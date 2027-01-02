mod activation_requests;
mod deepseek_tools_commands;
mod image_mcp_commands;
mod auto_takeover;
mod cloud_sync_commands;
pub mod commands;
mod codex_wsl_sync_commands;
mod dynamic_route_commands;
mod extension_panel;
mod fingerprint_commands;
mod gateway_commands;
mod gateway_extras_commands;
mod global_dictation;
pub mod install;
mod lightweight;
mod layout_snapshot;
mod prompt_presets_commands;
mod provider_lookup_commands;
mod request_inspect_commands;
mod resource_import_commands;
mod runtime_health;
mod session_retention;
mod skill_backup_usage;
mod skill_installer;
mod tray_panel;
mod window_theme;
mod shutdown_watchdog;
#[cfg(any(windows, test))]
mod windows_crash_summary;

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, WindowEvent};

pub(crate) const TRAY_ID: &str = "codex_plus_tray";
/// 主窗口的标签。轻量模式下主窗口会被销毁、按需重建（#2677），统一按这个标签查找。
pub(crate) const MAIN_WINDOW_LABEL: &str = "main";
/// 主窗口按需重建时加载的页面。
const MAIN_WINDOW_URL: &str = "/index.html";

static APP_EXITING: AtomicBool = AtomicBool::new(false);
static SHUTDOWN_STARTED: AtomicBool = AtomicBool::new(false);
static SHUTDOWN_COMPLETE: AtomicBool = AtomicBool::new(false);
/// 防止启动期或轻量模式重建期间多次触发显示请求时并发拉起多个等待任务（#3909）。
static SHOW_WHEN_READY_PENDING: AtomicBool = AtomicBool::new(false);
static SHOW_RESTORE_MAXIMIZED: AtomicBool = AtomicBool::new(false);
/// 二次启动的显示请求；用户关窗后，此前的请求作废（#3955）。
static ACTIVATION_REQUESTS: activation_requests::ActivationRequests =
    activation_requests::ActivationRequests::new();
/// 整个退出流程的等待上限，包含清理完成后的最终框架退出。
const SHUTDOWN_WATCHDOG: u64 = 10;
const TRAY_MENU_SHOW: &str = "tray_show_main";
const TRAY_MENU_QUIT: &str = "tray_quit_app";
const MANAGER_NAVIGATION_EVENT: &str = "manager-navigation-requested";
/// 网页链接存下待确认的供应商导入后通知界面读取。
const PENDING_IMPORT_CHANGED_EVENT: &str = "manager-pending-import-changed";
/// 主窗口 / 托盘面板隐藏或显示时通知前端暂停或恢复轮询（#3623）。
pub(crate) const WINDOW_VISIBILITY_EVENT: &str = "codex-plus-window-visibility";

pub(crate) fn app_is_exiting() -> bool {
    APP_EXITING.load(Ordering::SeqCst)
}

fn shutdown_entry_snapshot(code: Option<i32>) -> serde_json::Value {
    serde_json::json!({
        "code": code,
        "appExiting": APP_EXITING.load(Ordering::SeqCst),
        "shutdownStarted": SHUTDOWN_STARTED.load(Ordering::SeqCst),
        "cleanupComplete": SHUTDOWN_COMPLETE.load(Ordering::SeqCst),
        "observedAtMs": std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64,
    })
}

fn record_shutdown_entry(event: &'static str, detail: serde_json::Value) {
    shutdown_watchdog::record_best_effort(move || {
        let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(event, detail);
    });
}

/// Codex 钩子分发：`--codex-plus-hook <事件>`，由 Codex 在对应时机经 shell 调用。
pub fn run_extension_hook(event: &str) -> i32 {
    let manager = commands::default_user_script_manager();
    // 钩子进程不托管后台：服务调用经 Codex 页面桥接转发（钩子不继承管理器环境，按默认状态目录找端口）。
    codex_plus_core::extension_backend::set_remote_bridge_ports(extension_debug_ports(
        &codex_plus_core::paths::default_app_state_dir(),
    ));
    tauri::async_runtime::block_on(codex_plus_core::extension_hooks::run_cli(&manager, event))
}

/// 宿主调用：`--codex-plus-host-call`，本地拓展的 Node 进程经它读写会话、调模型、问用户。
pub fn run_extension_host_call() -> i32 {
    let manager = commands::default_user_script_manager();
    codex_plus_core::extension_backend::set_remote_bridge_ports(extension_debug_ports(
        &codex_plus_core::paths::default_app_state_dir(),
    ));
    tauri::async_runtime::block_on(codex_plus_core::extension_backend::run_host_call_cli(&manager))
}

/// 钩子和本地拓展宿主按状态目录查找已启动的 Codex。
fn extension_debug_ports(state_dir: &std::path::Path) -> Vec<u16> {
    let mut ports = Vec::new();
    let mut push = |port: Option<u16>| {
        if let Some(port) = port.filter(|port| *port > 0) {
            if !ports.contains(&port) {
                ports.push(port);
            }
        }
    };
    let latest = |path: std::path::PathBuf| {
        codex_plus_core::status::StatusStore::new(path)
            .load_latest()
            .ok()
            .flatten()
            .and_then(|status| status.debug_port)
    };
    push(latest(state_dir.join("latest-status.json")));
    if let Some(base) = codex_plus_core::user_dirs::BaseDirs::new() {
        push(latest(base.home_dir().join(".codex-session-delete/latest-status.json")));
    }
    push(Some(9229));
    ports
}

/// 卸载清理：把走网关的 Agent 恢复成直连（见 [`gateway_commands::restore_for_uninstall`]）。
pub fn restore_gateway_for_uninstall() -> anyhow::Result<()> {
    gateway_commands::restore_for_uninstall()
}

