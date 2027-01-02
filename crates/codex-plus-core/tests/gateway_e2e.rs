//! 网关模式端到端：真实 helper 与模拟上游，覆盖 Codex 接入和旧客户端隔离。
//!
//! 常驻 helper 是进程级单例、状态目录靠进程级环境变量覆盖，所以全部场景放在一个测试里顺序执行。

use std::sync::{Arc, Mutex};

use codex_plus_core::gateway::store::{
    AgentBinding, DefaultModelSelection, GatewayGroup, GatewayProvider,
    GatewaySettings, GatewayStore, GroupMember, GroupMode,
};
use codex_plus_core::settings::{RelayApiKey, RelayProfile, RelayProtocol};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

type Captured = Arc<Mutex<Vec<(String, Value)>>>;

/// 起一个模拟上游：按顺序回放 `responses`（用完后重复最后一个），记录每个请求的 (请求头, 请求体)。
async fn mock_upstream(responses: Vec<(u16, &'static str, String)>) -> (String, Captured) {
    mock_upstream_with_hook(responses, |_| {}).await
}

async fn mock_upstream_with_hook(
    responses: Vec<(u16, &'static str, String)>,
    on_request: impl Fn(usize) + Send + 'static,
) -> (String, Captured) {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let address = listener.local_addr().unwrap();
    let captured: Captured = Arc::default();
    let sink = captured.clone();
    tokio::spawn(async move {
        let mut index = 0;
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let (head, body) = read_request(&mut stream).await;
            sink.lock().unwrap().push((head, body));
            on_request(index);
            let (status, content_type, body) = responses[index.min(responses.len() - 1)].clone();
            index += 1;
            let retry_after = if matches!(status, 402 | 429) {
                "Retry-After: 23\r\n"
            } else {
                ""
            };
            let response = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: {content_type}\r\ncontent-length: {}\r\n{retry_after}connection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes()).await;
            let _ = stream.shutdown().await;
        }
    });
    (format!("http://{address}/v1"), captured)
}

async fn read_request(stream: &mut tokio::net::TcpStream) -> (String, Value) {
    let mut buffer = Vec::new();
    let mut chunk = [0; 8192];
    let (header_end, length) = loop {
        let read = stream.read(&mut chunk).await.unwrap();
        assert!(read > 0);
        buffer.extend_from_slice(&chunk[..read]);
        let Some(end) = buffer.windows(4).position(|window| window == b"\r\n\r\n") else {
            continue;
        };
        let head = String::from_utf8_lossy(&buffer[..end]).to_string();
        let length = head
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("content-length")
                    .then(|| value.trim().parse::<usize>().ok())
                    .flatten()
            })
            .unwrap_or(0);
        break (end + 4, length);
    };
    while buffer.len() < header_end + length {
        let read = stream.read(&mut chunk).await.unwrap();
        assert!(read > 0);
        buffer.extend_from_slice(&chunk[..read]);
    }
    let head = String::from_utf8_lossy(&buffer[..header_end]).to_string();
    let body =
        serde_json::from_slice(&buffer[header_end..header_end + length]).unwrap_or(Value::Null);
    (head, body)
}

fn relay(
    id: &str,
    base_url: &str,
    key: &str,
    protocol: RelayProtocol,
    models: &str,
) -> RelayProfile {
    let mut profile = codex_plus_core::provider_import::pool_relay_profile(
        id,
        base_url,
        key,
        protocol,
        models.lines().next().unwrap_or_default(),
        models,
        &[],
    )
    .unwrap();
    profile.id = id.to_string();
    profile
}

fn sse_events(text: &str) -> Vec<Value> {
    text.split("\n\n")
        .filter_map(|block| block.lines().find_map(|line| line.strip_prefix("data: ")))
        .filter(|data| *data != "[DONE]")
        .map(|data| serde_json::from_str(data).unwrap())
        .collect()
}

fn chat_sse(text: &str) -> String {
    chat_sse_with_usage(text, json!({"prompt_tokens":20,"completion_tokens":5,"total_tokens":25}))
}

