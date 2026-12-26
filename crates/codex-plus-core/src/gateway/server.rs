//! Lite 网关只在 `/gw/codex` 提供模型列表、Responses、压缩和图片请求。
//! 保留 Codex 代理及 ChatGPT 订阅的原生事件，上游协议转换由代理负责。

use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;

use crate::gateway::key_pool::{self, KeySlot};
use crate::gateway::pipeline::{GatewayRequest, GatewayUpstream};
use crate::gateway::route;
use crate::gateway::store::{GatewaySettings, GatewayStore, token_matches};
use crate::launcher::{
    proxy_memory, ProxyOpener, ProxyRequestLog, decode_protocol_proxy_request_body_owned,
    handle_protocol_proxy_connection, header_value_from_headers, log_helper_response,
    write_http_response,
};
use crate::protocol_proxy::{ProxySessionHeaders, UpstreamProxyResponse, UpstreamWireApi};
use crate::settings::SettingsStore;
use crate::tools::ToolId;

const JSON: &str = "application/json; charset=utf-8";
/// 只接收 Codex 的网关路径，去掉可选的 `/v1` 前缀。
pub fn split_gateway_path(path: &str) -> Option<(ToolId, String)> {
    let rest = path.strip_prefix("/gw/")?;
    let (agent, tail) = rest.split_once('/').unwrap_or((rest, ""));
    if agent != ToolId::Codex.as_str() {
        return None;
    }
    let agent = ToolId::Codex;
    let tail = format!("/{tail}");
    // 只去掉完整的 `/v1` 段。
    let tail = match tail.strip_prefix("/v1") {
        Some(rest) if rest.is_empty() || rest.starts_with('/') || rest.starts_with('?') => rest,
        _ => &tail,
    };
    let tail = if tail.is_empty() { "/" } else { tail };
    Some((agent, tail.trim_end_matches('/').to_string()))
}

fn client_token(headers: &str) -> Option<String> {
    if let Some(key) = header_value_from_headers(headers, "x-api-key")
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
    {
        return Some(key);
    }
    header_value_from_headers(headers, "authorization").and_then(|value| {
        let value = value.trim();
        value
            .strip_prefix("Bearer ")
            .or_else(|| value.strip_prefix("bearer "))
            .map(|token| token.trim().to_string())
    })
}

async fn write_error(
    stream: &mut tokio::net::TcpStream,
    status: u16,
    message: &str,
) -> anyhow::Result<()> {
    let body = json!({ "error": { "message": message, "type": "gateway_error", "code": status } });
    write_http_response(
        stream,
        &crate::protocol_proxy::http_status_line(status),
        JSON,
        &serde_json::to_vec(&body)?,
    )
    .await?;
    stream.shutdown().await?;
    Ok(())
}