pub fn run() {
    install_panic_logger();
    let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
        "manager.start",
        serde_json::json!({
            "version": env!("CARGO_PKG_VERSION")
        }),
    );
    let Some(_guard) = acquire_single_instance_guard() else {
        return;
    };
    #[cfg(target_os = "macos")]
    if let Some(root) = codex_plus_core::install::default_install_root() {
        match codex_plus_core::install::macos::migrate_legacy_manager_bundle(&root) {
            Ok(Some(archive)) => {
                let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                    "manager.legacy_manager_migrated",
                    serde_json::json!({ "archive": archive }),
                );
            }
            Ok(None) => {}
            Err(error) => {
                let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                    "manager.legacy_manager_migration_failed",
                    serde_json::json!({ "message": error.to_string() }),
                );
            }
        }
    }
    if let Ok(settings) = codex_plus_core::settings::SettingsStore::default().load() {
        codex_plus_launcher::sync_usage_history_capture();
        // 请求体上限是运行期策略：管理器启动即按设置应用，之后启动的 helper 直接继承，
        // 不必等完整启动流程。环境变量仍由 launcher 侧统一优先。
        codex_plus_core::launcher::set_http_body_limit_bytes(
            settings.helper_max_request_body_bytes(),
        );
    }
    let autostart = std::env::args().any(|arg| arg == "--autostart");
    let start_minimized = autostart && codex_plus_core::watcher::watcher_start_minimized();
    let start_codex_at_login = autostart && codex_plus_core::watcher::watcher_start_codex();
    let start_codex_on_open = !autostart && codex_plus_core::watcher::watcher_start_codex_on_open();
    let app_result = tauri::Builder::default()
        .manage(extension_panel::PanelDocuments::default())
        .register_uri_scheme_protocol("cpp-panel", |context, request| {
            context.app_handle().state::<extension_panel::PanelDocuments>()
                .serve(context.webview_label(), &request)
        })
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            lightweight::install_ready_listener(app.handle());
            // 先按隐藏创建主窗口，等前端加载完成（监听、主题底色同步与首帧绘制就绪）再显示：
            // 直接可见地创建会先闪一帧未渲染的空白窗口（#3794、#3909）。等不到就绪时超时兜底显示。
            build_main_window(app.handle(), MAIN_WINDOW_URL, false)?;
            if !start_minimized {
                schedule_show_main_window_when_ready(app.handle(), false);
            }
            install_tray(app)?;
            gateway_commands::set_app_handle(app.handle().clone());
            // Codex 钩子的分发条目里写的是程序绝对路径：程序换了位置（更新、换安装目录）后
            // 旧条目会指向不存在的路径，启动时按当前程序与拓展同步一次。没有拓展钩子时只读不写。
            tauri::async_runtime::spawn_blocking(|| {
                let report = codex_plus_core::extension_hooks::sync_default(&commands::default_user_script_manager());
                if report["error"].is_string() {
                    codex_plus_core::user_scripts::notify_user_scripts_changed();
                }
            });
            codex_plus_core::settings::set_external_settings_change_listener(
                || {
                    codex_plus_launcher::sync_usage_history_capture();
                    gateway_commands::notify_settings_changed();
                },
            );
            let scripts_app = app.handle().clone();
            codex_plus_core::user_scripts::on_user_scripts_changed(move || {
                if let Err(error) = scripts_app.emit("codex-plus-user-scripts-changed", ()) {
                    eprintln!("通知管理器刷新拓展状态失败：{error}");
                }
            });
            // Codex 页面里的「供应商」页经 bridge 调这里的保存 / 切换（core `provider_page`）。
            codex_plus_core::provider_page::set_provider_page_host(commands::provider_page_host());
            // Codex 设置页里的「全局听写热键」经 bridge 调这里保存并重新注册（热键回调在管理器进程里）。
            codex_plus_core::global_dictation::set_apply_host(global_dictation::save_and_apply_config);
            if start_minimized {
                set_manager_activation_policy(app.handle(), false);
            }
            let navigation_app = app.handle().clone();
            codex_plus_launcher::set_navigation_handler(move |_payload| {
                let app = navigation_app.clone();
                navigation_app.run_on_main_thread(move || {
                    show_main_window(&app);
                    let _ = app.emit(MANAGER_NAVIGATION_EVENT, ());
                })?;
                Ok(())
            });
            start_window_activation_listener(app.handle().clone());
            let start_codex = start_codex_at_login || start_codex_on_open;
            commands::resume_existing_codex_background(app.handle().clone(), start_codex);
            // 网关模式：有 Agent 走网关时常驻 helper 必须在线。后台线程里跑，
            // WSL 网卡查询与监听绑定不拖慢窗口出现。自动启动路径已在同一后台任务中
            // 先完成网关恢复和 live 配置同步，避免它晚于 Codex app-server 写配置。
            if !start_codex {
                gateway_commands::start_from_saved_state_in_background();
            }
            gateway_commands::start_model_watch();
            session_retention::start_scheduler();
            // 自动接管官方 App（默认关闭）：设置里开着才起守护线程。
            auto_takeover::start_supervisor();
            if let Err(error) = global_dictation::apply_config() {
                let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                    "dictation.global_hotkey_start_failed",
                    serde_json::json!({ "message": error.to_string() }),
                );
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            deepseek_tools_commands::deepseek_tools_request,
            image_mcp_commands::image_mcp_request,
            commands::backend_version,
            commands::consume_pending_manager_navigation,
            commands::load_overview,
            commands::codex_app_running,
            commands::launch_codex_plus,
            commands::get_full_access_lock_status,
            commands::set_full_access_lock,
            commands::restart_codex_plus,
            commands::stop_codex_plus,
            commands::load_settings,
            commands::load_tray_settings,
            codex_wsl_sync_commands::codex_wsl_sync_request,
            commands::load_request_logs,
            commands::load_request_flow,
            commands::clear_request_logs,
            commands::reveal_log_file,
            commands::cancel_request_log_live,
            commands::dictation_local_model_status,
            commands::download_dictation_local_model,
            commands::load_global_dictation_hotkey,
            commands::set_global_dictation_hotkey,
            commands::native_browser_status,
            commands::save_settings,
            commands::save_imported_settings,
            commands::set_manager_agent_focus,
            commands::list_tools,
            commands::test_vlm,
            provider_lookup_commands::fetch_provider_models,
            provider_lookup_commands::lookup_model_prices,
            cloud_sync_commands::cloud_sync_request,
            dynamic_route_commands::dynamic_route_request,
            gateway_extras_commands::gateway_extras_request,
            prompt_presets_commands::prompt_presets_request,
            request_inspect_commands::request_inspect_request,
            resource_import_commands::resource_import_request,
            gateway_commands::gateway_request_policy_mode,
            gateway_commands::load_gateway,
            gateway_commands::load_tray_gateway,
            gateway_commands::start_configured_helper,
            gateway_commands::save_gateway_binding,
            gateway_commands::preview_gateway_disconnect,
            gateway_commands::disable_gateway_binding,
            gateway_commands::disable_gateway_binding_full_switch,
            gateway_commands::use_gateway_own_model,
            gateway_commands::save_gateway_own_models_shown,
            gateway_commands::set_gateway_pool_member,
            gateway_commands::rotate_gateway_token,
            gateway_commands::reset_gateway_model_selections,
            gateway_commands::save_gateway_model_suffix,
            gateway_commands::save_gateway_responses_websocket,
            gateway_commands::sync_codex_websocket_config,
            gateway_commands::save_gateway_redaction,
            gateway_commands::save_gateway_auto_group,
            gateway_commands::save_gateway_auto_group_settings,
            gateway_commands::reorder_gateway_auto_group_members,
            gateway_commands::sync_gateway_auto_groups_to_provider_order,
            gateway_commands::set_gateway_auto_group_enabled,
            gateway_commands::save_gateway_auto_models,
            gateway_commands::save_gateway_favorites,
            gateway_commands::save_gateway_options,
            gateway_commands::load_gateway_port,
            gateway_commands::save_gateway_port,
            gateway_commands::save_gateway_subagent_model_policy,
            gateway_commands::save_gateway_context_preset,
            gateway_commands::save_gateway_native_model_default,
            gateway_commands::save_gateway_subscription_reset_priority,
            gateway_commands::reset_gateway_key_health,
            gateway_commands::reset_all_gateway_key_health,
            gateway_commands::set_gateway_key_temporarily_disabled,
            gateway_commands::create_gateway_provider,
            gateway_commands::update_gateway_provider,
            gateway_commands::get_native_auth_state,
            gateway_commands::repair_codex_login_metadata,
            gateway_commands::set_native_auth_account,
            gateway_commands::set_codex_login_identity,
            gateway_commands::add_gateway_provider_key,
            gateway_commands::remove_gateway_provider_account,
            gateway_commands::save_gateway_credentials,
            gateway_commands::set_gateway_provider_rotation,
            gateway_commands::set_gateway_credential_settings,
            gateway_commands::set_gateway_credential_order,
            gateway_commands::replace_gateway_provider_key,
            gateway_commands::delete_gateway_provider_key,
            gateway_commands::test_gateway_provider,
            gateway_commands::cancel_gateway_provider_test,
            gateway_commands::probe_gateway_model_reasoning_levels,
            gateway_commands::cancel_gateway_model_reasoning_probe,
            fingerprint_commands::get_fingerprint_bank_status,
            fingerprint_commands::refresh_fingerprint_bank,
            fingerprint_commands::run_gateway_model_fingerprint,
            fingerprint_commands::cancel_gateway_model_fingerprint,
            gateway_commands::refresh_gateway_reset_credits,
            gateway_commands::consume_gateway_reset_card,
            gateway_commands::abandon_gateway_reset_operation,
            gateway_commands::delete_gateway_provider,
            gateway_commands::preview_gateway_provider_models_sync,
            gateway_commands::apply_gateway_provider_models_sync,
            gateway_commands::preview_gateway_provider_meta_sync,
            gateway_commands::apply_gateway_provider_windows_sync,
            gateway_commands::apply_gateway_provider_reasoning_sync,
            gateway_commands::save_gateway_provider_models,
            gateway_commands::refresh_gateway_quota,
            gateway_commands::load_gateway_quota_history,
            gateway_commands::load_gateway_quota_value,
            gateway_commands::sync_gateway_provider_prices,
            gateway_commands::set_gateway_responses_files,
            gateway_commands::set_gateway_provider_enabled,
            gateway_commands::reorder_gateway_providers,
            gateway_commands::save_gateway_group,
            gateway_commands::save_gateway_group_settings,
            gateway_commands::reorder_gateway_group_members,
            gateway_commands::set_gateway_group_enabled,
            gateway_commands::delete_gateway_group,
            gateway_commands::reveal_gateway_agent_config,
            gateway_commands::read_relay_common_config,
            gateway_commands::load_gateway_usage,
            gateway_commands::load_codex_session_usage,
            gateway_commands::clear_gateway_usage,
            gateway_commands::load_gateway_balances,
            gateway_commands::probe_gateway_provider_billing,
            gateway_commands::login_gateway_chatgpt,
            gateway_commands::import_gateway_chatgpt_auth_json,
            gateway_commands::copy_gateway_provider_to_direct,
            gateway_commands::start_gateway_copilot_login,
            gateway_commands::finish_gateway_copilot_login,
            gateway_commands::login_gateway_grok,
            gateway_commands::start_gateway_subscription_login,
            gateway_commands::finish_gateway_subscription_login,
            gateway_commands::login_gateway_chatgpt_api,
            gateway_commands::cancel_gateway_login,
            gateway_commands::gateway_login_url,
            gateway_commands::import_gateway_providers,
            gateway_commands::save_gateway_provider_extras,
            gateway_commands::save_gateway_provider_limits,
            gateway_commands::save_gateway_provider_newapi_access,
            gateway_commands::save_gateway_provider_windows,
            gateway_commands::save_gateway_provider_metadata,
            gateway_commands::gateway_provider_reasoning,
            gateway_commands::save_gateway_image_model,
            gateway_commands::save_gateway_image_inline,
            tray_panel::tray_panel_action,
            tray_panel::tray_panel_enabled,
            tray_panel::set_tray_panel_enabled,
            tray_panel::refresh_tray_mode,
            lightweight::lightweight_mode_enabled,
            lightweight::set_lightweight_mode_enabled,
            lightweight::main_window_prepare,
            lightweight::main_window_release_when_hidden,
            window_theme::sync_main_window_theme,
            commands::query_builtin_model_metadata,
            commands::builtin_model_metadata_index,
            commands::load_ccs_providers,
            commands::import_ccs_providers,
            commands::load_magpie_providers,
            commands::import_magpie_providers,
            commands::load_pending_provider_import,
            commands::confirm_pending_provider_import,
            commands::dismiss_pending_provider_import,
            commands::list_local_sessions,
            commands::list_project_sessions,
            commands::list_source_group_sessions,
            commands::save_session_source_rules,
            commands::save_session_retention_policy,
            commands::get_session_retention_status,
            commands::inspect_session_retention_undo,
            commands::undo_session_retention,
            commands::delete_local_session,
            commands::delete_local_sessions,
            commands::undo_delete_local_sessions,
            commands::archive_local_sessions,
            commands::preview_session_relocation,
            commands::apply_session_relocation,
            commands::load_provider_sync_targets,
            commands::repair_session_index,
            commands::load_session_index_repair_report,
            commands::preview_session_index_cleanup,
            commands::preview_provider_sync,
            commands::apply_session_index_cleanup,
            commands::sync_providers_now,
            commands::load_provider_sync_recovery,
            commands::recover_provider_sync,
            commands::list_native_installed_plugins,
            commands::refresh_plugin_market,
            commands::install_plugin_market_item,
            commands::uninstall_plugin_market_item,
            commands::plugin_market_install_status,
            commands::refresh_user_script_inventory,
            commands::reload_user_scripts,
            commands::set_user_scripts_enabled,
            commands::set_user_scripts_skip_next_start,
            commands::set_user_script_enabled,
            commands::set_extension_config,
            commands::update_extension_config_live,
            commands::extension_manager_page,
            extension_panel::discard_extension_panel,
            commands::extension_manager_asset,
            commands::extension_manager_preview,
            commands::extension_manager_readme,
            commands::extension_page_call,
            commands::extension_manager_backend_call,
            commands::extension_manager_data,
            commands::delete_user_script,
            commands::refresh_skill_catalog,
            commands::list_installed_skills,
            commands::list_skill_versions,
            commands::manage_skill_version,
            commands::list_skill_file_times,
            commands::find_skill_repository_matches,
            commands::apply_skill_repository_matches,
            commands::discover_skill_source_evidence,
            commands::preview_skill_duplicates,
            commands::archive_skill_duplicate,
            commands::preview_skill_in_place_update,
            commands::discard_skill_in_place_update_preview,
            commands::execute_skill_in_place_update,
            commands::import_ccs_skills,
            commands::import_local_skills,
            commands::export_skill_bundle,
            commands::import_skill_bundle,
            commands::install_skill,
            commands::update_skill,
            commands::set_skill_enabled,
            commands::set_skill_enabled_for,
            commands::uninstall_skill,
            commands::restore_skill_backup,
            commands::delete_skill_backup,
            skill_backup_usage::skill_backup_usage,
            skill_installer::list_skill_installers,
            skill_installer::inspect_skill_installer,
            skill_installer::check_skill_installer,
            skill_installer::apply_skill_installer,
            commands::upsert_skill_repo,
            commands::inspect_skill_repo,
            commands::delete_skill_repo,
            commands::open_external_url,
            commands::open_local_project_thread,
            commands::repair_shortcuts,
            commands::load_watcher_state,
            commands::set_watcher_enabled,
            commands::set_watcher_start_minimized,
            commands::set_watcher_start_codex,
            commands::set_watcher_start_codex_on_open,
            commands::load_relay_proxy,
            commands::load_relay_proxies,
            commands::release_codex_model_catalog,
            commands::ssh_provider_session,
            commands::set_relay_proxy,
            commands::load_relay_feature,
            commands::set_relay_feature,
            // 自动接管官方 App：前端 invoke 找不到命令时是运行期静默失败，
            // 没有编译期兜底，所以这三个必须注册在这里（契约测试会守）。
            commands::load_auto_takeover_state,
            commands::take_over_codex_now,
            commands::pause_auto_takeover_for_instance,
            commands::read_latest_logs,
            commands::clear_logs,
            commands::scan_agent_cache,
            commands::clean_agent_cache,
            commands::copy_diagnostics,
            commands::export_settings,
            commands::preview_import_settings,
            commands::set_settings_path,
            commands::reset_settings_path,
            commands::reset_settings,
            commands::relay_status,
            commands::read_relay_files,
            commands::check_env_conflicts,
            commands::check_relay_environment,
            commands::remove_env_conflicts,
            commands::save_relay_file,
            commands::write_diagnostic_event,
            commands::backfill_relay_profile_from_live,
            commands::list_context_entries,
            commands::read_live_context_entries,
            commands::sync_live_context_entries,
            commands::upsert_context_entry,
            commands::apply_context_entry,
            commands::delete_context_entry,
            commands::parse_mcp_entry,
            commands::inspect_mcp_startup,
            commands::build_mcp_entry,
            commands::preview_mcp_servers_json,
            commands::import_mcp_servers_json,
            commands::extract_relay_common_config,
            commands::test_relay_profile,
            commands::diagnose_relay_profile,
            commands::fetch_relay_profile_models,
            commands::probe_relay_billing,
            commands::switch_relay_profile,
            commands::apply_relay_injection,
            commands::apply_pure_api_injection,
            commands::clear_relay_injection,
            manager_exit_app,
            manager_hide_to_tray,
            update_tray_labels
        ])
        .build(tauri::generate_context!());
    match app_result {
        Ok(app) => app.run(|app_handle, event| {
            if let tauri::RunEvent::ExitRequested { api, code, .. } = &event {
                if code.is_none() && !APP_EXITING.load(Ordering::SeqCst) {
                    // 轻量模式销毁主窗口时，Tauri 可能发出不带退出码的请求；后端、网关和托盘
                    // 必须继续运行。真正退出由托盘、app.exit 或已设置 APP_EXITING 的路径触发。
                    api.prevent_exit();
                    return;
                }
                let detail = shutdown_entry_snapshot(*code);
                let start_shutdown = if !SHUTDOWN_COMPLETE.load(Ordering::SeqCst) {
                    api.prevent_exit();
                    !SHUTDOWN_STARTED.swap(true, Ordering::SeqCst)
                } else {
                    false
                };
                if start_shutdown {
                    APP_EXITING.store(true, Ordering::SeqCst);
                    shutdown_watchdog::arm(
                        std::time::Duration::from_secs(SHUTDOWN_WATCHDOG),
                        || {
                            let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                                "app.shutdown_watchdog_forced",
                                serde_json::json!({
                                    "waitedSeconds": SHUTDOWN_WATCHDOG,
                                    "cleanupComplete": SHUTDOWN_COMPLETE.load(Ordering::SeqCst),
                                }),
                            );
                        },
                    );
                    session_retention::begin_shutdown();
                }
                // 入口状态已采样；首次退出必须先启用兜底，再交给后台写盘。
                record_shutdown_entry("app.exit_requested", detail);
                if start_shutdown {
                    auto_takeover::stop_supervisor();
                    let app = app_handle.clone();
                    tauri::async_runtime::spawn_blocking(move || {
                        session_retention::wait_for_mutations();
                        if let Err(error) = codex_plus_launcher::shutdown() {
                            let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                                "app.shutdown_failed",
                                serde_json::json!({ "message": error.to_string() }),
                            );
                        }
                        // 常驻本地代理只在 Codex++ 退出时停止；Codex 会话结束
                        // 不会关它（见 core::resident_helper）。
                        gateway_commands::restore_for_exit();
                        codex_plus_core::resident_helper::stop_resident_helper();
                        SHUTDOWN_COMPLETE.store(true, Ordering::SeqCst);
                        app.exit(0);
                    });
                }
            }
            #[cfg(target_os = "macos")]
            match event {
                tauri::RunEvent::Opened { urls } => {
                    for url in urls {
            if handle_resource_import_url(url.as_str()) || handle_provider_import_url(url.as_str()) {
                            show_main_window(app_handle);
                            // 界面收到后读一次待确认导入并弹确认框（不再轮询）。
                            let _ = app_handle.emit(PENDING_IMPORT_CHANGED_EVENT, ());
                        }
                    }
                }
                tauri::RunEvent::Reopen { .. } => {
                    show_main_window(app_handle);
                }
                _ => {}
            }

            #[cfg(not(target_os = "macos"))]
            let _ = (app_handle, event);
        }),
        Err(error) => {
            let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                "manager.run_failed",
                serde_json::json!({
                    "error": error.to_string()
                }),
            );
        }
    }
}

