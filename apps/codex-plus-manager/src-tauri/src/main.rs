#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    #[cfg(windows)]
    if let Some(code) = codex_plus_core::browser_repl_proxy::run_if_invoked() {
        std::process::exit(code);
    }
    // 虚拟账号的登录代理：Codex 把本程序当成自己的内核拉起，必须在其它任何处理之前。
    if let Some(code) = codex_plus_core::codex_login_proxy::run_if_invoked() {
        std::process::exit(code);
    }
    // Windows MSIX 包上下文无控制台启动 helper（issue #3948）：必须在 GUI 与单实例锁之前处理。
    if let Some(code) = codex_plus_core::packaged_launch::run_packaged_exec_if_invoked() {
        std::process::exit(code);
    }
    let args: Vec<_> = std::env::args_os().collect();
    // 上游安装留下的 MCP、worker、更新器和皮肤链接不能回落成一次 GUI 启动。
    if args.iter().skip(1).filter_map(|arg| arg.to_str()).any(|arg| {
        matches!(arg, "--codex-plus-agent-mcp" | "--codex-plus-jiajia-mcp"
            | "--codex-plus-claude-extension-mcp" | "--codex-plus-browser-turn-end"
            | "--codex-plus-cu-mcp" | "--codex-plus-browser-mcp" | "--codex-plus-cu-cli"
            | "--codex-plus-image-mcp" | "--codex-plus-dsh-mcp"
            | "--codex-plus-extension-mcp" | "--codex-plus-plugin-mcp"
            | "--codex-plus-skydive-route-watchdog"
            | "--codex-plus-multi-worker" | "--apply-codex-plus-update" | "--show-update")
            || arg.starts_with("dreamskin://")
            || arg.split(['?', '#']).next().is_some_and(|url| {
                url.eq_ignore_ascii_case("codexplusplus://v1/extension/install")
                    || url.eq_ignore_ascii_case("codexplusplus://extension/install")
            })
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
    // Linux 的用户级卸载前检查需要明确的退出码。Windows 卸载器仍按原有约定尽力清理。
    if args.get(1).is_some_and(|arg| arg == "--codex-plus-uninstall-cleanup") {
        // 卸载前把走网关的 Codex 恢复成直连。
        // 失败只记日志，万一 panic 也接住，不影响下面的清理。
        let _ = std::panic::catch_unwind(codex_plus_manager_lib::restore_gateway_for_uninstall);
        let home = codex_plus_core::codex_home::default_codex_home_dir();
        let result = codex_plus_core::relay_config::clear_managed_proxy_config_for_uninstall(&home);
        #[cfg(target_os = "linux")]
        let result = result.and_then(|changed| {
            verify_uninstall_proxy_config(&home)?;
            Ok(changed)
        });
        let detail = match &result {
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
        if cfg!(target_os = "linux") {
            if result.is_err() {
                eprintln!("清理 Codex 本机代理配置失败，请检查 Codex++ 诊断日志，修复后再卸载。");
                std::process::exit(1);
            }
            println!("当前用户的 Agent 直连恢复与 Codex 本机代理清理已完成。");
        }
        return;
    }
    // Codex 钩子分发：拓展在 codexpp.json 里声明的 hooks 都经这一条命令运行，stdout 写合并后的决定。
    if args.get(1).is_some_and(|arg| arg == codex_plus_core::extension_hooks::HOOK_FLAG) {
        let event = args.get(2).and_then(|arg| arg.to_str()).unwrap_or_default().to_string();
        std::process::exit(codex_plus_manager_lib::run_extension_hook(&event));
    }
    if args.get(1).is_some_and(|arg| arg == codex_plus_core::extension_backend::HOST_CALL_FLAG) {
        std::process::exit(codex_plus_manager_lib::run_extension_host_call());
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
        if codex_plus_manager_lib::handle_resource_import_url(&arg)
            || codex_plus_manager_lib::handle_provider_import_url(&arg)
        {
            codex_plus_manager_lib::focus_existing_manager_window();
        }
    }
    codex_plus_manager_lib::run();
}

// 常驻代理检测会把读取或解析失败当作未启用，卸载前必须能确认配置可用。
#[cfg(any(target_os = "linux", test))]
fn verify_uninstall_proxy_config(home: &std::path::Path) -> anyhow::Result<()> {
    let contents = match std::fs::read_to_string(home.join("config.toml")) {
        Ok(contents) => contents,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    // 解析错误可能带有原始配置行，诊断日志中只记录错误类型。
    contents
        .trim_start_matches('\u{feff}')
        .parse::<toml_edit::DocumentMut>()
        .map_err(|_| anyhow::anyhow!("卸载前无法解析 Codex 配置文件"))?;
    Ok(())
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
