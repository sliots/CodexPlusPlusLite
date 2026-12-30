use codex_plus_core::bundled_extensions::materialize;
use codex_plus_core::settings::BackendSettings;
use codex_plus_core::user_scripts::UserScriptManager;
use serde_json::{Value, json};

const LITE_EXCLUDED: [&str; 3] = ["agent-pet", "typing-effects", "image-overlay"];

fn manager(root: &std::path::Path) -> UserScriptManager {
    UserScriptManager::new(root.join("builtin"), root.join("user"), root.join("user_scripts.json"))
        .with_bundled_dir(root.join("bundled"))
}

fn script(manager: &UserScriptManager, key: &str) -> Value {
    manager.inventory().unwrap()["scripts"].as_array().unwrap().iter().find(|item| item["key"] == key).cloned().unwrap()
}

fn ready(root: &std::path::Path) -> UserScriptManager {
    materialize(&root.join("bundled")).unwrap();
    manager(root)
}

#[test]
fn lite_ignores_stale_bundles_but_keeps_same_named_local_extensions() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let bundled = root.join("bundled");
    materialize(&bundled).unwrap();
    for id in LITE_EXCLUDED {
        assert!(!bundled.join(id).exists());
        for base in [&bundled, &root.join("user")] {
            let dir = base.join(id);
            std::fs::create_dir_all(&dir).unwrap();
            let manifest = json!({"id": id, "renderer": ["main.js"], "engines": {"codexpp": 1}});
            std::fs::write(dir.join("codexpp.json"), manifest.to_string()).unwrap();
            std::fs::write(dir.join("main.js"), format!("window[{id:?}] = true;")).unwrap();
        }
    }
    let manager = ready(root);
    let inventory = manager.inventory().unwrap();
    let scripts = inventory["scripts"].as_array().unwrap();
    assert_eq!(scripts.len(), 4, "{inventory}");
    for id in LITE_EXCLUDED {
        assert!(bundled.join(id).join("main.js").exists());
        assert!(!scripts.iter().any(|item| item["key"] == format!("bundled:{id}")));
        assert_eq!(script(&manager, &format!("user:{id}"))["error"], "");
    }
}

#[test]
fn file_format_is_only_accepted_on_string_fields() {
    let temp = tempfile::tempdir().unwrap();
    let manager = ready(temp.path());
    let write = |id: &str, config: Value| {
        let dir = temp.path().join("user").join(id);
        std::fs::create_dir_all(&dir).unwrap();
        let manifest = json!({ "id": id, "renderer": ["main.js"], "engines": { "codexpp": 1 }, "config": config });
        std::fs::write(dir.join("codexpp.json"), manifest.to_string()).unwrap();
        std::fs::write(dir.join("main.js"), "").unwrap();
    };
    write("ok-file", json!({ "path": { "type": "string", "format": "file", "extensions": ["txt"] } }));
    write("bad-kind", json!({ "count": { "type": "number", "format": "file" } }));
    write("bad-format", json!({ "path": { "type": "string", "format": "folder" } }));
    write("bad-extension", json!({ "path": { "type": "string", "format": "file", "extensions": [".png"] } }));
    write("orphan-extensions", json!({ "path": { "type": "string", "extensions": ["png"] } }));
    assert_eq!(script(&manager, "user:ok-file")["error"], "");
    for id in ["bad-kind", "bad-format", "bad-extension", "orphan-extensions"] {
        let error = script(&manager, &format!("user:{id}"))["error"].as_str().unwrap().to_string();
        assert!(error.contains("format") || error.contains("extensions"), "{id}: {error}");
    }
}

// ---- 请求状态条：官方拓展包；用量状态栏已下架（社区替代），保留兼容 ----

use codex_plus_core::bundled_extensions::{
    PROXY_REQUEST_STATUS_KEY, USAGE_STATUSLINE_DIR, USAGE_STATUSLINE_KEY, materialize as materialize_bundled,
    proxy_request_status_files,
};

#[test]
fn status_bar_packages_are_valid_and_only_use_public_interfaces() {
    let temp = tempfile::tempdir().unwrap();
    let manager = ready(temp.path());
    let api = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/inject/renderer-inject/91-extension-api.js")).unwrap();
    let item = script(&manager, PROXY_REQUEST_STATUS_KEY);
    assert_eq!(item["error"], "", "{item}");
    assert_eq!(item["source"], "bundled");
    assert_eq!(item["package"]["id"], "proxy-request-status");
    let routes = item["package"]["routes"].as_array().unwrap();
    assert!(routes.iter().any(|item| item == "/proxy-status"), "proxy-request-status 要在清单里声明 /proxy-status");
    // 声明的路由都在拓展路由白名单里。
    for route in routes {
        assert!(api.contains(&format!("\"{}\"", route.as_str().unwrap())), "{route} 不在拓展路由白名单里");
    }
    for (path, content) in proxy_request_status_files() {
        if !path.ends_with(".js") {
            continue;
        }
        let source = String::from_utf8(content).unwrap();
        for private in [
            "postJson(",
            "codexPlusSettings(",
            "codexPlusBackendSettings",
            "__codexPlusBuiltinInactive",
            "registerCodexPlusExtensionSelector",
            "sendCodexPlusDiagnostic",
            "recordCodexPlusBridgeFailure",
            "currentSessionRef",
            "visibleElement(",
            "runScanStep",
            "__codexSessionDeleteBridge",
            "__CODEX_PLUS_",
        ] {
            assert!(!source.contains(private), "{path} 还在用 {private}");
        }
    }
    // 不再是内置拓展：设置清单与内置拓展目录里都没有它们。
    for id in ["usage-statusline", "proxy-request-status"] {
        assert!(codex_plus_core::settings_catalog::builtin_extension_def(id).is_none(), "{id} 还在内置拓展目录里");
    }
}