pub fn handle_resource_import_url(url: &str) -> bool {
    if !codex_plus_core::resource_import_link::is_resource_import_url(url) {
        return false;
    }
    match codex_plus_core::resource_import_link::save_pending_resource_import_from_url(url) {
        Ok(request) => {
            let kind = match &request {
                codex_plus_core::resource_import_link::ResourceImportRequest::Mcp(_) => "mcp",
                codex_plus_core::resource_import_link::ResourceImportRequest::Skill(_) => "skill",
                codex_plus_core::resource_import_link::ResourceImportRequest::Prompt(_) => "prompt",
            };
            let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                "manager.resource_import_url.pending",
                serde_json::json!({ "kind": kind }),
            );
            true
        }
        Err(error) => {
            let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                "manager.resource_import_url.failed",
                serde_json::json!({ "error": error.to_string() }),
            );
            false
        }
    }
}

/// 网页导入链接（codexplusplus://v1/import/provider?…）：存为待确认导入，界面读到后弹出确认框。
/// Windows 从启动参数传进来（新进程存好后唤起已有窗口，界面在窗口获得焦点时读取），
/// macOS 由系统的「打开 URL」事件送达（应用已在运行时也走这里，随后发 `PENDING_IMPORT_CHANGED_EVENT`）。
pub fn handle_provider_import_url(url: &str) -> bool {
    if !url.starts_with("codexplusplus://") {
        return false;
    }
    match codex_plus_core::provider_import::save_pending_provider_import_from_url(url) {
        Ok(request) => {
            let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                "manager.provider_import_url.pending",
                serde_json::json!({
                    "name": request.name,
                    "baseUrl": request.base_url,
                    "target": request.target
                }),
            );
            true
        }
        Err(error) => {
            let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                "manager.provider_import_url.failed",
                serde_json::json!({
                    "error": error.to_string()
                }),
            );
            false
        }
    }
}