async fn write_files_response(
    stream: &mut tokio::net::TcpStream,
    result: Result<(u16, Value), (u16, &'static str)>,
) -> anyhow::Result<()> {
    let (status, reply) = match result {
        Ok(reply) => reply,
        Err((status, message)) => return write_error(stream, status, message).await,
    };
    write_http_response(
        stream,
        &crate::protocol_proxy::http_status_line(status),
        JSON,
        &serde_json::to_vec(&reply)?,
    )
    .await?;
    stream.shutdown().await?;
    Ok(())
}

/// `/gw/*` 的总入口，由 helper 连接处理函数调用。
///
/// 正文按值传入：helper 把已经收完的缓冲整份移交进来，解码时直接变成 String，
/// 不再在整个流式响应期间另外保留一份原文（#3362）。
pub(crate) async fn handle(
    stream: &mut tokio::net::TcpStream,
    method: &str,
    path: &str,
    headers: &str,
    body: impl Into<Vec<u8>>,
    read_ahead: Vec<u8>,
    remote_addr_text: Option<String>,
) -> anyhow::Result<()> {
    let body: Vec<u8> = body.into();
    let path = path.split('?').next().unwrap_or(path);
    let Some((agent, tail)) = split_gateway_path(path) else {
        return write_error(stream, 404, "未知的本地服务路径").await;
    };
    if method == "OPTIONS" {
        write_http_response(stream, "204 No Content", JSON, &[]).await?;
        stream.shutdown().await?;
        return Ok(());
    }
    // 路由组按 Agent 各自一份（#2972）：这次请求从头到尾只看这个 Agent 的那份。
    let gateway = GatewayStore::default()
        .load()
        .unwrap_or_default()
        .with_extension_providers()
        .into_agent_scope(&agent);
    let Some(binding) = gateway.active_binding(&agent) else {
        let message = format!(
            "Codex++ 本地服务模式没有为 {} 开启，请在 Codex++ 里打开本地服务模式或切回直连供应商",
            crate::tools::tool_display_name(&agent)
        );
        return write_error(stream, 503, &message).await;
    };
    let provided = client_token(headers).unwrap_or_default();
    if !token_matches(&binding.token, provided.trim()) {
        log_helper_response(
            "gateway.unauthorized",
            method,
            path,
            "401 Unauthorized",
            remote_addr_text,
        );
        return write_error(
            stream,
            401,
            "本地服务 token 无效，请在 Codex++ 里重新应用本地服务模式",
        )
        .await;
    }
    let tail = tail.split('?').next().unwrap_or_default();
    match (method, tail) {
        ("GET", "/models") => handle_models(stream, &gateway, &agent).await,
        ("GET", "/responses") => {
            crate::responses_websocket::handle(
                stream,
                headers,
                read_ahead,
                path,
                ProxyOpener::Gateway(agent),
            )
            .await
        }
        ("POST", "/files") => {
            let result = super::responses_files::upload(&gateway, headers, &body).await;
            write_files_response(stream, result).await
        }
        ("DELETE", file) if file.starts_with("/files/") => {
            let id = &file["/files/".len()..];
            let result = super::responses_files::delete(&gateway, headers, id).await;
            write_files_response(stream, result).await
        }
        ("POST", "/responses" | "/responses/compact") => {
            let request_body = match decode_protocol_proxy_request_body_owned(
                body,
                header_value_from_headers(headers, "content-encoding").as_deref(),
            ) {
                Ok(body) => body,
                Err(error) if error.is::<proxy_memory::MemoryPressure>() => {
                    return proxy_memory::write_pressure_response(stream).await;
                }
                Err(error) => return write_error(stream, 400, &error.to_string()).await,
            };
            let user_agent = header_value_from_headers(headers, "user-agent");
            let session_id = header_value_from_headers(headers, "session-id");
            // Codex 带自己的会话头和实验特性头，照旧传给上游。
            let thread_id = header_value_from_headers(headers, "thread-id");
            let opencode_session = header_value_from_headers(headers, "x-opencode-session")
                .or_else(|| header_value_from_headers(headers, "x-opencode-session-id"));
            let beta_features = header_value_from_headers(headers, "x-codex-beta-features");
            // Codex 的客户端身份头（originator、x-codex-* 等）照原样带给上游（#2783）。
            let client_identity = client_identity_headers(&agent, headers);
            handle_protocol_proxy_connection(
                stream,
                &request_body,
                user_agent.as_deref(),
                beta_features.as_deref(),
                ProxySessionHeaders {
                    session_id: session_id.as_deref(),
                    thread_id: thread_id.as_deref(),
                    opencode_session: opencode_session.as_deref(),
                    client_identity: &client_identity,
                },
                method,
                path,
                remote_addr_text,
                ProxyOpener::Gateway(agent),
            )
            .await
        }
        ("POST", "/images/generations" | "/images/edits") => {
            let content_type =
                header_value_from_headers(headers, "content-type").unwrap_or_default();
            let user_agent = header_value_from_headers(headers, "user-agent");
            handle_images(
                stream,
                &gateway,
                &agent,
                ImageRequest {
                    edits: tail == "/images/edits",
                    body: &body,
                    content_type: &content_type,
                    user_agent: user_agent.as_deref(),
                },
                method,
                path,
                remote_addr_text,
            )
            .await
        }
        _ => write_error(stream, 404, &format!("本地服务不支持 {method} {tail}")).await,
    }
}

/// 只向上游透传 Codex 原生客户端的标识头。
pub fn client_identity_headers(agent: &ToolId, raw_headers: &str) -> Vec<(String, String)> {
    if *agent != ToolId::Codex {
        return Vec::new();
    }
    crate::protocol_proxy::codex_client_identity_headers(raw_headers)
}

/// 一个生图请求：`/images/edits`（multipart）或 `/images/generations`（JSON）。
pub(crate) struct ImageRequest<'a> {
    pub edits: bool,
    pub body: &'a [u8],
    pub content_type: &'a str,
    pub user_agent: Option<&'a str>,
}