fn chat_sse_with_usage(text: &str, usage: Value) -> String {
    [
        json!({"id":"c1","object":"chat.completion.chunk","model":"up","choices":[{"index":0,"delta":{"role":"assistant","content":text}}]}),
        json!({"id":"c1","object":"chat.completion.chunk","model":"up","choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}),
        json!({"id":"c1","object":"chat.completion.chunk","model":"up","choices":[],"usage":usage}),
    ]
    .iter()
    .map(|chunk| format!("data: {chunk}\n\n"))
    .collect::<String>()
        + "data: [DONE]\n\n"
}

fn binding(model: &str, token: &str) -> AgentBinding {
    AgentBinding {
        enabled: true,
        model: model.to_string(),
        token: token.to_string(),
        ..AgentBinding::default()
    }
}

/// 网关的共享供应商只存在 gateway.json，不碰 settings.json。
fn providers(relays: Vec<RelayProfile>) -> Vec<GatewayProvider> {
    relays
        .into_iter()
        .map(|relay| GatewayProvider {
            linked_codex_relay: None,
            owner: String::new(),
            enabled: true,
            source: String::new(),
            price: None,
            model_prices: Default::default(),
            model_windows: Default::default(),
            context_window: None,
            max_output_tokens: None,
            model_max_output_tokens: Default::default(),
            proxy: String::new(),
            key_rpm: None,
            key_concurrency: None,
            upstream_new: Vec::new(),
            upstream_gone: Vec::new(),
            models_checked_at_ms: 0,
            newapi_access: None,
            subscription_policy: None,
            upstream_meta: Default::default(),
            upstream_reasoning: None,
            auto_compact: Default::default(),
            relay,
            extra: Default::default(),
            credentials: Default::default(),
        })
        .collect()
}

fn save(gateway: &GatewaySettings) {
    GatewayStore::default().save(gateway).unwrap();
}

async fn post(port: u16, path: &str, token: &str, body: &Value) -> (u16, String) {
    let response = reqwest::Client::new()
        .post(format!("http://127.0.0.1:{port}{path}"))
        .bearer_auth(token)
        .json(body)
        .send()
        .await
        .unwrap();
    let status = response.status().as_u16();
    (status, response.text().await.unwrap())
}

async fn native_auth_compatibility(home: &std::path::Path) {
    use base64::Engine;
    use codex_plus_core::native_auth;
    use codex_plus_core::official_login;
    use codex_plus_core::settings::{BackendSettings, RelayMode, SettingsStore};

    let auth = |subject: &str| {
        let claims = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(
            json!({"iss": "https://auth.openai.com", "sub": subject}).to_string(),
        );
        json!({
            "auth_mode": "chatgpt",
            official_login::GATEWAY_OWNED_MARKER: true,
            "tokens": {
                "id_token": format!("header.{claims}.signature"),
                "account_id": "native-test-workspace",
                "access_token": format!("access-{subject}"),
                "refresh_token": format!("refresh-{subject}")
            }
        }).to_string()
    };
    let store = GatewayStore::default();
    let settings = SettingsStore::default();
    let settings_path = codex_plus_core::paths::default_settings_path();
    assert_eq!(settings_path.parent(), home.parent());
    assert!(!settings_path.exists() && !store.path.exists());
    settings.save(&BackendSettings::default()).unwrap();
    std::fs::write(home.join("auth.json"), auth("native-a")).unwrap();
    assert!(native_auth::preserve_live_auth(home).unwrap().is_none());
    assert_eq!(native_auth::project_native_auth(home, "{}").unwrap(), "{}");
    assert!(!store.path.exists(), "legacy apply must not materialize a native gateway copy");
    codex_plus_core::relay_config::apply_pure_api_config_to_home(
        home, "http://127.0.0.1:9/v1", "synthetic-api",
    ).unwrap();
    let live: Value = serde_json::from_slice(&std::fs::read(home.join("auth.json")).unwrap()).unwrap();
    assert_eq!(live, json!({"OPENAI_API_KEY": "synthetic-api"}));
    assert!(!store.path.exists());

    let mut gateway = GatewaySettings {
        providers: providers(vec![RelayProfile {
            id: "native-test-b".into(), name: "Account B".into(),
            relay_mode: RelayMode::Official, auth_contents: auth("native-b"),
            ..Default::default()
        }]),
        ..Default::default()
    };
    gateway.providers[0].source = "login:chatgpt".into();
    store.save(&gateway).unwrap();
    std::fs::write(home.join("auth.json"), auth("native-a")).unwrap();
    native_auth::set_native_auth_selection(Some("native-test-b")).unwrap();
    let gateway = store.load().unwrap();
    let backup = gateway.providers.iter().find(|provider| provider.source == "native:external").unwrap();
    assert!(!backup.enabled);
    assert!(official_login::is_native_owned_login(&backup.relay));
    assert!(native_auth::same_account(
        &std::fs::read_to_string(home.join("auth.json")).unwrap(), &auth("native-b"),
    ));
    let mut old_lent = gateway.providers[0].relay.clone();
    old_lent.id = "old-lent-session".into();
    let mut old_auth: Value = serde_json::from_str(&old_lent.auth_contents).unwrap();
    old_auth[official_login::LENT_TO_CODEX_MARKER] = json!(true);
    old_auth["tokens"]["access_token"] = json!("old-independent-access");
    old_auth["tokens"]["refresh_token"] = json!("old-independent-refresh");
    old_lent.auth_contents = old_auth.to_string();
    let native_before = std::fs::read_to_string(home.join("auth.json")).unwrap();
    for credential in [
        official_login::resolve_official_credential(&old_lent, false).await.unwrap(),
        official_login::resolve_official_credential_for_quota(&old_lent).await.unwrap(),
    ] {
        assert_eq!(credential.access_token, "old-independent-access",
            "an old lending marker must not merge an independently selected session");
    }
    assert_eq!(std::fs::read_to_string(home.join("auth.json")).unwrap(), native_before);
    codex_plus_core::relay_config::apply_pure_api_config_to_home(
        home, "http://127.0.0.1:9/v1", "synthetic-api-2",
    ).unwrap();
    assert!(native_auth::same_account(
        &std::fs::read_to_string(home.join("auth.json")).unwrap(), &auth("native-b"),
    ));
    // 同一家下的附加账号在改写为纯 API 后仍保持选择；不能复用已经删除的登录引用。
    let secondary = RelayProfile {
        id: "secondary-login".into(), name: "Account C".into(),
        relay_mode: RelayMode::Official, auth_contents: auth("native-c"),
        ..Default::default()
    };
    let add = || codex_plus_core::gateway::credentials::add_account(&store, "native-test-b", &secondary).unwrap();
    add();
    let slot = store.load().unwrap().provider("native-test-b").unwrap().relay.accounts[0].id.clone();
    let reference = format!("native-test-b~{slot}");
    native_auth::set_native_auth_selection(Some(&reference)).unwrap();
    codex_plus_core::relay_config::apply_pure_api_config_to_home(
        home, "http://127.0.0.1:9/v1", "synthetic-api-3",
    ).unwrap();
    let live = std::fs::read_to_string(home.join("auth.json")).unwrap();
    assert!(native_auth::same_account(&live, &auth("native-c")));
    let after = store.load().unwrap();
    assert_eq!(after.providers.len(), 2, "不要为已保存的附加账号重复建备份");
    assert!(native_auth::same_account(&after.credential("native-test-b").unwrap().auth_contents, &auth("native-b")));
    let remove = || codex_plus_core::gateway::credentials::remove_account(&store, "native-test-b", &slot);
    assert!(remove().is_err());
    native_auth::set_native_auth_selection(Some("native-test-b")).unwrap();
    remove().unwrap();
    add();
    assert!(store.load().unwrap().credential(&reference).is_none());
    assert!(native_auth::set_native_auth_selection(Some(&reference)).is_err());
    assert!(native_auth::same_account(
        &std::fs::read_to_string(home.join("auth.json")).unwrap(), &auth("native-b"),
    ));
    native_auth::set_native_auth_selection(None).unwrap();
    let live: Value = serde_json::from_slice(&std::fs::read(home.join("auth.json")).unwrap()).unwrap();
    assert!(live.get("tokens").is_none());
    assert_eq!(store.load().unwrap().providers.len(), 2);

    // Old native backups without the new marker are also read-only.
    let mut legacy = backup.relay.clone();
    let mut legacy_auth: Value = serde_json::from_str(&legacy.auth_contents).unwrap();
    legacy_auth.as_object_mut().unwrap().remove(official_login::NATIVE_OWNED_MARKER);
    legacy.auth_contents = legacy_auth.to_string();
    let mut gateway = store.load().unwrap();
    gateway.providers.iter_mut().find(|provider| provider.relay.id == legacy.id).unwrap().relay = legacy.clone();
    store.save(&gateway).unwrap();
    assert!(official_login::resolve_official_credential(&legacy, true).await
        .unwrap_err().to_string().contains("不会轮换"));

    std::fs::remove_file(settings_path).unwrap();
    std::fs::remove_file(&store.path).unwrap();
    std::fs::remove_file(home.join("auth.json")).unwrap();
    std::fs::remove_file(home.join("config.toml")).unwrap();
}

// #3716 / #3625：同一个会话连续远程压缩，在每轮里把上个断点传回上游。
// 直连、显式网关及本地代理转网关三条路径都不能因 SSE 末帧连写而重复请求。
async fn repeated_compaction_roundtrips(port: u16, gateway: &GatewaySettings) {
    let model = "deepseek-v4.1-flash-1214";
    let mut replies = vec![];
    for round in 0..9 {
        let compact = json!({
            "id":format!("resp_compact_{round}"), "object":"response.compaction",
            "output":[{"type":"compaction","id":format!("cmp_{round}"),
                "encrypted_content":format!("checkpoint_{round}")}]
        });
        let message = json!({
            "type":"message","id":format!("msg_{round}"),"role":"assistant","status":"completed",
            "content":[{"type":"output_text","text":format!("<think>step {round}</think>answer {round}")}]
        });
        let start = json!({"type":"response.created","response":{"id":format!("resp_{round}"),
            "status":"in_progress","model":model,"output":[]}});
        let done = json!({"type":"response.output_item.done","output_index":0,"item":message});
        let finish = json!({"type":"response.completed","response":{
            "id":format!("resp_{round}"),"object":"response","model":model,"status":"completed",
            "output":[message],"usage":{"input_tokens":200000+round,"output_tokens":3}
        }});
        let wire = match round % 3 {
            0 => format!("data: {start}\n\ndata: {done}\ndata: {finish}\n\n"),
            1 => format!("data: {start}\r\n\r\ndata: {done}\r\n\r\ndata: {finish}"),
            _ => format!("data: {start}\n\ndata: {done}\ndata: {finish}"),
        };
        replies.push((200, "application/json", compact.to_string()));
        replies.push((200, "text/event-stream", wire));
    }
    let (base, seen) = mock_upstream(replies).await;
    let mut local = gateway.clone();
    local.providers = providers(vec![relay(
        "serial-compact", &base, "sk-fake-compact", RelayProtocol::Responses, model,
    )]);
    local.bindings.insert("codex".into(), binding(model, "cpx-gw-codex-e2e"));
    save(&local);
    let client = reqwest::Client::builder().no_proxy().timeout(std::time::Duration::from_secs(15))
        .build().unwrap();
    let long = json!({"type":"message","role":"user",
        "content":[{"type":"input_text","text":"history ".repeat(32768)}]});
    let store = codex_plus_core::settings::SettingsStore::default();
    let original = store.load().unwrap();
    for (route, token, offset) in [
        ("/gw/codex/v1/responses", "cpx-gw-codex-e2e", 0),
        ("/v1/responses", "chatgpt-access-token", 3),
        ("/v1/responses", "direct-fixture", 6),
    ] {
        if offset == 6 {
            let mut direct = original.clone();
            direct.relay_profiles = vec![relay(
                "direct-serial-compact", &base, "sk-only-direct", RelayProtocol::Responses, model,
            )];
            direct.active_relay_id = direct.relay_profiles[0].id.clone();
            store.save(&direct).unwrap();
        }
        let url = format!("http://127.0.0.1:{port}{route}");
        let post = |url: &str| client.post(url).bearer_auth(token)
            .header("session-id", format!("long-session-{offset}"));
        let mut history = Vec::<Value>::new();
        for round in offset..offset + 3 {
            history.push(long.clone());
            let response = post(&format!("{url}/compact"))
                .json(&json!({"model":model,"input":history,"instructions":"Summarize"}))
                .send().await.unwrap();
            let compact: Value = response.error_for_status().unwrap().json().await.unwrap();
            let checkpoint = compact["output"][0].clone();
            assert_eq!(checkpoint["encrypted_content"], format!("checkpoint_{round}"));
            let response = post(&url).json(&json!({
                "model":model,"input":[checkpoint,long],"stream":true
            })).send().await.unwrap();
            let wire = response.error_for_status().unwrap().text().await.unwrap();
            let events = sse_events(&wire.replace("\r\n", "\n"));
            let terminals: Vec<_> = events.iter().filter(|e| e["type"] == "response.completed").collect();
            assert_eq!(terminals.len(), 1, "round {round}: {wire}");
            let result = &terminals[0]["response"];
            assert_eq!(result["usage"]["input_tokens"], 200000 + round);
            assert_eq!(result["output"][0]["type"], "reasoning");
            assert_eq!(result["output"][1]["content"][0]["text"], format!("answer {round}"));
            assert!(!wire.contains("<think>"));
            history = vec![checkpoint, result["output"][1].clone()];
            let calls = seen.lock().unwrap();
            assert_eq!(calls.len(), (round as usize + 1) * 2);
            let compact = &calls[round as usize * 2];
            let turn = &calls[round as usize * 2 + 1];
            assert!(compact.0.starts_with("POST /v1/responses/compact "));
            assert!(turn.0.starts_with("POST /v1/responses "));
            assert!(!turn.0.contains(token), "客户端凭据不能出现在上游");
            let expected = if offset == 6 { "sk-only-direct" } else { "sk-fake-compact" };
            for upstream in [turn, compact] {
                assert!(upstream.0.to_ascii_lowercase().contains(&format!("authorization: bearer {expected}")),
                    "请求必须走本轮指定的直连或网关绑定，round {round}");
            }
            assert_eq!(turn.1["input"][0]["encrypted_content"], format!("checkpoint_{round}"));
            if round > offset {
                assert_eq!(compact.1["input"][0]["encrypted_content"], format!("checkpoint_{}", round - 1));
            }
        }
    }
    let mut restored = store.load().unwrap();
    restored.relay_profiles = original.relay_profiles;
    restored.active_relay_id = original.active_relay_id;
    store.save(&restored).unwrap();
}

// #3362：现场只知道请求体大小。用 Codex 的 Responses 经本地代理转网关，
// 假上游读完两份请求才回第一份，确保两份确实同时在途。
async fn concurrent_large_codex_requests(port: u16, gateway: &GatewaySettings) {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let mut gateway = gateway.clone();
    gateway.providers = providers(vec![relay(
        "large",
        &format!("http://{}/v1", listener.local_addr().unwrap()),
        "sk-large",
        RelayProtocol::Responses,
        "glm-5.3",
    )]);
    save(&gateway);

    let template = json!({
        "model": "glm-5.3", "stream": false,
        "input": [{"type":"message", "role":"user", "content":[{"type":"input_text", "text":""}]}]
    });
    let overhead = template.to_string().len();
    let cases = [(525_411, "a"), (1_046_520, "b")];
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let send = |(size, marker): (usize, &'static str)| {
        let mut body = template.clone();
        body["input"][0]["content"][0]["text"] = Value::String(marker.repeat(size - overhead));
        let bytes = serde_json::to_vec(&body).unwrap();
        assert_eq!(bytes.len(), size);
        let request = client
            .post(format!("http://127.0.0.1:{port}/v1/responses"))
            .bearer_auth("chatgpt-access-token")
            .header("session-id", format!("large-{size}"))
            .header("content-type", "application/json")
            .body(bytes);
        async move {
            let response = request.send().await.unwrap();
            assert_eq!(response.status().as_u16(), 200);
            let reply: Value = response.json().await.unwrap();
            assert_eq!(reply["id"], format!("resp_{marker}"));
        }
    };
    let upstream = async {
        let mut pending = Vec::new();
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().await.unwrap();
            let (head, body) = read_request(&mut stream).await;
            assert!(head.starts_with("POST /v1/responses"));
            let text = body["input"][0]["content"][0]["text"].as_str().unwrap();
            let (size, marker) = cases
                .into_iter()
                .find(|(size, _)| *size == text.len() + overhead)
                .expect("上游收到的正文长度不符");
            assert!(text == marker.repeat(size - overhead), "大请求内容不符");
            pending.push((stream, marker));
        }
        assert_ne!(pending[0].1, pending[1].1, "上游收到了重复请求");
        for (mut stream, marker) in pending {
            let body = json!({
                "id": format!("resp_{marker}"), "object": "response", "status": "completed",
                "model": "glm-5.3", "output": []
            })
            .to_string();
            let response = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).await.unwrap();
        }
    };
    tokio::time::timeout(std::time::Duration::from_secs(20), async {
        tokio::join!(send(cases[0]), send(cases[1]), upstream);
    })
    .await
    .expect("两份大请求未能同时到达上游并完成响应");
}