fn install_tray<R: tauri::Runtime>(app: &tauri::App<R>) -> tauri::Result<()> {
    let show_item = MenuItem::with_id(app, TRAY_MENU_SHOW, "显示主窗口", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, TRAY_MENU_QUIT, "退出程序", true, None::<&str>)?;
    let tray_menu = Menu::with_items(app, &[&show_item, &quit_item])?;

    let mut tray_builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&tray_menu)
        .tooltip("Codex++")
        .on_menu_event(|app, event| match event.id.as_ref() {
            TRAY_MENU_SHOW => {
                show_main_window(app);
            }
            TRAY_MENU_QUIT => {
                record_shutdown_entry("app.tray_quit", shutdown_entry_snapshot(None));
                APP_EXITING.store(true, Ordering::SeqCst);
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            // 快捷面板打开时左键单击交给面板；关掉时保持原来的行为。
            if tray_panel::handle_tray_event(tray.app_handle(), &event) {
                return;
            }
            if tray_event_shows_main_window(&event) {
                show_main_window(tray.app_handle());
            }
        });

    // 左键单击是否弹出菜单按平台区分（issue #2676）：Windows 的托盘惯例是
    // 左键唤起主窗口、右键弹菜单；macOS 菜单栏图标惯例是任意点击弹出菜单，
    // Linux 同样保持既有行为不变。
    #[cfg(windows)]
    {
        tray_builder = tray_builder.show_menu_on_left_click(false);
    }
    #[cfg(not(windows))]
    {
        // macOS 27 上托盘创建后再调用 set_show_menu_on_left_click(false)
        // 可能已经错过原生入口初始化。面板是默认开启的，创建时就决定左键是否交给菜单。
        tray_builder = tray_builder.show_menu_on_left_click(!tray_panel::enabled());
    }

    #[cfg(target_os = "macos")]
    {
        // 系统按 18pt 显示，不加标题占据菜单栏空间。
        // 模板模式：跟其他菜单栏图标统一着色，深浅色菜单栏自动适配。
        tray_builder = tray_builder.icon(macos_tray_icon()).icon_as_template(true);
    }
    #[cfg(not(target_os = "macos"))]
    if let Some(icon) = app.default_window_icon().cloned() {
        tray_builder = tray_builder.icon(icon);
    }

    // Tauri 的资源表持有托盘对象，局部句柄释放不会移除菜单栏入口。
    let _ = tray_builder.build(app)?;
    tray_panel::apply_tray_mode(app.handle(), TRAY_ID);
    Ok(())
}

