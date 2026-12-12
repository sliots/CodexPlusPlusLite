#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    let args: Vec<_> = std::env::args_os().collect();
    // 上游安装留下的 MCP、worker、更新器和皮肤链接不能回落成一次 GUI 启动。
    if args.iter().skip(1).filter_map(|arg| arg.to_str()).any(|arg| {
        matches!(arg, "--codex-plus-agent-mcp" | "--codex-plus-jiajia-mcp"
            | "--codex-plus-claude-extension-mcp" | "--codex-plus-browser-turn-end"
            | "--codex-plus-cu-mcp" | "--codex-plus-browser-mcp" | "--codex-plus-cu-cli"
            | "--codex-plus-image-mcp"
            | "--codex-plus-multi-worker" | "--apply-codex-plus-update" | "--show-update")
            || arg.starts_with("dreamskin://")
    }) {
        return;
    }
    // MCP 是独立 stdio 进程，必须在 GUI、单实例锁和启动日志之前处理。
    // Codex 使用的 DeepSeek 工具（联网搜索 / 网页读取）。
    if args.get(1).is_some_and(|arg| arg == codex_plus_core::deepseek_tools::MCP_FLAG) {
        if let Err(error) = codex_plus_core::deepseek_tools::run_mcp(&args[2..]) {
            eprintln!("DeepSeek 工具 MCP 退出：{error:#}");
            std::process::exit(1);
        }
        return;
    }
    // 卸载器在删除主程序前调用：config.toml 仍指向本机代理时恢复官方配置（issue #406）。
    // 结果只写诊断日志，失败也以 0 退出，不能让卸载器卡住。
    if args.get(1).is_some_and(|arg| arg == "--codex-plus-uninstall-cleanup") {
        // 卸载前把走网关的 Codex 恢复成直连。
        // 失败只记日志，万一 panic 也接住，不影响下面的清理。
        let _ = std::panic::catch_unwind(codex_plus_manager_lib::restore_gateway_for_uninstall);
        let home = codex_plus_core::codex_home::default_codex_home_dir();
        let detail = match codex_plus_core::relay_config::clear_managed_proxy_config_for_uninstall(
            &home,
        ) {
            Ok(changed) => serde_json::json!({
                "home": home.to_string_lossy(),
                "changed": changed,
            }),
            Err(error) => serde_json::json!({
                "home": home.to_string_lossy(),
                "error": format!("{error:#}"),
            }),
        };
        let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
            "uninstall.proxy_config_cleanup",
            detail,
        );
        return;
    }
    if args
        .get(1)
        .is_some_and(|arg| arg == codex_plus_core::dsh_plugins::MCP_FLAG)
    {
        match codex_plus_core::dsh_plugins::run_mcp(&args[2..]) {
            Ok(code) => std::process::exit(code),
            Err(error) => {
                eprintln!("dsh 插件 MCP 启动失败：{error:#}");
                std::process::exit(1);
            }
        }
    }
    // Codex 钩子分发：拓展在 codexpp.json 里声明的 hooks 都经这一条命令运行，stdout 写合并后的决定。
    if args.get(1).is_some_and(|arg| arg == codex_plus_core::extension_hooks::HOOK_FLAG) {
        let event = args.get(2).and_then(|arg| arg.to_str()).unwrap_or_default().to_string();
        std::process::exit(codex_plus_manager_lib::run_extension_hook(&event));
    }
    if args.get(1).is_some_and(|arg| arg == codex_plus_core::extension_backend::HOST_CALL_FLAG) {
        std::process::exit(codex_plus_manager_lib::run_extension_host_call());
    }
    // 旧参数 --codex-plus-plugin-mcp 是改名前接入写下的，重新接入前仍要能启动。
    if args.get(1).is_some_and(|arg| {
        arg == codex_plus_core::extension_creator::MCP_FLAG
            || arg == codex_plus_core::extension_creator::LEGACY_MCP_FLAG
    }) {
        if let Err(error) = codex_plus_manager_lib::run_extension_creator_mcp(&args[2..]) {
            eprintln!("拓展创作 MCP 启动失败：{error:#}");
            std::process::exit(1);
        }
        return;
    }
    #[cfg(target_os = "macos")]
    if launched_from_legacy_manager_compat_bundle() {
        // 旧版更新器要求 DMG 中有第二个 manager bundle，并会在替换后打开它。
        // 兼容壳只满足身份校验；让真正的统一 Codex++ app 接管界面。
        return;
    }
    // 开机启动也只打开界面；禁用开机项不影响用户主动双击。
    if should_skip_autostart(
        std::env::args(),
        codex_plus_core::watcher::default_watcher_disabled_flag().exists(),
    ) {
        return;
    }
    for arg in std::env::args() {
        if codex_plus_manager_lib::handle_extension_install_url(&arg) {
            codex_plus_manager_lib::focus_existing_manager_window();
        } else if codex_plus_manager_lib::handle_provider_import_url(&arg) {
            codex_plus_manager_lib::focus_existing_manager_window();
        }
    }
    codex_plus_manager_lib::run();
}

#[cfg(target_os = "macos")]
fn launched_from_legacy_manager_compat_bundle() -> bool {
    std::env::current_exe()
        .ok()
        .map(|path| path.to_string_lossy().contains("Codex++ 管理工具.app"))
        .unwrap_or(false)
}

fn should_skip_autostart(args: impl IntoIterator<Item = String>, disabled: bool) -> bool {
    disabled && args.into_iter().any(|arg| arg == "--autostart")
}

#[cfg(test)]
mod tests {
    use super::should_skip_autostart;

    #[test]
    fn disabling_login_startup_still_allows_opening_the_gui() {
        for args in [
            vec!["codex-plus-plus"],
            vec!["codex-plus-plus", "--background"],
            vec!["codex-plus-plus", "--helper-only"],
        ] {
            assert!(!should_skip_autostart(
                args.into_iter().map(String::from),
                true
            ));
        }
        assert!(should_skip_autostart(
            ["codex-plus-plus", "--autostart"].map(String::from),
            true
        ));
        assert!(!should_skip_autostart(
            ["codex-plus-plus", "--autostart"].map(String::from),
            false
        ));
    }
}

/// 测试不许碰用户的真实目录：main 之前进家目录沙箱（见 `codex_plus_core::test_sandbox`）。
#[cfg(test)]
#[ctor::ctor]
fn enter_test_sandbox() {
    codex_plus_core::test_sandbox::enter();
}