/// `assets/extensions/` 里的包要么随 Codex++ 下发，要么写明为什么不下发，免得新增的包漏登记（#3993）。
#[test]
fn every_extension_source_is_bundled_or_explicitly_left_out() {
    let not_bundled = [
        USAGE_STATUSLINE_DIR,  // 已由社区拓展替代，下架
        "native-image-route",  // 会接管图片页并可能产生费用，只能手动安装
    ];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/extensions");
    let mut sources = std::fs::read_dir(root)
        .unwrap()
        .flatten()
        .filter(|entry| entry.path().join("codexpp.json").is_file())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    sources.sort();
    let mut expected = codex_plus_core::bundled_extensions::packages()
        .into_iter()
        .map(|(name, _)| name)
        .chain(not_bundled)
        .chain(LITE_EXCLUDED)
        .collect::<Vec<_>>();
    expected.sort();
    assert_eq!(sources, expected);
}

#[test]
fn retired_usage_statusline_is_unlisted_and_stale_dir_cleaned() {
    let temp = tempfile::tempdir().unwrap();
    let bundled_dir = temp.path().join("bundled");
    let stale = bundled_dir.join(USAGE_STATUSLINE_DIR);
    std::fs::create_dir_all(&stale).unwrap();
    std::fs::write(stale.join("codexpp.json"), "{}").unwrap();

    materialize_bundled(&bundled_dir).unwrap();
    assert!(!stale.exists(), "下架后应自动清理旧版落盘的 usage-statusline 目录");

    let manager = ready(temp.path());
    let scripts = manager.inventory().unwrap()["scripts"].as_array().cloned().unwrap();
    assert!(
        !scripts.iter().any(|item| item["key"] == USAGE_STATUSLINE_KEY),
        "已下架的官方用量状态栏不应再出现在清单中"
    );
}

#[test]
fn old_status_bar_switches_migrate_once() {
    // 默认都是开的：老用户升级后请求状态条照旧显示。
    let temp = tempfile::tempdir().unwrap();
    let manager = ready(temp.path());
    manager.migrate_bundled_builtins(&BackendSettings::default()).unwrap();
    assert_eq!(script(&manager, PROXY_REQUEST_STATUS_KEY)["enabled"], true);

    // 原来关掉的：迁移成停用；迁移过之后改旧字段不再影响。
    let other = tempfile::tempdir().unwrap();
    let manager = ready(other.path());
    let off = BackendSettings {
        codex_app_proxy_request_status: false,
        ..BackendSettings::default()
    };
    manager.migrate_bundled_builtins(&off).unwrap();
    assert_eq!(script(&manager, PROXY_REQUEST_STATUS_KEY)["enabled"], false);
    manager.migrate_bundled_builtins(&BackendSettings::default()).unwrap();
    assert_eq!(script(&manager, PROXY_REQUEST_STATUS_KEY)["enabled"], false, "迁移只做一次");
    // 停用时不声明路由，Codex++ 不替它干活。
    assert!(!manager.route_declared("/proxy-status"));
    manager.set_script_enabled(PROXY_REQUEST_STATUS_KEY, true).unwrap();
    assert!(manager.route_declared("/proxy-status"));
}

#[test]
fn replacing_a_retired_builtin_id_makes_the_bundled_package_yield() {
    let temp = tempfile::tempdir().unwrap();
    let manager = ready(temp.path());
    manager.migrate_bundled_builtins(&BackendSettings::default()).unwrap();
    // 社区拓展包声明 replaces: ["usage-statusline"] 仍然合法，即使官方用量状态栏已下架。
    let usage_dir = temp.path().join("user").join("community-usage");
    std::fs::create_dir_all(&usage_dir).unwrap();
    std::fs::write(
        usage_dir.join("codexpp.json"),
        json!({ "id": "community-usage", "renderer": ["main.js"], "replaces": ["usage-statusline"] }).to_string(),
    )
    .unwrap();
    std::fs::write(usage_dir.join("main.js"), "").unwrap();
    let community = script(&manager, "user:community-usage");
    assert_eq!(community["error"], "", "{community}");
    assert_eq!(community["package"]["replaces"], json!(["usage-statusline"]));

    // replaces: ["proxy-request-status"] 启用时，对应的官方拓展包让位。
    let dir = temp.path().join("user").join("my-bar");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("codexpp.json"),
        json!({ "id": "my-bar", "renderer": ["main.js"], "replaces": ["proxy-request-status"] }).to_string(),
    )
    .unwrap();
    std::fs::write(dir.join("main.js"), "").unwrap();

    let mine = script(&manager, "user:my-bar");
    assert_eq!(mine["error"], "", "{mine}");
    assert_eq!(mine["package"]["replaces"], json!(["proxy-request-status"]));
    let bundled = script(&manager, PROXY_REQUEST_STATUS_KEY);
    assert_eq!(bundled["enabled"], false, "顶替它的拓展启用时官方拓展包让位");
    assert_eq!(bundled["status"], "disabled");
    assert_eq!(bundled["replacedBy"], "user:my-bar");

    // 顶替它的拓展停用后，官方拓展包回来。
    manager.set_script_enabled("user:my-bar", false).unwrap();
    let bundled = script(&manager, PROXY_REQUEST_STATUS_KEY);
    assert_eq!(bundled["enabled"], true);
    assert!(bundled["replacedBy"].is_null());
}
