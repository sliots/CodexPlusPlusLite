//! 断开网关 / 退出 / 更新前把 Agent 还原成接入前的样子：只改回网关改过的键，
//! 接入期间别的改动（MCP、刷新的 token、新登录）保留；状态对不上时也能断开。
//! 全部用临时目录里的假配置，不碰本机真实目录。

use codex_plus_core::gateway::apply::{
    ApplyContext, ProviderInput, create_provider, disable_binding, enable_binding, reapply_enabled,
    reapply_if_port_changed, refresh_enabled, restore_all_for_exit, restore_for_update,
    sync_codex_identity,
};
use codex_plus_core::gateway::store::{AgentBinding, GatewayStore};
use codex_plus_core::settings::{BackendSettings, RelayMode, RelayProfile, RelayProtocol};
use codex_plus_core::tools::ToolId;
use serde_json::{Value, json};

struct Fixture {
    _temp: tempfile::TempDir,
    ctx: ApplyContext,
}

fn fixture(port: u16) -> Fixture {
    let temp = tempfile::tempdir().unwrap();
    let state = temp.path().join("state");
    let ctx = ApplyContext {
        gateway: GatewayStore::at(state.join("gateway.json")),
        codex_home: temp.path().join("codex"),
        settings: codex_plus_core::settings::SettingsStore::new(state.join("settings.json")),
        backup_root: state.join("backups"),
        port,
    };
    std::fs::create_dir_all(&ctx.codex_home).unwrap();
    create_provider(
        &ctx.gateway,
        &ProviderInput {
            name: "DeepSeek".into(),
            base_url: "https://api.deepseek.test/v1".into(),
            protocol: RelayProtocol::ChatCompletions,
            keys: vec!["sk-ds".into()],
            model: "deepseek-v4-pro".into(),
            model_list: "deepseek-v4-pro\ndeepseek-v4-flash".into(),
            price: None,
            model_prices: None,
            proxy: None,
            strip_image_generation_tool: None,
            subscription_policy: None,
            strip_responses_image_detail: None,
            strip_responses_output_encrypted_content: None,
            image_compress: None,
            zstd_request_compression: None,
            compaction_model: None,
            disable_tool_search: None,
            local_compaction_prompt_at_end: None,
            multi_agent: None,
            max_output_tokens: None,
            custom_headers: None,
        },
        "preset:deepseek",
        None,
    )
    .unwrap();
    Fixture { _temp: temp, ctx }
}

fn binding() -> AgentBinding {
    AgentBinding {
        model: "deepseek-v4-pro".into(),
        ..AgentBinding::default()
    }
}