/// Codex 以 ChatGPT 官方身份接入网关时，它的生图请求发到本地代理的 `/v1/images/...`
/// （`openai_base_url`），不经过 `/gw/codex/...`。这时 Codex 的供应商是网关托管的那一个，
/// 按直连模式转发会指回本地代理自己；改由网关按 Codex 的生图模型处理。
pub(crate) async fn handle_codex_images_from_helper(
    stream: &mut tokio::net::TcpStream,
    request: ImageRequest<'_>,
    method: &str,
    path: &str,
    remote_addr_text: Option<String>,
) -> anyhow::Result<()> {
    let gateway = GatewayStore::default()
        .load()
        .unwrap_or_default()
        .with_extension_providers()
        .into_agent_scope(&ToolId::Codex);
    handle_images(
        stream,
        &gateway,
        &ToolId::Codex,
        request,
        method,
        path,
        remote_addr_text,
    )
    .await
}

/// 生图：按「生图模型」排出上游依次试，鉴权失败、限流、上游出错时换下一家；最后一家的答复原样返回。
async fn handle_images(
    stream: &mut tokio::net::TcpStream,
    gateway: &GatewaySettings,
    agent: &ToolId,
    request: ImageRequest<'_>,
    method: &str,
    path: &str,
    remote_addr_text: Option<String>,
) -> anyhow::Result<()> {
    let ImageRequest {
        edits,
        body,
        content_type,
        user_agent,
    } = request;
    let requested = crate::gateway::images::requested_model(body, content_type);
    // 每次生图记一条请求日志（用量也从这里汇总）：类型记成 imageGenerations / imageEdits。
    let mut log = ProxyRequestLog::begin(method, path, None, None);
    log.set_agent(agent);
    log.entry.model = requested.clone().unwrap_or_default();
    log.entry.wire_api = if edits {
        "imageEdits"
    } else {
        "imageGenerations"
    }
    .to_string();
    let targets = match crate::gateway::images::targets(gateway, agent, requested.as_deref()) {
        Ok(targets) => targets,
        Err(message) => {
            log.record_error("400", message.clone());
            return write_error(stream, 400, &message).await;
        }
    };
    let count = targets.len();
    let mut last_error = String::new();
    for (index, target) in targets.into_iter().enumerate() {
        let has_more = index + 1 < count;
        let no_credentials = crate::gateway::store::ProviderCredentials::default();
        let keys = crate::gateway::key_pool::order_credentials(
            &target.relay,
            "",
            gateway
                .provider(&target.relay.id)
                .map_or(&no_credentials, |provider| &provider.credentials),
            gateway.key_policy.mode,
            None,
            std::time::Instant::now(),
            true,
        )
        .available;
        // 主动限速：跳过名额满了的 Key（不排队），占到的名额持有到这一家的答复读完。
        let limits = gateway
            .provider(&target.relay.id)
            .map(crate::gateway::store::GatewayProvider::key_limits)
            .unwrap_or_default();
        let Some((key, _slot)) = keys.into_iter().find_map(|key| {
            key_pool::try_acquire(&key.key, limits, std::time::Instant::now())
                .map(|slot| (key, slot))
        }) else {
            last_error = format!(
                "{} 的 Key 都在冷却、熔断中或达到了 Codex++ 本地限速上限",
                target.relay.name
            );
            continue;
        };
        let relay = match crate::gateway::accounts::prepare_relay(&key.relay).await {
            Ok(relay) => relay,
            Err(error) => {
                last_error = format!("{}：{error:#}", target.relay.name);
                continue;
            }
        };
        let request = crate::gateway::images::prepare_request_body_with_config(
            body,
            content_type,
            &relay,
            target.model.as_deref(),
            &gateway.image_config,
        );
        log.entry.attempts += 1;
        log.entry.relay_id = target.relay.id.clone();
        log.entry.relay_name = target.relay.name.clone();
        log.entry.upstream_model = target
            .model
            .clone()
            .or_else(|| requested.clone())
            .unwrap_or_default();
        let mut upstream = match crate::protocol_proxy::open_gateway_image_request(
            &relay,
            edits,
            &request,
            content_type,
            user_agent,
        )
        .await
        {
            Ok(upstream) => upstream,
            Err(error) => {
                last_error = format!("{}：{error:#}", target.relay.name);
                continue;
            }
        };
        if has_more && crate::gateway::images::should_try_next(upstream.status_code) {
            last_error = format!("{} 返回 {}", target.relay.name, upstream.status_code);
            continue;
        }
        let mut status = upstream.status();
        let mut resp_content_type = if upstream.content_type.is_empty() {
            JSON.to_string()
        } else {
            upstream.content_type.clone()
        };
        let mut answer = match upstream.read_body().await {
            Ok(answer) => answer,
            // 读答复时断了：和连不上一样，换下一家。
            Err(error) => {
                last_error = format!("{}：{error:#}", target.relay.name);
                continue;
            }
        };
        // 若上游仍因可选扩展参数 400/422 拒收，剥离非通用字段后对同一上游重试一次（#3503）。
        if !upstream.is_success()
            && crate::gateway::images::looks_like_unsupported_param_error(
                upstream.status_code,
                &answer,
            )
            && let Some(minimal_request) =
                crate::gateway::images::strip_optional_fields_for_target(&request, content_type, Some(&relay))
            && let Ok(mut retry_upstream) = crate::protocol_proxy::open_gateway_image_request(
                &relay,
                edits,
                &minimal_request,
                content_type,
                user_agent,
            )
            .await
        {
            log.entry.auto_retries += 1;
            if let Ok(retry_answer) = retry_upstream.read_body().await {
                upstream = retry_upstream;
                status = upstream.status();
                resp_content_type = if upstream.content_type.is_empty() {
                    JSON.to_string()
                } else {
                    upstream.content_type.clone()
                };
                answer = retry_answer;
            }
        }
        if upstream.is_success() {
            if gateway.inline_image_urls_for(agent)
                && let Ok(client) =
                    crate::gateway::images::image_download_client_for_relay(&relay)
            {
                // 只给了图片链接的，下载下来补成 b64_json（Codex 只认它）；走这家自己的代理且禁用重定向。
                answer = crate::gateway::images::inline_image_urls(answer, &client).await;
            }
            // OpenAI Images 兼容：Grok Imagine 等上游成功 JSON 响应缺少 created 时补齐 Unix 秒整数（#3907）。
            answer = crate::gateway::images::ensure_openai_image_created(answer);
        }
        log.entry.status_code = upstream.status_code;
        log.entry.success = upstream.is_success();
        if upstream.is_success() {
            log.record_usage_json(&answer);
        } else {
            let preview: String = String::from_utf8_lossy(&answer).chars().take(460).collect();
            log.entry.error = Some(format!(
                "上游「{}」返回 HTTP {}：{}",
                target.relay.name, upstream.status_code, preview
            ));
        }
        write_http_response(stream, &status, &resp_content_type, &answer).await?;
        log_helper_response(
            if upstream.is_success() {
                "gateway.image_ok"
            } else {
                "gateway.image_upstream_error"
            },
            method,
            path,
            &status,
            remote_addr_text,
        );
        stream.shutdown().await?;
        return Ok(());
    }
    let message = format!("生图失败：{last_error}");
    log.record_error("502", message.clone());
    write_error(stream, 502, &message).await
}

