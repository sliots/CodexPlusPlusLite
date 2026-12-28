//! Lite 网关只在 `/gw/codex` 提供模型列表、Responses、压缩和图片请求。
//! 保留 Codex 代理及 ChatGPT 订阅的原生事件，上游协议转换由代理负责。

use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;

use crate::gateway::key_pool::{self, KeySlot};
use crate::gateway::pipeline::{self, GatewayRequest, GatewayUpstream};
use crate::gateway::route;
use crate::gateway::store::{GatewaySettings, GatewayStore, token_matches};
use crate::launcher::{
    current_time_ms, proxy_memory, ProxyOpener, ProxyRequestLog, decode_protocol_proxy_request_body_owned,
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
            // 将带兼容重发和取消监听的生图 future 隔离，避免撑大其余所有入口的调试栈。
            Box::pin(handle_images(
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
            ))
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

/// 一个生图请求：`/images/edits`（multipart 或 JSON）或 `/images/generations`（JSON）。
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
    Box::pin(handle_images(
        stream,
        &gateway,
        &ToolId::Codex,
        request,
        method,
        path,
        remote_addr_text,
    ))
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
    let mut dispatch_gate = super::quota::DispatchGate::default();
    let policy = key_pool::DispatchPolicy {
        use_registered_limits: true,
        ..Default::default()
    };
    let mut last_status = 502;
    let mut last_error = String::new();
    for (index, target) in targets.iter().enumerate() {
        // API 可能改写模型名，官方账号保留来路模型；未指定时用该账号在生图列表中的默认模型。
        let model = target.model.as_deref().or(requested.as_deref())
            .unwrap_or(super::images::CHATGPT_IMAGE_LABEL).trim();
        if model.is_empty() {
            last_status = 400;
            last_error = "生图模型不能为空".into();
            continue;
        }
        let mut keys = match dispatch_gate.check_member_for(
            gateway, &target.relay, model, Default::default(), std::time::Instant::now(),
        ) {
            Ok(keys) if !keys.is_empty() => keys,
            Ok(_) => {
                last_status = 403;
                last_error = format!("{} 没有允许使用该生图模型的凭据", target.relay.name);
                continue;
            }
            Err(blocked) => {
                last_status = blocked.status;
                last_error = blocked.message;
                if blocked.action == super::store::SubscriptionLimitAction::Stop {
                    break;
                }
                continue;
            }
        };
        let Some(provider) = gateway.provider(&target.relay.id) else {
            continue;
        };
        key_pool::sort_available(
            &mut keys.available,
            &target.relay,
            &provider.credentials,
            gateway.key_policy.mode,
            None,
            true,
        );
        // 主动限速：跳过名额满了的 Key（不排队），占到的名额持有到这一家的答复读完。
        let limits = provider.key_limits();
        let Some((key, slot)) = keys.available.into_iter().find_map(|key| {
            key_pool::try_acquire_for(&key.key, model, limits, policy, std::time::Instant::now())
                .ok()
                .map(|slot| (key, slot))
        }) else {
            last_status = 429;
            last_error = format!(
                "{} 没有能使用该生图模型的可用凭据，请检查模型限制、冷却状态和本地限速",
                target.relay.name
            );
            continue;
        };
        let mut candidate = route::GatewayCandidate {
            relay: key.relay,
            key: key.key,
            upstream_model: model.to_string(),
            window: None,
            max_output_tokens: None,
            limits,
        };
        let live_id = log.entry.id.clone();
        let started = std::time::Instant::now();
        let mut dispatched = false;
        // 预占要包住登录准备和取消监听，未提交请求时由 AttemptSlot 退回 RPM。
        let result = pipeline::with_dispatch(
            &candidate,
            policy,
            Some(slot),
            pipeline::cancellable(Some(&live_id), Some(stream), async {
                pipeline::check_upstream_dispatch()?;
                let relay = super::accounts::prepare_relay(&candidate.relay).await?;
                let request = super::images::prepare_request_body_with_config(
                    body, content_type, &relay, target.model.as_deref(), &gateway.image_config,
                );
                let mut send = async |body: &[u8], retry: bool| -> anyhow::Result<_> {
                    pipeline::check_upstream_dispatch()?;
                    log.entry.attempts += 1;
                    log.entry.auto_retries += u32::from(retry);
                    log.entry.relay_id = target.relay.id.clone();
                    log.entry.relay_name = target.relay.name.clone();
                    log.entry.account_identity = super::credentials::account_fingerprint(&relay);
                    log.entry.upstream_model = model.to_string();
                    log.entry.upstream_started_at_ms = Some(current_time_ms());
                    crate::request_log::update_running(&log.entry);
                    dispatched = true;
                    let mut upstream = crate::protocol_proxy::open_gateway_image_request(
                        &relay, edits, body, content_type, user_agent,
                    ).await?;
                    let headers = upstream.response.as_ref()
                        .filter(|_| !upstream.is_success())
                        .map(|response| response.headers().clone());
                    let answer = upstream.read_body().await?;
                    let failure = (!upstream.is_success()).then(|| {
                        key_pool::classify_failure(upstream.status_code, &headers.unwrap_or_default(), &answer)
                    });
                    Ok((upstream, answer, failure))
                };
                // 图片重写可能耗时，提交首个 HTTP 请求前再消费一次期间到达的取消。
                let mut reply =
                    pipeline::cancellable(Some(&live_id), Some(stream), send(&request, false)).await??;
                // 400/422 时仅重试一次。重试前再次检查取消，防止同时就绪的错误触发新调用。
                if super::images::looks_like_unsupported_param_error(reply.0.status_code, &reply.1)
                    && let Some(minimal) = super::images::strip_optional_fields_for_target(
                        &request, content_type, Some(&relay), edits.then_some(reply.1.as_slice()),
                    )
                {
                    match pipeline::cancellable(Some(&live_id), Some(stream), send(&minimal, true)).await? {
                        Ok(retry) => reply = retry,
                        Err(error) if error.is::<super::quota::SubscriptionBlocked>()
                            || error.is::<pipeline::LocalRateLimited>()
                            || error.is::<pipeline::DispatchBlocked>() => return Err(error),
                        // 兼容重发本身未得到答复时沿用原来的参数错误，避免额外改派。
                        Err(_) => {}
                    }
                }
                Ok::<_, anyhow::Error>((relay, reply))
            }),
        ).await;
        let result = result.unwrap_or_else(|cancelled| Err(cancelled.into()));
        let (relay, (upstream, mut answer, failure)) = match result {
            Ok(response) => response,
            Err(error) => {
                if let Some(cancelled) = error.downcast_ref::<pipeline::Cancelled>() {
                    log.record_error("499", cancelled.to_string());
                    return write_error(stream, 499, &cancelled.to_string()).await;
                }
                last_error = format!("{}：{error:#}", target.relay.name);
                if let Some(blocked) = error.downcast_ref::<super::quota::SubscriptionBlocked>() {
                    last_status = blocked.status;
                    if !dispatch_gate.allow_fallback(blocked.action) {
                        break;
                    }
                } else if error.is::<pipeline::LocalRateLimited>() {
                    last_status = 429;
                } else if error.is::<pipeline::DispatchBlocked>() {
                    last_status = 403;
                } else {
                    if dispatched {
                        pipeline::record_candidate_failure(
                            &candidate, &key_pool::FailureClass::ServerError, gateway.key_policy.disable_on_auth_error,
                        );
                    }
                    last_status = 502;
                }
                continue;
            }
        };
        // 登录准备可能刷新过账号。失败只作用于实际出站使用的登录凭据。
        candidate.relay = relay;
        let mut try_next = super::images::should_try_next(upstream.status_code);
        if let Some(class) = failure {
            pipeline::record_candidate_failure(&candidate, &class, gateway.key_policy.disable_on_auth_error);
            if matches!(class, key_pool::FailureClass::QuotaExhausted { .. })
                && crate::official_login::member_uses_official_login_transport(&candidate.relay)
            {
                try_next = dispatch_gate.after_exhaustion(gateway, &candidate.relay);
            }
        }
        if try_next && targets[index + 1..].iter().any(|next| dispatch_gate.permits_transport(&next.relay)) {
            last_status = upstream.status_code;
            last_error = format!("{} 返回 {}", target.relay.name, upstream.status_code);
            continue;
        }
        let business_error = if upstream.is_success() {
            super::images::normalize_image_response(&mut answer)
        } else {
            None
        };
        let status_code = if business_error.is_some() { 502 } else { upstream.status_code };
        let status = crate::protocol_proxy::http_status_line(status_code);
        let resp_content_type = if upstream.content_type.is_empty() {
            JSON.to_string()
        } else {
            upstream.content_type.clone()
        };
        if let Some(message) = business_error {
            // 业务失败不再派发，保留上游原始答复，避免重复生成与计费。
            log.record_error(&status, message);
        } else if upstream.is_success() {
            key_pool::record_success_since(&candidate.key, model, None, started);
            if gateway.inline_image_urls_for(agent)
                && let Ok(client) = super::images::image_download_client_for_relay(&candidate.relay)
            {
                let download = super::images::inline_image_urls(answer, &client);
                answer = match pipeline::cancellable(Some(&live_id), Some(stream), download).await {
                    Ok(answer) => answer,
                    Err(cancelled) => {
                        log.record_error("499", cancelled.to_string());
                        return write_error(stream, 499, &cancelled.to_string()).await;
                    }
                };
            }
            log.entry.status_code = status_code;
            log.entry.success = true;
            log.record_usage_json(&answer);
        } else {
            let preview: String = String::from_utf8_lossy(&answer).chars().take(460).collect();
            log.record_error(&status, format!(
                "上游「{}」返回 HTTP {}：{}", target.relay.name, upstream.status_code, preview
            ));
        }
        log.deliver(write_http_response(stream, &status, &resp_content_type, &answer)).await?;
        log.deliver(stream.shutdown()).await?;
        log_helper_response(
            if log.entry.success { "gateway.image_ok" } else { "gateway.image_upstream_error" },
            method,
            path,
            &status,
            remote_addr_text,
        );
        return Ok(());
    }
    let message = format!("生图失败：{last_error}");
    log.record_error(&last_status.to_string(), message.clone());
    write_error(stream, last_status, &message).await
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
    redaction: &mut Option<Box<super::redaction::RedactionSession>>,
) -> anyhow::Result<(UpstreamProxyResponse, Option<KeySlot>)> {
    anyhow::ensure!(*agent == ToolId::Codex, "仅支持 Codex 接入本地服务");
    let settings = SettingsStore::default().load().unwrap_or_default();
    let gateway = GatewayStore::default()
        .load()
        .unwrap_or_default()
        .with_extension_providers()
        .into_agent_scope(agent);
    let mut request: Value = serde_json::from_str(request_body)?;
    *redaction = super::redaction::RedactionSession::from_settings(&gateway.redaction).map(Box::new);
    // 文件在改派、压缩回退、协议转换之前固定到上传账号。失效的本地 id 也不能回落到普通路由。
    if let Some(opened) = pipeline::cancellable(
        live_request_id,
        client,
        Box::pin(super::responses_files::open_if_bound(
            &gateway, agent, request_path, &mut request, live_request_id, redaction.as_deref_mut(),
        )),
    ).await? {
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
    let native_pinned = super::native_models::is_pinned(&gateway, agent, model);
    if *agent == ToolId::Codex && conversation_request && !native_pinned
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
    let target = if gateway.dynamic_routing.enabled
        && conversation_request
        && !native_pinned
        && !super::subagent_models::pinned_child(&gateway, agent, session_headers, model)
        && !super::dynamic_route::is_websocket_continuation(&request)
    {
        pipeline::cancellable(live_request_id, client, Box::pin(super::dynamic_route::resolve_target(
            &settings, &gateway, agent, model, request_path, conversation.as_deref(), &request,
        ))).await?
    } else {
        None
    };
    let mut plan = if let Some((plan, reason)) = target {
        dynamic_notes.push(reason);
        plan
    } else {
        route::resolve_plan_for_request(&gateway, agent, model, conversation.as_deref(), &request)
            .inspect_err(|_| {
                if is_memory_request && let Some(id) = live_request_id {
                    crate::request_log::mark_local_rejection(id);
                }
            })?
    };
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
    if let Some(session) = redaction.as_mut() {
        session.redact_json_value(&mut request);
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
            // 内层只知道最后一个候选的重试。前一家也曾重试时，以派发层累计值为准。
            if trace.auto_retries > merged.auto_retries {
                merged.auto_retries = trace.auto_retries;
                merged.retry_reasons = trace.retry_reasons;
            }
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

/// 处理原生 SSE 流分片还原，兼容跨 TCP 包切分的多字节 UTF-8 序列。
pub(crate) fn restore_stream_chunk(
    restorer: &mut crate::gateway::redaction::StreamRestorer<'_>,
    utf8_pending: &mut Vec<u8>,
    bytes: &[u8],
) -> Vec<u8> {
    if utf8_pending.is_empty()
        && let Ok(text) = std::str::from_utf8(bytes)
    {
        return restorer.push(text).into_bytes();
    }
    utf8_pending.extend_from_slice(bytes);
    let mut out = Vec::new();
    let mut offset = 0usize;
    while offset < utf8_pending.len() {
        match std::str::from_utf8(&utf8_pending[offset..]) {
            Ok(valid) => {
                out.extend_from_slice(restorer.push(valid).as_bytes());
                offset = utf8_pending.len();
            }
            Err(err) => {
                let valid_len = err.valid_up_to();
                if valid_len > 0 {
                    if let Ok(valid) = std::str::from_utf8(&utf8_pending[offset..offset + valid_len])
                    {
                        out.extend_from_slice(restorer.push(valid).as_bytes());
                    }
                    offset += valid_len;
                }
                if let Some(invalid_len) = err.error_len() {
                    out.extend_from_slice(restorer.finish().as_bytes());
                    out.extend_from_slice(&utf8_pending[offset..offset + invalid_len]);
                    offset += invalid_len;
                } else {
                    break;
                }
            }
        }
    }
    utf8_pending.drain(..offset);
    out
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
#[path = "server_delivery_tests.rs"]
mod delivery_tests;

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
