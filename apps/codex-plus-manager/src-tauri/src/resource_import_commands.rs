//! 一键深度链接导入（MCP / Skill / Prompt）与分享链接生成命令。
//!
//! 单个入口 `resource_import_request` 按 `action` 分发，与 `config_doctor_commands` 一致：
//! - `loadPending` / `dismissPending` / `confirmPending`
//! - `buildProviderLink` / `buildMcpLink` / `buildSkillLink` / `buildPromptLink`

use std::path::{Path, PathBuf};

use anyhow::Context;
use codex_plus_core::resource_import_link::McpTargetSnapshot;
use codex_plus_core::prompt_presets::{self, PromptPresetInput, PromptTargetAgent};
use codex_plus_core::provider_import;
use codex_plus_core::relay_config;
use codex_plus_core::resource_import_link::{
    self, McpImportConfirmation, McpImportPayload, McpImportProgress, PendingResourceImport, PendingResourceImportChanged,
    PromptImportPayload, ResourceImportRequest, SkillImportPayload,
};
use codex_plus_core::settings::{BackendSettings, SettingsStore};
use codex_plus_core::skills::{self, SkillRepo};
use serde_json::{Value, json};

const VALID_MCP_AGENTS: &[&str] = &["codex"];

fn mcp_path() -> PathBuf {
    relay_config::default_codex_home_dir().join("config.toml")
}

struct McpWrite {
    settings: BackendSettings,
    path: PathBuf,
    live_before: String,
    live_after: String,
}

/// 预览和确认使用同一版本，同时核对公共配置、实时条目和路径。
fn read_mcp_target(path: &Path, store: &SettingsStore) -> anyhow::Result<(McpWrite, McpTargetSnapshot)> {
    let settings = store.load()?;
    let live_before = crate::commands::read_optional_text_file(path)
        .with_context(|| format!("读取 {} 失败", path.display()))?;
    let snapshot = McpTargetSnapshot::from_toml(path, &[&settings.relay_context_config_contents, &live_before])?;
    let write = McpWrite {
        settings,
        path: path.to_owned(),
        live_before,
        live_after: String::new(),
    };
    Ok((write, snapshot))
}

fn mcp_preview(
    mcp: &McpImportPayload,
    progress: Option<McpImportProgress>,
    path: &Path,
    store: &SettingsStore,
) -> anyhow::Result<Value> {
    let mut request = json!(mcp);
    request["kind"] = json!("mcp");
    let mut unavailable = Vec::new();
    let mut configured = Vec::new();
    let mut revisions = serde_json::Map::new();
    for &target in VALID_MCP_AGENTS {
        match read_mcp_target(path, store) {
            Ok((_, snapshot)) => {
                revisions.insert(target.to_owned(), Value::String(snapshot.revision));
                configured.push((target, snapshot.ids));
            }
            Err(_) => unavailable.push(target),
        }
    }
    // 预览只返回同名冲突和操作含义，不把本机的命令、环境变量或请求头发给弹窗。
    for (index, item) in mcp.items.iter().enumerate() {
        let existing: Vec<_> = configured
            .iter()
            .filter(|(_, ids)| ids.contains(&item.id))
            .map(|(target, _)| *target)
            .collect();
        let preview = &mut request["items"][index];
        // 确认时按指纹重读磁盘上的原请求。预览不需要携带环境变量和请求头的原始值。
        if let Some(summary) = preview.as_object_mut() {
            summary.remove("tomlBody");
        }
        let details = item.details()?;
        if details.is_sse {
            preview["transport"] = json!("sse");
        }
        preview["existingAgents"] = json!(existing);
        preview["enabled"] = json!(details.enabled);
        preview["envKeys"] = json!(details.env_keys);
        preview["headerKeys"] = json!(details.header_keys);
        preview["advancedKeys"] = json!(details.advanced_keys);
    }
    request["unavailableAgents"] = json!(unavailable);
    request["targetRevisions"] = Value::Object(revisions);
    if let Some(progress) = progress {
        request["targetAgents"] = json!(progress.targets);
        request["completedAgents"] = json!(progress.completed);
    }
    Ok(request)
}