#[derive(Debug, thiserror::Error)]
#[error("所选本地服务模型 {0} 已不可用，请重新选择模型")]
pub(crate) struct RetiredCodexModel(pub String);

/// 按 Codex 的绑定选择上游，返回值交给 Codex 代理的输出链路。
///
/// 第二项是成功时占着的限速名额：调用方要持有到响应转发完（流式读完、出错或客户端断开）再放掉。
pub(crate) async fn open_responses_for_agent(
    agent: &ToolId,
    request_path: &str,
    request_body: &str,
    user_agent: Option<&str>,
    session_headers: ProxySessionHeaders<'_>,
    live_request_id: Option<&str>,
    client: Option<&tokio::net::TcpStream>,
) -> anyhow::Result<(UpstreamProxyResponse, Option<KeySlot>)> {
    anyhow::ensure!(*agent == ToolId::Codex, "仅支持 Codex 接入本地服务");
    let settings = SettingsStore::default().load().unwrap_or_default();
    let gateway = GatewayStore::default()
        .load()
        .unwrap_or_default()
        .with_extension_providers()
        .into_agent_scope(agent);
    let mut request: Value = serde_json::from_str(request_body)?;
    // 文件在改派、压缩回退、协议转换之前固定到上传账号。失效的本地 id 也不能回落到普通路由。
    if let Some(opened) = super::responses_files::open_if_bound(&gateway, agent, request_path, &mut request).await {
        return Ok(opened);
    }
    // 起名模型：Codex 给会话起名的请求改发到绑定指定的模型，不落到订阅额度上。
    // 记忆托管请求（cpx-memory/extract / cpx-memory/consolidation，#3718）由路由层按阶段严格解析，
    // 不参与起名改写、子代理继承或已退役模型拦截。
    // 非 ASCII 供应商/模型组在 Codex 传输层使用纯 ASCII 路由别名（#3830），入站先还原为逻辑模型名，
    // 使子代理继承、停用/退役拦截、动态路由、普通/预热/压缩转发与请求日志都看到一致的逻辑身份。
    if *agent == ToolId::Codex
        && let Some(binding) = gateway.active_binding(agent)
        && let Some(raw_model) = request.get("model").and_then(Value::as_str)
        && let Some(logical) = route::codex_alias_target(&gateway, binding, raw_model)
    {
        request["model"] = Value::String(logical);
    }
    let requested_model = request.get("model").and_then(Value::as_str).unwrap_or("");
    let is_memory_request = crate::aggregate_catalog::is_aggregate_memory_model(requested_model);
    let title_model = if is_memory_request {
        None
    } else {
        route::title_model_override(&gateway, agent, &request)
    };
    let conversation_request = title_model.is_none()
        && !route::is_codex_title_request(&request)
        && requested_model != crate::aggregate_catalog::CODEX_AUTO_REVIEW_MODEL
        && !is_memory_request;
    if conversation_request {
        super::subagent_models::prepare(&gateway, agent, &mut request, session_headers).await?;
    }
    let model = title_model
        .as_deref()
        .unwrap_or_else(|| request.get("model").and_then(Value::as_str).unwrap_or(""));
    if super::capture::is_enabled()
        && let Some(id) = live_request_id
    {
        let mut capture_headers = Vec::new();
        if let Some(ua) = user_agent {
            capture_headers.push(("user-agent".to_string(), ua.to_string()));
        }
        let is_stream = request
            .get("stream")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        super::capture::begin_capture(
            id,
            agent.as_str(),
            "POST",
            request_path,
            model,
            is_stream,
            &capture_headers,
            request_body.as_bytes(),
        );
    }
    if *agent == ToolId::Codex && conversation_request
        && let Some(binding) = gateway.active_binding(agent)
    {
        let (slug, _) = crate::model_suffix::parse_model_suffix(model.trim());
        if route::retired_codex_model(&gateway, binding, &slug) || route::is_disabled_group_model(&gateway, &slug) {
            if let Some(id) = live_request_id {
                crate::request_log::mark_local_rejection(id);
            }
            return Err(RetiredCodexModel(slug).into());
        }
    }
    let conversation = session_headers.session_id.map(str::to_string).or_else(|| {
        request
            .get("prompt_cache_key")
            .and_then(Value::as_str)
            .map(str::to_string)
    });
    let mut dynamic_notes = Vec::new();
    let mut effective_target_model: Option<String> = None;
    if gateway.dynamic_routing.enabled
        && conversation_request
        && !super::subagent_models::pinned_child(&gateway, agent, session_headers, model)
        && !super::dynamic_route::is_websocket_continuation(&request)
    {
        let signals = super::dynamic_route::RequestSignals::extract(&request, request_path, model);
        let matched = match super::dynamic_route::evaluate_rules(
            &gateway.dynamic_routing,
            agent.as_str(),
            model,
            &signals,
        ) {
            Some(found) => Some(found),
            None if gateway.dynamic_routing.intent.enabled => {
                super::dynamic_route::classify_intent(
                    &settings,
                    &gateway,
                    &gateway.dynamic_routing,
                    agent.as_str(),
                    model,
                    &signals,
                )
                .await
            }
            None => None,
        };
        if let Some(m) = matched {
            if route::preview_plan_for_request(
                &gateway,
                agent,
                &m.target_model,
                conversation.as_deref(),
                &request,
            )
            .is_ok()
            {
                dynamic_notes.push(m.reason);
                effective_target_model = Some(m.target_model);
            }
        }
    }
    let mut plan = route::resolve_plan_for_request(
        &gateway,
        agent,
        effective_target_model.as_deref().unwrap_or(model),
        conversation.as_deref(),
        &request,
    ).inspect_err(|_| {
        // 托管记忆请求不走意图分类，此处失败时还没有向上游发过请求。
        if is_memory_request && let Some(id) = live_request_id {
            crate::request_log::mark_local_rejection(id);
        }
    })?;
    if effective_target_model.is_some() {
        // 动态规则改派时不覆盖原模型组的会话粘滞记录。
        plan.sticky_ttl = None;
    }
    // 工具输出省 Token 压缩（默认关闭，保守白名单仅压缩 CLI 工具输出）。
    if gateway.tool_output_compression.enabled {
        let stats = super::tool_compress::compress_request_json(
            &mut request,
            &gateway.tool_output_compression,
        );
        if let Some(note) = stats.note() {
            dynamic_notes.push(note);
        }
    }
    crate::responses_websocket::restrict_plan(&mut plan)?;
    // 压缩模型（#3142）：压缩请求先改发到绑定里的压缩模型，失败回退原模型；没配置时照原样走。
    let (outcome, compaction_notes) = Box::pin(super::compaction_model::open(
        &settings,
        &gateway,
        agent,
        &plan,
        GatewayRequest {
            responses_body: request,
            anthropic: None,
            user_agent,
            session_headers,
            live_request_id,
            auto_retry: true,
            is_stream: false,
            upstream_path: if request_path.ends_with("/responses/compact") {
                "/responses/compact"
            } else {
                "/responses"
            },
            client,
            queue_timeout: key_pool::LIMIT_QUEUE_TIMEOUT,
        },
        conversation.as_deref(),
    ))
    .await?;
    let trace = outcome.trace;
    let slot = outcome.slot;
    match outcome.upstream {
        GatewayUpstream::Pipeline(mut response) => {
            let mut merged = response.request_trace.take().unwrap_or_default();
            merged.model = trace.model;
            merged.attempts = trace.attempts.max(merged.attempts);
            // 上游真正发出的时刻在网关这层记的，内层协议代理的痕迹里没有时，带过去：
            // 否则 Codex（Responses）请求的日志详情里没有「转发前耗时」（#3318）。
            if merged.attempt_started_at_ms.is_none() {
                merged.attempt_started_at_ms = trace.attempt_started_at_ms;
            }
            if merged.relay_id.is_empty() {
                merged.relay_id = trace.relay_id;
                merged.relay_name = trace.relay_name;
                merged.upstream_model = trace.upstream_model;
            }
            // 请求日志标出这次压缩或动态路由用了哪个模型、有没有回退（只是说明，不算重试）。
            merged.retry_reasons.extend(dynamic_notes);
            merged.retry_reasons.extend(compaction_notes);
            response.request_trace = Some(merged);
            Ok((response, slot))
        }
        GatewayUpstream::Cooling(wait) => {
            if crate::responses_websocket::active()
                && crate::responses_websocket::pinned_key().is_some()
            {
                return Err(crate::responses_websocket::ContinuationLost(
                    "WS 续接的原供应商或 Key 正在冷却（额度耗尽或限流）；请使用完整上下文开始新响应",
                )
                .into());
            }
            Ok((cooling_response(wait, trace), None))
        }
        GatewayUpstream::Native(_) => anyhow::bail!("Responses 客户端不会走 Anthropic 原样转发"),
    }
}

