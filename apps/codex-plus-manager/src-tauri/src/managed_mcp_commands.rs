//! 拓展创作和 dsh 共用的托管 MCP 事务。

use std::path::Path;

use anyhow::{Context, bail};
use codex_plus_core::settings::SettingsStore;
use serde_json::{Value, json};

/// 只更新指定托管 MCP 这一条。使用既有局部更新 API，保留其他设置与供应商数据。
pub(crate) fn connect_codex(
    spec: &codex_plus_core::managed_mcp::ManagedMcp,
    settings_store: &SettingsStore,
    home: &Path,
    executable: &Path,
    state_dir: &Path,
) -> anyhow::Result<()> {
    let registration = codex_plus_core::managed_mcp::status(spec, home, executable, state_dir)?;
    if registration.status == "conflict" {
        bail!("同名{}属于其他配置，未覆盖", spec.label);
    }
    commit_managed_change(
        spec,
        settings_store,
        "接入",
        |contents| {
            codex_plus_core::managed_mcp::upsert_managed_context(
                spec, contents, executable, state_dir,
            )
        },
        || codex_plus_core::managed_mcp::install(spec, home, executable, state_dir).map(|_| ()),
    )
}

/// 取消接入：托管上下文与 live 配置里本工具的条目都置为 `enabled = false`（切换供应商重写配置时
/// 也不会被重新启用）。条目归属不符时什么都不改。
pub(crate) fn disconnect_codex(
    spec: &codex_plus_core::managed_mcp::ManagedMcp,
    settings_store: &SettingsStore,
    home: &Path,
    executable: &Path,
    state_dir: &Path,
) -> anyhow::Result<()> {
    commit_managed_change(
        spec,
        settings_store,
        "取消接入",
        |contents| codex_plus_core::managed_mcp::disable_managed_context(spec, contents),
        || codex_plus_core::managed_mcp::disable(spec, home, executable, state_dir).map(|_| ()),
    )
}

/// 两段提交：先写 Codex++ 托管上下文，再写 Codex live 配置；live 失败时只回滚本次写入的上下文。
fn commit_managed_change(
    spec: &codex_plus_core::managed_mcp::ManagedMcp,
    settings_store: &SettingsStore,
    verb: &str,
    transform: impl FnOnce(&str) -> anyhow::Result<String>,
    commit_live: impl FnOnce() -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let settings = settings_store
        .load()
        .with_context(|| format!("无法读取 Codex++ 托管配置，未{verb}"))?;
    let before = settings.relay_context_config_contents.clone();
    let updated = transform(&before)?;
    let changed = updated != before;
    let mut committed_context = updated.clone();
    if changed {
        let committed = settings_store
            .update(context_patch(&settings, &updated)?)
            .with_context(|| format!("无法保存{}托管配置，未修改 Codex live 配置", spec.label))?;
        // 设置存储会归一化 TOML，以实际提交结果作为回滚的比较基准。
        committed_context = committed.relay_context_config_contents;
    }
    if let Err(error) = commit_live() {
        if changed {
            // 重新读取，恢复的仅是本次写入的上下文字段，不能覆盖期间的其他设置变化。
            let rollback = (|| -> anyhow::Result<()> {
                let latest = settings_store.load()?;
                if latest.relay_context_config_contents != committed_context {
                    bail!("托管 MCP 已被其他操作修改，未覆盖新数据");
                }
                settings_store
                    .update(context_patch(&latest, &before)?)
                    .map(|_| ())
            })();
            if rollback.is_err() {
                bail!("{verb} Codex 失败：{error}；托管配置未能恢复，请刷新 MCP 设置后检查");
            }
        }
        return Err(error).with_context(|| format!("{}{verb}失败，托管配置已保持原状", spec.label));
    }
    Ok(())
}

fn context_patch(
    settings: &codex_plus_core::settings::BackendSettings,
    contents: &str,
) -> anyhow::Result<Value> {
    let mut patch = json!({"relayContextConfigContents": contents});
    // 较新的设置存储支持条件更新；通过序列化元数据兼容已有公开 API。
    if let Some(revision) = serde_json::to_value(settings)?
        .get("revision")
        .filter(|value| value.is_string())
    {
        patch["revision"] = revision.clone();
    }
    Ok(patch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use codex_plus_core::{dsh_plugins, extension_creator, managed_mcp};

    #[test]
    fn retained_tools_share_the_managed_config_without_overwriting_each_other() -> anyhow::Result<()>
    {
        let dir = tempfile::tempdir()?;
        let home = dir.path().join("codex-home");
        std::fs::create_dir(&home)?;
        let state = dir.path().join("state");
        let executable = std::env::current_exe()?;
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{"futurePreference":{"keep":true}}"#)?;
        let store = SettingsStore::new(path.clone());
        let creator = &extension_creator::SPEC;
        let dsh = &dsh_plugins::SPEC;
        for spec in [creator, dsh] {
            connect_codex(spec, &store, &home, &executable, &state)?;
            assert!(managed_mcp::status(spec, &home, &executable, &state)?.registered);
        }
        let managed = store.load()?.relay_context_config_contents;
        assert!(managed.contains(creator.flag));
        assert!(managed.contains(dsh.flag));
        connect_codex(creator, &store, &home, &executable, &state)?;
        assert_eq!(store.load()?.relay_context_config_contents, managed);

        disconnect_codex(creator, &store, &home, &executable, &state)?;
        let managed = store.load()?.relay_context_config_contents;
        assert!(managed_mcp::disabled_in_context(creator, &managed));
        assert!(managed_mcp::status(creator, &home, &executable, &state)?.disabled);
        assert!(managed.contains(dsh.flag));
        assert!(managed_mcp::status(dsh, &home, &executable, &state)?.registered);
        let saved: Value = serde_json::from_slice(&std::fs::read(path)?)?;
        assert_eq!(saved["futurePreference"], json!({"keep": true}));
        Ok(())
    }

    #[test]
    fn failed_live_write_rolls_back_the_managed_context() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let store = SettingsStore::new(dir.path().join("settings.json"));
        let before = store.load()?.relay_context_config_contents;
        let result = commit_managed_change(
            &dsh_plugins::SPEC,
            &store,
            "接入",
            |_| Ok("[mcp_servers.example]\ncommand = 'example'\n".into()),
            || {
                assert_ne!(store.load()?.relay_context_config_contents, before);
                bail!("模拟写入失败")
            },
        );
        assert!(format!("{:#}", result.unwrap_err()).contains("模拟写入失败"));
        assert_eq!(store.load()?.relay_context_config_contents, before);
        Ok(())
    }
}