// 托盘图标事件是否唤起主窗口（issue #2676）。Windows 遵循「左键单击唤窗、
// 右键弹菜单」的平台惯例，单击在按钮抬起时触发一次；其余平台左键仍由托盘
// 菜单处理，只保留原有的左键双击唤窗行为，macOS / Linux 行为不变。
fn tray_event_shows_main_window(event: &TrayIconEvent) -> bool {
    let left_click_up = matches!(
        event,
        TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        }
    );
    let left_double_click = matches!(
        event,
        TrayIconEvent::DoubleClick {
            button: MouseButton::Left,
            ..
        }
    );
    left_double_click || (cfg!(windows) && left_click_up)
}

#[cfg(any(target_os = "macos", test))]
fn macos_tray_icon() -> tauri::image::Image<'static> {
    // 模板图标只看透明度。品牌 logo 的白十字和灰阴影本身不透明，直接用会糊成
    // 两块实心方块，所以按「偏橙程度」（R - B）重算 alpha：橙色块保留，
    // 白十字/阴影抠空，过渡带线性渐变保留抗锯齿边缘。
    let brand = tauri::include_image!("icons/icon.png");
    let rgba = brand
        .rgba()
        .chunks_exact(4)
        .flat_map(|pixel| {
            let warmth = pixel[0].saturating_sub(pixel[2]) as u32;
            let coverage = warmth.saturating_sub(40).min(60) * 255 / 60;
            let alpha = (coverage * pixel[3] as u32 / 255) as u8;
            [0, 0, 0, alpha]
        })
        .collect();
    tauri::image::Image::new_owned(rgba, brand.width(), brand.height())
}

#[cfg(test)]
mod tray_tests {
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconEvent, TrayIconId};
    use tauri::{PhysicalPosition, Rect};

    #[test]
    fn macos_tray_template_keeps_the_blocks_and_hollows_out_the_crosses() {
        let icon = super::macos_tray_icon();
        assert_eq!(icon.width(), icon.height());
        let size = icon.width() as usize;
        let alpha_at = |x: usize, y: usize| icon.rgba()[(y * size + x) * 4 + 3];
        // 坐标按 512px 品牌图取比例：前方块正面左侧为橙色，前方十字中心为白色。
        let at = |fraction: f32| (fraction * size as f32) as usize;
        assert_eq!(alpha_at(at(0.15), at(0.5)), 255, "橙色方块应不透明");
        assert_eq!(alpha_at(at(0.37), at(0.64)), 0, "白十字应抠空");
        assert_eq!(alpha_at(0, 0), 0, "背景应透明");
        // 模板图标只用 alpha，颜色通道统一为黑。
        assert!(icon.rgba().chunks_exact(4).all(|pixel| pixel[..3] == [0, 0, 0]));
    }

    fn click(button: MouseButton, button_state: MouseButtonState) -> TrayIconEvent {
        TrayIconEvent::Click {
            id: TrayIconId::new(super::TRAY_ID),
            position: PhysicalPosition::default(),
            rect: Rect::default(),
            button,
            button_state,
        }
    }

    fn double_click(button: MouseButton) -> TrayIconEvent {
        TrayIconEvent::DoubleClick {
            id: TrayIconId::new(super::TRAY_ID),
            position: PhysicalPosition::default(),
            rect: Rect::default(),
            button,
        }
    }

    // issue #2676：左键单击唤窗只在 Windows 生效；右键留给托盘菜单，
    // 按下的中间过程不触发；左键双击唤窗是各平台原有行为，保持不变。
    // CI 只在 Windows 跑测试，平台门控的守护见 windows_subsystem.rs 的
    // 文本断言；这里按平台各写死字面量，避免 assert_eq!(…, cfg!(windows))
    // 在单一平台上沦为同义反复。
    #[test]
    fn tray_left_click_restores_the_main_window_only_on_windows() {
        #[cfg(windows)]
        assert!(super::tray_event_shows_main_window(&click(
            MouseButton::Left,
            MouseButtonState::Up
        )));
        #[cfg(not(windows))]
        assert!(!super::tray_event_shows_main_window(&click(
            MouseButton::Left,
            MouseButtonState::Up
        )));
        assert!(!super::tray_event_shows_main_window(&click(
            MouseButton::Right,
            MouseButtonState::Up
        )));
        assert!(!super::tray_event_shows_main_window(&click(
            MouseButton::Middle,
            MouseButtonState::Up
        )));
        assert!(!super::tray_event_shows_main_window(&click(
            MouseButton::Left,
            MouseButtonState::Down
        )));
        assert!(super::tray_event_shows_main_window(&double_click(
            MouseButton::Left
        )));
        assert!(!super::tray_event_shows_main_window(&double_click(
            MouseButton::Right
        )));
        assert!(!super::tray_event_shows_main_window(
            &TrayIconEvent::Enter {
                id: TrayIconId::new(super::TRAY_ID),
                position: PhysicalPosition::default(),
                rect: Rect::default(),
            }
        ));
    }
}

