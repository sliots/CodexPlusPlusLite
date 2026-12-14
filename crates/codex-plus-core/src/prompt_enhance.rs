//! 提示词增强只使用 Codex 供应商，不读取旧建议服务的模型和凭据。

use std::time::Duration;

use anyhow::Context;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue};
use serde_json::{Value, json};

use crate::settings::BackendSettings;

fn redact_secret(value: &str, secret: &str) -> String {
    let secret = secret.trim();
    let value = if secret.is_empty() {
        value.to_string()
    } else {
        value.replace(secret, "[redacted]")
    };
    value.chars().take(240).collect()
}

/// 提示词增强（#3381）：把口语化、简略的需求改写成结构清晰、严谨可执行的工程提示词。
/// 仅使用当前直连供应商或共享供应商池中可用的模型。
pub(crate) async fn enhance_prompt(
    prompt: &str,
    locale: &str,
    settings: &BackendSettings,
) -> anyhow::Result<Value> {
    let raw = prompt.trim();
    if raw.is_empty() {
        return Ok(json!({
            "status": "failed",
            "message": "提示词为空，请先输入内容"
        }));
    }

    let (base_url, api_key, model, use_responses) = resolve_prompt_enhance_target(settings)?;
    let system_prompt = if locale.to_ascii_lowercase().starts_with("en") {
        "You are a senior software engineering prompt editor. Rewrite the user's rough request into a clear, concise, rigorous, and actionable engineering prompt. Keep the same language, preserve all concrete details (files, commands, names, constraints), structure it cleanly (Goal, Constraints, Expected Output when helpful), and do NOT invent requirements or answer the request. Output ONLY the rewritten prompt text."
    } else {
        "你是一位资深软件工程提示词优化专家。请将用户的口语化/简略需求改写为结构清晰、表述严谨、可直接执行的工程提示词。保持与用户输入相同的语言，完整保留所有具体细节（文件路径、命令、术语、限制条件），按需清晰列出目标、约束与验收标准，不要杜撰未提及的需求，也不要直接回答问题。只输出优化后的提示词正文，不要加前后说明或代码块包裹。"
    };

    let client = crate::http_client::proxied_client("")?;
    let timeout = Duration::from_secs(8);
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    if !api_key.is_empty() {
        headers.insert(
            AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {api_key}"))?,
        );
    }

    let (endpoint, body) = if use_responses {
        (
            format!("{}/responses", base_url.trim_end_matches('/')),
            json!({
                "model": model,
                "instructions": system_prompt,
                "input": raw,
                "stream": false,
            }),
        )
    } else {
        (
            format!("{}/chat/completions", base_url.trim_end_matches('/')),
            json!({
                "model": model,
                "messages": [
                    { "role": "system", "content": system_prompt },
                    { "role": "user", "content": raw }
                ],
                "temperature": 0.3,
                "stream": false,
            }),
        )
    };

    let response = client
        .post(&endpoint)
        .headers(headers)
        .timeout(timeout)
        .json(&body)
        .send()
        .await
        .with_context(|| "请求提示词增强接口失败")?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Ok(json!({
            "status": "failed",
            "message": format!("上游返回 {}：{}", status.as_u16(), redact_secret(&text, &api_key))
        }));
    }
    let data: Value = serde_json::from_str(&text).with_context(|| "解析提示词增强响应失败")?;
    let enhanced = extract_enhanced_prompt_text(&data)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow::anyhow!("上游未返回有效的增强提示词文本"))?;
    Ok(json!({
        "status": "ok",
        "enhanced": enhanced,
        "model": model
    }))
}