fn cooling_message(wait: std::time::Duration, trace: &crate::request_log::RequestTrace) -> String {
    let target = if super::route::is_codex_review(&trace.model) {
        "自动审批通道"
    } else {
        "当前模型"
    };
    // 只返回目标模型，不暴露账号名、凭据、供应商内网地址。
    let model: String = trace.upstream_model.chars().filter(|c| !c.is_control()).take(96).collect();
    let label = if model.is_empty() { String::new() } else { format!("「{model}」") };
    format!("{target}{label}的可用凭据正在冷却，约 {} 秒后恢复", wait.as_secs().max(1))
}

/// 本地回的 429：带上候选循环的 trace，请求日志才看得出本来要发给哪家、哪个模型（#3229）。
fn cooling_response(
    wait: std::time::Duration,
    trace: crate::request_log::RequestTrace,
) -> UpstreamProxyResponse {
    UpstreamProxyResponse {
        web_search_context: None,
        status_code: 429,
        content_type: JSON.to_string(),
        is_stream: false,
        wire_api: UpstreamWireApi::Responses,
        compaction: false,
        native_compaction_passthrough: false,
        upstream_reasoning_included: false,
        buffered_body: Some(
            serde_json::to_vec(&json!({
                "error": { "type": "rate_limit_error", "code": "gateway_keys_cooling", "message": cooling_message(wait, &trace) }
            }))
            .unwrap_or_default(),
        ),
        stream_prefix: Vec::new(),
        request_trace: Some(trace),
        exec_adapted: false,
        exec_outcome: None,
        websocket: None,
        response: None,
    }
}

