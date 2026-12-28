//! Lite 本地网关只接受 Codex 客户端。
//!
//! Codex 可选直连或接入本地 helper 的 `/gw/codex/...`，由绑定选择上游。
//! 复用 Codex 代理已有的协议转换、官方登录与请求日志，并支持多 Key 轮换与模型组。
//!
//! - [`store`]：`gateway.json`，各 Agent 的绑定；[`codex_link`]：Codex 直连供应商在共享供应商里的引用（不复制，连接资料现取）；
//! - [`route`]：绑定 → 模型 → 候选上游；
//! - [`key_pool`]：多 Key 冷却与熔断；[`accounts`]：在网关里登录订阅账号；
//! - [`subscriptions`]：私有接口订阅（Cursor、Kiro 等）包成本地 Chat Completions 上游（`/sub/<供应商>`）；
//! - [`quota`]：订阅账号的剩余额度（[`coding_plan`]：OpenCode Go、Command Code 等 API Key 套餐）；[`speed`]：各上游的响应速度（模型组「额度优先」「速度优先」用）；
//! - [`activity`]：路由动态（最近一次请求怎么走的、计数），供界面实时展示；
//! - [`images`]：生图请求（`/images/generations`、`/images/edits`）发给哪家；
//! - [`model_sync`]：重新拉上游模型、补公开价格、定期检查新模型；
//! - [`meta_sync`]：从上游 `/models` 的元数据同步上下文窗口和思考等级（先列差异，确认后写入）；
//! - [`usage`]：按天汇总的用量统计；[`balance`]：供应商余额；
//! - [`compaction_model`]：Codex 的上下文压缩请求改发到单独指定的压缩模型，失败回退原模型；
//! - [`pipeline`]：候选循环；[`probe`]：共享供应商的「测试」（单发一条短请求，不计入路由与统计）；
//! - [`provider_headers`]：共享供应商的自定义请求头（敏感值打码、换站点不沿用凭据）；
//! - [`anthropic_inbound`]：协议代理与上游兼容所需的模型参数和消息处理；
//! - [`server`]：Codex HTTP 入口；
//! - [`apply`]：开启和关闭时改写 Codex 配置；[`restore`]：接入前配置的存档与断开时的还原；
//! - [`own_models`]：Agent 自带的模型（不经网关直连厂商），选中即断开网关。

pub mod accounts;
pub mod activity;
pub mod anthropic_inbound;
pub mod apply;
pub mod balance;
pub mod capture;
pub mod chat_outbound;
pub mod chatgpt_backend;
pub mod codex_link;
pub mod coding_plan;
pub mod compaction_model;
pub mod connection_generation;
mod copilot_auto;
pub mod credentials;
pub mod diagnostics;
pub mod disconnect_preview;
pub mod drift;
pub mod dynamic_route;
pub mod fingerprint;
pub mod images;
#[cfg(any(windows, test))]
pub(crate) mod native_images;
pub mod key_pool;
pub mod meta_sync;
pub mod model_sync;
pub mod native_models;
pub mod opencode;
pub mod otlp;
pub mod own_models;
pub mod pipeline;
pub mod probe;
pub mod provider_headers;
pub mod quota;
pub mod quota_history;
pub mod quota_value;
pub mod redaction;
pub mod reset_credits;
pub mod restore;
mod responses_files;
mod responses_output;
pub use responses_files::set_default_upload_provider;
pub mod route;
pub mod server;
pub mod speed;
pub mod store;
mod subagent_models;
pub mod subscriptions;
pub mod tool_compress;
pub mod usage;

/// OpenAI / Copilot 的 `/responses` 要求 `max_output_tokens >= 16`，
/// 而 Anthropic / Chat / Gemini 客户端允许更小的值（Claude Code 切模型探活就发 `max_tokens: 1`）。
pub const RESPONSES_MIN_MAX_OUTPUT_TOKENS: u64 = 16;

/// 转成 Responses 请求时的 `max_output_tokens`：不足下限的抬到下限，避免上游 400。
pub fn responses_max_output_tokens(requested: u64) -> u64 {
    requested.max(RESPONSES_MIN_MAX_OUTPUT_TOKENS)
}

/// helper 收到的路径是否归网关处理。
pub fn is_gateway_path(path: &str) -> bool {
    path == "/gw" || path.starts_with("/gw/")
}

/// 有 Agent 开着网关模式时，常驻 helper 必须一直在跑。
pub fn needs_helper() -> bool {
    store::GatewayStore::default()
        .load()
        .is_ok_and(|settings| settings.any_enabled())
}