/// 按 tauri.conf.json 里 main 窗口的配置创建主窗口（标题、尺寸、最小尺寸、图标、主题底色），并挂上窗口事件。
/// 启动时和轻量模式下按需重建（#2677）都走这里，保证重建后的窗口与首次启动一致。
fn build_main_window<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    url: &str,
    visible: bool,
) -> tauri::Result<tauri::WebviewWindow<R>> {
    let (theme_preference, initial_bg_color) = window_theme::initial_builder_theme_and_color();
    let mut main_window_builder = tauri::WebviewWindowBuilder::new(
        app,
        MAIN_WINDOW_LABEL,
        tauri::WebviewUrl::App(url.into()),
    )
    .title("Codex++")
    .visible(visible)
    .focused(visible)
    .inner_size(1180.0, 820.0)
    .min_inner_size(960.0, 720.0);
    // 建窗前同步对齐原生窗口（HWND WM_ERASEBKGND）与 WebView（WebView2 DefaultBackgroundColor）底色（#3909）。
    if let Some(color) = initial_bg_color {
        main_window_builder = main_window_builder.background_color(color);
    }
    // Windows 上同步窗口级主题（DWM 标题栏明暗与 WebView2 PreferredColorScheme）；
    // macOS 上 `theme` 是应用级外观且使用 Overlay 标题栏，不在这里覆写。
    #[cfg(windows)]
    {
        main_window_builder =
            main_window_builder.theme(window_theme::tauri_theme_preference(theme_preference));
    }
    // macOS 去掉系统标题栏：红黄绿按钮浮在侧栏左上角（系统默认位置，中心约在顶部 14px），页面标题占据标题栏那一行。
    // 不用 traffic_light_position：实测首次显示时不生效，缩放后又可能跳回，按钮和标题会对不齐。
    // 前端据此给 <html> 加 mac-titlebar（见 mac-titlebar.ts），留出按钮位置并把标题行做成拖动区域。
    #[cfg(target_os = "macos")]
    {
        main_window_builder = main_window_builder
            .title_bar_style(tauri::TitleBarStyle::Overlay)
            .hidden_title(true);
    }
    if let Some(icon) = app.default_window_icon().cloned() {
        main_window_builder = main_window_builder.icon(icon)?;
    }
    lightweight::mark_main_window_loading();
    window_theme::reset_applied_color_cache();
    let main_window = main_window_builder.build()?;
    window_theme::apply_after_build(&main_window, theme_preference, initial_bg_color);
    #[cfg(windows)]
    ensure_windows_clip_children(&main_window);
    register_main_window_events(main_window.clone());
    Ok(main_window)
}

/// 取主窗口；轻量模式下已销毁时按原配置重建（保持隐藏，由调用方决定是否显示）。
/// 返回窗口以及它是不是刚建的。必须在主线程调用。
pub(crate) fn ensure_main_window<R: tauri::Runtime>(
    app_handle: &tauri::AppHandle<R>,
) -> Option<(tauri::WebviewWindow<R>, bool)> {
    if let Some(window) = app_handle.get_webview_window(MAIN_WINDOW_LABEL) {
        return Some((window, false));
    }
    match build_main_window(app_handle, MAIN_WINDOW_URL, false) {
        Ok(window) => {
            lightweight::restore_geometry(&window);
            let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                "manager.main_window_recreated",
                serde_json::json!({}),
            );
            Some((window, true))
        }
        Err(error) => {
            let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                "manager.main_window_recreate_failed",
                serde_json::json!({ "message": error.to_string() }),
            );
            None
        }
    }
}

fn register_main_window_events<R: tauri::Runtime>(window: tauri::WebviewWindow<R>) {
    let event_window = window.clone();
    let close_event_window = event_window.clone();
    let close_event_app = event_window.app_handle().clone();
    let focus_event_window = event_window.clone();
    let theme_event_window = event_window.clone();

    event_window.on_window_event(move |event| match event {
        WindowEvent::Focused(true) => {
            // 窗口被唤起（含外部实例直接 ShowWindow）：取消轻量模式尚未执行的销毁。
            lightweight::cancel_pending_release();
            // 外部实例通过 Win32 ShowWindow 唤起时，Tao 的 VISIBLE 标记可能仍为 false。
            // 仅在框架仍认为窗口隐藏时补一次 show()，避免每次聚焦都触发冗余的样式同步。
            #[cfg(windows)]
            if !focus_event_window.is_visible().unwrap_or(true) {
                let _ = focus_event_window.show();
                ensure_windows_clip_children(&focus_event_window);
            }
            sync_webview_visibility(&focus_event_window, true);
            let _ = focus_event_window.emit(MANAGER_NAVIGATION_EVENT, ());
        }
        WindowEvent::ThemeChanged(theme) => {
            // 系统外观变化时，跟随系统模式下同步更新 HWND 与 WebView2 底色（#3909）。
            window_theme::handle_system_theme_changed(&theme_event_window, *theme);
        }
        WindowEvent::Destroyed => {
            lightweight::mark_main_window_loading();
            window_theme::reset_applied_color_cache();
        }
        WindowEvent::CloseRequested { api, .. } => {
            if APP_EXITING.load(Ordering::SeqCst) {
                return;
            }

            api.prevent_close();
            lightweight::remember_geometry(&close_event_window);
            // Windows 上 Tao 的 VISIBLE 标记可能停在 false（窗口曾被 Win32 直接显示
            // 或隐藏），此时 hide() 会被框架当成重复操作跳过，窗口既不关闭也不隐藏
            // （issue #1542）。先强制同步为可见再隐藏，保证 hide() 真正执行。
            #[cfg(windows)]
            let _ = close_event_window.show();
            let _ = close_event_window.hide();
            sync_webview_visibility(&close_event_window, false);
            ACTIVATION_REQUESTS.note_hidden(read_window_activation_request);
            set_manager_activation_policy(&close_event_app, false);
            // 轻量模式：先隐藏，稍后销毁窗口释放 WebView 内存；关掉开关时只隐藏（#2677）。
            lightweight::schedule_release(&close_event_app);
        }
        _ => {}
    });
}