fn pending_response(pending: Option<PendingResourceImport>) -> anyhow::Result<Value> {
    let Some(pending) = pending else {
        return Ok(json!({ "status": "ok", "pending": Value::Null, "fingerprint": "" }));
    };
    let request = match &pending.request {
        ResourceImportRequest::Mcp(mcp) => mcp_preview(
            mcp,
            pending.mcp_progress,
            &mcp_path(),
            &SettingsStore::default(),
        )?,
        other => json!(other),
    };
    Ok(json!({ "status": "ok", "pending": request, "fingerprint": pending.fingerprint }))
}

fn read_string(payload: &Value, key: &str) -> Option<String> {
    payload.get(key).and_then(Value::as_str).map(str::to_string)
}

fn read_string_any(payload: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| read_string(payload, key))
}

fn read_string_list(payload: &Value, key: &str) -> Option<Vec<String>> {
    let array = payload.get(key)?.as_array()?;
    let mut items = Vec::with_capacity(array.len());
    for item in array {
        if let Some(text) = item.as_str() {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                items.push(trimmed.to_string());
            }
        }
    }
    Some(items)
}

fn filter_mcp_agents(raw: &[String]) -> Vec<String> {
    let mut selected = Vec::new();
    for item in raw {
        let normalized = item.trim().to_ascii_lowercase();
        if VALID_MCP_AGENTS.contains(&normalized.as_str()) && !selected.contains(&normalized) {
            selected.push(normalized);
        }
    }
    selected
}

fn resolve_mcp_target_agents(payload: &Value, mcp: &McpImportPayload) -> Vec<String> {
    if payload.get("agents").is_some() {
        filter_mcp_agents(&read_string_list(payload, "agents").unwrap_or_default())
    } else {
        filter_mcp_agents(&mcp.target_agents)
    }
}

struct McpPlan {
    ids: Vec<String>,
    write: Option<McpWrite>,
}

fn plan_mcp_import(
    confirmation: &McpImportConfirmation,
    targets: &[String],
    path: &Path,
    store: &SettingsStore,
    revisions: &Value,
) -> anyhow::Result<McpPlan> {
    anyhow::ensure!(targets == ["codex"], "仅支持导入到 Codex");
    let mut ids = Vec::new();
    let mut imported = String::new();
    for item in &confirmation.request.items {
        if item.details()?.skip_reason("codex").is_some() {
            continue;
        }
        ids.push(item.id.clone());
        imported = relay_config::upsert_context_entry_in_common_config(
            &imported, "mcp", &item.id, &item.toml_body,
        )?;
    }
    anyhow::ensure!(!ids.is_empty(), "没有可导入 Codex 的 MCP 配置");
    if confirmation.completed("codex") {
        return Ok(McpPlan { ids, write: None });
    }
    let (mut write, snapshot) = read_mcp_target(path, store)?;
    if revisions.get("codex").and_then(Value::as_str) != Some(snapshot.revision.as_str()) {
        return Err(PendingResourceImportChanged.into());
    }
    // 只同步本次预览的条目，不让公共配置覆盖未参与导入的本机服务。
    for item in &confirmation.request.items {
        if ids.contains(&item.id) {
            write.settings.relay_context_config_contents = relay_config::upsert_context_entry_in_common_config(
                &write.settings.relay_context_config_contents, "mcp", &item.id, &item.toml_body,
            )?;
        }
    }
    write.live_after = relay_config::sync_live_config_context_entries(&write.live_before, &imported)?;
    store.validate_save(&write.settings)?;
    Ok(McpPlan { ids, write: Some(write) })
}

