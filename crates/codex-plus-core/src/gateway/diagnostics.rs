//! Codex 接入的只读诊断：配置、helper 状态与网关看到的流量。
//!
//! 没有流量只表示尚未验证。配置值只输出脱敏后的地址，凭据只比较是否匹配。

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::gateway::activity::{ActivitySnapshot, RouteRecord};
use crate::gateway::apply::{ApplyContext, CODEX_GATEWAY_RELAY_ID, gateway_base_url};
use crate::gateway::restore;
use crate::gateway::store::{AgentBinding, GatewaySettings};
use crate::settings::BackendSettings;
use crate::tools::ToolId;

const RECENT_TRAFFIC_MS: u64 = 5 * 60 * 1000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CodexWebsocketStatus {
    pub gateway_enabled: bool,
    pub codex_connected: bool,
    pub active_provider: String,
    pub custom_provider_supports_websockets: Option<bool>,
    pub custom_points_to_gateway: bool,
    pub block_reason: Option<String>,
    pub effective_state: String,
    pub can_sync_config: bool,
}

/// 只读检查 Codex 的 WebSocket 实际生效状态（结合网关总开关、协议池兼容性、
/// 临时 HTTP 回退窗口与 `codex_home/config.toml` 中 `[model_providers.custom].supports_websockets`）。
pub fn codex_websocket_status(
    codex_home: &Path,
    settings: &BackendSettings,
    gateway: &GatewaySettings,
    codex_connected: bool,
) -> CodexWebsocketStatus {
    let gateway_enabled = gateway.responses_websocket;
    let block_reason =
        crate::protocol_proxy::websocket_upgrade_block_reason_for(settings, gateway)
            .map(str::to_string);

    let config_path = codex_home.join("config.toml");
    let parsed = std::fs::read_to_string(&config_path)
        .ok()
        .and_then(|text| restore::toml_value(Some(&text)).ok());

    let (
        config_unreadable,
        active_provider,
        custom_provider_supports_websockets,
        custom_points_to_gateway,
    ) = match parsed {
        Some(value) => {
            let active_provider = value
                .get("model_provider")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .unwrap_or("openai")
                .to_string();
            let custom = value
                .get("model_providers")
                .and_then(|providers| providers.get("custom"));
            let supports = custom
                .and_then(|table| table.get("supports_websockets"))
                .and_then(Value::as_bool);
            let points_to_gateway = custom
                .and_then(|table| table.get("base_url"))
                .and_then(Value::as_str)
                .is_some_and(crate::relay_config::is_local_codex_gateway_or_proxy_url);
            (false, active_provider, supports, points_to_gateway)
        }
        None => (true, String::new(), None, false),
    };

    let (effective_state, can_sync_config) = if !gateway_enabled {
        ("off", false)
    } else if !codex_connected {
        ("notConnected", false)
    } else if config_unreadable {
        ("unreadableConfig", false)
    } else if block_reason.as_deref() == Some("mixed_protocol_relays") {
        ("blockedMixedProtocol", false)
    } else if custom_points_to_gateway && custom_provider_supports_websockets == Some(false) {
        ("explicitlyDisabled", true)
    } else if custom_points_to_gateway && custom_provider_supports_websockets.is_none() {
        ("missingConfig", true)
    } else if !custom_points_to_gateway {
        ("missingConfig", false)
    } else if block_reason.as_deref() == Some("upstream_requires_http") {
        ("upstreamHttpFallback", false)
    } else {
        ("ready", false)
    };

    CodexWebsocketStatus {
        gateway_enabled,
        codex_connected,
        active_provider,
        custom_provider_supports_websockets,
        custom_points_to_gateway,
        block_reason,
        effective_state: effective_state.to_string(),
        can_sync_config,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigEvidence {
    pub path: String,
    pub field: String,
    pub code: String,
    pub endpoint: Option<String>,
    pub expected_endpoint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentError {
    pub kind: String,
    pub status: Option<u16>,
    pub at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentDiagnostics {
    /// disabled / configMissing / configUnreadable / configUnverified / configChanged /
    /// gatewayStopped / awaitingTraffic / active / upstreamError。
    pub state: String,
    pub endpoint: Option<String>,
    pub expected_endpoint: String,
    pub config_evidence: Vec<ConfigEvidence>,
    pub requests: u64,
    pub errors: u64,
    pub in_flight: u64,
    pub last_seen_ms: Option<u64>,
    pub recent_error: Option<RecentError>,
}

struct Inspection<'a> {
    ctx: &'a ApplyContext,
    valid: bool,
    endpoint: Option<String>,
    expected_endpoint: String,
    evidence: Vec<ConfigEvidence>,
    modified_at_ms: u64,
}

impl<'a> Inspection<'a> {
    fn new(ctx: &'a ApplyContext, agent: &ToolId) -> Self {
        Self {
            ctx,
            valid: true,
            endpoint: None,
            expected_endpoint: gateway_base_url(ctx.port, agent),
            evidence: Vec::new(),
            modified_at_ms: 0,
        }
    }

    fn watch(&mut self, path: &Path) {
        if let Some(time) = std::fs::metadata(path)
            .ok()
            .and_then(|metadata| metadata.modified().ok())
            .and_then(unix_ms)
        {
            self.modified_at_ms = self.modified_at_ms.max(time);
        }
    }

    fn add(
        &mut self,
        path: &Path,
        field: &str,
        code: &str,
        endpoint: Option<String>,
        expected_endpoint: Option<String>,
    ) {
        self.watch(path);
        if self.endpoint.is_none() && endpoint.is_some() {
            self.endpoint = endpoint.clone();
        }
        if !matches!(
            code,
            "endpoint_match" | "credential_match" | "selection_match"
        ) {
            self.valid = false;
        }
        self.evidence.push(ConfigEvidence {
            path: crate::user_dirs::BaseDirs::new()
                .and_then(|dirs| path.strip_prefix(dirs.home_dir()).ok())
                .map(|rest| format!("~/{}", rest.to_string_lossy().replace('\\', "/")))
                .unwrap_or_else(|| path.to_string_lossy().into_owned()),
            field: safe_field(field),
            code: code.to_string(),
            endpoint,
            expected_endpoint,
        });
    }

    fn endpoint(&mut self, path: &Path, field: &str, actual: Option<&str>, expected: &str) {
        let code = endpoint_code(actual, expected);
        self.add(
            path,
            field,
            code,
            actual.and_then(safe_endpoint),
            safe_endpoint(expected),
        );
    }

    fn credential(&mut self, path: &Path, field: &str, matches: bool) {
        self.add(
            path,
            field,
            if matches {
                "credential_match"
            } else {
                "credential_changed"
            },
            None,
            None,
        );
    }

    fn read(&mut self, path: &Path) -> Option<String> {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                self.watch(path);
                Some(text)
            }
            Err(error) => {
                self.add(
                    path,
                    "",
                    if error.kind() == std::io::ErrorKind::NotFound {
                        "config_missing"
                    } else {
                        "config_unreadable"
                    },
                    None,
                    None,
                );
                None
            }
        }
    }
}

fn unix_ms(time: SystemTime) -> Option<u64> {
    time.duration_since(UNIX_EPOCH)
        .ok()
        .map(|duration| duration.as_millis().min(u64::MAX as u128) as u64)
}

/// 不写配置、不触发模型探测。`helper_running` 必须来自常驻 helper 的实际状态。
pub fn inspect(
    ctx: &ApplyContext,
    agent: &ToolId,
    gateway: &GatewaySettings,
    helper_running: bool,
    activity: &ActivitySnapshot,
) -> AgentDiagnostics {
    let now = unix_ms(SystemTime::now()).unwrap_or_default();
    let current = activity
        .agents
        .iter()
        .find(|current| current.agent == agent.as_str());
    let last = current.and_then(|current| current.last.as_ref());
    let in_flight = current.map_or(0, |current| current.in_flight.len() as u64);
    let binding = gateway.binding(agent);
    let enabled = binding.is_some_and(|binding| binding.enabled);
    let mut config = Inspection::new(ctx, agent);
    if let Some(binding) = binding.filter(|_| enabled) {
        match agent {
            ToolId::Codex => codex(&mut config, binding),
            _ => config.add(Path::new(""), "", "unsupported_agent", None, None),
        }
    }

    let recent = last.filter(|last| {
        last.finished_at_ms >= config.modified_at_ms
            && last.finished_at_ms <= now.saturating_add(5_000)
            && now.saturating_sub(last.finished_at_ms) <= RECENT_TRAFFIC_MS
    });
    let state = if !enabled {
        "disabled"
    } else if config
        .evidence
        .iter()
        .any(|item| item.code == "config_missing")
    {
        "configMissing"
    } else if config
        .evidence
        .iter()
        .any(|item| matches!(item.code.as_str(), "config_unreadable" | "config_invalid"))
    {
        "configUnreadable"
    } else if config.evidence.iter().any(|item| {
        matches!(
            item.code.as_str(),
            "config_unverified" | "unsupported_agent"
        )
    }) {
        "configUnverified"
    } else if !config.valid {
        "configChanged"
    } else if !helper_running {
        "gatewayStopped"
    } else if in_flight > 0 {
        "active"
    } else if recent.is_some_and(|last| last.result != "answered") {
        "upstreamError"
    } else if recent.is_some() {
        "active"
    } else {
        "awaitingTraffic"
    };
    AgentDiagnostics {
        state: state.to_string(),
        endpoint: config.endpoint,
        expected_endpoint: config.expected_endpoint,
        config_evidence: config.evidence,
        requests: current.map_or(0, |current| current.requests),
        errors: current.map_or(0, |current| current.errors),
        in_flight,
        last_seen_ms: last.map(|last| last.finished_at_ms),
        recent_error: recent
            .filter(|last| last.result != "answered")
            .map(recent_error),
    }
}

fn codex(inspection: &mut Inspection<'_>, binding: &AgentBinding) {
    let path = inspection.ctx.codex_home.join("config.toml");
    let Some(text) = inspection.read(&path) else {
        return;
    };
    let Ok(value) = restore::toml_value(Some(&text)) else {
        inspection.add(&path, "", "config_invalid", None, None);
        return;
    };
    let provider = value
        .get("model_provider")
        .and_then(Value::as_str)
        .unwrap_or("openai");
    if provider == "openai" {
        let expected = crate::protocol_proxy::local_responses_proxy_base_url(inspection.ctx.port);
        inspection.expected_endpoint = expected.clone();
        inspection.endpoint(
            &path,
            "openai_base_url",
            value.get("openai_base_url").and_then(Value::as_str),
            &expected,
        );
        // /v1 本身不能证明经网关：协议代理按当前供应商决定下一跳。
        let selected = match inspection.ctx.settings.load() {
            Ok(settings) => Some(settings).filter(|settings| {
                settings.relay_profiles_enabled
                    && settings.active_relay_id == CODEX_GATEWAY_RELAY_ID
            }),
            Err(_) => {
                inspection.add(&path, "gateway.upstream", "config_unverified", None, None);
                return;
            }
        };
        inspection.add(
            &path,
            "model_provider",
            if selected.is_some() {
                "selection_match"
            } else {
                "selection_changed"
            },
            None,
            None,
        );
        if let Some(settings) = selected {
            let profile = settings.active_relay_profile();
            let expected = format!("{}/v1", codex_expected_root(inspection.ctx, &text));
            let upstream = crate::relay_config::relay_profile_base_url(&profile);
            inspection.endpoint(&path, "gateway.upstream", Some(&upstream), &expected);
        }
    } else {
        let table = value
            .get("model_providers")
            .and_then(|providers| providers.get(provider));
        let base = codex_expected_root(inspection.ctx, &text);
        let expected = format!("{base}/v1");
        inspection.expected_endpoint = expected.clone();
        inspection.endpoint(
            &path,
            "model_providers.<selected>.base_url",
            table
                .and_then(|table| table.get("base_url"))
                .and_then(Value::as_str),
            &expected,
        );
        inspection.credential(
            &path,
            "model_providers.<selected>.experimental_bearer_token",
            table
                .and_then(|table| table.get("experimental_bearer_token"))
                .and_then(Value::as_str)
                == Some(binding.token.as_str()),
        );
    }
}

fn codex_expected_root(ctx: &ApplyContext, config: &str) -> String {
    let host = crate::wsl_network::codex_runs_in_wsl_config(config)
        .then(crate::wsl_network::wsl_listener_address)
        .flatten()
        .filter(|(_, port)| *port == ctx.port)
        .map(|(address, _)| address.to_string())
        .unwrap_or_else(|| crate::wsl_network::LOOPBACK_HOST.to_string());
    crate::gateway::apply::gateway_base_url_on(&host, ctx.port, &ToolId::Codex)
}

/// 字段来自固定的 Codex 诊断项，选中供应商的实际名称不进入回执。
fn safe_field(field: &str) -> String {
    match field {
        "" | "openai_base_url" | "model_provider" | "gateway.upstream" => field.to_string(),
        "model_providers.<selected>.base_url" => "model_providers.*.base_url".into(),
        "model_providers.<selected>.experimental_bearer_token" => {
            "model_providers.*.experimental_bearer_token".into()
        }
        _ => "*".into(),
    }
}

fn endpoint_code(actual: Option<&str>, expected: &str) -> &'static str {
    let Some(actual) = actual.filter(|actual| !actual.trim().is_empty()) else {
        return "endpoint_missing";
    };
    let Ok(actual) = Url::parse(actual.trim()) else {
        return "endpoint_invalid";
    };
    let Ok(expected) = Url::parse(expected) else {
        return "endpoint_invalid";
    };
    if !actual.username().is_empty()
        || actual.password().is_some()
        || actual.query().is_some()
        || actual.fragment().is_some()
    {
        return "endpoint_changed";
    }
    if actual.scheme() != expected.scheme() || actual.host() != expected.host() {
        return "endpoint_host_mismatch";
    }
    if actual.port_or_known_default() != expected.port_or_known_default() {
        return "endpoint_port_mismatch";
    }
    if actual.path().trim_end_matches('/') != expected.path().trim_end_matches('/') {
        return "endpoint_path_mismatch";
    }
    "endpoint_match"
}

