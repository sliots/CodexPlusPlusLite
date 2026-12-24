//! Codex 原生生图模型和供应商参数。外部客户端的 MCP 适配器不参与 Lite 构建。
use std::collections::BTreeMap;

use anyhow::Context;
use codex_plus_core::gateway::images::ImageGenerationConfig;
use codex_plus_core::gateway::store::GatewayStore;
use codex_plus_core::tools::ToolId;
use serde_json::{Value, json};

#[tauri::command]
pub async fn image_mcp_request(
    action: Option<String>,
    config: Option<ImageGenerationConfig>,
    agent_models: Option<BTreeMap<String, String>>,
    inline_urls: Option<bool>,
) -> Result<Value, String> {
    match action.as_deref().unwrap_or("status") {
        "save" => save(config, agent_models, inline_urls).map_err(|error| format!("{error:#}")),
        _ => status().map_err(|error| format!("{error:#}")),
    }
}

fn save(
    config: Option<ImageGenerationConfig>,
    agent_models: Option<BTreeMap<String, String>>,
    inline_urls: Option<bool>,
) -> anyhow::Result<Value> {
    let store = GatewayStore::default();
    let codex_image_changed = agent_models
        .as_ref()
        .is_some_and(|models| models.contains_key(ToolId::Codex.as_str()));
    let mut codex_bound = false;
    store.update(|gateway| {
        if let Some(inline) = inline_urls {
            gateway.image_keep_urls.retain(|id| id != ToolId::Codex.as_str());
            if !inline {
                gateway.image_keep_urls.push(ToolId::Codex.as_str().to_string());
            }
        }
        if let Some(config) = config {
            let mut next = config.normalized();
            // 保存 Codex 参数时保留上游版 MCP 的目录设置。
            next.output_dir = gateway.image_config.output_dir.clone();
            gateway.image_config = next;
        }
        if let Some(models) = agent_models {
            let codex = ToolId::Codex.as_str();
            anyhow::ensure!(models.keys().all(|id| id == codex), "仅支持 Codex");
            if let Some(model) = models.get(codex) {
                if model.trim().is_empty() {
                    gateway.image_models.remove(codex);
                } else {
                    gateway
                        .image_models
                        .insert(codex.to_string(), model.trim().to_string());
                }
            }
        }
        codex_bound = gateway
            .binding(&ToolId::Codex)
            .is_some_and(|binding| binding.enabled);
        Ok(())
    })?;
    if codex_image_changed && codex_bound {
        // 与旧版 `save_gateway_image_model` 对齐：修改 Codex 生图模型后立即同步
        // `~/.codex/config.toml` 的 `x-openai-actor-authorization` 占位头，避免会话内 `image_gen` 工具消失。
        codex_plus_core::gateway::apply::refresh_enabled_coalesced_wait(
            &crate::gateway_commands::context(),
        )
        .context("生图设置已保存，但应用 Codex 配置失败")?;
    }
    status()
}

fn status() -> anyhow::Result<Value> {
    let gateway = GatewayStore::default().load().unwrap_or_default();
    let with_ext = gateway.with_extension_providers();
    let options = codex_plus_core::gateway::images::options(&with_ext);
    let mut models: Vec<String> = Vec::new();
    for option in &options {
        if !models.contains(&option.model) {
            models.push(option.model.clone());
        }
    }
    let auto_choice = codex_plus_core::gateway::images::auto_choice(&with_ext)
        .map(|choice| format!("{} / {}", choice.provider_name, choice.model))
        .unwrap_or_default();
    Ok(json!({
        "imageModels": models,
        "inlineUrls": with_ext.inline_image_urls_for(&ToolId::Codex),
        "config": {
            "defaultSize": with_ext.image_config.default_size,
            "defaultAspectRatio": with_ext.image_config.default_aspect_ratio,
            "extraParams": with_ext.image_config.extra_params
        },
        "imageOptions": options,
        "agentModels": { "codex": with_ext.image_model_for(&ToolId::Codex) },
        "autoChoice": auto_choice,
    }))
}