fn commit_mcp_import(
    mut confirmation: McpImportConfirmation,
    plan: McpPlan,
    store: &SettingsStore,
) -> anyhow::Result<Value> {
    if let Some(McpWrite { settings, path, live_before, live_after }) = plan.write {
        store.save_with_commit(&settings, |_| {
            relay_config::update_live_context_config(&path, |current| {
                if current != live_before {
                    return Err(PendingResourceImportChanged.into());
                }
                Ok(live_after)
            })?;
            Ok(())
        }).context("写入 Codex 失败")?;
        confirmation.mark_completed("codex")?;
    }
    let skipped = confirmation.request.items.len() - plan.ids.len();
    confirmation.finish()?;
    Ok(json!({
        "status": "ok",
        "kind": "mcp",
        "importedCount": plan.ids.len(),
        "agents": ["codex"],
        "message": format!("已导入 {} 个 MCP 服务器到 Codex，跳过 {skipped} 项。", plan.ids.len()),
    }))
}

async fn confirm_mcp(
    fingerprint: String,
    targets: Vec<String>,
    revisions: Value,
) -> Result<Value, String> {
    let result = tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<_> {
        let confirmation = McpImportConfirmation::begin_at(
            &resource_import_link::default_pending_resource_import_path(),
            &fingerprint,
            &targets,
        )?;
        let store = SettingsStore::default();
        let plan = plan_mcp_import(
            &confirmation,
            &targets,
            &mcp_path(),
            &store,
            &revisions,
        )?;
        commit_mcp_import(confirmation, plan, &store)
    })
    .await
    .map_err(|error| format!("导入 MCP 后台任务异常：{error}"))?;
    match result {
        Ok(result) => Ok(result),
        Err(error) => Ok(json!({
            "status": "error",
            "kind": "mcp",
            "changed": error.is::<PendingResourceImportChanged>(),
            "message": format!("导入 MCP 失败：{error}"),
        })),
    }
}

async fn confirm_skill(skill: SkillImportPayload, fingerprint: String) -> Result<Value, String> {
    let repo = SkillRepo {
        owner: skill.owner.clone(),
        name: skill.name.clone(),
        branch: skill.branch.clone(),
        subdir: skill.subdir.clone().unwrap_or_default(),
        enabled: true,
    };
    let normalized_repo =
        skills::normalize_repo(repo).map_err(|error| format!("Skill 仓库参数无效：{error:#}"))?;
    let repo_key = normalized_repo.key();

    let manager =
        crate::commands::default_skills_manager().map_err(|error| format!("{error:#}"))?;
    let upsert_manager = manager.clone();
    let repo_to_save = normalized_repo.clone();
    tauri::async_runtime::spawn_blocking(move || {
        resource_import_link::commit_pending_resource_import_at(
            &resource_import_link::default_pending_resource_import_path(),
            &fingerprint,
            || upsert_manager.upsert_repo(repo_to_save),
        )
    })
    .await
    .map_err(|error| format!("添加 Skill 仓库后台任务异常：{error}"))?
    .map_err(|error| format!("添加 Skill 仓库失败：{error:#}"))?;

    let target_skill_id = skill
        .skill_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);

    let Some(skill_id) = target_skill_id else {
        return Ok(json!({
            "status": "ok",
            "kind": "skill",
            "repo": skill.repo,
            "repoKey": repo_key,
            "skillId": Value::Null,
            "installed": false,
            "message": format!("已添加 Skill 仓库 {}，可在 Skills 页面浏览并安装。", skill.repo),
        }));
    };

    // 仓库源已添加完成；若链接指定了具体 Skill ID，顺带尝试下载并安装。
    // 若因网络波动或本地已存在而未能自动安装，保留已添加的仓库并如实提示用户。
    let install_result: Result<(), String> = async {
        let guard_manager = manager.clone();
        let guard_skill_id = skill_id.clone();
        let guard_repo_key = repo_key.clone();
        let guard = tauri::async_runtime::spawn_blocking(move || {
            guard_manager.capture_download_guard(&guard_skill_id, &guard_repo_key, true)
        })
        .await
        .map_err(|error| format!("检查安装状态异常：{error}"))?
        .map_err(|error| format!("{error:#}"))?;

        let zip = skills::download_repo_zip(&guard.repo)
            .await
            .map_err(|error| format!("{error:#}"))?;

        let install_manager = manager.clone();
        tauri::async_runtime::spawn_blocking(move || {
            install_manager.install_downloaded_zip(&zip, &guard)
        })
        .await
        .map_err(|error| format!("解包安装异常：{error}"))?
        .map_err(|error| format!("{error:#}"))?;

        Ok(())
    }
    .await;

    match install_result {
        Ok(()) => Ok(json!({
            "status": "ok",
            "kind": "skill",
            "repo": skill.repo,
            "repoKey": repo_key,
            "skillId": skill_id,
            "installed": true,
            "message": format!("已添加 Skill 仓库 {} 并安装「{}」。", skill.repo, skill_id),
        })),
        Err(warning) => Ok(json!({
            "status": "ok",
            "kind": "skill",
            "repo": skill.repo,
            "repoKey": repo_key,
            "skillId": skill_id,
            "installed": false,
            "installWarning": warning,
            "message": format!(
                "已添加 Skill 仓库 {}；Skill「{}」未自动安装（{}），可在 Skills 页面查看。",
                skill.repo, skill_id, warning
            ),
        })),
    }
}