fn resolve_prompt_enhance_target(
    settings: &BackendSettings,
) -> anyhow::Result<(String, String, String, bool)> {
    let active_key = |relay: &crate::settings::RelayProfile| -> String {
        if !relay.active_api_key_id.trim().is_empty()
            && let Some(found) = relay
                .api_keys
                .iter()
                .find(|k| k.id == relay.active_api_key_id && !k.api_key.trim().is_empty())
        {
            return found.api_key.trim().to_string();
        }
        if !relay.api_key.trim().is_empty() {
            return relay.api_key.trim().to_string();
        }
        relay
            .api_keys
            .iter()
            .find(|k| !k.api_key.trim().is_empty())
            .map(|k| k.api_key.trim().to_string())
            .unwrap_or_default()
    };

    if let Some(active) = settings
        .relay_profiles
        .iter()
        .find(|p| p.id == settings.active_relay_id)
        .filter(|p| !p.base_url.trim().is_empty() && !p.base_url.contains("/gw/"))
    {
        let key = active_key(active);
        let model = crate::relay_config::relay_profile_model(active);
        if !model.trim().is_empty() && (!key.trim().is_empty() || active.uses_no_auth()) {
            let is_resp = active.protocol_for_model(&model) == crate::settings::RelayProtocol::Responses;
            return Ok((active.base_url.trim().to_string(), key, model, is_resp));
        }
    }

    if let Ok(gateway) = crate::gateway::store::GatewayStore::default().load() {
        for provider in &gateway.providers {
            if !provider.enabled {
                continue;
            }
            if crate::gateway::accounts::relay_account_kind(&provider.relay).is_some() {
                continue;
            }
            let base_url = provider.relay.base_url.trim();
            let key = active_key(&provider.relay);
            let model = crate::relay_config::relay_profile_model(&provider.relay);
            if !base_url.is_empty()
                && !model.trim().is_empty()
                && (!key.trim().is_empty() || provider.relay.uses_no_auth())
            {
                let proto = provider.relay.protocol_for_model(&model);
                if matches!(
                    proto,
                    crate::settings::RelayProtocol::ChatCompletions
                        | crate::settings::RelayProtocol::Responses
                ) {
                    return Ok((
                        base_url.to_string(),
                        key,
                        model,
                        proto == crate::settings::RelayProtocol::Responses,
                    ));
                }
            }
        }
    }

    anyhow::bail!("尚未配置可用的提示词增强模型，请先配置供应商")
}

fn extract_enhanced_prompt_text(data: &Value) -> Option<String> {
    if let Some(text) = data
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
    {
        return Some(text.to_string());
    }
    if let Some(text) = data.get("output_text").and_then(Value::as_str) {
        return Some(text.to_string());
    }
    if let Some(outputs) = data.get("output").and_then(Value::as_array) {
        let mut parts = Vec::new();
        for item in outputs {
            if let Some(content) = item.get("content").and_then(Value::as_array) {
                for block in content {
                    if let Some(text) = block.get("text").and_then(Value::as_str) {
                        parts.push(text);
                    }
                }
            }
        }
        if !parts.is_empty() {
            return Some(parts.join("\n"));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{RelayProfile, RelayProtocol};

    #[test]
    fn active_provider_wins_even_when_old_suggestion_settings_are_present() {
        let mut settings: BackendSettings = serde_json::from_value(json!({
            "codexAppStepwiseBaseUrl": "https://legacy.invalid",
            "codexAppStepwiseApiKey": "legacy",
            "codexAppStepwiseModel": "retired"
        })).unwrap();
        settings.active_relay_id = "local".into();
        settings.relay_profiles = vec![RelayProfile {
            id: "local".into(),
            base_url: "https://provider.invalid/v1".into(),
            api_key: "fixture".into(),
            model: "test-model".into(),
            protocol: RelayProtocol::Responses,
            ..Default::default()
        }];
        let (url, key, model, responses) = resolve_prompt_enhance_target(&settings).unwrap();
        assert_eq!(url, "https://provider.invalid/v1");
        assert_eq!(key, "fixture");
        assert_eq!(model, "test-model");
        assert!(responses);
    }

    #[test]
    fn reads_chat_completions_and_responses_without_suggestion_fields() {
        for response in [
            json!({"choices": [{"message": {"content": "one\ntwo"}}]}),
            json!({"output_text": "one\ntwo"}),
            json!({"output": [{"content": [{"text": "one"}, {"text": "two"}]}]}),
        ] {
            assert_eq!(extract_enhanced_prompt_text(&response).as_deref(), Some("one\ntwo"));
        }
        assert_eq!(extract_enhanced_prompt_text(&json!({"items": []})), None);
    }
}