async fn handle_models(
    stream: &mut tokio::net::TcpStream,
    gateway: &GatewaySettings,
    agent: &ToolId,
) -> anyhow::Result<()> {
    let models = exposed_models(gateway, agent);
    let body = json!({
        "object": "list",
        "data": models.iter().map(|model| json!({
            "id": route::codex_transport_model(model),
            "object": "model",
            "created": 0,
            "owned_by": "codex-plus"
        })).collect::<Vec<_>>()
    });
    write_http_response(stream, "200 OK", JSON, &serde_json::to_vec(&body)?).await?;
    stream.shutdown().await?;
    Ok(())
}

pub fn exposed_models(gateway: &GatewaySettings, agent: &ToolId) -> Vec<String> {
    if *agent != ToolId::Codex {
        return Vec::new();
    }
    let gateway = gateway.for_agent(agent);
    gateway
        .binding(agent)
        .map(|binding| route::codex_binding_models(&gateway, binding))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gateway_paths_only_admit_codex() {
        for (path, tail) in [
            ("/gw/codex/v1/responses", "/responses"),
            ("/gw/codex/responses/compact", "/responses/compact"),
            ("/gw/codex/v1/models/", "/models"),
        ] {
            assert_eq!(split_gateway_path(path), Some((ToolId::Codex, tail.into())));
        }
        for path in [
            "/v1/messages",
            "/gw/claude/v1/messages",
            "/gw/grok/v1/responses",
            "/gw/claude-desktop/v1/models",
            "/gw/claude-desktop-local/v1/models",
            "/gw/opencode/v1/chat/completions",
            "/gw/other/x",
            "/gw/ codex /v1/models",
        ] {
            assert_eq!(split_gateway_path(path), None, "{path}");
        }
    }

    #[test]
    fn client_token_reads_api_key_or_bearer() {
        let headers = "POST /gw/codex/v1/responses HTTP/1.1\r\nx-api-key: cpx-gw-codex-1\r\n";
        assert_eq!(client_token(headers).as_deref(), Some("cpx-gw-codex-1"));
        let headers = "POST / HTTP/1.1\r\nAuthorization: Bearer cpx-gw-codex-2\r\n";
        assert_eq!(client_token(headers).as_deref(), Some("cpx-gw-codex-2"));
        assert_eq!(client_token("POST / HTTP/1.1\r\n"), None);
    }
}