#[tauri::command]
fn manager_exit_app<R: tauri::Runtime>(app: tauri::AppHandle<R>) {
    record_shutdown_entry("app.manager_exit_app", shutdown_entry_snapshot(None));
    APP_EXITING.store(true, Ordering::SeqCst);
    app.exit(0);
}

#[tauri::command]
fn manager_hide_to_tray<R: tauri::Runtime>(window: tauri::WebviewWindow<R>) {
    let app_handle = window.app_handle();
    lightweight::remember_geometry(&window);
    let _ = window.hide();
    sync_webview_visibility(&window, false);
    ACTIVATION_REQUESTS.note_hidden(read_window_activation_request);
    set_manager_activation_policy(&app_handle, false);
    lightweight::schedule_release(app_handle);
}

/// 同步底层 WebView 的可见状态并通知前端（#3623）：
/// Tauri v2 的 `WebviewWindow::hide()` 在 Windows 上只调 Win32 `ShowWindow(SW_HIDE)`，
/// 不会调 `ICoreWebView2Controller::SetIsVisible(FALSE)`，导致 WebView2 隐藏到托盘后
/// `document.visibilityState` 长期保持 `"visible"`、前端轮询继续唤醒主进程。
pub(crate) fn sync_webview_visibility<R: tauri::Runtime>(
    window: &tauri::WebviewWindow<R>,
    visible: bool,
) {
    let webview: &tauri::Webview<R> = window.as_ref();
    if visible {
        let _ = webview.show();
    } else {
        let _ = webview.hide();
    }
    let _ = window.emit(WINDOW_VISIBILITY_EVENT, visible);
}

#[tauri::command]
fn update_tray_labels<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    show_label: String,
    quit_label: String,
    window_title: String,
) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let show_item = MenuItem::with_id(&app, TRAY_MENU_SHOW, &show_label, true, None::<&str>);
        let quit_item = MenuItem::with_id(&app, TRAY_MENU_QUIT, &quit_label, true, None::<&str>);
        if let (Ok(show), Ok(quit)) = (show_item, quit_item) {
            if let Ok(menu) = Menu::with_items(&app, &[&show, &quit]) {
                let _ = tray.set_menu(Some(menu));
            }
        }
    }
    if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        let _ = window.set_title(&window_title);
    }
}

/// 托盘快捷面板的「打开 Codex++」。
pub(crate) fn show_main_window_from<R: tauri::Runtime>(app_handle: &tauri::AppHandle<R>) {
    show_main_window(app_handle);
}

/// 托盘快捷面板的「退出」：与托盘菜单的退出一致。
pub(crate) fn request_app_exit<R: tauri::Runtime>(app_handle: &tauri::AppHandle<R>) {
    APP_EXITING.store(true, Ordering::SeqCst);
    app_handle.exit(0);
}

#[cfg(windows)]
fn ensure_windows_clip_children<R: tauri::Runtime>(window: &tauri::WebviewWindow<R>) {
    // tao 在每次变更 WindowFlags（如 show / maximize）时会用 SetWindowLongW 覆写 GWL_STYLE，
    // 这里在显示/最大化完成后补回 WS_CLIPCHILDREN，防止最大化时父窗口 WM_ERASEBKGND 盖住 WebView2（#3909）。
    if let Ok(hwnd) = window.hwnd() {
        codex_plus_core::windows_ensure_window_clip_children(hwnd.0 as isize);
    }
}

/// 立即把已存在的主窗口展示并聚焦。必须在主线程调用。
fn reveal_main_window_now<R: tauri::Runtime>(
    app_handle: &tauri::AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    restore_maximized: bool,
) {
    if APP_EXITING.load(Ordering::SeqCst) {
        return;
    }
    set_manager_activation_policy(app_handle, true);
    if window.is_minimized().unwrap_or(false) {
        let _ = window.unminimize();
    }
    // Windows 在显示一个已隐藏的最大化窗口时，tao 可能先恢复上次的普通窗口矩形，
    // 再在下一条消息里应用最大化状态。先在隐藏状态设置最大化，避免托盘恢复时闪过
    // 普通尺寸（#4032）。
    #[cfg(windows)]
    if restore_maximized {
        let _ = window.maximize();
    }
    // 先保证底层 WebView 可见再展示顶层窗口（#3623、#3909）。
    sync_webview_visibility(&window, true);
    let _ = window.show();
    #[cfg(not(windows))]
    if restore_maximized {
        let _ = window.maximize();
    }
    #[cfg(windows)]
    ensure_windows_clip_children(&window);
    let _ = window.set_focus();
}

/// 等主窗口前端就绪（含 20 秒兜底超时）后回到主线程显示窗口；同一加载周期内去重。
fn schedule_show_main_window_when_ready<R: tauri::Runtime>(
    app_handle: &tauri::AppHandle<R>,
    restore_maximized: bool,
) {
    if restore_maximized {
        SHOW_RESTORE_MAXIMIZED.store(true, Ordering::SeqCst);
    }
    if SHOW_WHEN_READY_PENDING
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    let startup_app = app_handle.clone();
    let ready_app = startup_app.clone();
    tauri::async_runtime::spawn(async move {
        lightweight::main_window_wait_ready().await;
        let _ = startup_app.run_on_main_thread(move || {
            SHOW_WHEN_READY_PENDING.store(false, Ordering::SeqCst);
            let maximize = SHOW_RESTORE_MAXIMIZED.swap(false, Ordering::SeqCst);
            if APP_EXITING.load(Ordering::SeqCst) {
                return;
            }
            if let Some(window) = ready_app.get_webview_window(MAIN_WINDOW_LABEL) {
                reveal_main_window_now(&ready_app, window, maximize);
            }
        });
    });
}

/// 所有「打开主窗口」的入口（托盘、Dock、二次启动、导航请求、快捷面板）都走这里：
/// 窗口在且前端已就绪就立即显示并聚焦；刚在轻量模式下重建或仍在加载首帧时，先等前端就绪后再显示（#2677、#3909）。
/// 必须在主线程调用。
fn show_main_window<R: tauri::Runtime>(app_handle: &tauri::AppHandle<R>) {
    lightweight::cancel_pending_release();
    // 打开主窗口时顺手收起快捷面板（开着才会真的收起）。
    tray_panel::hide(app_handle);
    let Some((window, created)) = ensure_main_window(app_handle) else {
        return;
    };
    let hidden = !window.is_visible().unwrap_or(false);
    let restore_maximized = hidden
        && (created && lightweight::was_maximized()
            || window.is_maximized().unwrap_or(false));
    if lightweight::should_wait_for_ready_before_show(created, lightweight::is_main_window_ready())
    {
        schedule_show_main_window_when_ready(app_handle, restore_maximized);
        return;
    }
    reveal_main_window_now(app_handle, window, restore_maximized);
}