/// 仅供界面展示的地址：去除用户身份、密码、查询参数和片段，非标准路径段替换为占位符。
///
/// 无法解析或不是 HTTP(S) 时返回 None，调用方不能回退为原始字符串（其中可能有凭据）。
pub fn safe_endpoint(value: &str) -> Option<String> {
    let mut url = Url::parse(value.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return None;
    }
    let _ = url.set_username("");
    let _ = url.set_password(None);
    url.set_query(None);
    url.set_fragment(None);
    let mut gateway_id = false;
    let path = url
        .path_segments()?
        .map(|segment| {
            let allowed = matches!(
                segment,
                "" | "api"
                    | "v1"
                    | "v1beta"
                    | "openai"
                    | "anthropic"
                    | "responses"
                    | "messages"
                    | "chat"
                    | "completions"
                    | "models"
                    | "gw"
            ) || gateway_id && segment == "codex";
            gateway_id = segment == "gw";
            if allowed { segment } else { "[redacted]" }
        })
        .collect::<Vec<_>>()
        .join("/");
    url.set_path(&path);
    Some(url.to_string().trim_end_matches('/').to_string())
}

fn recent_error(record: &RouteRecord) -> RecentError {
    let step = record
        .steps
        .iter()
        .rev()
        .find(|step| step.outcome != "answered");
    let status = step.and_then(|step| step.status);
    let kind = match step.and_then(|step| step.failure.as_deref()) {
        Some("auth_invalid") => "auth_invalid",
        Some("rate_limited") => "rate_limited",
        Some("quota_exhausted") => "quota_exhausted",
        Some("server_error") => "server_error",
        Some("client_error") => "client_error",
        _ if record.result == "cooling" => "cooling",
        _ if step.is_some_and(|step| step.outcome == "transport") => "transport",
        _ if matches!(status, Some(401 | 403)) => "auth_invalid",
        _ if status == Some(429) => "rate_limited",
        _ if status.is_some_and(|status| status >= 500) => "server_error",
        _ => "upstream_error",
    };
    RecentError {
        kind: kind.to_string(),
        status,
        at_ms: record.finished_at_ms,
    }
}
