use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use codex_plus_core::plugin_market::{self, MARKETPLACE_NAME};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn assert_keys(value: &Value, expected: &[&str]) {
    let mut actual: Vec<_> = value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    actual.sort_unstable();
    let mut expected = expected.to_vec();
    expected.sort_unstable();
    assert_eq!(actual, expected);
}

// 同时检查文件内容与目录集合，防止“只读”查询偷偷创建数据库、缓存、WAL 或锁文件。
fn disk_snapshot(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    fn walk(root: &Path, path: &Path, result: &mut BTreeMap<PathBuf, Option<Vec<u8>>>) {
        for entry in fs::read_dir(path).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                result.insert(path.strip_prefix(root).unwrap().to_path_buf(), None);
                walk(root, &path, result);
            } else if kind.is_file() {
                result.insert(
                    path.strip_prefix(root).unwrap().to_path_buf(),
                    Some(fs::read(&path).unwrap()),
                );
            }
        }
    }
    let mut result = BTreeMap::new();
    walk(root, root, &mut result);
    result
}

fn plugin_id(source: &str, id: &str, name: &str) -> String {
    let hash = format!("{:x}", Sha256::digest(format!("{source}:{id}").as_bytes()));
    format!("{name}@{MARKETPLACE_NAME}-{}", &hash[..12])
}

fn write_installed(home: &Path) {
    let market = home.join(".tmp").join(MARKETPLACE_NAME);
    fs::create_dir_all(&market).unwrap();
    fs::write(
        market.join("installed.json"),
        serde_json::to_vec(&json!({
            "plugins": {
                "public:alpha": {
                    "id": "alpha", "name": "alpha-plugin", "version": "1.2.3",
                    "source": "public", "tree": "a".repeat(40),
                    "repository": "https://secret-repository.invalid/private",
                    "path": "/secret/package/path", "auth": "SECRET_INSTALL_AUTH"
                },
                "full:beta": {
                    "id": "beta", "name": "beta-plugin", "version": "2.0.0",
                    "source": "full", "tree": "b".repeat(40)
                }
            }
        }))
        .unwrap(),
    )
    .unwrap();
    // 摘要不能读取索引、包文件或 manifest，也不能为了修复索引触发下载。
    fs::write(market.join("index-public.json"), b"invalid index").unwrap();
}

#[test]
fn installed_summary_is_local_allowlisted_and_respects_enabled_config() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    write_installed(&home);
    let alpha_id = plugin_id("public", "alpha", "alpha-plugin");
    let beta_id = plugin_id("full", "beta", "beta-plugin");
    fs::write(
        home.join("config.toml"),
        format!(
            "api_key = \"SECRET_CONFIG_AUTH\"\n\
             [marketplaces.unmanaged]\nsource = \"/secret/marketplace/path\"\n\
             [plugins.\"{alpha_id}\"]\nenabled = false\n\
             [plugins.\"unmanaged@external\"]\nenabled = true\n"
        ),
    )
    .unwrap();
    let before = disk_snapshot(temp.path());
    let summary = plugin_market::installed_summary(&home).unwrap();
    assert_keys(&summary, &["plugins"]);
    let plugins = summary["plugins"].as_array().unwrap();
    assert_eq!(plugins.len(), 2);
    for plugin in plugins {
        assert_keys(plugin, &["id", "name", "version", "source", "enabled"]);
    }
    let alpha = plugins
        .iter()
        .find(|plugin| plugin["id"] == alpha_id)
        .unwrap();
    assert_eq!(
        alpha,
        &json!({
            "id": alpha_id, "name": "alpha-plugin", "version": "1.2.3",
            "source": "public", "enabled": false
        })
    );
    let beta = plugins
        .iter()
        .find(|plugin| plugin["id"] == beta_id)
        .unwrap();
    assert_eq!(
        beta,
        &json!({
            "id": beta_id, "name": "beta-plugin", "version": "2.0.0",
            "source": "full", "enabled": true
        })
    );
    let encoded = summary.to_string();
    for sensitive in [
        "SECRET_INSTALL_AUTH",
        "SECRET_CONFIG_AUTH",
        "secret-repository",
        "/secret/",
        "unmanaged",
        &"a".repeat(40),
        &"b".repeat(40),
    ] {
        assert!(
            !encoded.contains(sensitive),
            "unexpected value: {sensitive}"
        );
    }
    assert_eq!(disk_snapshot(temp.path()), before);
}

#[test]
fn installed_summary_missing_home_or_state_creates_nothing() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("missing").join("home");
    assert_eq!(
        plugin_market::installed_summary(&home).unwrap(),
        json!({"plugins": []})
    );
    assert!(disk_snapshot(temp.path()).is_empty());
    fs::create_dir_all(&home).unwrap();
    fs::write(
        home.join("config.toml"),
        "[plugins.\"external@market\"]\nenabled = true\n",
    )
    .unwrap();
    let before = disk_snapshot(temp.path());
    assert_eq!(
        plugin_market::installed_summary(&home).unwrap(),
        json!({"plugins": []})
    );
    assert_eq!(disk_snapshot(temp.path()), before);
}

#[cfg(unix)]
#[test]
fn installed_summary_rejects_symlinked_state_and_config() {
    use std::os::unix::fs::symlink;

    let temp = tempfile::tempdir().unwrap();
    let outside = temp.path().join("outside.json");
    fs::write(&outside, r#"{"plugins":{}}"#).unwrap();
    let state_home = temp.path().join("state-home");
    let market = state_home.join(".tmp").join(MARKETPLACE_NAME);
    fs::create_dir_all(&market).unwrap();
    symlink(&outside, market.join("installed.json")).unwrap();
    assert!(plugin_market::installed_summary(&state_home).is_err());
    let config_home = temp.path().join("config-home");
    fs::create_dir_all(&config_home).unwrap();
    symlink(
        temp.path().join("missing-config.toml"),
        config_home.join("config.toml"),
    )
    .unwrap();
    assert!(plugin_market::installed_summary(&config_home).is_err());
    assert_eq!(fs::read_to_string(outside).unwrap(), r#"{"plugins":{}}"#);
    assert!(!temp.path().join("missing-config.toml").exists());
}