#[cfg(target_os = "macos")]
fn set_manager_activation_policy<R: tauri::Runtime>(
    app_handle: &tauri::AppHandle<R>,
    main_window_visible: bool,
) {
    // 关闭窗口收起到菜单栏；重新打开窗口时才恢复 Dock 图标。
    let policy = if main_window_visible {
        tauri::ActivationPolicy::Regular
    } else {
        tauri::ActivationPolicy::Accessory
    };
    let _ = app_handle.set_activation_policy(policy);
}

#[cfg(not(target_os = "macos"))]
fn set_manager_activation_policy<R: tauri::Runtime>(
    _app_handle: &tauri::AppHandle<R>,
    _main_window_visible: bool,
) {
}

/// Restores and focuses an existing manager window on desktop platforms.
pub fn focus_existing_manager_window() {
    // 锁持有者在主进程内消费请求，Linux 及隐藏窗口也能重新打开。
    let path = window_activation_request_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let request = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
        .to_string();
    let _ = std::fs::write(path, request);
    // Windows 上本进程刚由用户启动，持有前台权限，借它把已显示的主窗口提到前台。
    // 只碰可见窗口：隐藏窗口若用 Win32 直接翻出来，会绕过 tao 的可见标记，主窗口已销毁时
    // 还会翻出隐藏的托盘快捷面板且收不起来（issue #3223）。隐藏/已销毁的主窗口由上面的请求文件
    // 交给主进程 show_main_window 处理。
    #[cfg(windows)]
    {
        let current_process_id = std::process::id();
        for process in codex_plus_core::windows_enumerate_processes() {
            if process.process_id == current_process_id {
                continue;
            }
            if ["codex-plus-plus.exe", "codex-plus-plus-manager.exe"]
                .iter()
                .any(|name| process.exe_file.eq_ignore_ascii_case(name))
                && codex_plus_core::windows_activate_visible_process_window(process.process_id)
            {
                break;
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Ok(executable) = std::env::current_exe()
            && let Ok(app) =
                codex_plus_core::install::macos::native_application_bundle_from_executable(
                    &executable,
                )
        {
            let _ = std::process::Command::new("/usr/bin/open")
                .arg(app)
                .status();
        }
    }
}

fn window_activation_request_path() -> std::path::PathBuf {
    codex_plus_core::paths::default_app_state_dir().join(format!(
        "window-activation-{}.request",
        codex_plus_core::ports::manager_guard_port()
    ))
}

fn read_window_activation_request() -> Vec<u8> {
    std::fs::read(window_activation_request_path()).unwrap_or_default()
}

fn start_window_activation_listener(app: tauri::AppHandle) {
    ACTIVATION_REQUESTS.ignore_existing(read_window_activation_request);
    std::thread::spawn(move || {
        while !SHUTDOWN_STARTED.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(300));
            if let Some(pending) = ACTIVATION_REQUESTS.take_new(read_window_activation_request) {
                let app = app.clone();
                let handle = app.clone();
                let _ = handle.run_on_main_thread(move || {
                    // 排到主线程之前用户又关了窗口：以用户的操作为准。
                    if !ACTIVATION_REQUESTS.is_current(pending) {
                        return;
                    }
                    show_main_window(&app);
                    let _ = app.emit(MANAGER_NAVIGATION_EVENT, ());
                });
            }
        }
    });
}

fn install_panic_logger() {
    std::panic::set_hook(Box::new(|panic_info| {
        let payload = panic_info
            .payload()
            .downcast_ref::<&str>()
            .map(|message| (*message).to_string())
            .or_else(|| panic_info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "非字符串 panic payload".to_string());
        let location = panic_info.location().map(|location| {
            serde_json::json!({
                "file": location.file(),
                "line": location.line(),
                "column": location.column()
            })
        });
        let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
            "manager.panic",
            serde_json::json!({
                "payload": payload,
                "location": location
            }),
        );
    }));
}

struct SingleInstanceGuard {
    _port_guard: Option<codex_plus_core::ports::LoopbackPortGuard>,
    _fallback_lock_file: Option<std::fs::File>,
}

fn acquire_single_instance_guard() -> Option<SingleInstanceGuard> {
    match codex_plus_core::ports::acquire_resilient_loopback_port_guard(
        codex_plus_core::ports::manager_guard_port(),
    ) {
        Ok(guard) => {
            if let Some(fallback_lock_path) = guard.fallback_path() {
                let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                    "manager.guard_fallback",
                    serde_json::json!({
                        "requested_guard_port": codex_plus_core::ports::manager_guard_port(),
                        "fallback_lock_path": fallback_lock_path
                    }),
                );
            }
            Some(SingleInstanceGuard {
                _port_guard: Some(guard),
                _fallback_lock_file: None,
            })
        }
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::AddrInUse | std::io::ErrorKind::WouldBlock
            ) =>
        {
            let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                "manager.already_running",
                serde_json::json!({
                    "guard_port": codex_plus_core::ports::manager_guard_port()
                }),
            );
            focus_existing_manager_window();
            None
        }
        Err(error) => {
            let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                "manager.guard_failed",
                serde_json::json!({
                    "guard_port": codex_plus_core::ports::manager_guard_port(),
                    "error": error.to_string()
                }),
            );
            // 禁止退化到无互斥约束的随机端口 `127.0.0.1:0`；改用状态目录内的 OS 排他文件锁守住单实例语义。
            let state_dir = codex_plus_core::paths::default_app_state_dir();
            if let Err(dir_error) = std::fs::create_dir_all(&state_dir) {
                let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                    "manager.guard_fallback_failed",
                    serde_json::json!({
                        "error": dir_error.to_string()
                    }),
                );
                return None;
            }
            let lock_path = state_dir.join("manager-instance.lock");
            let file = match std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(&lock_path)
            {
                Ok(file) => file,
                Err(fallback_error) => {
                    let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                        "manager.guard_fallback_failed",
                        serde_json::json!({
                            "lock_path": lock_path,
                            "error": fallback_error.to_string()
                        }),
                    );
                    return None;
                }
            };
            match file.try_lock() {
                Ok(()) => {
                    let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                        "manager.guard_file_lock_fallback",
                        serde_json::json!({
                            "lock_path": lock_path
                        }),
                    );
                    Some(SingleInstanceGuard {
                        _port_guard: None,
                        _fallback_lock_file: Some(file),
                    })
                }
                Err(std::fs::TryLockError::WouldBlock) => {
                    let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                        "manager.already_running",
                        serde_json::json!({
                            "lock_path": lock_path
                        }),
                    );
                    focus_existing_manager_window();
                    None
                }
                Err(std::fs::TryLockError::Error(fallback_error)) => {
                    let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                        "manager.guard_fallback_failed",
                        serde_json::json!({
                            "lock_path": lock_path,
                            "error": fallback_error.to_string()
                        }),
                    );
                    None
                }
            }
        }
    }
}

/// 测试不许碰用户的真实目录：main 之前进家目录沙箱（见 `codex_plus_core::test_sandbox`）。
#[cfg(test)]
#[ctor::ctor]
fn enter_test_sandbox() {
    codex_plus_core::test_sandbox::enter();
}