async fn confirm_prompt(
    prompt: PromptImportPayload,
    fingerprint: String,
    apply_prompt: bool,
    requested_agents: Vec<String>,
) -> Result<Value, String> {
    let outcome = tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<_> {
        let saved = resource_import_link::commit_pending_resource_import_at(
            &resource_import_link::default_pending_resource_import_path(),
            &fingerprint,
            || prompt_presets::upsert_preset(PromptPresetInput {
                id: None,
                name: prompt.name,
                description: prompt.description,
                content: prompt.content,
                tags: prompt.tags,
            }),
        )?;

        let mut applied_agents = Vec::new();
        let mut applied_labels = Vec::new();
        let mut warnings = Vec::new();

        if apply_prompt && !requested_agents.is_empty() {
            let mut seen = Vec::new();
            for raw in requested_agents {
                let Some(agent) = PromptTargetAgent::from_id(&raw) else {
                    continue;
                };
                if seen.contains(&agent) {
                    continue;
                }
                seen.push(agent);
                match prompt_presets::apply_preset_to_agent(agent, Some(&saved.id)) {
                    Ok(_) => {
                        applied_agents.push(agent.id().to_string());
                        applied_labels.push(agent.label());
                    }
                    Err(error) => {
                        warnings.push(format!("{}：{error:#}", agent.label()));
                    }
                }
            }
        }

        Ok((saved, applied_agents, applied_labels, warnings))
    })
    .await
    .map_err(|error| format!("导入系统提示词后台任务异常：{error}"))?
    .map_err(|error| format!("导入系统提示词失败：{error:#}"))?;

    let (saved, applied_agents, applied_labels, warnings) = outcome;
    let message = if applied_labels.is_empty() && warnings.is_empty() {
        format!("已保存系统提示词预设「{}」。", saved.name)
    } else if warnings.is_empty() {
        format!(
            "已保存系统提示词预设「{}」，并应用到 {}。",
            saved.name,
            applied_labels.join("、")
        )
    } else if applied_labels.is_empty() {
        format!(
            "已保存系统提示词预设「{}」，但应用到目标 Agent 失败（{}）。",
            saved.name,
            warnings.join("；")
        )
    } else {
        format!(
            "已保存系统提示词预设「{}」，已应用到 {}；部分失败（{}）。",
            saved.name,
            applied_labels.join("、"),
            warnings.join("；")
        )
    };

    let mut response = json!({
        "status": "ok",
        "kind": "prompt",
        "presetId": saved.id,
        "presetName": saved.name,
        "appliedAgents": applied_agents,
        "message": message,
    });
    if !warnings.is_empty()
        && let Some(object) = response.as_object_mut()
    {
        object.insert("warnings".to_string(), json!(warnings));
    }
    Ok(response)
}