/// 使用下面 8b 的同一个本机官方模拟端，逐次检查真实调用数（包括尚未写入额度缓存的首次 429）。
async fn subscription_dispatch_guards(port: u16, official_seen: &Captured) {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use codex_plus_core::gateway::{quota, store::{SubscriptionLimitAction, SubscriptionPolicy}};

    let token = "cpx-gw-guard-fixture";
    let model = "gpt-6.1-sol";
    let subscription = |id: &str, on_limit| {
        let claims = URL_SAFE_NO_PAD.encode(json!({ "sub": id }).to_string());
        let relay = RelayProfile {
            id: id.into(),
            name: id.into(),
            relay_mode: codex_plus_core::settings::RelayMode::Official,
            protocol: RelayProtocol::Responses,
            model: model.into(),
            model_list: model.into(),
            auth_contents: json!({
                "auth_mode": "chatgpt", "codex_plus_gateway": true,
                "tokens": {
                    "access_token": "fixture", "refresh_token": "fixture",
                    "account_id": id, "id_token": format!("header.{claims}.signature")
                }
            }).to_string(),
            ..Default::default()
        };
        quota::record_for_relay(&relay, quota::ProviderQuota {
            windows_complete: true,
            official_allowed: Some(true),
            updated_at_ms: std::time::UNIX_EPOCH.elapsed().unwrap().as_millis() as u64,
            ..Default::default()
        });
        let mut provider = GatewayProvider::new(relay, "login:chatgpt");
        provider.subscription_policy = Some(SubscriptionPolicy { on_limit, ..Default::default() });
        provider
    };
    for (name, action, next, expected_status, api_calls) in [
        ("stop", SubscriptionLimitAction::Stop, false, 429, 0),
        ("next", SubscriptionLimitAction::NextPermitted, false, 429, 0),
        ("api", SubscriptionLimitAction::ApiFallback, false, 200, 1),
        ("tightened", SubscriptionLimitAction::ApiFallback, false, 429, 0),
        ("next-sub", SubscriptionLimitAction::NextPermitted, true, 200, 0),
    ] {
        let (base, seen) = mock_upstream(vec![(200, "text/event-stream", chat_sse("backup"))]).await;
        let mut gateway = GatewaySettings::default();
        let group_id = format!("quota-{name}");
        gateway.providers.push(subscription(&group_id, action));
        gateway.providers.push(GatewayProvider::new(
            relay(&format!("backup-{name}"), &base, "fixture", RelayProtocol::ChatCompletions, model),
            "custom",
        ));
        if next {
            gateway.providers.push(subscription("remaining-subscription", SubscriptionLimitAction::Stop));
        }
        gateway.groups.push(GatewayGroup {
            id: group_id.clone(),
            name: group_id.clone(),
            members: gateway.providers.iter().map(|provider| GroupMember {
                model: format!("{}/{model}", provider.relay.id),
                weight: 1,
            }).collect(),
            ..Default::default()
        });
        let requested = format!("group/{group_id}");
        gateway.bindings.insert("codex".into(), binding(&requested, token));
        save(&gateway);
        let before = official_seen.lock().unwrap().len();
        let (status, _) = post(port, "/gw/codex/v1/responses", token, &json!({
            "model": requested, "input": "hello", "stream": false
        })).await;
        assert_eq!(seen.lock().unwrap().len(), api_calls, "{name}");
        assert_eq!(official_seen.lock().unwrap().len() - before, if next { 2 } else { 1 }, "{name}");
        assert_eq!(status, expected_status, "{name}");
        assert_eq!(quota::dispatch_decision(&gateway, &gateway.providers[0].relay).unwrap_err().status, 429);
        if !next && api_calls == 0 {
            // 再次请求在本地预判时拦截，HTTP 状态和选路判定一致。
            let (blocked, body) = post(port, "/gw/codex/v1/responses", token, &json!({
                "model": requested, "input": "hello again", "stream": false
            })).await;
            assert_eq!(blocked, 429, "{name}");
            let body: Value = serde_json::from_str(&body).unwrap();
            assert_eq!(body["error"]["type"], "usage_limit_reached");
            assert_eq!(body["error"]["code"], "usage_limit_reached");
            assert_eq!(official_seen.lock().unwrap().len(), before + 1);
            assert!(seen.lock().unwrap().is_empty());
        }
    }

    // 官方生图同样受订阅策略约束，手动上限和上游首次报耗尽都不能跳到计费 API。
    let (base, seen) = mock_upstream(vec![(200, "application/json", "{}".into())]).await;
    let mut gateway = GatewaySettings::default();
    gateway.bindings.insert("codex".into(), binding(model, token));
    gateway.providers.push(subscription("image-subscription", SubscriptionLimitAction::Stop));
    gateway.providers.push(GatewayProvider::new(
        relay("image-backup", &base, "fixture", RelayProtocol::Responses, "gpt-image-1"),
        "custom",
    ));
    let before = official_seen.lock().unwrap().len();
    for (limit, count) in [(Some(0), 0), (None, 1), (None, 1)] {
        gateway.providers[0].subscription_policy.as_mut().unwrap().default_used_percent_limit = limit;
        save(&gateway);
        let (status, _) = post(port, "/gw/codex/v1/images/generations", token, &json!({
            "prompt": "test", "model": "gpt-image-1"
        })).await;
        assert_eq!(status, 429);
        assert_eq!(official_seen.lock().unwrap().len() - before, count);
        assert!(seen.lock().unwrap().is_empty());
    }
}

async fn image_credential_guards(port: u16) {
    use codex_plus_core::gateway::{credentials, store::CredentialSettings};

    let id = "restricted-painter";
    let token = "cpx-gw-painter-fixture";
    let path = "/gw/codex/v1/images/generations";
    let (base, seen) = mock_upstream_with_hook(vec![
        (400, "application/json", json!({"error":"unsupported parameter style"}).to_string()),
        (200, "application/json", json!({"data":[{"b64_json":"AAAA"}]}).to_string()),
    ], move |index| {
        if index == 0 {
            // 首次请求抵达后、返回参数兼容错误前收紧这把 Key 的模型限制。
            credentials::set_credential_settings(&GatewayStore::default(), id, "image", CredentialSettings {
                models: vec!["text-only".into()],
                ..Default::default()
            }).unwrap();
        }
    }).await;
    let mut profile = relay(id, &base, "fixture-text", RelayProtocol::Responses, "gpt-image-1");
    profile.api_keys = ["text", "image"].into_iter().map(|name| RelayApiKey {
        id: name.into(), name: name.into(), api_key: format!("fixture-{name}"),
    }).collect();
    profile.active_api_key_id = "text".into();
    let mut provider = GatewayProvider::new(profile, "custom");
    for (key, model) in [("text", "text-only"), ("image", "gpt-image-1")] {
        provider.credentials.settings.insert(key.into(), CredentialSettings {
            models: vec![model.into()],
            ..Default::default()
        });
    }
    let mut gateway = GatewaySettings::default();
    gateway.providers.push(provider);
    gateway.bindings.insert("codex".into(), binding("gpt-image-1", token));
    save(&gateway);
    let body = json!({ "model": "gpt-image-2", "prompt": "hello", "style": "fixture" });
    let (status, _) = post(port, path, token, &body).await;
    assert_eq!(status, 403);
    {
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1, "收紧限制后禁止参数兼容重发");
        assert!(seen[0].0.to_ascii_lowercase().contains("authorization: bearer fixture-image"));
        assert_eq!(seen[0].1["model"], "gpt-image-1");
        assert_eq!(seen[0].1["style"], "fixture");
    }
    // 恢复原设置后实际能用这把 Key 正常生图。
    save(&gateway);
    let (status, _) = post(port, path, token, &body).await;
    assert_eq!(status, 200);
    assert_eq!(seen.lock().unwrap().len(), 2);
}

