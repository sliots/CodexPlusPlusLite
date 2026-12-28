//! Lite 随程序提供请求状态条。只扫描本版清单里的官方包，避免恢复旧安装遗留的功能。
use std::path::Path;

use anyhow::Context;
use serde_json::{Map, Value, json};

/// 官方拓展包的来源名，也是脚本 key 的前缀。
pub const BUNDLED_SOURCE: &str = "bundled";
/// 用量状态栏拓展包。
pub const USAGE_STATUSLINE_DIR: &str = "usage-statusline";
pub const USAGE_STATUSLINE_KEY: &str = "bundled:usage-statusline";
/// 请求状态条拓展包。
pub const PROXY_REQUEST_STATUS_DIR: &str = "proxy-request-status";
pub const PROXY_REQUEST_STATUS_KEY: &str = "bundled:proxy-request-status";

/// 改成官方拓展包的内置拓展：(原内置拓展 id, 接替它的官方拓展包 key)。第三方拓展包清单里
/// `replaces` 写原 id 仍然有效，它启用时对应的官方拓展包让位（见 `UserScriptManager` 的扫描）。
pub const RETIRED_BUILTINS: &[(&str, &str)] = &[
    ("usage-statusline", USAGE_STATUSLINE_KEY),
    ("proxy-request-status", PROXY_REQUEST_STATUS_KEY),
];

/// 原内置拓展 id 现在由哪个官方拓展包接替。
pub fn retired_builtin_key(id: &str) -> Option<&'static str> {
    RETIRED_BUILTINS.iter().find(|(retired, _)| *retired == id).map(|(_, key)| *key)
}

const USAGE_STATUSLINE_MANIFEST: &str = include_str!("../../../assets/extensions/usage-statusline/codexpp.json");
const USAGE_STATUSLINE_ENGINE: &str = include_str!("../../../assets/extensions/usage-statusline/statusline.js");
const USAGE_STATUSLINE_MAIN: &str = include_str!("../../../assets/extensions/usage-statusline/main.js");
const PROXY_REQUEST_STATUS_MANIFEST: &str = include_str!("../../../assets/extensions/proxy-request-status/codexpp.json");
const PROXY_REQUEST_STATUS_ENGINE: &str = include_str!("../../../assets/extensions/proxy-request-status/status.js");
const PROXY_REQUEST_STATUS_MAIN: &str = include_str!("../../../assets/extensions/proxy-request-status/main.js");

/// 用量状态栏拓展包的全部文件。
pub fn usage_statusline_files() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("codexpp.json", USAGE_STATUSLINE_MANIFEST.as_bytes().to_vec()),
        ("statusline.js", USAGE_STATUSLINE_ENGINE.as_bytes().to_vec()),
        ("main.js", USAGE_STATUSLINE_MAIN.as_bytes().to_vec()),
    ]
}

/// 请求状态条拓展包的全部文件。
pub fn proxy_request_status_files() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("codexpp.json", PROXY_REQUEST_STATUS_MANIFEST.as_bytes().to_vec()),
        ("status.js", PROXY_REQUEST_STATUS_ENGINE.as_bytes().to_vec()),
        ("main.js", PROXY_REQUEST_STATUS_MAIN.as_bytes().to_vec()),
    ]
}

/// 已下架的官方拓展包目录名：`materialize` 时如在 `<配置目录>/bundled_extensions` 发现旧残留目录则自动清理。
pub const RETIRED_BUNDLED_DIRS: &[&str] = &[USAGE_STATUSLINE_DIR];

type PackageFiles = Vec<(&'static str, Vec<u8>)>;
const BUNDLED_PACKAGES: &[(&str, fn() -> PackageFiles)] = &[
    (PROXY_REQUEST_STATUS_DIR, proxy_request_status_files),
];

/// 全部官方拓展包：(目录名, 包内文件)。
pub fn packages() -> Vec<(&'static str, PackageFiles)> {
    BUNDLED_PACKAGES.iter().map(|&(name, files)| (name, files())).collect()
}

/// 把官方拓展包写到 `directory`（`<配置目录>/bundled_extensions`）下；内容没变的文件不重写。
/// 同时清理已下架官方拓展包的旧残留目录。
pub fn materialize(directory: &Path) -> anyhow::Result<()> {
    materialize_pending(directory, &mut Default::default())
}

/// 默认目录由进程负责物化。只缓存写完的包，单个包失败后下一次扫描仍可补齐。
pub(crate) fn ensure_materialized(directory: &Path) {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Mutex;
    static READY: Mutex<BTreeMap<std::path::PathBuf, BTreeSet<&'static str>>> = Mutex::new(BTreeMap::new());
    let mut ready = READY.lock().unwrap();
    let installed = ready.entry(directory.to_owned()).or_default();
    if let Err(error) = materialize_pending(directory, installed) {
        let _ = crate::diagnostic_log::append_diagnostic_log(
            "bundled_extensions.materialize_failed",
            json!({ "error": format!("{error:#}") }),
        );
    }
}

fn materialize_pending(directory: &Path, installed: &mut std::collections::BTreeSet<&'static str>) -> anyhow::Result<()> {
    // 运行途中清掉目录或移走包时，下一次扫描也能重新补齐。
    installed.retain(|name| directory.join(name).join("codexpp.json").is_file());
    if installed.len() == BUNDLED_PACKAGES.len() {
        return Ok(());
    }
    for retired in RETIRED_BUNDLED_DIRS {
        let stale = directory.join(retired);
        if stale.exists() {
            let _ = std::fs::remove_dir_all(&stale);
        }
    }
    let mut failures = Vec::new();
    for &(package, files) in BUNDLED_PACKAGES {
        if installed.contains(package) {
            continue;
        }
        match materialize_package(&directory.join(package), files()) {
            Ok(()) => { installed.insert(package); }
            Err(error) => failures.push(format!("{package}: {error:#}")),
        }
    }
    anyhow::ensure!(failures.is_empty(), "{}", failures.join("；"));
    Ok(())
}

fn materialize_package(root: &Path, files: PackageFiles) -> anyhow::Result<()> {
    for (relative, content) in files {
        let path = root.join(relative);
        if std::fs::read(&path).is_ok_and(|existing| existing == content) {
            continue;
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).with_context(|| format!("无法创建 {}", parent.display()))?;
        }
        crate::settings::atomic_write(&path, &content).with_context(|| format!("无法写入 {}", path.display()))?;
    }
    Ok(())
}

/// 原来的用量状态栏开关（`codexAppUsageStatusLine`，默认开）换算成用量状态栏拓展的 (配置, 是否启用)。没有配置项。
pub fn usage_statusline_migration(settings: &crate::settings::BackendSettings) -> (Map<String, Value>, bool) {
    (Map::new(), settings.codex_app_usage_status_line)
}

/// 原来的请求状态条开关（`codexAppProxyRequestStatus`，默认开）换算成请求状态条拓展的 (配置, 是否启用)。没有配置项。
pub fn proxy_request_status_migration(settings: &crate::settings::BackendSettings) -> (Map<String, Value>, bool) {
    (Map::new(), settings.codex_app_proxy_request_status)
}