fn handle_build_provider_link(payload: &Value) -> Result<Value, String> {
    let name = read_string(payload, "name").unwrap_or_default();
    let base_url = read_string_any(payload, &["baseUrl", "base_url"]).unwrap_or_default();
    if name.trim().is_empty() {
        return Err("生成供应商分享链接缺少名称".to_string());
    }
    let trimmed_base_url = base_url.trim();
    if trimmed_base_url.is_empty() {
        return Err("生成供应商分享链接缺少 Base URL".to_string());
    }
    let lower_base = trimmed_base_url.to_ascii_lowercase();
    if !lower_base.starts_with("http://") && !lower_base.starts_with("https://") {
        return Err("Base URL 只支持 http:// 或 https:// 地址".to_string());
    }
    let api_key = read_string_any(payload, &["apiKey", "api_key"]).unwrap_or_default();
    let wire_api = read_string_any(payload, &["wireApi", "wire_api"])
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "responses".to_string());
    let target_pool = payload
        .get("targetPool")
        .or_else(|| payload.get("target_pool"))
        .and_then(Value::as_bool)
        .unwrap_or_else(|| {
            read_string(payload, "target")
                .is_some_and(|value| value.trim().eq_ignore_ascii_case("pool"))
        });
    let model = read_string(payload, "model").unwrap_or_default();
    let model_list = read_string_any(payload, &["modelList", "model_list", "models"])
        .or_else(|| read_string_list(payload, "models").map(|items| items.join("\n")))
        .unwrap_or_default();

    let url = provider_import::build_provider_import_url(
        &name,
        trimmed_base_url,
        &api_key,
        &wire_api,
        target_pool,
        &model,
        &model_list,
    );
    Ok(json!({
        "status": "ok",
        "url": url,
    }))
}

fn handle_build_mcp_link(payload: &Value) -> Result<Value, String> {
    let id = read_string(payload, "id").unwrap_or_default();
    let toml_body = read_string_any(payload, &["tomlBody", "toml_body"]).unwrap_or_default();
    let agents = read_string_list(payload, "agents").unwrap_or_default();
    let url = resource_import_link::build_mcp_import_url(&id, &toml_body, &agents)
        .map_err(|error| format!("生成 MCP 导入链接失败：{error}"))?;
    Ok(json!({
        "status": "ok",
        "url": url,
    }))
}

fn handle_build_skill_link(payload: &Value) -> Result<Value, String> {
    let mut owner = read_string(payload, "owner").unwrap_or_default();
    let mut name = read_string(payload, "name").unwrap_or_default();
    if (owner.trim().is_empty() || name.trim().is_empty())
        && let Some(repo) = read_string(payload, "repo")
    {
        let stripped = repo
            .trim()
            .strip_prefix("https://github.com/")
            .or_else(|| repo.trim().strip_prefix("http://github.com/"))
            .unwrap_or(repo.trim());
        let stripped = stripped.strip_suffix(".git").unwrap_or(stripped);
        if let Some((repo_owner, repo_name)) = stripped.split_once('/') {
            if owner.trim().is_empty() {
                owner = repo_owner.to_string();
            }
            if name.trim().is_empty() {
                name = repo_name.to_string();
            }
        }
    }
    if owner.trim().is_empty() || name.trim().is_empty() {
        return Err("生成 Skill 导入链接缺少仓库 owner 或名称".to_string());
    }
    let branch = read_string(payload, "branch")
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "main".to_string());
    let repo = skills::normalize_repo(SkillRepo {
        owner,
        name,
        branch,
        subdir: read_string(payload, "subdir").unwrap_or_default(),
        enabled: true,
    })
    .map_err(|error| format!("Skill 仓库参数无效：{error:#}"))?;
    let skill_id = if let Some(path) = read_string_any(payload, &["repoPath", "repo_path"]) {
        Some(repo.skill_id_for_path(&path)
            .map_err(|error| format!("生成 Skill 导入链接失败：{error:#}"))?)
    } else {
        read_string_any(payload, &["skillId", "skill_id", "id"])
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    let url = resource_import_link::build_skill_import_url(
        &repo.owner,
        &repo.name,
        &repo.branch,
        Some(&repo.subdir),
        skill_id.as_deref(),
    );
    // 用解析器复验生成的链接，确保仓库名、分支、子目录和 Skill ID 都符合安全约束。
    resource_import_link::parse_resource_import_url(&url)
        .map_err(|error| format!("生成 Skill 导入链接失败：{error:#}"))?;
    Ok(json!({
        "status": "ok",
        "url": url,
    }))
}