#[test]
fn gateway_end_to_end() {
    let state_dir = tempfile::tempdir().unwrap();
    let codex_home = state_dir.path().join("codex-home");
    let sqlite_home = state_dir.path().join("codex-sqlite");
    std::fs::create_dir_all(&codex_home).unwrap();
    std::fs::create_dir_all(&sqlite_home).unwrap();
    // 在启动 tokio 多线程运行时之前设置进程环境变量，避免与其他工作线程并发改写环境。
    unsafe {
        std::env::set_var(
            codex_plus_core::paths::STATE_DIR_ENV,
            state_dir.path().to_str().unwrap(),
        );
        std::env::set_var("CODEX_HOME", &codex_home);
        std::env::set_var("CODEX_SQLITE_HOME", &sqlite_home);
        std::env::set_var("APPDATA", state_dir.path());
        std::env::set_var("XDG_CONFIG_HOME", state_dir.path());
    }
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
    assert_eq!(
        codex_plus_core::user_scripts::default_user_scripts_config_dir(),
        state_dir.path().join("Codex++"),
    );
    native_auth_compatibility(&codex_home).await;
    let port = {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.local_addr().unwrap().port()
    };
    codex_plus_core::resident_helper::ensure_resident_helper(port).unwrap();
    let token = "cpx-gw-codex-e2e";
    let path = "/gw/codex/v1/responses";
    let request = |model| json!({"model":model,"stream":true,"input":[{"role":"user","content":"test"}]});
    let mut gateway = GatewaySettings::default();
    let store = GatewayStore::default();

    // 模拟用完整版保存过的配置。即使还有有效的旧绑定，Lite 也不能暴露对应的入口。
    let legacy = GatewayStore::at(&store.path);
    for agent in ["claude", "claude-desktop", "claude-desktop-local", "grok", "opencode", "gemini", "dsh"] {
        gateway.bindings.insert(agent.into(), binding("legacy", token));
    }
    legacy.save(&gateway).unwrap();
    for route in [
        "/gw/claude/v1/messages", "/gw/claude/v1/messages/count_tokens",
        "/gw/claude-desktop/v1/models", "/gw/claude-desktop-local/v1/messages",
        "/gw/grok/v1/responses", "/gw/grok/v1/images/generations",
        "/gw/opencode/v1/chat/completions", "/gw/gemini/v1beta/models/test:generateContent",
        "/gw/dsh/v1/responses", "/gw/unknown/v1/responses",
    ] {
        let (status, text) = post(port, route, token, &request("legacy")).await;
        assert_eq!(status, 404, "{route}: {text}");
    }
    gateway = store.load().unwrap();
    assert!(gateway.bindings.is_empty());
    assert_eq!(post(port, path, token, &request("legacy")).await.0, 503);

    // —— 5. 多 Key：第一个 Key 429 → 换第二个，之后的请求直接跳过冷却中的 Key ——
    let (multi_base, multi_seen) = mock_upstream(vec![
        (
            429,
            "application/json",
            "{\"error\":{\"message\":\"slow down\"}}".to_string(),
        ),
        (200, "text/event-stream", chat_sse("第二个 Key")),
        (200, "text/event-stream", chat_sse("还是第二个 Key")),
    ])
    .await;
    let mut multi = relay(
        "multi",
        &multi_base,
        "sk-one",
        RelayProtocol::ChatCompletions,
        "deepseek-v4-pro",
    );
    multi.api_keys = vec![
        RelayApiKey {
            id: "one".into(),
            name: "one".into(),
            api_key: "sk-one".into(),
        },
        RelayApiKey {
            id: "two".into(),
            name: "two".into(),
            api_key: "sk-two".into(),
        },
    ];
    multi.active_api_key_id = "one".into();
    gateway.providers = providers(vec![multi]);
    gateway
        .bindings
        .insert("codex".into(), binding("deepseek-v4-pro", token));
    save(&gateway);
    let req = request("deepseek-v4-pro");
    assert!(legacy.load().unwrap().bindings.contains_key("claude"));
    let (status, text) = post(port, path, token, &req).await;
    assert_eq!(status, 200, "{text}");
    assert!(text.contains("第二个 Key"), "{text}");
    let (status, text) = post(port, path, token, &req).await;
    assert_eq!(status, 200, "{text}");
    {
        let seen = multi_seen.lock().unwrap();
        let keys = seen
            .iter()
            .map(|(head, _)| {
                head.lines()
                    .find_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("authorization: bearer ")
                            .map(str::to_string)
                    })
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>();
        assert_eq!(keys, vec!["sk-one", "sk-two", "sk-two"]);
    }

    // 缓存错误正文并释放上游连接后，仍应向 Codex 透传重试时间。
    for (status, error) in [
        (402, json!({"code":"insufficient_balance","estimatedOutputTokens":42,
            "message":"Balance reservation failed"})),
        (429, json!({"code":"rate_limit_exceeded","message":"Slow down"})),
    ] {
        let model = format!("error-{status}");
        let (error_base, error_seen) = mock_upstream(vec![(
            status,
            "application/json",
            json!({"error":error}).to_string(),
        )]).await;
        gateway.providers = providers(vec![relay(
            &model, &error_base, "fixture-key", RelayProtocol::ChatCompletions, &model,
        )]);
        let codex_token = "cpx-gw-codex-e2e";
        gateway.bindings.insert("codex".into(), binding(&model, codex_token));
        save(&gateway);
        let response = reqwest::Client::new()
            .post(format!("http://127.0.0.1:{port}/gw/codex/v1/responses"))
            .bearer_auth(codex_token)
            .json(&json!({"model":model,"input":"fixture","stream":false}))
            .send().await.unwrap();
        let actual_status = response.status().as_u16();
        let retry_after = response.headers().get("retry-after").cloned();
        let body = response.text().await.unwrap();
        assert_eq!(actual_status, status, "{body}");
        assert_eq!(retry_after.as_ref().and_then(|header| header.to_str().ok()), Some("23"),
            "HTTP {status}: {body}");
        assert_eq!(error_seen.lock().unwrap().len(), 1);
    }

    // 余额预留失败后切换 Key，新会话的小请求仍可使用原 Key。
    let reservation_model = "balance-reservation-model";
    let (reservation_base, reservation_seen) = mock_upstream(vec![
        (
            402,
            "application/json",
            json!({
                "code": "insufficient_balance",
                "estimatedOutputTokens": 131072,
                "error": "Insufficient balance"
            })
            .to_string(),
        ),
        (200, "text/event-stream", chat_sse("backup fixture")),
        (200, "text/event-stream", chat_sse("smaller fixture")),
    ])
    .await;
    let mut reservation = relay(
        "balance-reservation",
        &reservation_base,
        "fixture-primary",
        RelayProtocol::ChatCompletions,
        reservation_model,
    );
    reservation.api_keys = vec![
        RelayApiKey {
            id: "primary".into(),
            name: "primary".into(),
            api_key: "fixture-primary".into(),
        },
        RelayApiKey {
            id: "backup".into(),
            name: "backup".into(),
            api_key: "fixture-backup".into(),
        },
    ];
    reservation.active_api_key_id = "primary".into();
    gateway.providers = providers(vec![reservation]);
    let codex_token = "cpx-gw-codex-e2e";
    gateway
        .bindings
        .insert("codex".into(), binding(reservation_model, codex_token));
    save(&gateway);
    let client = reqwest::Client::new();
    for (session, budget, expected) in [
        ("reservation-large", 131072, "backup fixture"),
        ("reservation-small", 256, "smaller fixture"),
    ] {
        let response = client
            .post(format!("http://127.0.0.1:{port}/gw/codex/v1/responses"))
            .bearer_auth(codex_token)
            .header("session_id", session)
            .json(&json!({
                "model": reservation_model,
                "input": "fixture",
                "max_output_tokens": budget,
                "stream": true
            }))
            .send()
            .await
            .unwrap();
        let status = response.status();
        let body = response.text().await.unwrap();
        assert_eq!(status, 200, "{body}");
        assert!(body.contains(expected), "{body}");
    }
    {
        let seen = reservation_seen.lock().unwrap();
        assert_eq!(seen.len(), 3);
        for ((head, _), key) in seen
            .iter()
            .zip(["fixture-primary", "fixture-backup", "fixture-primary"])
        {
            assert!(
                head.to_ascii_lowercase()
                    .contains(&format!("authorization: bearer {key}\r\n"))
            );
        }
    }

    // —— 6. 路由组：400 不切换；5xx 切到下一个成员 ——
    let (bad_base, _) = mock_upstream(vec![
        (
            400,
            "application/json",
            "{\"error\":{\"message\":\"context_length_exceeded\"}}".to_string(),
        ),
        (
            502,
            "application/json",
            "{\"error\":{\"message\":\"bad gateway\"}}".to_string(),
        ),
    ])
    .await;
    let (good_base, good_seen) =
        mock_upstream(vec![(200, "text/event-stream", chat_sse("备用成员"))]).await;
    gateway.providers = providers(vec![
        relay(
            "bad",
            &bad_base,
            "sk-bad",
            RelayProtocol::ChatCompletions,
            "deepseek-v4-pro",
        ),
        relay(
            "good",
            &good_base,
            "sk-good",
            RelayProtocol::ChatCompletions,
            "glm-5.3",
        ),
    ]);
    // Codex 通过默认路由组在成员间切换。
    gateway.groups = vec![GatewayGroup {
        id: "group".into(),
        name: "group".into(),
        mode: GroupMode::InOrder,
        sticky: Default::default(),
        members: vec![
            GroupMember {
                model: "bad/deepseek-v4-pro".into(),
                weight: 1,
            },
            GroupMember {
                model: "good/glm-5.3".into(),
                weight: 1,
            },
        ],
        extra: Default::default(),
        ..GatewayGroup::default()
    }];
    gateway
        .bindings
        .insert("codex".into(), binding("group/group", token));
    save(&gateway);
    let req = request("group/group");
    let (status, text) = post(port, path, token, &req).await;
    assert_eq!(status, 400, "{text}");
    let error: Value = serde_json::from_str(&text).unwrap();
    assert!(error["error"].is_object(), "{text}");
    assert!(good_seen.lock().unwrap().is_empty(), "400 不应切到其它成员");
    // 响应读完时上一条失败记录可能仍在写入，先等它完成再发下一条。
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while !codex_plus_core::gateway::activity::snapshot().agents.iter().any(|a| {
            a.agent == "codex" && a.in_flight.is_empty()
                && a.last.as_ref().is_some_and(|r| r.steps.last().is_some_and(|s| s.status == Some(400)))
        }) {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }).await.expect("400 路由记录应在下一次请求前完成");
    let (status, text) = post(port, path, token, &req).await;
    assert_eq!(status, 200, "{text}");
    assert!(text.contains("备用成员"), "{text}");
    assert_eq!(
        good_seen.lock().unwrap()[0].1["model"],
        "glm-5.3",
        "成员不认识的模型换成成员默认模型"
    );
    // 路由动态：最近一次请求先试 bad（502）再由 good 回答，计数里有换过上游和 Agent 收到的错误。
    {
        // 客户端读到 EOF 时，服务端可能尚未返回并 drop InFlight；等待清理完成，
        // 不把客户端收完响应当作服务端清理完成的同步信号。超时仍报错，防止漏清理被掩盖。
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        let activity = loop {
            let activity = codex_plus_core::gateway::activity::snapshot();
            let codex = activity
                .agents
                .iter()
                .find(|agent| agent.agent == "codex")
                .expect("codex 有路由动态");
            if codex.in_flight.is_empty() && codex.last.as_ref().is_some_and(|r| r.result == "answered") {
                break activity;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "响应转发完后应清空正在回答状态，等待 5 秒后仍未清理：{codex:?}"
            );
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        };
        let codex = activity
            .agents
            .iter()
            .find(|agent| agent.agent == "codex")
            .expect("codex 有路由动态");
        let last = codex.last.as_ref().expect("有最近一次记录");
        assert_eq!(last.result, "answered");
        assert_eq!(last.group_id.as_deref(), Some("group"));
        let planned = last
            .planned
            .iter()
            .map(|member| member.relay_id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(planned, vec!["bad", "good"]);
        let steps = last
            .steps
            .iter()
            .map(|step| (step.relay_id.as_str(), step.outcome.as_str(), step.status))
            .collect::<Vec<_>>();
        assert_eq!(
            steps,
            vec![
                ("bad", "failed", Some(502)),
                ("good", "answered", Some(200))
            ]
        );
        assert!(codex.rerouted >= 2, "429 换 Key 与 502 换成员都算换过上游");
        assert!(codex.errors >= 1, "400 原样交给了 Agent");
        assert!(codex.in_flight.is_empty(), "响应转发完后不再显示正在回答");
    }

    let (status, text) = post(port, path, "cpx-gw-codex-wrong", &req).await;
    assert_eq!(status, 401, "{text}");
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["error"]["code"], 401);
    for route in ["/gw/codex/v1/messages", "/gw/codex/v1/chat/completions"] {
        assert_eq!(post(port, route, token, &req).await.0, 404, "{route}");
    }

    // Codex 的公开列表直接验证条目、顺序和去重：错误的额外裸模型不能
    // 借默认组或默认供应商获得伪归属。
    let mut codex_binding = binding("group/group", "cpx-gw-codex-e2e");
    codex_binding.extra_models = vec![
        "deepseek-v4-pro".into(),
        "deepseek-v4-pro".into(),
        "declared-only".into(),
    ];
    gateway.bindings.insert("codex".into(), codex_binding);
    save(&gateway);
    let models = reqwest::Client::new()
        .get(format!("http://127.0.0.1:{port}/gw/codex/v1/models"))
        .header("x-api-key", "cpx-gw-codex-e2e")
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let ids = models["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|model| model["id"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        ids,
        vec!["group/group", "deepseek-v4-pro", "glm-5.3", "declared-only"]
    );
    assert_eq!(ids.iter().filter(|id| **id == "deepseek-v4-pro").count(), 1);

    let mut selected = binding("bad/deepseek-v4-pro", "cpx-gw-codex-e2e");
    selected.default_model_selection = Some(DefaultModelSelection {
        provider_id: "bad".into(),
        upstream_model: "deepseek-v4-pro".into(),
        provider_source: String::new(),
        provider_removed: false,
    });
    let expected = codex_plus_core::gateway::route::codex_binding_models(&gateway, &selected);
    gateway.bindings.insert("codex".into(), selected);
    save(&gateway);
    let selected_models = reqwest::Client::new()
        .get(format!("http://127.0.0.1:{port}/gw/codex/v1/models"))
        .header("x-api-key", "cpx-gw-codex-e2e")
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let selected_ids = selected_models["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|model| model["id"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(selected_ids, expected);
    assert_eq!(selected_ids[0], "bad/deepseek-v4-pro");
    assert_eq!(
        selected_ids
            .iter()
            .filter(|id| **id == "bad/deepseek-v4-pro")
            .count(),
        1
    );
    assert!(!selected_ids.contains(&"deepseek-v4-pro"));
    gateway.bindings.remove("codex");
    save(&gateway);

    // Codex Responses 转到 Chat 上游，仍然返回 Responses 事件流。
    let (chat_base, chat_seen) =
        mock_upstream(vec![(200, "text/event-stream", chat_sse("Codex 你好"))]).await;
    gateway.providers = providers(vec![relay(
        "chatup",
        &chat_base,
        "sk-codex",
        RelayProtocol::ChatCompletions,
        "glm-5.3",
    )]);
    gateway
        .bindings
        .insert("codex".into(), binding("glm-5.3", "cpx-gw-codex-e2e"));
    save(&gateway);
    let response = reqwest::Client::new()
        .post(format!("http://127.0.0.1:{port}/gw/codex/v1/responses"))
        .bearer_auth("cpx-gw-codex-e2e")
        .json(&json!({
            "model": "glm-5.3",
            "stream": true,
            "input": [{ "type": "message", "role": "user", "content": [{ "type": "input_text", "text": "hi" }] }]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status().as_u16(), 200);
    let text = response.text().await.unwrap();
    assert!(text.contains("response.output_text.delta"), "{text}");
    assert!(text.contains("Codex 你好"), "{text}");
    assert!(text.contains("response.completed"), "{text}");
    assert_eq!(chat_seen.lock().unwrap()[0].1["model"], "glm-5.3");

    // —— 8b. ChatGPT 订阅账号：请求整理成 Codex CLI 的样子（system → developer、store:false、只流式），
    //        客户端要非流式时从 response.completed 拼回完整响应 ——
    let completed = json!({ "type": "response.completed", "response": {
        "id": "resp_1", "object": "response", "status": "completed", "model": "gpt-6.1-sol",
        "output": [{ "type": "message", "role": "assistant", "content": [{ "type": "output_text", "text": "订阅回答" }] }],
        "usage": { "input_tokens": 12, "output_tokens": 3, "total_tokens": 15 }
    }});
    let delta = json!({ "type": "response.output_text.delta", "delta": "订阅回答" });
    let exhausted = (429, "application/json", json!({"error":{"code":"usage_limit_reached"}}).to_string());
    let (official_base, official_seen) = mock_upstream_with_hook(vec![
        (
            200,
            "text/event-stream",
            format!("event: response.completed\ndata: {completed}\n\n"),
        ),
        // 订阅后端在回复前后夹带私有事件：Codex 认得，Codex 不认得。
        (
            200,
            "text/event-stream",
            format!(
                "event: codex.rate_limits\ndata: {{\"type\":\"codex.rate_limits\",\"rate_limits\":{{}}}}\n\n\
                 event: response.metadata\ndata: {{\"type\":\"response.metadata\",\"metadata\":{{}}}}\n\n\
                 event: response.output_text.delta\ndata: {delta}\n\n\
                 event: response.completed\ndata: {completed}\n\n"
            ),
        ),
        // subscription_dispatch_guards：停止、只允许订阅、允许 API、在途收紧、另有可用订阅、官方生图。
        exhausted.clone(),
        exhausted.clone(),
        exhausted.clone(),
        exhausted.clone(),
        exhausted.clone(),
        (200, "text/event-stream", format!("event: response.completed\ndata: {completed}\n\n")),
        exhausted,
    ], |_| {
        let store = GatewayStore::default();
        if store.load().unwrap().provider("quota-tightened").is_some() {
            store.update(|gateway| {
                gateway.providers[0].subscription_policy.as_mut().unwrap().on_limit =
                    codex_plus_core::gateway::store::SubscriptionLimitAction::Stop;
                Ok(())
            }).unwrap();
        }
    })
    .await;
    unsafe {
        std::env::set_var(
            "CODEX_PLUS_OFFICIAL_BASE_URL",
            official_base.trim_end_matches("/v1"),
        );
    }
    let mut chatgpt = codex_plus_core::settings::RelayProfile {
        id: "chatgpt".into(),
        name: "ChatGPT Pro".into(),
        relay_mode: codex_plus_core::settings::RelayMode::Official,
        protocol: RelayProtocol::Responses,
        auth_contents: json!({
            "auth_mode": "chatgpt",
            "codex_plus_gateway": true,
            "tokens": { "access_token": "at-official", "refresh_token": "rt", "account_id": "acc-1" }
        })
        .to_string(),
        model_list: "gpt-6.1-sol".into(),
        ..codex_plus_core::settings::RelayProfile::default()
    };
    chatgpt.model = "gpt-6.1-sol".into();
    // Codex 的流式 HTTP 入口在选路阶段就拒绝请求。只有明确达限才返回 usage_limit_reached。
    let mut limited = GatewaySettings {
        providers: providers(vec![chatgpt.clone()]),
        ..Default::default()
    };
    limited.providers[0].relay.name = "ChatGPT · test-account@example.org".into();
    let quota_token = "cpx-gw-codex-quota";
    limited.bindings.insert("codex".into(), binding(&chatgpt.model, quota_token));
    for (limit, status, code) in [
        (0, 429, "usage_limit_reached"),
        (90, 503, "subscription_usage_unavailable"),
    ] {
        limited.providers[0].subscription_policy = Some(codex_plus_core::gateway::store::SubscriptionPolicy {
            default_used_percent_limit: Some(limit),
            unknown_usage: codex_plus_core::gateway::store::SubscriptionUnknownUsage::Block,
            ..Default::default()
        });
        save(&limited);
        let (actual, body) = post(port, "/gw/codex/v1/responses", quota_token, &json!({
            "model": chatgpt.model, "input": "test", "stream": true
        })).await;
        assert_eq!(actual, status);
        let body: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(body["error"]["type"], code);
        assert_eq!(body["error"]["code"], code);
        assert!(!body["error"]["message"].as_str().unwrap().contains("test-account"));
        assert!(official_seen.lock().unwrap().is_empty());
    }
    gateway.providers = providers(vec![chatgpt]);
    gateway
        .bindings
        .insert("codex".into(), binding("gpt-6.1-sol", "cpx-gw-codex-e2e"));
    save(&gateway);
    let response = reqwest::Client::new()
        .post(format!("http://127.0.0.1:{port}/gw/codex/v1/responses"))
        .bearer_auth("cpx-gw-codex-e2e")
        .json(&json!({
            "model": "gpt-6.1-sol",
            "stream": false,
            "temperature": 0.3,
            "instructions": "You are Codex.",
            "input": [
                { "type": "message", "role": "system", "content": [{ "type": "input_text", "text": "系统规则" }] },
                { "type": "message", "role": "user", "content": [{ "type": "input_text", "text": "hi" }] }
            ]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status().as_u16(), 200);
    let text = response.text().await.unwrap();
    assert!(text.contains("订阅回答"), "{text}");
    {
        let seen = official_seen.lock().unwrap();
        let (head, body) = &seen[0];
        let head_lower = head.to_ascii_lowercase();
        assert!(
            head_lower.contains("authorization: bearer at-official"),
            "{head}"
        );
        assert!(head_lower.contains("chatgpt-account-id: acc-1"), "{head}");
        assert!(head_lower.contains("originator: codex_cli_rs"), "{head}");
        assert!(head_lower.contains("user-agent: codex_cli_rs/"), "{head}");
        assert!(head_lower.contains("session-id: "), "{head}");
        assert_eq!(body["store"], false);
        assert_eq!(body["stream"], true);
        assert!(body.get("temperature").is_none());
        let roles = body["input"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["role"].as_str().unwrap_or_default().to_string())
            .collect::<Vec<_>>();
        assert!(!roles.contains(&"system".to_string()), "{roles:?}");
        assert!(roles.contains(&"developer".to_string()), "{roles:?}");
    }
    // Codex 原生客户端应收到响应元数据和限额事件。
    let response = reqwest::Client::new()
        .post(format!("http://127.0.0.1:{port}/gw/codex/v1/responses"))
        .bearer_auth("cpx-gw-codex-e2e")
        .json(&json!({
            "model": "gpt-6.1-sol",
            "stream": true,
            "input": [{ "type": "message", "role": "user", "content": [{ "type": "input_text", "text": "hi" }] }]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status().as_u16(), 200);
    let text = response.text().await.unwrap();
    assert!(text.contains("response.output_text.delta"), "{text}");
    assert!(text.contains("response.completed"), "{text}");
    assert!(text.contains("response.metadata"), "{text}");
    assert!(text.contains("codex.rate_limits"), "{text}");
    Box::pin(subscription_dispatch_guards(port, &official_seen)).await;
    unsafe {
        std::env::remove_var("CODEX_PLUS_OFFICIAL_BASE_URL");
    }

    // —— 8c. ChatGPT API（用 ChatGPT 登录）：直接发 api.openai.com，保留 Agent 自己的指令 ——
    let (api_base, api_seen) = mock_upstream(vec![(
        200,
        "text/event-stream",
        format!("event: response.completed\ndata: {completed}\n\n"),
    )])
    .await;
    let far = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
        + 3_600_000;
    let siwc = RelayProfile {
        id: "chatgpt-api".into(),
        name: "ChatGPT API Plus".into(),
        protocol: RelayProtocol::Responses,
        auth_contents: json!({
            "codex_plus_account": "chatgpt-api",
            "client_id": "app_1",
            "access_token": "siwc-at",
            "refresh_token": "siwc-rt",
            "expires_at_ms": far,
            "api_base": api_base,
        })
        .to_string(),
        model_list: "gpt-6.1-sol".into(),
        model: "gpt-6.1-sol".into(),
        ..RelayProfile::default()
    };
    gateway.providers = providers(vec![siwc]);
    save(&gateway);
    let response = reqwest::Client::new()
        .post(format!("http://127.0.0.1:{port}/gw/codex/v1/responses"))
        .bearer_auth("cpx-gw-codex-e2e")
        .json(&json!({
            "model": "gpt-6.1-sol",
            "stream": false,
            "temperature": 0.3,
            "instructions": "You are Codex.",
            "tools": [{ "type": "code_interpreter" }, { "type": "function", "name": "run" }],
            "input": [
                { "type": "message", "role": "system", "content": [{ "type": "input_text", "text": "系统规则" }] },
                { "type": "message", "role": "user", "content": [{ "type": "input_text", "text": "hi" }] }
            ]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status().as_u16(), 200);
    let text = response.text().await.unwrap();
    assert!(text.contains("订阅回答"), "{text}");
    {
        let seen = api_seen.lock().unwrap();
        let (head, body) = &seen[0];
        let head_lower = head.to_ascii_lowercase();
        assert!(head_lower.starts_with("post /v1/responses"), "{head}");
        assert!(
            head_lower.contains("authorization: bearer siwc-at"),
            "{head}"
        );
        assert!(!head_lower.contains("originator: codex_cli_rs"), "{head}");
        assert_eq!(body["instructions"], "You are Codex.");
        assert_eq!(body["store"], false);
        assert_eq!(body["stream"], true);
        assert!(body.get("temperature").is_none());
        assert_eq!(body["input"][0]["role"], "developer");
        assert_eq!(body["tools"].as_array().unwrap().len(), 1);
    }

    // —— 8d. Codex 以 ChatGPT 官方身份接入：请求带着 Codex 自己的登录先到本地代理（openai_base_url），
    //        经托管的「Codex++ 本地服务」供应商转进网关，再按池路由 ——
    let (codex_base, codex_seen) =
        mock_upstream(vec![(200, "text/event-stream", chat_sse("经网关回答"))]).await;
    gateway.providers = providers(vec![relay(
        "glm",
        &codex_base,
        "sk-glm",
        RelayProtocol::ChatCompletions,
        "glm-5.3",
    )]);
    gateway
        .bindings
        .insert("codex".into(), binding("glm-5.3", "cpx-gw-codex-e2e"));
    save(&gateway);
    let managed = codex_plus_core::gateway::apply::codex_gateway_profile(
        &gateway,
        gateway
            .binding(&codex_plus_core::tools::ToolId::Codex)
            .unwrap(),
        port,
        true,
    )
    .unwrap();
    let mut direct = codex_plus_core::settings::BackendSettings::default();
    direct.relay_profiles_enabled = true;
    direct.relay_profiles = vec![managed];
    direct.active_relay_id = codex_plus_core::gateway::apply::CODEX_GATEWAY_RELAY_ID.into();
    codex_plus_core::settings::SettingsStore::default()
        .save(&direct)
        .unwrap();
    let response = reqwest::Client::new()
        .post(format!("http://127.0.0.1:{port}/v1/responses"))
        .bearer_auth("chatgpt-access-token")
        .header("chatgpt-account-id", "acc-codex")
        .header("session-id", "codex-session-1")
        .json(&json!({
            "model": "glm-5.3",
            "stream": true,
            "instructions": "You are Codex.",
            "input": [{ "type": "message", "role": "user", "content": [{ "type": "input_text", "text": "hi" }] }]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status().as_u16(), 200);
    let text = response.text().await.unwrap();
    assert!(text.contains("经网关回答"), "{text}");
    assert!(text.contains("response.completed"), "{text}");
    {
        let seen = codex_seen.lock().unwrap();
        let (head, body) = &seen[0];
        assert!(
            head.to_ascii_lowercase()
                .contains("authorization: bearer sk-glm"),
            "{head}"
        );
        assert!(
            !head.contains("chatgpt-access-token"),
            "Codex 的登录凭据不外传给池里的供应商：{head}"
        );
        assert_eq!(body["model"], "glm-5.3");
    }
    // 本地代理这一跳不另记日志：只有网关那一条（带 agent）。
    for _ in 0..50 {
        if codex_plus_core::request_log::read_request_logs(100)
            .unwrap_or_default()
            .into_iter()
            .any(|entry| entry.thread_id.as_deref() == Some("codex-session-1"))
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let codex_entries = codex_plus_core::request_log::read_request_logs(100)
        .unwrap_or_default()
        .into_iter()
        .filter(|entry| entry.thread_id.as_deref() == Some("codex-session-1"))
        .collect::<Vec<_>>();
    assert_eq!(codex_entries.len(), 1, "{codex_entries:?}");
    assert_eq!(codex_entries[0].agent.as_deref(), Some("codex"));
    // #3318：Codex（Responses）经网关的请求也记下上游真正发出的时刻，详情里才有「转发前耗时」。
    let upstream_started = codex_entries[0]
        .upstream_started_at_ms
        .expect("Codex 经网关的请求要记上游发出时刻");
    assert!(upstream_started >= codex_entries[0].started_at_ms, "{codex_entries:?}");

    Box::pin(concurrent_large_codex_requests(port, &gateway)).await;
    Box::pin(repeated_compaction_roundtrips(port, &gateway)).await;

    // —— 8d2. #2783、#4076：向 Responses 上游透传允许的 Codex 身份头，过滤窗口、安装和请求 ID，
    //         直接访问网关、以 ChatGPT 身份经本地代理转进网关两条路都一样 ——
    let codex_ua = "codex_cli_rs/0.165.0 (Windows 10.0.26100; x86_64) WindowsTerminal";
    let responses_json = json!({
        "id": "resp_e2e", "object": "response", "status": "completed", "model": "gpt-up",
        "output": [{ "type": "message", "role": "assistant", "content": [{ "type": "output_text", "text": "ok" }] }]
    })
    .to_string();
    let (identity_base, identity_seen) =
        mock_upstream(vec![(200, "application/json", responses_json)]).await;
    gateway.providers = providers(vec![relay(
        "sub2api",
        &identity_base,
        "sk-sub2api",
        RelayProtocol::Responses,
        "glm-5.3",
    )]);
    save(&gateway);
    let codex_body = json!({
        "model": "glm-5.3",
        "instructions": "You are Codex.",
        "input": [{ "type": "message", "role": "user", "content": [{ "type": "input_text", "text": "hi" }] }]
    });
    for (url, auth) in [
        (
            format!("http://127.0.0.1:{port}/gw/codex/v1/responses"),
            "cpx-gw-codex-e2e",
        ),
        (
            format!("http://127.0.0.1:{port}/v1/responses"),
            "chatgpt-access-token",
        ),
    ] {
        let response = reqwest::Client::new()
            .post(&url)
            .bearer_auth(auth)
            .header("user-agent", codex_ua)
            .header("originator", "codex_cli_rs")
            .header("x-codex-window-id", "win-2783:0")
            .header("x-codex-installation-id", "installation-4076")
            .header("x-client-request-id", "request-4076")
            .header("x-codex-turn-metadata", "{\"turn_id\":\"t-2783\"}")
            .header("x-codex-beta-features", "remote_compaction_v2")
            .header("x-codex-turn-state", "sticky-from-elsewhere")
            .header("cookie", "secret=1")
            .header("session-id", "codex-session-2783")
            .json(&codex_body)
            .send()
            .await
            .unwrap();
        let status = response.status().as_u16();
        let response_body = response.text().await.unwrap();
        assert_eq!(status, 200, "{url}: {response_body}");
        let seen = identity_seen.lock().unwrap();
        let (head, _) = seen.last().unwrap();
        let head = head.to_ascii_lowercase();
        for expected in [
            format!("user-agent: {}", codex_ua.to_ascii_lowercase()),
            "originator: codex_cli_rs".to_string(),
            "x-codex-turn-metadata: {\"turn_id\":\"t-2783\"}".to_string(),
            "x-codex-beta-features: remote_compaction_v2".to_string(),
            "session-id: codex-session-2783".to_string(),
            "authorization: bearer sk-sub2api".to_string(),
        ] {
            assert!(head.contains(&expected), "{url} 缺 {expected}：{head}");
        }
        for leaked in [
            "x-codex-window-id:",
            "x-codex-installation-id:",
            "x-client-request-id:",
            "x-codex-turn-state",
            "cookie:",
            "cpx-gw-codex-e2e",
            "chatgpt-access-token",
        ] {
            assert!(!head.contains(leaked), "{url} 不该带 {leaked}：{head}");
        }
        assert_eq!(head.matches("originator:").count(), 1, "{head}");
    }
    assert_eq!(identity_seen.lock().unwrap().len(), 2);
    assert!(
        state_dir
            .path()
            .join("gateway-subagent-models.sqlite")
            .is_file()
    );

    let saved_gateway = gateway.clone();
    let fake_response = json!({
        "id": "resp_inheritance", "object": "response", "status": "completed",
        "model": "gpt-6.1-sol", "output": []
    })
    .to_string();
    let (first_base, first_seen) =
        mock_upstream(vec![(200, "application/json", fake_response.clone())]).await;
    let (second_base, second_seen) =
        mock_upstream(vec![(200, "application/json", fake_response)]).await;
    gateway.providers = providers(vec![
        relay(
            "inherit-a",
            &first_base,
            "fake-a",
            RelayProtocol::Responses,
            "gpt-6.1-sol\ngpt-6.1-terra",
        ),
        relay(
            "inherit-b",
            &second_base,
            "fake-b",
            RelayProtocol::Responses,
            "gpt-6.1-sol\ngpt-6.1-terra",
        ),
    ]);
    gateway.bindings.get_mut("codex").unwrap().model = "inherit-a/gpt-6.1-sol".into();
    save(&gateway);
    for (index, (url, auth)) in [
        (
            format!("http://127.0.0.1:{port}/gw/codex/v1/responses"),
            "cpx-gw-codex-e2e",
        ),
        (
            format!("http://127.0.0.1:{port}/v1/responses"),
            "chatgpt-access-token",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let parent = format!("inherit-parent-{index}");
        let child = format!("inherit-child-{index}");
        for (thread, model, parent_thread) in [
            (parent.as_str(), "inherit-b/gpt-6.1-terra", None),
            (child.as_str(), "gpt-6.1-sol", Some(parent.as_str())),
        ] {
            let metadata = json!({"thread_id":thread,"turn_id":"turn", "parent_thread_id":parent_thread.unwrap_or(""), "parent_turn_id":if parent_thread.is_some() { "turn" } else { "" }});
            let mut request = reqwest::Client::new()
                .post(&url)
                .bearer_auth(auth)
                .header("session-id", thread)
                .header("x-codex-turn-metadata", metadata.to_string())
                .json(&json!({"model":model,"input":[]}));
            if let Some(parent_thread) = parent_thread {
                request = request
                    .header("x-codex-parent-thread-id", parent_thread)
                    .header("x-openai-subagent", "collab_spawn");
            }
            let response = request.send().await.unwrap();
            let status = response.status();
            let body = response.text().await.unwrap();
            assert_eq!(status.as_u16(), 200, "{url}: {body}");
        }
    }
    assert!(first_seen.lock().unwrap().is_empty());
    {
        let seen = second_seen.lock().unwrap();
        assert_eq!(seen.len(), 4);
        assert!(
            seen.iter()
                .all(|(_, body)| body["model"] == "gpt-6.1-terra")
        );
    }
    let explicit_response = reqwest::Client::new()
        .post(format!("http://127.0.0.1:{port}/gw/codex/v1/responses"))
        .bearer_auth("cpx-gw-codex-e2e")
        .header("session-id", "explicit-child")
        .header("x-codex-parent-thread-id", "inherit-parent-0")
        .header("x-codex-turn-metadata", json!({"thread_id":"explicit-child","turn_id":"turn","parent_thread_id":"inherit-parent-0","parent_turn_id":"turn"}).to_string())
        .json(&json!({"model":"inherit-a/gpt-6.1-sol","input":[]}))
        .send().await.unwrap();
    assert_eq!(explicit_response.status().as_u16(), 200);
    assert_eq!(
        first_seen.lock().unwrap().last().unwrap().1["model"],
        "gpt-6.1-sol"
    );
    gateway.groups = vec![GatewayGroup {
        id: "inherit-group".into(),
        name: "inherit-group".into(),
        mode: GroupMode::Manual,
        members: vec![
            GroupMember {
                model: "inherit-a/gpt-6.1-sol".into(),
                weight: 1,
            },
            GroupMember {
                model: "inherit-b/gpt-6.1-terra".into(),
                weight: 1,
            },
        ],
        pick: "inherit-b/gpt-6.1-terra".into(),
        ..Default::default()
    }];
    save(&gateway);
    for (thread, model, parent) in [
        ("group-parent", "group/inherit-group", None),
        ("group-child", "gpt-6.1-sol", Some("group-parent")),
    ] {
        if parent.is_some() {
            gateway.groups[0].pick = "inherit-a/gpt-6.1-sol".into();
            save(&gateway);
        }
        let metadata = json!({"thread_id":thread,"turn_id":"turn", "parent_thread_id":parent.unwrap_or(""), "parent_turn_id":if parent.is_some() { "turn" } else { "" }});
        let mut request = reqwest::Client::new()
            .post(format!("http://127.0.0.1:{port}/gw/codex/v1/responses"))
            .bearer_auth("cpx-gw-codex-e2e")
            .header("session-id", thread)
            .header("x-codex-turn-metadata", metadata.to_string())
            .json(&json!({"model":model,"input":[]}));
        if let Some(parent) = parent {
            request = request
                .header("x-codex-parent-thread-id", parent)
                .header("x-openai-subagent", "collab_spawn");
        }
        let response = request.send().await.unwrap();
        let status = response.status();
        let body = response.text().await.unwrap();
        assert_eq!(status.as_u16(), 200, "{thread}: {body}");
    }
    assert_eq!(first_seen.lock().unwrap().len(), 2);
    assert_eq!(second_seen.lock().unwrap().len(), 5);
    assert_eq!(
        first_seen.lock().unwrap().last().unwrap().1["model"],
        "gpt-6.1-sol"
    );
    assert_eq!(
        second_seen.lock().unwrap().last().unwrap().1["model"],
        "gpt-6.1-terra"
    );
    gateway = saved_gateway;
    save(&gateway);

    // —— 8e. 生图：自动选池里的生图模型，第一家 5xx 换下一家，请求里的模型名换成那一家的 ——
    let (bad_base, _) = mock_upstream(vec![(
        500,
        "application/json",
        "{\"error\":\"boom\"}".to_string(),
    )])
    .await;
    let (image_base, image_seen) = mock_upstream(vec![(
        200,
        "application/json",
        json!({ "data": [{ "b64_json": "AAAA" }] }).to_string(),
    )])
    .await;
    gateway.providers = providers(vec![
        relay(
            "chatonly",
            &chat_base,
            "sk-chat",
            RelayProtocol::ChatCompletions,
            "glm-5.3",
        ),
        relay(
            "bad",
            &bad_base,
            "sk-bad",
            RelayProtocol::Responses,
            "gpt-image-1",
        ),
        relay(
            "painter",
            &image_base,
            "sk-paint",
            RelayProtocol::Responses,
            "flux-1-schnell",
        ),
    ]);
    save(&gateway);
    let response = reqwest::Client::new()
        .post(format!(
            "http://127.0.0.1:{port}/gw/codex/v1/images/generations"
        ))
        .bearer_auth("cpx-gw-codex-e2e")
        .json(&json!({ "model": "gpt-image-2", "prompt": "a cat" }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status().as_u16(), 200);
    assert!(response.text().await.unwrap().contains("AAAA"));
    {
        let seen = image_seen.lock().unwrap();
        let (head, body) = &seen[0];
        assert!(head.starts_with("POST /v1/images/generations"), "{head}");
        assert!(
            head.to_ascii_lowercase()
                .contains("authorization: bearer sk-paint"),
            "{head}"
        );
        assert_eq!(body["model"], "flux-1-schnell");
        assert_eq!(body["prompt"], "a cat");
    }
    // 生图也记进请求日志：类型、Agent、最后回答的那家、试了几家。
    let mut image_entry = None;
    for _ in 0..40 {
        let log =
            std::fs::read_to_string(state_dir.path().join("request-log.jsonl")).unwrap_or_default();
        image_entry = log
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .find(|entry| {
                entry["model"] == "gpt-image-2"
                    && (entry["wire_api"] == "imageGenerations" || entry["wireApi"] == "imageGenerations")
            });
        if image_entry.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let image_entry = image_entry.expect("生图请求要记进请求日志");
    let field = |snake: &str, camel: &str| {
        image_entry
            .get(snake)
            .or_else(|| image_entry.get(camel))
            .cloned()
            .unwrap_or(Value::Null)
    };
    assert_eq!(field("agent", "agent"), "codex");
    assert_eq!(field("relay_id", "relayId"), "painter");
    assert_eq!(field("attempts", "attempts"), 2);
    assert_eq!(field("success", "success"), true);
    // 关掉生图：直接报错，不发给上游。
    gateway.image_models.insert("codex".into(), "off".into());
    save(&gateway);
    let response = reqwest::Client::new()
        .post(format!(
            "http://127.0.0.1:{port}/gw/codex/v1/images/generations"
        ))
        .bearer_auth("cpx-gw-codex-e2e")
        .json(&json!({ "prompt": "a cat" }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status().as_u16(), 400);
    assert!(response.text().await.unwrap().contains("生图已关闭"));
    gateway.image_models.clear();

    // Codex 以 ChatGPT 身份接入（8d 里 Codex 的供应商已是网关托管的那个）：它的生图请求打到本地代理的
    // `/v1/images/generations`，也要按 Codex 的生图模型走网关，不能按直连转回本地代理自己。
    // 同时回归 #3907：Grok Imagine 等上游成功返回缺少顶层整数 `created` 或 `created: null` 时，
    // 网关应统一补齐 Unix 秒整数（即使关闭图片链接转图片数据也生效），已有整数则原样保留。
    let (codex_image_base, codex_image_seen) = mock_upstream(vec![
        (
            200,
            "application/json",
            json!({ "data": [{ "b64_json": "BBBB" }], "usage": { "total_tokens": 5 } }).to_string(),
        ),
        (
            200,
            "application/json",
            json!({ "created": null, "data": [{ "b64_json": "CCCC" }] }).to_string(),
        ),
        (
            200,
            "application/json",
            json!({ "created": 1700000123, "data": [{ "b64_json": "DDDD" }] }).to_string(),
        ),
    ])
    .await;
    gateway.providers = providers(vec![
        relay(
            "chatonly",
            &chat_base,
            "sk-chat",
            RelayProtocol::ChatCompletions,
            "glm-5.3",
        ),
        relay(
            "painter",
            &codex_image_base,
            "sk-paint",
            RelayProtocol::Responses,
            "gpt-image-2",
        ),
    ]);
    save(&gateway);
    let response = reqwest::Client::new()
        .post(format!("http://127.0.0.1:{port}/v1/images/generations"))
        .bearer_auth("chatgpt-access-token")
        .json(&json!({ "model": "gpt-image-2", "prompt": "a cat" }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status().as_u16(), 200);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["data"][0]["b64_json"], "BBBB");
    assert!(
        body["created"].as_u64().is_some_and(|ts| ts > 0),
        "缺少 created 的成功生图 JSON 响应应补齐 Unix 秒整数：{body}"
    );
    {
        let seen = codex_image_seen.lock().unwrap();
        let (head, body) = &seen[0];
        assert!(head.starts_with("POST /v1/images/generations"), "{head}");
        assert!(
            head.to_ascii_lowercase()
                .contains("authorization: bearer sk-paint"),
            "{head}"
        );
        assert_eq!(body["model"], "gpt-image-2");
    }
    // 关闭 inline_image_urls 且上游返回 created: null 时同样补齐整数 created。
    gateway.image_keep_urls = vec!["codex".into()];
    save(&gateway);
    let response = reqwest::Client::new()
        .post(format!("http://127.0.0.1:{port}/v1/images/generations"))
        .bearer_auth("chatgpt-access-token")
        .json(&json!({ "model": "gpt-image-2", "prompt": "a dog" }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status().as_u16(), 200);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["data"][0]["b64_json"], "CCCC");
    assert!(
        body["created"].as_u64().is_some_and(|ts| ts > 0),
        "created 为 null 且关闭 URL 内联时仍应补齐 Unix 秒整数：{body}"
    );
    // 已有合法整数 created 时原样保留。
    let response = reqwest::Client::new()
        .post(format!("http://127.0.0.1:{port}/v1/images/generations"))
        .bearer_auth("chatgpt-access-token")
        .json(&json!({ "model": "gpt-image-2", "prompt": "a bird" }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status().as_u16(), 200);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["data"][0]["b64_json"], "DDDD");
    assert_eq!(body["created"], 1700000123);
    Box::pin(image_credential_guards(port)).await;
    gateway.image_keep_urls.clear();
    save(&gateway);

    // 关闭 Codex 绑定后，已知路径返回 503。
    gateway.bindings.get_mut("codex").unwrap().enabled = false;
    save(&gateway);
    assert_eq!(post(port, path, token, &req).await.0, 503);

    // #3072: an unavailable, previously advertised model must not reach the default upstream.
    let (generic_base, generic_seen) = mock_upstream(vec![(
        200, "text/event-stream", chat_sse("default model reply"),
    )]).await;
    gateway.providers = providers(vec![relay(
        "default", &generic_base, "synthetic-default", RelayProtocol::ChatCompletions, "deepseek-v4-pro",
    )]);
    let (added_base, added_seen) = mock_upstream(vec![(
        200, "text/event-stream", chat_sse("added model reply"),
    )]).await;
    gateway.providers.extend(providers(vec![relay(
        "added", &added_base, "synthetic-added", RelayProtocol::ChatCompletions, "new-model",
    )]));
    let mut codex_binding = binding("deepseek-v4-pro", token);
    codex_binding.extra_models.push("added/private-model".into());
    gateway.bindings.insert("codex".into(), codex_binding);
    save(&gateway);
    assert_eq!(post(port, path, token, &request("new-model")).await.0, 200);
    assert_eq!(post(port, path, token, &request("added/private-model")).await.0, 200);
    assert_eq!(added_seen.lock().unwrap().last().unwrap().1["model"], "private-model");
    let generic_count = generic_seen.lock().unwrap().len();
    let mut added_count = 2;
    for delete in [false, true] {
        if delete {
            codex_plus_core::gateway::apply::delete_provider(&store, "added").unwrap();
        } else {
            codex_plus_core::gateway::apply::set_provider_enabled(&store, "added", false).unwrap();
        }
        for model in ["new-model", "added/private-model"] {
            let (status, text) = post(port, path, token, &request(model)).await;
            assert_eq!(status, 400, "{model}: {text}");
            let error: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(error["error"]["code"], "model_not_found");
            assert!(text.contains("请重新选择模型"), "{model}: {text}");
        }
        assert_eq!(generic_seen.lock().unwrap().len(), generic_count);
        assert_eq!(added_seen.lock().unwrap().len(), added_count);
        if !delete {
            codex_plus_core::gateway::apply::set_provider_enabled(&store, "added", true).unwrap();
            assert_eq!(post(port, path, token, &request("new-model")).await.0, 200);
            added_count += 1;
            assert_eq!(added_seen.lock().unwrap().len(), added_count);
        }
    }
    assert_eq!(post(port, path, token, &request("unrecognized-model")).await.0, 200);
    assert_eq!(generic_seen.lock().unwrap().last().unwrap().1["model"], "deepseek-v4-pro");

    // #3830：非 ASCII 供应商/模型组经 Codex /v1/models 暴露纯 ASCII 传输标识，
    // 附带 x-codex-routing-hint 请求头发起预热（generate: false）、普通会话与远程压缩
    // (/responses/compact) 均能准确还原并路由到目标上游。
    let compact_json = serde_json::to_string(&json!({
        "id": "resp_compact_3830",
        "object": "response.compaction",
        "output": [{"type": "compaction", "id": "cmp_3830", "encrypted_content": "enc_3830"}]
    }))
    .unwrap();
    let (non_ascii_base, non_ascii_seen) = mock_upstream(vec![
        (200, "text/event-stream", chat_sse("prewarm ok")),
        (200, "text/event-stream", chat_sse("turn ok")),
        (200, "application/json", compact_json),
    ])
    .await;
    let mut non_ascii_relay = relay(
        "catalog(本地分组)",
        &non_ascii_base,
        "synthetic-non-ascii",
        RelayProtocol::Responses,
        "model-name",
    );
    non_ascii_relay.name = "catalog(本地分组)".into();
    let mut other_relay = relay(
        "ascii-peer",
        &generic_base,
        "synthetic-ascii-peer",
        RelayProtocol::Responses,
        "model-name",
    );
    other_relay.name = "ASCII Peer".into();
    gateway.providers.extend(providers(vec![non_ascii_relay, other_relay]));
    gateway.groups.push(GatewayGroup {
        id: "本地分组".into(),
        name: "本地分组".into(),
        mode: GroupMode::InOrder,
        members: vec![GroupMember {
            model: "catalog(本地分组)/model-name".into(),
            weight: 1,
        }],
        ..GatewayGroup::default()
    });
    let non_ascii_binding = binding("catalog(本地分组)/model-name", token);
    gateway.bindings.insert("codex".into(), non_ascii_binding);
    save(&gateway);

    let codex_models = reqwest::Client::new()
        .get(format!("http://127.0.0.1:{port}/gw/codex/v1/models"))
        .header("x-api-key", token)
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let codex_ids: Vec<String> = codex_models["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_str().unwrap().to_string())
        .collect();
    for id in &codex_ids {
        let hv = reqwest::header::HeaderValue::from_str(id).unwrap();
        assert_eq!(hv.to_str().unwrap(), id, "Codex /v1/models 返回非 ASCII id: {id}");
    }
    let transport_provider = codex_plus_core::gateway::route::codex_transport_model("catalog(本地分组)/model-name");
    let transport_group = codex_plus_core::gateway::route::codex_transport_model("group/本地分组");
    assert!(codex_ids.contains(&transport_provider), "{codex_ids:?}");
    assert!(codex_ids.contains(&transport_group), "{codex_ids:?}");

    let client = reqwest::Client::new();
    // 1) 预热风格请求（generate: false）+ x-codex-routing-hint 请求头
    let prewarm = client
        .post(format!("http://127.0.0.1:{port}/gw/codex/v1/responses"))
        .header("x-api-key", token)
        .header("x-codex-routing-hint", &transport_provider)
        .json(&json!({
            "model": transport_provider,
            "generate": false,
            "stream": true,
            "input": []
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(prewarm.status(), 200);
    let _ = prewarm.text().await.unwrap();

    // 2) 普通会话请求（通过中文模型组传输别名）+ x-codex-routing-hint 请求头
    let turn = client
        .post(format!("http://127.0.0.1:{port}/gw/codex/v1/responses"))
        .header("x-api-key", token)
        .header("x-codex-routing-hint", &transport_group)
        .json(&json!({
            "model": transport_group,
            "stream": true,
            "input": [{"role": "user", "content": "hi"}]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(turn.status(), 200);
    let _ = turn.text().await.unwrap();

    // 3) 远程压缩请求（/responses/compact）+ x-codex-routing-hint 请求头
    let compact = client
        .post(format!("http://127.0.0.1:{port}/gw/codex/v1/responses/compact"))
        .header("x-api-key", token)
        .header("x-codex-routing-hint", &transport_provider)
        .json(&json!({
            "model": transport_provider,
            "input": [{"role": "user", "content": "summarize"}]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(compact.status(), 200);
    let _ = compact.text().await.unwrap();

    {
        let recorded = non_ascii_seen.lock().unwrap();
        assert_eq!(recorded.len(), 3, "预热、普通会话和压缩都应命中中文供应商上游");
        assert!(recorded[0].0.contains("POST /v1/responses "));
        assert_eq!(recorded[0].1["model"], "model-name");
        assert!(recorded[1].0.contains("POST /v1/responses "));
        assert_eq!(recorded[1].1["model"], "model-name");
        assert!(recorded[2].0.contains("POST /v1/responses/compact "));
        assert_eq!(recorded[2].1["model"], "model-name");
    }

    codex_title_routing(port, path, token).await;
    stop_during_helper_replacement(port);
    });
}

fn stop_during_helper_replacement(old_port: u16) {
    use codex_plus_core::resident_helper::{
        ensure_resident_helper, resident_helper_port, stop_resident_helper,
    };
    use std::time::{Duration, Instant};

    // 占住新端口，让换端口停在绑定重试阶段。旧实现会看到空槽就返回，
    // 此时释放端口，尚在重试的 ensure 就能在 stop 返回后重新启动服务。
    assert_eq!(resident_helper_port(), Some(old_port));
    let occupied = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = occupied.local_addr().unwrap().port();
    let replacing = std::thread::spawn(move || ensure_resident_helper(port));
    let deadline = Instant::now() + Duration::from_secs(5);
    while resident_helper_port() == Some(old_port) {
        assert!(Instant::now() < deadline, "未进入换端口阶段");
        std::thread::sleep(Duration::from_millis(5));
    }
    stop_resident_helper();
    drop(occupied);
    let result = replacing.join().unwrap();
    assert_eq!(resident_helper_port(), None, "停止返回后 helper 又启动了");
    assert!(result.is_err(), "换端口时应仍被占用");
}

/// #3696：Codex 的起名请求可转到 Messages 供应商，客户端入口仍只接受 Codex Responses。
async fn codex_title_routing(port: u16, path: &str, token: &str) {
    let responses = ["title-model", "chat-model"].map(|model| {
        let message = json!({
            "id": "msg_title", "type": "message", "role": "assistant", "model": model,
            "content": [{"type": "text", "text": r#"{"description":"修复登录"}"#}],
            "stop_reason": "end_turn", "usage": {"input_tokens": 20, "output_tokens": 5}
        });
        (200, "application/json", message.to_string())
    });
    let (base, seen) = mock_upstream(responses.into()).await;
    let mut gateway = GatewaySettings::default();
    gateway.providers = providers(vec![relay(
        "messages", &base, "synthetic-key", RelayProtocol::AnthropicMessages, "chat-model\ntitle-model",
    )]);
    let mut codex = binding("chat-model", token);
    codex.title_model = "messages/title-model".into();
    gateway.bindings.insert("codex".into(), codex);
    save(&gateway);

    let schema = json!({
        "type": "object", "properties": {"description": {"type": "string"}},
        "required": ["description"], "additionalProperties": false
    });
    let mut turn = json!({
        "model": "chat-model", "stream": false,
        "input": [{"role": "user", "content": "请概括这段对话"}],
        "client_metadata": {"x-codex-turn-metadata": {"thread_source": "thread_description"}},
        "tools": [{"type": "function", "name": "lookup_task", "parameters": {"type": "object", "properties": {}}}],
        "tool_choice": "auto",
        "text": {"format": {"type": "json_schema", "name": "metadata", "schema": schema}}
    });
    for route in ["/gw/claude/v1/messages", "/gw/codex/v1/messages"] {
        assert_eq!(post(port, route, token, &turn).await.0, 404, "{route}");
    }
    let (status, text) = post(port, path, token, &turn).await;
    assert_eq!(status, 200, "{text}");
    assert!(text.contains("修复登录"), "{text}");

    // 只改元数据，普通对话使用同一格式时仍应走原模型。
    turn["client_metadata"] = json!({"x-codex-turn-metadata": {"turn_trigger": "composer"}});
    let (status, text) = post(port, path, token, &turn).await;
    assert_eq!(status, 200, "{text}");

    let requests = seen.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].1["model"], "title-model");
    assert_eq!(requests[1].1["model"], "chat-model");
    // 经由网关转换成 Messages 时，只有无状态起名请求应丢弃默认工具。
    assert!(requests[0].1.get("tools").is_none());
    assert!(requests[0].1.get("tool_choice").is_none());
    assert_eq!(requests[1].1["tools"][0]["name"], "lookup_task");
    for (head, body) in requests.iter() {
        assert!(head.starts_with("POST /v1/messages "), "{head}");
        // 默认开启提示缓存，system 以内容块传送。
        let system = body["system"][0]["text"].as_str().unwrap();
        assert_eq!(system.matches(&schema.to_string()).count(), 1, "{system}");
    }
}

/// 测试不许碰用户的真实目录：main 之前进家目录沙箱（见 `codex_plus_core::test_sandbox`）。
#[ctor::ctor]
fn enter_test_sandbox() {
    codex_plus_core::test_sandbox::enter();
}