fn read(path: &std::path::Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

fn direct_config(ctx: &ApplyContext) -> (std::path::PathBuf, String) {
    seed_codex_direct(ctx);
    let path = ctx.codex_home.join("config.toml");
    // 带上网关首次发布模型目录时启用的界面偏好，验证断开时也会保留它。
    append(&path, "\n[desktop]\nshow-context-window-usage = true\n");
    let original = read(&path);
    assert!(original.contains("api.direct.test"));
    (path, original)
}

#[test]
fn stale_clients_are_ignored_during_refresh_exit_and_restart() {
    let fixture = fixture(57413);
    let ctx = &fixture.ctx;
    let (path, original) = direct_config(ctx);
    let mut gateway = ctx.gateway.load().unwrap();
    for id in ["claude", "claude-desktop", "grok", "opencode"] {
        gateway.bindings.insert(id.into(), AgentBinding { enabled: true, ..binding() });
    }
    ctx.gateway.save(&gateway).unwrap();
    let before = std::fs::read(&ctx.gateway.path).unwrap();
    assert_eq!(refresh_enabled(ctx).unwrap(), 0);
    assert_eq!(reapply_if_port_changed(ctx).unwrap(), 0);
    restore_all_for_exit(ctx, &ctx.settings.load().unwrap(), true).unwrap();
    assert_eq!(reapply_enabled(ctx).unwrap(), 0);
    assert_eq!(read(&path), original);
    assert_eq!(std::fs::read(&ctx.gateway.path).unwrap(), before);
}

fn assert_direct_restored(path: &std::path::Path, original: &str) {
    // 直连供应商会重新生成 TOML，键的顺序不影响实际配置。
    let expected = toml::from_str::<toml::Value>(original).unwrap();
    assert_eq!(toml::from_str::<toml::Value>(&read(path)).unwrap(), expected);
}

/// 退出（打开了「退出时恢复直连」）把 Agent 还原，绑定保持开启并记下「已恢复」；
/// 下次启动重新接回网关，再断开仍能回到最初的配置。
#[test]
fn exit_restore_then_startup_reapply_round_trip() {
    let fixture = fixture(57414);
    let ctx = &fixture.ctx;
    let (path, original) = direct_config(ctx);
    enable_binding(ctx, &ToolId::Codex, binding()).unwrap();
    assert!(!ctx.gateway.load().unwrap().restore_on_exit, "默认关");
    let mut gateway = ctx.gateway.load().unwrap();
    gateway.restore_on_exit = true;
    ctx.gateway.save(&gateway).unwrap();

    restore_all_for_exit(ctx, &ctx.settings.load().unwrap(), false).unwrap();
    assert_direct_restored(&path, &original);
    let saved = ctx.gateway.load().unwrap();
    assert!(saved.restored_at_exit);
    assert!(saved.binding(&ToolId::Codex).unwrap().enabled, "绑定保留");
    // 退出流程会再调一次（更新前已经还原过）：不能把已还原的配置再改坏。
    restore_all_for_exit(ctx, &ctx.settings.load().unwrap(), false).unwrap();
    assert_direct_restored(&path, &original);

    assert_eq!(reapply_enabled(ctx).unwrap(), 1);
    assert!(read(&path).contains("/gw/codex"));
    assert!(!ctx.gateway.load().unwrap().restored_at_exit, "标记清掉");

    disable_binding(ctx, &ctx.settings.load().unwrap(), &ToolId::Codex).unwrap();
    assert_direct_restored(&path, &original);
}

/// 「退出时恢复直连」关着（默认）：普通退出不还原；安装更新前（force）照样还原。
#[test]
fn update_restore_ignores_the_exit_switch() {
    let fixture = fixture(57415);
    let ctx = &fixture.ctx;
    let (path, original) = direct_config(ctx);
    enable_binding(ctx, &ToolId::Codex, binding()).unwrap();

    restore_all_for_exit(ctx, &ctx.settings.load().unwrap(), false).unwrap();
    assert!(read(&path).contains("/gw/codex"), "开关关着：普通退出不动");
    restore_all_for_exit(ctx, &ctx.settings.load().unwrap(), true).unwrap();
    assert_direct_restored(&path, &original);
    assert!(ctx.gateway.load().unwrap().restored_at_exit);
}

#[test]
fn update_restore_keeps_live_login_when_official_account_reference_is_missing() {
    let fixture = fixture(57450);
    let ctx = &fixture.ctx;
    seed_codex_direct(ctx);
    let snapshot_login =
        r#"{"auth_mode":"chatgpt","tokens":{"access_token":"snapshot-access","refresh_token":"snapshot-refresh","account_id":"snapshot-account"}}"#;
    let mut settings = ctx.settings.load().unwrap();
    let profile = settings
        .relay_profiles
        .iter_mut()
        .find(|profile| profile.id == "direct")
        .unwrap();
    profile.relay_mode = RelayMode::Official;
    profile.protocol = RelayProtocol::Responses;
    profile.base_url.clear();
    profile.upstream_base_url.clear();
    profile.api_key.clear();
    profile.auth_contents = snapshot_login.into();
    profile.official_account_ref = "missing-update-account".into();
    ctx.settings.save(&settings).unwrap();

    enable_binding(ctx, &ToolId::Codex, binding()).unwrap();
    let live_login =
        r#"{"auth_mode":"chatgpt","tokens":{"access_token":"live-access","refresh_token":"live-refresh","account_id":"live-account"}}"#;
    std::fs::write(ctx.codex_home.join("auth.json"), live_login).unwrap();

    restore_for_update(ctx).unwrap();

    let restored = ctx.settings.load().unwrap();
    let profile = restored
        .relay_profiles
        .iter()
        .find(|profile| profile.id == "direct")
        .unwrap();
    assert!(profile.official_account_ref.is_empty());
    assert_eq!(profile.auth_contents, live_login);
    assert_eq!(restored.active_relay_id, "direct");
    assert_eq!(read(&ctx.codex_home.join("auth.json")), live_login);
}

/// 在直连模式里放一个 Responses 供应商并切过去。
fn seed_codex_direct(ctx: &ApplyContext) {
    let mut direct = codex_plus_core::provider_import::pool_relay_profile(
        "直连",
        "https://api.direct.test/v1",
        "sk-direct",
        RelayProtocol::Responses,
        "gpt-direct",
        "gpt-direct",
        &[],
    )
    .unwrap();
    direct.id = "direct".into();
    direct.relay_mode = RelayMode::PureApi;
    codex_plus_core::relay_config::normalize_relay_profile_for_storage(&mut direct).unwrap();
    let mut seeded = BackendSettings::default();
    seeded.relay_profiles_enabled = true;
    seeded.relay_profiles = vec![direct];
    seeded.active_relay_id = "direct".into();
    codex_plus_core::relay_switch::switch_relay_profile_in_home(
        &ctx.settings,
        &ctx.codex_home,
        seeded,
        "",
    )
    .unwrap();
}

fn append(path: &std::path::Path, text: &str) {
    let mut current = read(path);
    current.push_str(text);
    std::fs::write(path, current).unwrap();
}

/// Codex 的实时配置被别的工具改过（接入时存了副本）：断开时只改回网关改过的键，
/// 接入期间加的 MCP 段留着，Codex 刷新过的 token 不被旧的覆盖。
#[test]
fn codex_disconnect_keeps_mcp_section_and_refreshed_token() {
    let fixture = fixture(57417);
    let ctx = &fixture.ctx;
    seed_codex_direct(ctx);
    let config_path = ctx.codex_home.join("config.toml");
    let auth_path = ctx.codex_home.join("auth.json");
    let edited = read(&config_path).replace(
        "https://api.direct.test/v1",
        "http://127.0.0.1:3425/other-tool",
    );
    std::fs::write(&config_path, &edited).unwrap();
    std::fs::write(
        &auth_path,
        r#"{"auth_mode":"chatgpt","tokens":{"id_token":"x","access_token":"at-1","refresh_token":"rt-1","account_id":"acc"}}"#,
    )
    .unwrap();

    enable_binding(ctx, &ToolId::Codex, binding()).unwrap();
    assert!(ctx.backup_root.join("codex-before-gateway.json").exists());
    assert!(read(&config_path).contains("/gw/codex/v1"));
    // 接入期间：加了一个 MCP，Codex 刷新了 token。
    append(
        &config_path,
        "\n[mcp_servers.x]\ncommand = \"node\"\nargs = [\"server.js\"]\n",
    );
    let mut auth: Value = serde_json::from_str(&read(&auth_path)).unwrap();
    auth["tokens"]["access_token"] = json!("at-2");
    auth["tokens"]["refresh_token"] = json!("rt-2");
    std::fs::write(&auth_path, auth.to_string()).unwrap();

    let settings = ctx.settings.load().unwrap();
    disable_binding(ctx, &settings, &ToolId::Codex).unwrap();
    let config: toml::Value = toml::from_str(&read(&config_path)).unwrap();
    assert_eq!(
        config["mcp_servers"]["x"]["command"].as_str(),
        Some("node"),
        "{config}"
    );
    let text = read(&config_path);
    assert!(text.contains("http://127.0.0.1:3425/other-tool"), "{text}");
    assert!(!text.contains("/gw/codex"), "{text}");
    let auth: Value = serde_json::from_str(&read(&auth_path)).unwrap();
    assert_eq!(auth["tokens"]["access_token"], "at-2", "保留刷新后的 token");
    assert_eq!(auth["tokens"]["refresh_token"], "rt-2");
    assert_eq!(ctx.settings.load().unwrap().active_relay_id, "direct");
    assert!(!ctx.backup_root.join("codex-before-gateway.json").exists());
}

/// 接入前 Codex 没有 auth.json，接入期间用户登录了：断开不能把新登录删掉。
#[test]
fn codex_disconnect_keeps_login_made_while_on_the_gateway() {
    let fixture = fixture(57418);
    let ctx = &fixture.ctx;
    seed_codex_direct(ctx);
    let config_path = ctx.codex_home.join("config.toml");
    let auth_path = ctx.codex_home.join("auth.json");
    let edited = read(&config_path).replace(
        "https://api.direct.test/v1",
        "http://127.0.0.1:3425/other-tool",
    );
    std::fs::write(&config_path, &edited).unwrap();
    let _ = std::fs::remove_file(&auth_path);

    enable_binding(ctx, &ToolId::Codex, binding()).unwrap();
    std::fs::write(
        &auth_path,
        r#"{"auth_mode":"chatgpt","OPENAI_API_KEY":null,"tokens":{"id_token":"x","access_token":"at-new","refresh_token":"rt-new","account_id":"acc-new"}}"#,
    )
    .unwrap();

    let settings = ctx.settings.load().unwrap();
    disable_binding(ctx, &settings, &ToolId::Codex).unwrap();
    let auth: Value = serde_json::from_str(&read(&auth_path)).unwrap();
    assert_eq!(auth["tokens"]["access_token"], "at-new", "{auth}");
}

/// issue #3222：接入前的供应商在实时 config.toml 里找不到有效 endpoint 时，接入网关不能卡死：
/// 先存原文再放弃回填，接入照常完成；接入前供应商的档案不被缺地址的实时配置写坏，断开后原文回来。
fn assert_codex_connects_despite_missing_live_endpoint(ctx: &ApplyContext, broken_live: &str) {
    let config_path = ctx.codex_home.join("config.toml");
    let direct_before = ctx
        .settings
        .load()
        .unwrap()
        .relay_profiles
        .into_iter()
        .find(|profile| profile.id == "direct")
        .unwrap();
    std::fs::write(&config_path, broken_live).unwrap();

    enable_binding(ctx, &ToolId::Codex, binding()).expect("live 缺 endpoint 不能挡住接入网关");

    assert!(read(&config_path).contains("/gw/codex/v1"), "{}", read(&config_path));
    let stash: Value =
        serde_json::from_str(&read(&ctx.backup_root.join("codex-before-gateway.json")))
            .expect("接入前的原文要存下来");
    assert_eq!(stash["configToml"].as_str(), Some(broken_live), "{stash}");
    let settings = ctx.settings.load().unwrap();
    let direct = settings
        .relay_profiles
        .iter()
        .find(|profile| profile.id == "direct")
        .unwrap();
    assert_eq!(direct.config_contents, direct_before.config_contents, "直连供应商的档案不能被回填写坏");
    assert_eq!(direct.auth_contents, direct_before.auth_contents);
    assert!(direct.config_contents.contains("https://api.direct.test/v1"));

    disable_binding(ctx, &settings, &ToolId::Codex).unwrap();
    let restored = read(&config_path);
    assert!(!restored.contains("/gw/codex"), "{restored}");
    assert_eq!(ctx.settings.load().unwrap().active_relay_id, "direct");
}

#[test]
fn codex_connects_when_live_provider_section_lacks_base_url() {
    let fixture = fixture(57440);
    let ctx = &fixture.ctx;
    seed_codex_direct(ctx);
    let seeded = read(&ctx.codex_home.join("config.toml"));
    let broken: String = seeded
        .lines()
        .filter(|line| !line.trim_start().starts_with("base_url"))
        .map(|line| format!("{line}\n"))
        .collect();
    assert!(!broken.contains("api.direct.test"), "{broken}");
    assert_codex_connects_despite_missing_live_endpoint(ctx, &broken);
}

#[test]
fn codex_connects_when_live_model_provider_points_at_missing_section() {
    let fixture = fixture(57441);
    let ctx = &fixture.ctx;
    seed_codex_direct(ctx);
    let broken = "model_provider = \"ghost\"\nmodel = \"gpt-direct\"\n";
    assert_codex_connects_despite_missing_live_endpoint(ctx, broken);
}

/// 正常接入（直连模式能从自己的记录还原，没存副本）：接入期间加的 MCP 段断开后仍在。
#[test]
fn codex_normal_disconnect_keeps_mcp_section() {
    let fixture = fixture(57419);
    let ctx = &fixture.ctx;
    seed_codex_direct(ctx);
    enable_binding(ctx, &ToolId::Codex, binding()).unwrap();
    assert!(!ctx.backup_root.join("codex-before-gateway.json").exists());
    let config_path = ctx.codex_home.join("config.toml");
    append(&config_path, "\n[mcp_servers.x]\ncommand = \"node\"\n");

    let settings = ctx.settings.load().unwrap();
    disable_binding(ctx, &settings, &ToolId::Codex).unwrap();
    let config: toml::Value = toml::from_str(&read(&config_path)).unwrap();
    assert_eq!(
        config["mcp_servers"]["x"]["command"].as_str(),
        Some("node"),
        "{config}"
    );
    assert!(read(&config_path).contains("api.direct.test"));
}

/// Codex 还停在托管的网关供应商上，但 gateway.json 里没有它的绑定（降级、换过文件）：
/// 断开照样切回直连，不再「被网关接管」卡住。
#[test]
fn codex_stuck_on_managed_profile_without_binding_switches_back() {
    let fixture = fixture(57420);
    let ctx = &fixture.ctx;
    seed_codex_direct(ctx);
    enable_binding(ctx, &ToolId::Codex, binding()).unwrap();
    let mut gateway = ctx.gateway.load().unwrap();
    gateway.bindings.clear();
    ctx.gateway.save(&gateway).unwrap();

    let settings = ctx.settings.load().unwrap();
    disable_binding(ctx, &settings, &ToolId::Codex).unwrap();
    let settings = ctx.settings.load().unwrap();
    assert_eq!(settings.active_relay_id, "direct");
    assert!(
        settings
            .relay_profiles
            .iter()
            .all(|profile| profile.id != "codex-plus-gateway")
    );
    assert!(!read(&ctx.codex_home.join("config.toml")).contains("/gw/codex"));
}

/// gateway.json 读不出来、托管供应商也已经不在列表里，只剩 active 指着它：照样切回直连。
#[test]
fn codex_stuck_with_unreadable_gateway_store_and_missing_profile_switches_back() {
    let fixture = fixture(57421);
    let ctx = &fixture.ctx;
    seed_codex_direct(ctx);
    enable_binding(ctx, &ToolId::Codex, binding()).unwrap();
    let mut settings = ctx.settings.load().unwrap();
    settings
        .relay_profiles
        .retain(|profile: &RelayProfile| profile.id != "codex-plus-gateway");
    ctx.settings.save(&settings).unwrap();
    std::fs::write(&ctx.gateway.path, "{ 坏掉的 json").unwrap();

    disable_binding(ctx, &settings, &ToolId::Codex).unwrap();
    let settings = ctx.settings.load().unwrap();
    assert_eq!(settings.active_relay_id, "direct");
    assert!(read(&ctx.codex_home.join("config.toml")).contains("api.direct.test"));
    assert_eq!(
        read(&ctx.gateway.path),
        "{ 坏掉的 json",
        "不碰读不出来的 gateway.json"
    );
}

fn binding_enabled(ctx: &ApplyContext, agent: &ToolId) -> bool {
    ctx.gateway
        .load()
        .unwrap()
        .binding(agent)
        .is_some_and(|binding| binding.enabled)
}

/// 接着网关时 Codex 的 config.toml 被别的工具改走：更新前还原不写 ~/.codex，
/// 只把直连模式的记录改回开启前的供应商、删掉托管供应商，绑定关掉。
#[test]
fn codex_taken_over_by_another_tool_is_not_clobbered_on_restore() {
    let fixture = fixture(57426);
    let ctx = &fixture.ctx;
    seed_codex_direct(ctx);
    enable_binding(ctx, &ToolId::Codex, binding()).unwrap();
    let config_path = ctx.codex_home.join("config.toml");
    let other = "model_provider = \"other\"\nmodel = \"gpt-other\"\n\n[model_providers.other]\nname = \"other\"\nbase_url = \"http://127.0.0.1:15721/v1\"\n";
    std::fs::write(&config_path, other).unwrap();

    let settings = ctx.settings.load().unwrap();
    restore_all_for_exit(ctx, &settings, true).unwrap();
    assert_eq!(read(&config_path), other);
    let settings = ctx.settings.load().unwrap();
    assert_eq!(settings.active_relay_id, "direct");
    assert!(
        settings
            .relay_profiles
            .iter()
            .all(|profile| profile.id != "codex-plus-gateway")
    );
    assert!(!binding_enabled(ctx, &ToolId::Codex));
    assert_eq!(reapply_enabled(ctx).unwrap(), 0);
    assert_eq!(read(&config_path), other);
}

/// 还原后、启动前被其他工具接管，启动时保留外部配置。
#[test]
fn startup_reapply_skips_agent_changed_after_update_restore() {
    let fixture = fixture(57427);
    let ctx = &fixture.ctx;
    let (path, original) = direct_config(ctx);
    enable_binding(ctx, &ToolId::Codex, binding()).unwrap();
    restore_all_for_exit(ctx, &ctx.settings.load().unwrap(), true).unwrap();
    assert_direct_restored(&path, &original);
    let other = "model_provider = \"other\"\nmodel = \"gpt-other\"\n";
    std::fs::write(&path, other).unwrap();

    assert_eq!(reapply_enabled(ctx).unwrap(), 0);
    assert_eq!(read(&path), other);
    assert!(!binding_enabled(ctx, &ToolId::Codex));
    assert!(!ctx.gateway.load().unwrap().restored_at_exit);
}

#[test]
fn failed_codex_port_change_keeps_previous_port_until_retry() {
    let mut fixture = fixture(57429);
    let ctx = &fixture.ctx;
    seed_codex_direct(ctx);
    enable_binding(ctx, &ToolId::Codex, binding()).unwrap();
    let mut settings = ctx.settings.load().unwrap();
    settings.relay_profiles_enabled = false;
    ctx.settings.save(&settings).unwrap();
    fixture.ctx.port = 57430;
    let ctx = &fixture.ctx;
    let error = reapply_if_port_changed(ctx).unwrap_err();
    assert!(format!("{error:#}").contains("codex"), "{error:#}");
    let gateway = ctx.gateway.load().unwrap();
    assert_eq!(gateway.binding(&ToolId::Codex).unwrap().restore.applied_port, Some(57429));
    assert!(read(&ctx.codex_home.join("config.toml")).contains("57429"));
    let mut settings = ctx.settings.load().unwrap();
    settings.relay_profiles_enabled = true;
    ctx.settings.save(&settings).unwrap();
    assert_eq!(reapply_if_port_changed(ctx).unwrap(), 1, "只重试失败项");
    assert_eq!(reapply_if_port_changed(ctx).unwrap(), 0);
}

#[test]
fn startup_identity_sync_preserves_external_takeover_in_both_reapply_paths() {
    for restore_on_exit in [false, true] {
        let fixture = fixture(57431);
        let ctx = &fixture.ctx;
        seed_codex_direct(ctx);
        enable_binding(ctx, &ToolId::Codex, binding()).unwrap();
        ctx.gateway
            .update(|gateway| {
                gateway.restore_on_exit = restore_on_exit;
                Ok(())
            })
            .unwrap();
        let config_path = ctx.codex_home.join("config.toml");
        let auth_path = ctx.codex_home.join("auth.json");
        let other = "model_provider = \"other\"\n[model_providers.other]\nbase_url = \"https://other.test/v1\"\n";
        let login = r#"{"auth_mode":"chatgpt","tokens":{"access_token":"fake-new-login","refresh_token":"fake-refresh","account_id":"fake-account"}}"#;
        std::fs::write(&config_path, other).unwrap();
        std::fs::write(&auth_path, login).unwrap();
        let settings = ctx.settings.revision().unwrap();
        let gateway = read(&ctx.gateway.path);
        if restore_on_exit {
            assert_eq!(reapply_enabled(ctx).unwrap(), 0);
        } else {
            let mut moved = ctx.clone();
            moved.port += 1;
            assert_eq!(reapply_if_port_changed(&moved).unwrap(), 0);
        }
        assert!(!sync_codex_identity(ctx).unwrap());
        assert_eq!(read(&config_path), other);
        assert_eq!(read(&auth_path), login);
        assert_eq!(ctx.settings.revision().unwrap(), settings);
        assert_eq!(read(&ctx.gateway.path), gateway);
        assert!(binding_enabled(ctx, &ToolId::Codex));
    }
}