fn handle_build_prompt_link(payload: &Value) -> Result<Value, String> {
    let name = read_string(payload, "name").unwrap_or_default();
    let description = read_string(payload, "description").unwrap_or_default();
    let content = read_string(payload, "content").unwrap_or_default();
    let tags = read_string_list(payload, "tags").unwrap_or_default();
    let agents = read_string_list(payload, "agents").unwrap_or_default();

    let url = resource_import_link::build_prompt_import_url(
        &name,
        &description,
        &content,
        &tags,
        &agents,
    );
    // 用解析器复验名称、正文非空与 128 KiB 大小上限，避免生成接收端无法解析的链接。
    resource_import_link::parse_resource_import_url(&url)
        .map_err(|error| format!("生成 Prompt 导入链接失败：{error:#}"))?;
    Ok(json!({
        "status": "ok",
        "url": url,
    }))
}

#[tauri::command]
pub async fn resource_import_request(
    window: tauri::WebviewWindow,
    action: String,
    payload: Option<Value>,
) -> Result<Value, String> {
    if window.label() != crate::MAIN_WINDOW_LABEL {
        return Err("请从管理器主窗口操作。".to_string());
    }
    let payload = payload.unwrap_or(Value::Null);
    match action.as_str() {
        "loadPending" => {
            tauri::async_runtime::spawn_blocking(|| {
                pending_response(resource_import_link::load_pending_resource_import_with_fingerprint()?)
            })
            .await
            .map_err(|error| format!("读取待确认资源导入任务异常：{error}"))?
            .map_err(|error| format!("读取待确认资源导入失败：{error}"))
        }
        "dismissPending" => {
            let fingerprint = read_string(&payload, "fingerprint");
            tauri::async_runtime::spawn_blocking(move || {
                pending_response(resource_import_link::dismiss_pending_resource_import_matching(
                    fingerprint.as_deref(),
                )?)
            })
            .await
            .map_err(|error| format!("取消资源导入任务异常：{error}"))?
            .map_err(|error| format!("取消资源导入失败：{error}"))
        }
        "confirmPending" => {
            let fingerprint = read_string(&payload, "fingerprint")
                .map(|value| value.trim().to_string())
                .unwrap_or_default();
            if fingerprint.is_empty() {
                return Ok(json!({
                    "status": "error",
                    "message": "缺少导入确认指纹，请重新打开确认弹窗。",
                }));
            }

            // MCP 在所有目标完成后才消费请求，失败可按同一指纹重试。
            let preview = tauri::async_runtime::spawn_blocking(
                resource_import_link::load_pending_resource_import_with_fingerprint,
            )
            .await
            .map_err(|error| format!("读取待确认资源导入任务异常：{error}"))?
            .map_err(|error| format!("读取待确认资源导入失败：{error:#}"))?;

            let Some(preview) = preview else {
                return Ok(json!({
                    "status": "error",
                    "message": "没有待确认的资源导入。",
                    "changed": true,
                }));
            };
            if preview.fingerprint != fingerprint {
                return Ok(json!({
                    "status": "error",
                    "message": "导入内容已变化，请重新确认",
                    "changed": true,
                }));
            }
            if let ResourceImportRequest::Mcp(ref mcp) = preview.request {
                let targets = resolve_mcp_target_agents(&payload, mcp);
                if targets.is_empty() {
                    return Ok(json!({
                        "status": "error",
                        "message": "请至少选择一个目标 Agent。",
                    }));
                }
                return confirm_mcp(fingerprint, targets, payload["targetRevisions"].clone()).await;
            }

            match preview.request {
                ResourceImportRequest::Mcp(_) => Err("导入内容已变化，请重新确认".into()),
                ResourceImportRequest::Skill(skill) => confirm_skill(skill, fingerprint).await,
                ResourceImportRequest::Prompt(prompt) => {
                    let apply_prompt = payload
                        .get("applyPrompt")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let requested_agents = read_string_list(&payload, "agents").unwrap_or_default();
                    confirm_prompt(prompt, fingerprint, apply_prompt, requested_agents).await
                }
            }
        }
        "buildProviderLink" => handle_build_provider_link(&payload),
        "buildMcpLink" => handle_build_mcp_link(&payload),
        "buildSkillLink" => handle_build_skill_link(&payload),
        "buildPromptLink" => handle_build_prompt_link(&payload),
        other => Err(format!("未知的资源导入动作：{other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use resource_import_link::{
        build_mcp_import_url, load_pending_resource_import_with_fingerprint_at,
        parse_resource_import_url, save_pending_resource_import_at,
    };
    use std::fs;

    #[test]
    fn skill_links_use_the_current_repository_path_instead_of_a_local_install_id() {
        let repo = skills::parse_repo_key("owner/kit@release/v2:tools").unwrap();
        let path = "tools/nested/alpha";
        let tree = json!({"tree": [{"type": "blob", "path": "tools/nested/alpha/SKILL.md"}]});
        let current = skills::parse_skills_from_tree(&repo, &tree).remove(0);
        let old_repo = SkillRepo { branch: "main".into(), ..repo.clone() };
        let old = skills::parse_skills_from_tree(&old_repo, &tree).remove(0);
        for local_id in ["alpha", old.id.as_str()] {
            let link = handle_build_skill_link(&json!({
                "repo": "owner/kit", "branch": repo.branch, "subdir": repo.subdir,
                "skillId": local_id, "repoPath": path,
            })).unwrap();
            let ResourceImportRequest::Skill(skill) =
                parse_resource_import_url(link["url"].as_str().unwrap()).unwrap()
            else { panic!("expected Skill") };
            assert_eq!(skill.skill_id.as_deref(), Some(current.id.as_str()));
        }
        for invalid in ["", ".", "tools/../alpha", "tools-other/alpha"] {
            assert!(handle_build_skill_link(&json!({
                "repo": "owner/kit", "subdir": "tools", "repoPath": invalid,
            })).is_err());
        }
    }

    fn fixture_mcp(body: &str) -> McpImportPayload {
        let url = build_mcp_import_url("one", body, &[]).unwrap();
        let ResourceImportRequest::Mcp(mcp) = parse_resource_import_url(&url).unwrap() else {
            panic!("expected MCP");
        };
        mcp
    }

    #[test]
    fn mcp_import_checks_live_only_conflicts_and_publishes_just_the_previewed_entries() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let store = SettingsStore::new(root.join("settings.json"));
        let path = root.join("pending.json");
        let codex = root.join("codex");
        let other_client = root.join("other");
        let mut settings = store.load().unwrap();
        settings.relay_context_config_contents = "[mcp_servers.other]\ncommand = 'common'\n".into();
        store.save(&settings).unwrap();
        fs::write(&codex, "model = 'kept'\nmcp_servers = { one = { command = 'local' }, other = { command = 'live' } }\n").unwrap();
        fs::write(
            &other_client,
            r#"{"mcpServers":{"one":{"type":"sse","url":"https://example.invalid/old"}}}"#,
        )
        .unwrap();
        let mcp = fixture_mcp("url = 'https://example.invalid/new'");
        let preview = mcp_preview(&mcp, None, &codex, &store).unwrap();
        assert_eq!(
            preview["items"][0]["existingAgents"],
            json!(["codex"])
        );
        assert_eq!(preview["items"][0]["transport"], "http");
        assert!(!preview.to_string().contains("local"));
        save_pending_resource_import_at(&path, &ResourceImportRequest::Mcp(mcp)).unwrap();
        let fp = load_pending_resource_import_with_fingerprint_at(&path)
            .unwrap()
            .unwrap()
            .fingerprint;
        let targets = vec!["codex".into()];
        let confirmation = McpImportConfirmation::begin_at(&path, &fp, &targets).unwrap();
        let plan = plan_mcp_import(
            &confirmation,
            &targets,
            &codex,
            &store,
            &preview["targetRevisions"],
        )
        .unwrap();
        let response = commit_mcp_import(confirmation, plan, &store).unwrap();
        assert_eq!(response["agents"], json!(targets));
        assert_eq!(response["importedCount"], 1);
        for (text, other) in [
            (fs::read_to_string(&codex).unwrap(), "live"),
            (
                store.load().unwrap().relay_context_config_contents,
                "common",
            ),
        ] {
            let doc = text.parse::<toml_edit::DocumentMut>().unwrap();
            assert_eq!(
                doc["mcp_servers"]["one"]["url"].as_str(),
                Some("https://example.invalid/new")
            );
            assert!(doc["mcp_servers"]["one"].get("command").is_none());
            assert_eq!(doc["mcp_servers"]["other"]["command"].as_str(), Some(other));
        }
        assert!(fs::read_to_string(&codex).unwrap().contains("kept"));
        assert!(fs::read_to_string(&other_client).unwrap().contains("example.invalid/old"));
    }

    #[test]
    fn mcp_confirmation_rechecks_preview_and_rolls_back_a_late_live_change() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let store = SettingsStore::new(root.join("settings.json"));
        let live = root.join("config.toml");
        let path = root.join("pending.json");
        let mcp = fixture_mcp("command = 'fixture'");
        let preview = mcp_preview(&mcp, None, &live, &store).unwrap();
        assert!(!preview.to_string().contains("tomlBody"));
        save_pending_resource_import_at(&path, &ResourceImportRequest::Mcp(mcp.clone())).unwrap();
        let fp = load_pending_resource_import_with_fingerprint_at(&path).unwrap().unwrap().fingerprint;
        assert!(McpImportConfirmation::begin_at(&path, &fp, &["other".into()]).is_err());
        let targets = vec!["codex".into()];
        let confirmation = McpImportConfirmation::begin_at(&path, &fp, &targets).unwrap();
        let external = "[mcp_servers.one]\ncommand = 'external'\n";
        fs::write(&live, external).unwrap();
        assert!(plan_mcp_import(&confirmation, &targets, &live, &store, &preview["targetRevisions"]).is_err());
        let new_preview = mcp_preview(&mcp, None, &live, &store).unwrap();
        let plan = plan_mcp_import(&confirmation, &targets, &live, &store, &new_preview["targetRevisions"]).unwrap();
        let late = format!("{external}# edited\n");
        fs::write(&live, &late).unwrap();
        assert!(commit_mcp_import(confirmation, plan, &store).is_err());
        assert_eq!(fs::read_to_string(&live).unwrap(), late);
        assert!(!store.load().unwrap().relay_context_config_contents.contains("fixture"));
        assert!(path.exists());
    }
}
