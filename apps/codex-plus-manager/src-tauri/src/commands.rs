use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use codex_plus_core::models::{DeleteResult, SessionRef};
use codex_plus_core::relay_environment::RelayEnvironmentReport;
use codex_plus_core::session_retention::SessionRetentionPolicy;
use codex_plus_core::session_sources::{
    SessionSourceRule, session_source_rules_revision, validate_session_source_rules,
    validate_source_group_key,
};
use codex_plus_core::settings::{
    BackendSettings, RelayMode, RelayProfile, RelayProtocol, RelaySessionProvider, SettingsStore,
    normalize_provider_sync_provider_list,
};
use codex_plus_core::status::{LaunchStatus, StatusStore};
use codex_plus_core::user_scripts::UserScriptManager;
use codex_plus_data::{RetentionStateStore, UndoInspection, UndoPartInspection, UndoStatus};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::Emitter;

use crate::gateway_commands;
use crate::install::{self, InstallActionResult};
use crate::session_retention::{self, SessionRetentionStatusPayload};

// 扫描快照仅驻留后端内存，不接受前端指定磁盘路径，不开放给扩展路由。
static AGENT_CACHE_PLAN: OnceLock<Mutex<Option<codex_plus_core::agent_cache::CachePlan>>> =
    OnceLock::new();

#[tauri::command]
pub fn dictation_local_model_status() -> Value {
    codex_plus_core::dictation::local_model_status()
}

/// 只注册为管理器命令，不开放给用户脚本或公开 HTTP 路由。
#[tauri::command]
pub async fn download_dictation_local_model() -> CommandResult<Value> {
    match codex_plus_core::dictation::prepare_local_model().await {
        Ok(state) => ok("本地 SenseVoice 模型下载并校验完成。", state),
        Err(error) => failed(&error.message, json!({})),
    }
}

#[tauri::command]
pub fn load_global_dictation_hotkey() -> CommandResult<Value> {
    ok(
        "全局听写热键设置已读取。",
        serde_json::to_value(codex_plus_core::global_dictation::load_config())
            .unwrap_or_else(|_| json!({})),
    )
}

#[tauri::command]
pub fn set_global_dictation_hotkey(enabled: bool, hotkey: String) -> CommandResult<Value> {
    let config = codex_plus_core::global_dictation::GlobalDictationConfig {
        enabled,
        hotkey: hotkey.trim().to_string(),
    };
    match crate::global_dictation::save_and_apply_config(&config) {
        Ok(()) => ok(
            if enabled {
                "全局听写热键已开启。"
            } else {
                "全局听写热键已关闭。"
            },
            serde_json::to_value(config).unwrap_or_else(|_| json!({})),
        ),
        Err(error) => failed(
            &format!("更新全局听写热键失败：{error:#}"),
            serde_json::to_value(codex_plus_core::global_dictation::load_config())
                .unwrap_or_else(|_| json!({})),
        ),
    }
}

#[tauri::command]
pub async fn scan_agent_cache() -> CommandResult<Value> {
    let result = tauri::async_runtime::spawn_blocking(|| -> anyhow::Result<Value> {
        let mut slot = AGENT_CACHE_PLAN
            .get_or_init(|| Mutex::new(None))
            .lock()
            .map_err(|_| anyhow::anyhow!("缓存扫描状态不可用"))?;
        *slot = None;
        let plan = codex_plus_core::agent_cache::scan_default_with_backups(
            codex_plus_data::BackupStore::visit_expired_backups,
        )?;
        let report = serde_json::to_value(&plan.report)?;
        *slot = Some(plan);
        Ok(json!({ "report": report }))
    })
    .await;
    match result {
        Ok(Ok(payload)) => ok("缓存扫描完成。", payload),
        Ok(Err(error)) => failed(&error.to_string(), json!({})),
        Err(error) => failed(&format!("缓存扫描失败：{error}"), json!({})),
    }
}

#[tauri::command]
pub async fn clean_agent_cache(
    scan_id: String,
    group_ids: Vec<String>,
    confirmed: bool,
) -> CommandResult<Value> {
    let result = tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<Value> {
        anyhow::ensure!(confirmed, "尚未确认清理。");
        let mut slot = AGENT_CACHE_PLAN
            .get_or_init(|| Mutex::new(None))
            .lock()
            .map_err(|_| anyhow::anyhow!("缓存扫描状态不可用"))?;
        let plan = slot
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("请先扫描缓存。"))?;
        plan.validate_selection(&scan_id, &group_ids, SystemTime::now())?;
        // 持锁消费快照，阻止并行扫描/清理和重复执行。
        let plan = slot
            .take()
            .ok_or_else(|| anyhow::anyhow!("请先扫描缓存。"))?;
        let result = plan.clean(&scan_id, &group_ids, confirmed)?;
        Ok(json!({ "result": result }))
    })
    .await;
    match result {
        Ok(Ok(payload)) => ok("缓存清理完成。", payload),
        Ok(Err(error)) => failed(&error.to_string(), json!({})),
        Err(error) => failed(&format!("缓存清理失败：{error}"), json!({})),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct CommandResult<T>
where
    T: Serialize,
{
    pub status: String,
    pub message: String,
    #[serde(flatten)]
    pub payload: T,
}

#[derive(Debug, Clone, Serialize)]
pub struct VersionPayload {
    pub version: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PathState {
    pub status: String,
    pub path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct OverviewPayload {
    pub codex_app: PathState,
    pub codex_version: Option<String>,
    pub silent_shortcut: PathState,
    pub management_shortcut: PathState,
    pub latest_launch: Option<LaunchStatus>,
    pub runtime_health: crate::runtime_health::RuntimeHealth,
    pub current_version: String,
    pub update_status: String,
    pub settings_path: String,
    pub logs_path: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SettingsPayload {
    pub revision: String,
    pub settings: BackendSettings,
    pub settings_path: String,
    pub user_scripts: Value,
}

/// 托盘快捷面板需要的设置摘要。这里不能复用 `SettingsPayload`，因为完整设置包含 API Key、登录快照和自定义请求头。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrayRelayProfile {
    pub id: String,
    pub name: String,
    pub model: String,
    pub base_url: String,
    pub protocol: RelayProtocol,
    pub relay_mode: codex_plus_core::settings::RelayMode,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TraySettingsPayload {
    pub relay_profiles_enabled: bool,
    pub active_relay_id: String,
    pub relay_profiles: Vec<TrayRelayProfile>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CcsProviderEntry {
    pub source_id: String,
    pub name: String,
    pub base_url: String,
    pub protocol: codex_plus_core::settings::RelayProtocol,
    pub has_key: bool,
}

#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CcsProvidersPayload {
    pub db_path: String,
    pub configured_db_path: String,
    pub fallback_reason: Option<String>,
    pub preview_revision: String,
    pub skipped: usize,
    pub providers: Vec<CcsProviderEntry>,
    /// 已经导入过的条目（`sourceId`），导入对话框里标「已导入」、默认不勾。
    pub imported: Vec<String>,
}

/// 「从第三方导入」里 Magpie 的一条供应商。不带 Key：列表只用来勾选，导入时后端再读一次。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MagpieProviderEntry {
    pub source_id: String,
    pub name: String,
    pub base_url: String,
    pub protocol: codex_plus_core::settings::RelayProtocol,
    /// 在 Magpie 里关掉了。
    pub disabled: bool,
    pub has_key: bool,
    pub imported: bool,
}

/// 「把 Magpie 当作一个上游」那一条：指向 Magpie 本地网关的地址。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MagpieGatewayEntry {
    pub source_id: String,
    pub base_url: String,
    pub imported: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MagpieProvidersPayload {
    /// 实际读的 `providers.json`。
    pub path: String,
    /// 这个文件在不在（不在就是没装 Magpie，或还没在里面加过供应商）。
    pub found: bool,
    /// 可以复制过来的各家供应商。
    pub providers: Vec<MagpieProviderEntry>,
    /// 把 Magpie 本身当作一个上游；没装 Magpie 时没有。
    pub gateway: Option<MagpieGatewayEntry>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingProviderImportPayload {
    pub pending: Option<codex_plus_core::provider_import::ProviderImportRequest>,
    /// pending 文件内容的指纹：确认 / 取消时带回，后端比对一致才动手。
    pub fingerprint: Option<String>,
}

impl PendingProviderImportPayload {
    fn empty() -> Self {
        Self {
            pending: None,
            fingerprint: None,
        }
    }

    fn from_pending(pending: Option<codex_plus_core::provider_import::PendingProviderImport>) -> Self {
        match pending {
            Some(pending) => Self {
                pending: Some(pending.request),
                fingerprint: Some(pending.fingerprint),
            },
            None => Self::empty(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalSessionsPayload {
    pub db_path: String,
    pub db_paths: Vec<String>,
    pub sessions: Vec<codex_plus_data::LocalSession>,
    pub offset: usize,
    pub limit: usize,
    pub has_more: bool,
    /// 筛选后的会话总数。
    pub total_count: usize,
    /// 筛选结果里每个项目的会话数（不受分页影响），按项目分组时显示整个项目的数量。
    pub projects: Vec<LocalSessionProjectCount>,
    pub source_groups: Vec<codex_plus_data::SessionSourceGroupSummary>,
    pub source_group_key: Option<String>,
    pub source_rules_revision: String,
    /// 本页对应的搜索词和归档筛选，界面据此判断结果是不是当前条件的。
    pub query: String,
    pub archived: Option<bool>,
}

impl LocalSessionsPayload {
    fn empty(offset: usize, limit: usize) -> Self {
        Self {
            db_path: String::new(),
            db_paths: Vec::new(),
            sessions: Vec::new(),
            offset,
            limit,
            has_more: false,
            total_count: 0,
            projects: Vec::new(),
            source_groups: Vec::new(),
            source_group_key: None,
            source_rules_revision: String::new(),
            query: String::new(),
            archived: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalSessionProjectCount {
    pub path: String,
    pub count: usize,
}

const DEFAULT_LOCAL_SESSIONS_PAGE_SIZE: usize = 50;
const MAX_LOCAL_SESSIONS_PAGE_SIZE: usize = 100;

fn default_local_sessions_page_size() -> usize {
    DEFAULT_LOCAL_SESSIONS_PAGE_SIZE
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListLocalSessionsRequest {
    #[serde(default)]
    pub offset: usize,
    #[serde(default = "default_local_sessions_page_size")]
    pub limit: usize,
    /// 搜索词：标题、目录、会话 ID、供应商里每个词都出现才算命中。在全部会话里搜，不只是当前页。
    #[serde(default)]
    pub query: String,
    /// 只看某个项目目录下的会话。
    #[serde(default)]
    pub cwd: Option<String>,
    /// `true` 只看已归档，`false` 只看未归档，不传看全部。
    #[serde(default)]
    pub archived: Option<bool>,
    #[serde(default)]
    pub source_group_key: Option<String>,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListSourceGroupSessionsRequest {
    pub source_group_key: String,
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub archived: Option<bool>,
    #[serde(default)]
    pub expected_source_rules_revision: Option<String>,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveSessionSourceRulesRequest {
    pub rules: Vec<SessionSourceRule>,
    #[serde(default)]
    pub expected_revision: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveSessionSourceRulesPayload {
    pub rules: Vec<SessionSourceRule>,
    pub source_rules_revision: String,
    pub settings_revision: String,
    #[serde(default)]
    pub disabled_policy_group_keys: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaveSessionRetentionPolicyRequest {
    pub policy: SessionRetentionPolicy,
    #[serde(default)]
    pub expected_revision: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveSessionRetentionPolicyPayload {
    pub policies: Vec<SessionRetentionPolicy>,
    pub settings_revision: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionRetentionOperationRequest {
    pub operation_id: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionRetentionUndoPayload {
    #[serde(flatten, with = "UndoInspectionWire")]
    inspection: UndoInspection,
}

// CommandResult owns the top-level `status`; keep the undo status distinct on the wire.
#[derive(Serialize)]
#[serde(remote = "UndoInspection", rename_all = "camelCase")]
struct UndoInspectionWire {
    operation_id: String,
    thread_id: String,
    #[serde(rename = "undoStatus")]
    status: UndoStatus,
    parts: Vec<UndoPartInspection>,
    can_undo: bool,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListProjectSessionsRequest {
    #[serde(default)]
    pub cwd: String,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteLocalSessionRequest {
    pub session_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub db_path: Option<String>,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteLocalSessionsRequest {
    #[serde(default)]
    pub sessions: Vec<DeleteLocalSessionRequest>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeletedLocalSession {
    pub session_id: String,
    pub title: String,
    pub deleted: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteLocalSessionsPayload {
    pub results: Vec<DeletedLocalSession>,
    pub succeeded: usize,
    pub failed: usize,
    /// 这次删除的全部备份，交给 `undo_delete_local_sessions` 一次恢复；没有可恢复的备份时为空。
    pub undo_token: Option<String>,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveLocalSessionsRequest {
    #[serde(default)]
    pub sessions: Vec<codex_plus_data::LocalSession>,
    #[serde(default)]
    pub archived: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayPayload {
    pub authenticated: bool,
    pub auth_source: String,
    pub account_label: Option<String>,
    pub config_path: String,
    pub configured: bool,
    pub requires_openai_auth: bool,
    pub has_bearer_token: bool,
    pub backup_path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayFilesPayload {
    pub config_path: String,
    pub auth_path: String,
    pub config_contents: String,
    pub auth_contents: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelaySwitchPayload {
    pub settings: BackendSettings,
    pub relay: RelayPayload,
    pub settings_path: String,
    pub user_scripts: Value,
    /// 实时配置 endpoint 被外部改过而停下时才有，前端据此弹窗让用户选择（#2666）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub live_conflict: Option<LiveConflictPayload>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveConflictPayload {
    pub profile_id: String,
    pub profile_name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsBackfillPayload {
    pub settings: BackendSettings,
    /// 回填因实时 endpoint 被外部改过而停下（#2666）；随后的切换会弹窗处理，前端不必再提示一次。
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub live_conflict: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextEntriesPayload {
    pub settings: BackendSettings,
    pub entries: codex_plus_core::relay_config::CodexContextEntries,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveContextEntriesPayload {
    pub entries: codex_plus_core::relay_config::CodexContextEntries,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractRelayCommonConfigPayload {
    pub common_config_contents: String,
    pub profile_config_contents: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayProfileTestPayload {
    pub http_status: u16,
    pub endpoint: String,
    pub response_preview: String,
    pub protocol_valid: bool,
    pub completion_status: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayProfileModelsPayload {
    pub models: Vec<String>,
    pub endpoint: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderDoctorCheck {
    pub id: String,
    pub title: String,
    pub status: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderDoctorPayload {
    pub profile_name: String,
    pub model: String,
    pub summary: String,
    pub recommendation: String,
    pub checks: Vec<ProviderDoctorCheck>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvConflictsPayload {
    pub conflicts: Vec<codex_plus_core::env_conflicts::EnvConflict>,
    /// 本机回环中转地址遇上 Codex 的 SSH 远端连接时的转发提示（issue #1195）。
    pub ssh_remote_loopback: Option<codex_plus_core::ssh_remote_loopback::SshRemoteLoopbackNotice>,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoveEnvConflictsRequest {
    pub names: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoveEnvConflictsPayload {
    pub removed: Vec<codex_plus_core::env_conflicts::EnvConflictRemoval>,
    pub backup_path: Option<String>,
    pub remaining: Vec<codex_plus_core::env_conflicts::EnvConflict>,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveRelayFileRequest {
    pub kind: String,
    pub contents: String,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackfillRelayProfileRequest {
    pub settings: BackendSettings,
    pub profile_id: String,
    #[serde(default)]
    pub adopt_provider_identity: bool,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextSettingsRequest {
    pub settings: BackendSettings,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextEntryRequest {
    pub settings: BackendSettings,
    pub kind: String,
    pub id: String,
    pub toml_body: String,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextDeleteRequest {
    pub settings: BackendSettings,
    pub kind: String,
    pub id: String,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractRelayCommonConfigRequest {
    pub config_contents: String,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchRequest {
    #[serde(default)]
    pub app_path: String,
    #[serde(default = "default_debug_port")]
    pub debug_port: u16,
    #[serde(default = "default_helper_port")]
    pub helper_port: u16,
    #[serde(default)]
    pub sync_active_relay: bool,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogRequest {
    #[serde(default = "default_log_lines")]
    pub lines: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogsPayload {
    pub path: String,
    pub text: String,
    pub lines: usize,
    pub truncated: bool,
    pub file_size: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiagnosticsPayload {
    pub report: String,
}

const SETTINGS_BACKUP_SCHEMA: u8 = 1;
// 导出文档多一层缩进和时间戳。内部设置仍须通过与落盘相同的大小检查。
const MAX_SETTINGS_BACKUP_BYTES: usize = 2 * codex_plus_core::settings::MAX_SETTINGS_FILE_BYTES;

#[derive(Debug, Serialize, Deserialize)]
struct SettingsExportDocument {
    schema: u8,
    exported_at_ms: u64,
    settings: BackendSettings,
}

#[derive(Debug, Clone, Serialize)]
pub struct WatcherPayload {
    pub enabled: bool,
    pub disabled_flag: String,
    pub start_minimized: bool,
    pub start_codex: bool,
    pub start_codex_on_open: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillsPayload {
    pub skills: Vec<codex_plus_core::skills::SkillEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scoped_id: Option<String>,
    pub overview_only: bool,
    pub inventory_ok: bool,
    pub repos: Vec<codex_plus_core::skills::SkillRepo>,
    pub repository_skills: Vec<codex_plus_core::skills::SkillEntry>,
    pub repo_counts: std::collections::BTreeMap<String, usize>,
    pub backups: Vec<codex_plus_core::skills::SkillBackup>,
    pub backups_ok: bool,
    /// 单个仓库拉取失败不该让整块面板空掉，把错误单独带回前端提示。
    pub repo_errors: Vec<String>,
    pub skills_dir: String,
    pub codex_skills_dir: String,
    pub shared_skills_dir: Option<PathBuf>,
    /// Codex 之外各 Agent 的 skills 目录（Agent id → 目录），前端用来标列头的提示。
    pub agent_skills_dirs: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolEntry {
    /// 工具的稳定标识。
    pub id: String,
    pub name: String,
    /// 该工具的配置根目录，UI 上作为副标题展示。
    pub home_dir: String,
    /// 供应商 profile 的写盘能力是否已接好；未接好的工具在 UI 上显示为不可切。
    pub switchable: bool,
    pub active: bool,
    /// 该工具当前选中的供应商名，没配置时为 None。
    pub active_relay_name: Option<String>,
    /// 该工具名下已保存的供应商数量。
    pub relay_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolsPayload {
    pub tools: Vec<ToolEntry>,
    pub active_tool: String,
}

/// 列出所有已注册的工具及其当前状态，供顶栏切换条渲染。
///
/// Lite 固定使用 Codex，不跟随上游版保存的 UI 焦点。
#[tauri::command]
pub fn list_tools() -> CommandResult<ToolsPayload> {
    let settings = SettingsStore::default().load().unwrap_or_default();
    let tools = codex_plus_core::tools::tool_specs()
        .into_iter()
        .map(|spec| {
            let (active_relay_name, relay_count) = tool_provider_summary(&settings, &spec.id);
            ToolEntry {
                id: spec.id.as_str().to_string(),
                name: spec.name,
                home_dir: spec.home_dir,
                switchable: spec.switchable,
                active: true,
                active_relay_name,
                relay_count,
            }
        })
        .collect();

    let payload = ToolsPayload {
        tools,
        active_tool: "codex".to_string(),
    };
    ok("工具列表已加载。", payload)
}

/// 工具栏中的当前供应商和供应商数量。
fn tool_provider_summary(
    settings: &BackendSettings,
    id: &codex_plus_core::tools::ToolId,
) -> (Option<String>, usize) {
    let config = settings.tool_config(id);
    let active_relay_name = config
        .relay_profiles
        .iter()
        .find(|profile| profile.id == config.active_relay_id)
        .map(|profile| profile.name.clone());
    (active_relay_name, config.relay_profiles.len())
}

#[tauri::command]
pub fn backend_version() -> CommandResult<VersionPayload> {
    ok(
        "后端版本已读取。",
        VersionPayload {
            version: codex_plus_core::version::VERSION.to_string(),
        },
    )
}

#[tauri::command]
pub fn consume_pending_manager_navigation()
-> Result<Option<codex_plus_core::manager_navigation::ManagerNavigationIntent>, String> {
    codex_plus_core::manager_navigation::consume_pending_manager_navigation()
        .map_err(|error| error.to_string())
}

/// 只查 Codex 桌面端进程还在不在，给前端定期轻量轮询用（#2778：在 Codex 自己的窗口里
/// 退出后，侧栏和顶栏仍显示「运行中 / 停止 Codex」）。不读设置、不探测端口，状态变了
/// 前端再走完整的 `load_overview`。后台任务失败返回 None，前端忽略这一轮。
#[tauri::command]
pub async fn codex_app_running() -> Option<bool> {
    tauri::async_runtime::spawn_blocking(|| {
        !codex_plus_core::watcher::find_codex_processes().is_empty()
    })
    .await
    .ok()
}

#[tauri::command]
pub async fn load_overview() -> CommandResult<OverviewPayload> {
    let payload = tauri::async_runtime::spawn_blocking(load_overview_payload).await;
    let Ok((codex_app_path, entrypoints, latest_launch, runtime_health)) = payload else {
        return failed(
            "概览后台任务失败。",
            OverviewPayload {
                codex_app: path_state(None),
                codex_version: None,
                silent_shortcut: path_state(None),
                management_shortcut: path_state(None),
                latest_launch: None,
                runtime_health: crate::runtime_health::RuntimeHealth::unavailable(),
                current_version: codex_plus_core::version::VERSION.to_string(),
                update_status: "not_checked".to_string(),
                settings_path: codex_plus_core::paths::default_settings_path()
                    .to_string_lossy()
                    .to_string(),
                logs_path: codex_plus_core::paths::default_diagnostic_log_path()
                    .to_string_lossy()
                    .to_string(),
            },
        );
    };
    ok(
        "概览已加载。",
        OverviewPayload {
            codex_version: codex_app_path
                .as_deref()
                .and_then(codex_plus_core::app_paths::codex_app_version),
            codex_app: path_state(codex_app_path),
            silent_shortcut: shortcut_state(entrypoints.silent_shortcut),
            management_shortcut: shortcut_state(entrypoints.management_shortcut),
            latest_launch,
            runtime_health,
            current_version: codex_plus_core::version::VERSION.to_string(),
            update_status: "not_checked".to_string(),
            settings_path: codex_plus_core::paths::default_settings_path()
                .to_string_lossy()
                .to_string(),
            logs_path: codex_plus_core::paths::default_diagnostic_log_path()
                .to_string_lossy()
                .to_string(),
        },
    )
}

#[tauri::command]
pub async fn launch_codex_plus(request: LaunchRequest) -> CommandResult<Value> {
    match tauri::async_runtime::spawn_blocking(move || {
        let _guard = match try_acquire_launch_guard() {
            Ok(guard) => guard,
            Err(message) => return failed(message, json!({})),
        };
        spawn_codex_plus_launch(request, "启动任务已在后台开始，可稍后查看概览状态。")
    })
    .await
    {
        Ok(result) => result,
        Err(error) => failed(&format!("启动后台任务失败：{error}"), json!({})),
    }
}

// 只用于停止主窗口时排除上游创建的独立实例，避免误关其他用户数据目录。
fn multi_instance_user_data_dir_with_root(
    slug: &str,
    electron_root: Option<PathBuf>,
    state: Option<PathBuf>,
) -> PathBuf {
    // 多开根与主实例 userData 同级，避免主实例清理时连带删除多开数据。
    if let Some(root) = electron_root.filter(|root| !root.as_os_str().is_empty()) {
        let parent = root.parent().unwrap_or_else(|| Path::new("."));
        let name = root
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("CodexPlusPlus");
        return parent.join(format!("{name}-multi")).join(slug);
    }
    // 显式状态目录是多开的隔离边界；普通实例继续使用历史布局。
    if let Some(state) = state.filter(|path| !path.as_os_str().is_empty()) {
        return state.join("codex-multi").join(slug).join("user-data");
    }
    legacy_multi_instance_user_data_dir(slug)
}

/// 多开实例用户数据所在的根目录：当前布局的根，加上历史默认布局的根（布局切换前开的多开窗口仍在那里）。
/// 主实例的用户数据不会落在这些目录下（多开根与主实例 userData 同级）。
#[cfg_attr(not(windows), allow(dead_code))]
fn multi_instance_user_data_roots() -> Vec<PathBuf> {
    multi_instance_user_data_roots_with(
        std::env::var_os("CODEX_ELECTRON_USER_DATA_PATH").map(PathBuf::from),
        codex_plus_core::paths::state_dir_override(),
    )
}

fn multi_instance_user_data_roots_with(
    electron_root: Option<PathBuf>,
    state: Option<PathBuf>,
) -> Vec<PathBuf> {
    // 用占位实例名推出布局，再取到实例名那一级的上一层，与 multi_instance_user_data_dir_with_root 同源。
    const PROBE: &str = "codex-plus-root-probe";
    let root_of = |path: PathBuf| -> Option<PathBuf> {
        path.ancestors()
            .find(|ancestor| ancestor.file_name().is_some_and(|name| name == PROBE))
            .and_then(Path::parent)
            .map(Path::to_path_buf)
    };
    let mut roots: Vec<PathBuf> = [
        multi_instance_user_data_dir_with_root(PROBE, electron_root, state.clone()),
        multi_instance_user_data_dir_with_root(PROBE, None, state),
        legacy_multi_instance_user_data_dir(PROBE),
    ]
    .into_iter()
    .filter_map(root_of)
    .collect();
    roots.dedup();
    roots
}

fn legacy_multi_instance_user_data_dir(slug: &str) -> PathBuf {
    codex_plus_core::user_dirs::BaseDirs::new()
        .map(|dirs| {
            dirs.data_local_dir()
                .join("CodexPlusPlus")
                .join("multi")
                .join(slug)
        })
        .unwrap_or_else(|| {
            codex_plus_core::paths::default_app_state_dir()
                .join("user-data")
                .join(slug)
        })
}

#[tauri::command]
pub async fn restart_codex_plus(request: LaunchRequest) -> CommandResult<Value> {
    match tauri::async_runtime::spawn_blocking(move || restart_codex_plus_blocking(request)).await {
        Ok(result) => result,
        Err(error) => failed(&format!("重启后台任务失败：{error}"), json!({})),
    }
}

static LAUNCH_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

struct LaunchGuard;

impl Drop for LaunchGuard {
    fn drop(&mut self) {
        LAUNCH_IN_PROGRESS.store(false, Ordering::Release);
    }
}

fn try_acquire_launch_guard() -> Result<LaunchGuard, &'static str> {
    LAUNCH_IN_PROGRESS
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .map(|_| LaunchGuard)
        .map_err(|_| "启动或重启正在进行，请等待本次操作完成。")
}

/// 供自动接管守护线程复用同一把串行锁：它与用户点「启动/重启」必须互斥，
/// 否则会出现两套 launcher 会话抢同一个官方 App。
pub fn try_acquire_launch_guard_for_takeover() -> Result<impl Drop, &'static str> {
    try_acquire_launch_guard()
}

/// 是否有启动/重启在途（判据用，只读）。
pub fn launch_in_progress() -> bool {
    LAUNCH_IN_PROGRESS.load(Ordering::Acquire)
}

/// 补挂时即使目标在复核后退出，也不能退回到启动新窗口。
pub fn run_auto_takeover_launch(request: LaunchRequest, restarting: bool) -> Result<(), String> {
    if crate::app_is_exiting() {
        return Err("Codex++ 正在退出，未启动 Codex".to_string());
    }
    let launch_options = codex_plus_launcher::LaunchOptions {
        app_dir: (!request.app_path.trim().is_empty())
            .then(|| PathBuf::from(request.app_path.trim())),
        debug_port: request.debug_port,
        helper_port: request.helper_port,
        status_store: StatusStore::default(),
        ..Default::default()
    };
    // 自动接管也走常驻 helper：Codex 之后退出时本地代理仍可被外部客户端使用。
    sync_resident_helper();
    if restarting {
        return codex_plus_launcher::start(launch_options).map_err(|error| error.to_string());
    }
    match codex_plus_launcher::resume_if_running(launch_options) {
        Ok(true) => Ok(()),
        Ok(false) => Err("恢复后台服务时 Codex 调试连接已断开".to_string()),
        Err(error) => Err(error.to_string()),
    }
}

// 界面会轮询 / 聚焦时读：不占主线程。
#[tauri::command(async)]
pub fn load_auto_takeover_state() -> CommandResult<crate::auto_takeover::AutoTakeoverPayload> {
    ok("自动接管状态已加载。", crate::auto_takeover::payload())
}

#[tauri::command]
pub fn take_over_codex_now() -> CommandResult<crate::auto_takeover::AutoTakeoverPayload> {
    match crate::auto_takeover::take_over_now() {
        Ok(()) => ok("已发起接管。", crate::auto_takeover::payload()),
        Err(message) => failed(&message, crate::auto_takeover::payload()),
    }
}

#[tauri::command]
pub fn pause_auto_takeover_for_instance() -> CommandResult<crate::auto_takeover::AutoTakeoverPayload>
{
    match crate::auto_takeover::pause_until_next_instance() {
        Ok(()) => ok(
            "本次不再自动接管，重启官方 App 后恢复。",
            crate::auto_takeover::payload(),
        ),
        Err(message) => failed(&message, crate::auto_takeover::payload()),
    }
}

#[derive(Debug, PartialEq, Eq)]
enum RestartDisposition {
    LaunchOnly,
    StopAndRestart,
}

fn restart_disposition(
    sync_active_relay: bool,
    app_running: bool,
    is_windows: bool,
) -> RestartDisposition {
    if !is_windows && !sync_active_relay && !app_running {
        RestartDisposition::LaunchOnly
    } else {
        RestartDisposition::StopAndRestart
    }
}

fn restart_codex_plus_blocking(request: LaunchRequest) -> CommandResult<Value> {
    let _launch_guard = match try_acquire_launch_guard() {
        Ok(guard) => guard,
        Err(message) => return failed(message, json!({})),
    };
    let request = normalize_launch_request(request);
    let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
        "manager.restart_requested",
        json!({
            "debug_port": request.debug_port,
            "helper_port": request.helper_port,
            "app_path": request.app_path.trim(),
            "sync_active_relay": request.sync_active_relay
        }),
    );
    let app_running = main_codex_may_be_running(request.debug_port);
    if restart_disposition(request.sync_active_relay, app_running, cfg!(windows))
        == RestartDisposition::LaunchOnly
    {
        // Windows 始终先执行停止流程；其他平台保留原来的直接启动分支。
        return spawn_codex_plus_launch_with(
            request,
            "Codex 未运行，已按直接启动方式在后台唤起。",
            start_embedded_launcher_for_restart,
        );
    }
    let Ok(_guard) = relay_switch_mutex().try_lock() else {
        return failed(
            "供应商切换正在进行或锁不可用，未执行重启；请稍后重试。",
            json!({}),
        );
    };
    let settings = if request.sync_active_relay {
        match SettingsStore::default().load() {
            Ok(settings) => Some(settings),
            Err(error) => {
                return failed(
                    &format!("读取已保存供应商设置失败，未执行重启：{error}"),
                    json!({
                        "debugPort": request.debug_port,
                        "helperPort": request.helper_port
                    }),
                );
            }
        }
    } else {
        None
    };
    let provider_guard = match ensure_provider_sync_is_idle_before_stop() {
        Ok(guard) => guard,
        Err(message) => return failed(&message, json!({})),
    };
    // 停止 Codex 后清理同进程后台服务，再确认浏览器恢复结果。
    // 先记录停止阶段，让界面在等待期间显示进度（issue #2403）。
    // 该状态带的是当前时间戳，早于后面返回给前端的 launch_started_at_ms，
    // 因此等待完成度判定时会被视作 stale，不会误报成最终结果。
    let store = StatusStore::default();
    let previous_status = store.load_latest().ok().flatten();
    let stopping = requested_launch_status_with_phase(
        &request,
        "stopping",
        "正在停止 Codex 并清理后台服务…",
        current_timestamp_ms(),
        "restart_stopping",
        10,
    );
    let _ = store.save_latest(&stopping);
    let native_browser_shutdown = match stop_codex_plus_for_restart(
        || stop_main_codex_process(&request).map(|_| ()),
        codex_plus_launcher::stop_after_codex_exit,
        wait_native_browser_shutdown,
    ) {
        Ok(shutdown) => shutdown,
        Err(error) => {
            let message = restart_stop_failure_message(&error);
            recover_stopping_status(
                &store,
                &stopping,
                previous_status.filter(|_| matches!(error, RestartStopError::Codex(_))),
                &message,
            );
            let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                "manager.restart_stop_failed",
                json!({"debug_port": request.debug_port, "message": message}),
            );
            return failed(
                &message,
                json!({"debugPort": request.debug_port, "helperPort": request.helper_port}),
            );
        }
    };
    let native_browser_restore_failed = matches!(
        native_browser_shutdown,
        codex_plus_core::native_browser::NativeBrowserShutdown::RestoreFailed
    );
    if native_browser_restore_failed {
        let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
            "native_browser.cleanup_not_restored",
            json!({"state": "blocked"}),
        );
    }
    if let Err(error) = prepare_fixed_helper_port_for_restart(settings.as_ref()) {
        let message = format!("重启 Codex 失败：{error:#}");
        recover_stopping_status(&store, &stopping, None, &message);
        return failed(
            &message,
            json!({"debugPort": request.debug_port, "helperPort": request.helper_port}),
        );
    }
    let home = codex_plus_core::relay_config::default_codex_home_dir();
    let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
        "manager.restart_starting",
        json!({
            "debug_port": request.debug_port,
            "helper_port": request.helper_port,
            "app_path": request.app_path.trim(),
            "sync_active_relay": request.sync_active_relay
        }),
    );
    let launch_started_at_ms = current_timestamp_ms();
    if let Err(error) = save_requested_launch_status(
        &request,
        "starting",
        "Codex++ launcher is starting",
        launch_started_at_ms,
    ) {
        let message = format!("记录重启状态失败，未执行重启：{error}");
        recover_stopping_status(&store, &stopping, None, &message);
        return failed(
            &message,
            json!({
                "debugPort": request.debug_port,
                "helperPort": request.helper_port,
                "syncActiveRelay": request.sync_active_relay
            }),
        );
    }
    let mut restart_message = "Codex 已请求重启，启动任务正在后台运行。".to_string();
    match restart_codex_plus_after_stop(&request, &home, settings.as_ref(), |request| {
        #[cfg(windows)]
        let start = start_embedded_launcher;
        #[cfg(not(windows))]
        let start = start_embedded_launcher_for_restart;
        spawn_after_provider_guard_release(provider_guard, request, start)
    }) {
        Ok(warnings) => {
            for warning in warnings {
                restart_message.push_str("\n\n");
                restart_message.push_str(&warning);
            }
            let (debug_port, helper_port, started_at_ms) =
                accepted_launch_identity(&request, launch_started_at_ms);
            CommandResult {
                status: "accepted".to_string(),
                message: restart_message,
                payload: json!({
                    "debugPort": debug_port,
                    "helperPort": helper_port,
                    "syncActiveRelay": request.sync_active_relay,
                    "launchStartedAtMs": started_at_ms,
                    "nativeBrowserRestoreFailed": native_browser_restore_failed,
                    "forcedStoppedLauncherCount": 0
                }),
            }
        }
        Err(error) => {
            let message = format!("重启 Codex 失败：{error}");
            let _ =
                save_requested_launch_status(&request, "failed", &message, launch_started_at_ms);
            failed(
                &message,
                json!({
                    "debugPort": request.debug_port,
                    "helperPort": request.helper_port,
                    "syncActiveRelay": request.sync_active_relay,
                    "launchStartedAtMs": launch_started_at_ms,
                    "nativeBrowserRestoreFailed": native_browser_restore_failed
                }),
            )
        }
    }
}

/// 结束主 Codex 进程并确认退出。重启和「停止 Codex」共用。
fn stop_main_codex_process(request: &LaunchRequest) -> anyhow::Result<usize> {
    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    {
        let session = codex_plus_launcher::session_snapshot();
        let needs_settings = (session.launch_extra_args.is_none() && !session.owned)
            || (session.app_dir.is_none() && request.app_path.trim().is_empty());
        let settings = needs_settings
            .then(|| SettingsStore::default().load())
            .transpose()?;
        // 设置可能在启动后被编辑；停止时沿用该会话真正使用过的参数。
        let launch_extra_args = session
            .launch_extra_args
            .as_deref()
            .or_else(|| {
                (!session.owned).then(|| {
                    settings
                        .as_ref()
                        .map(|settings| settings.codex_extra_args.as_slice())
                        .unwrap_or_default()
                })
            });
        let owned_debug_port = session.owned.then_some(session.debug_port).flatten();
        let app_dir = session.app_dir.or_else(|| {
            codex_plus_core::app_paths::resolve_codex_app_dir_with_saved(
                (!request.app_path.trim().is_empty())
                    .then(|| Path::new(request.app_path.trim())),
                settings
                    .as_ref()
                    .map(|settings| settings.codex_app_path.as_str()),
            )
        });
        let app_dir = app_dir.ok_or_else(|| anyhow::anyhow!("无法核实 Codex 应用路径"))?;
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            let debug_port = owned_debug_port.unwrap_or(request.debug_port);
            let count = codex_plus_core::watcher::stop_main_codex_processes_and_wait(
                &app_dir,
                debug_port,
                launch_extra_args.unwrap_or_default(),
                &multi_instance_user_data_roots(),
            )?;
            anyhow::ensure!(
                count != 0 || !session.owned,
                "无法确认托管的 Codex 主进程已退出，请稍后重试"
            );
            #[cfg(target_os = "linux")]
            anyhow::ensure!(
                !codex_plus_core::cdp::endpoint_available(debug_port),
                "调试端口仍被占用，无法确认主实例归属，请检查多开窗口或更换端口"
            );
            return Ok(count);
        }
        #[cfg(windows)]
        let executable = codex_plus_core::app_paths::build_codex_executable(&app_dir);
        // 多开窗口与主实例同一入口，按用户数据目录跳过它们（#3160）。
        #[cfg(windows)]
        return codex_plus_core::watcher::stop_windows_main_codex_processes_excluding_and_wait(
            &executable,
            owned_debug_port,
            launch_extra_args,
            &multi_instance_user_data_roots(),
        );
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        let debug_port = request.debug_port;
        let was_running = codex_plus_core::cdp::endpoint_available(debug_port);
        codex_plus_core::watcher::stop_codex_processes_for_debug_port_and_wait(debug_port);
        anyhow::ensure!(!codex_plus_core::cdp::endpoint_available(debug_port), "Codex 进程尚未退出");
        Ok(usize::from(was_running))
    }
}

/// 主窗口重载或仅剩 worker 时 CDP 没有可注入页面，仍须按实际托管会话核实进程。
fn main_codex_may_be_running(requested: u16) -> bool {
    main_codex_needs_process_check(
        codex_plus_launcher::session_snapshot().owned,
        requested,
        codex_plus_core::cdp::endpoint_available,
    )
}

fn main_codex_needs_process_check(
    owned: bool,
    requested: u16,
    endpoint_available: impl FnOnce(u16) -> bool,
) -> bool {
    owned || endpoint_available(requested)
}

/// 主 Codex 开着却没带调试端口：从 Dock / Finder 等外部启动，调试端口探测不到它。
/// 只在 macOS 上能精确区分它和多开实例；其它平台维持「只认调试端口」。
fn main_codex_running_without_debug_port() -> bool {
    #[cfg(target_os = "macos")]
    return !codex_plus_core::watcher::find_macos_codex_processes_without_debug_port().is_empty();
    #[cfg(not(target_os = "macos"))]
    false
}

fn wait_native_browser_shutdown()
-> anyhow::Result<codex_plus_core::native_browser::NativeBrowserShutdown> {
    codex_plus_core::native_browser::wait_for_monitor_shutdown(std::time::Duration::from_secs(10))
}

/// 侧栏 Codex 行的「停止」：走和重启相同的停止流程（结束进程 → 清理后台服务 → 等浏览器恢复），
/// 只是不再启动新实例。状态记为 stopped / user_stopped，前端据此不把它当成「意外停止」。
#[tauri::command]
pub async fn stop_codex_plus(request: LaunchRequest) -> CommandResult<Value> {
    match tauri::async_runtime::spawn_blocking(move || stop_codex_plus_blocking(request)).await {
        Ok(result) => result,
        Err(error) => failed(&format!("停止后台任务失败：{error}"), json!({})),
    }
}

fn stop_codex_plus_blocking(request: LaunchRequest) -> CommandResult<Value> {
    let _launch_guard = match try_acquire_launch_guard() {
        Ok(guard) => guard,
        Err(message) => return failed(message, json!({})),
    };
    let request = normalize_launch_request(request);
    let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
        "manager.stop_requested",
        json!({
            "debug_port": request.debug_port,
            "helper_port": request.helper_port,
            "app_path": request.app_path.trim()
        }),
    );
    if !cfg!(windows)
        && !main_codex_may_be_running(request.debug_port)
        && !main_codex_running_without_debug_port()
    {
        return ok("Codex 没有在运行。", json!({}));
    }
    let Ok(_guard) = relay_switch_mutex().try_lock() else {
        return failed("供应商切换正在进行，未停止 Codex；请稍后重试。", json!({}));
    };
    let _provider_guard = match ensure_provider_sync_is_idle_before_stop() {
        Ok(guard) => guard,
        Err(message) => return failed(&message, json!({})),
    };
    // 停止失败时要放回原状态，否则界面一直停在「正在停止」（#3160）。
    let store = StatusStore::default();
    let previous_status = store.load_latest().ok().flatten();
    let stopping = requested_launch_status_with_phase(
        &request,
        "stopping",
        "正在停止 Codex 并清理后台服务…",
        current_timestamp_ms(),
        "user_stopping",
        10,
    );
    let _ = store.save_latest(&stopping);
    let mut stopped_count = None;
    match stop_codex_plus_for_restart(
        || {
            let count = stop_main_codex_process(&request)?;
            stopped_count = Some(count);
            Ok(())
        },
        codex_plus_launcher::stop_after_codex_exit,
        wait_native_browser_shutdown,
    ) {
        Ok(_) => {
            let stopped_count = stopped_count.unwrap_or_default();
            let message = if stopped_count == 0 {
                "Codex 没有在运行。"
            } else {
                "Codex 已停止。"
            };
            let _ = StatusStore::default().save_latest(&requested_launch_status_with_phase(
                &request,
                "stopped",
                message,
                current_timestamp_ms(),
                "user_stopped",
                100,
            ));
            ok(message, json!({ "stoppedCount": stopped_count }))
        }
        Err(error) => {
            let message = stop_failure_message(&error);
            let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                "manager.stop_failed",
                json!({"debug_port": request.debug_port, "message": message}),
            );
            recover_stopping_status(
                &store,
                &stopping,
                previous_status.filter(|_| matches!(error, RestartStopError::Codex(_))),
                &message,
            );
            failed(&message, json!({}))
        }
    }
}

// 仅回滚本次停止的中间态，保留 launcher 已写入的新状态。主进程已停止后不能恢复旧的 running。
fn recover_stopping_status(
    store: &StatusStore,
    stopping: &LaunchStatus,
    previous: Option<LaunchStatus>,
    message: &str,
) {
    if store.load_latest().ok().flatten().as_ref() != Some(stopping) {
        return;
    }
    let recovered = previous
        .filter(|status| !matches!(status.status.as_str(), "starting" | "stopping"))
        .unwrap_or_else(|| LaunchStatus {
            status: "failed".to_string(),
            message: message.to_string(),
            phase: None,
            progress: None,
            ..stopping.clone()
        });
    let _ = store.save_latest(&recovered);
}

fn stop_failure_message(error: &RestartStopError) -> String {
    match error {
        RestartStopError::Codex(error) => format!("Codex 进程尚未确认退出：{error}"),
        RestartStopError::NativeBrowser(error) => {
            format!("Codex 已停止，但原生浏览器文件尚未恢复：{error}")
        }
        RestartStopError::Runtime(error) => {
            format!("Codex 已停止，但后台服务尚未清理完成：{error}")
        }
    }
}

fn stop_codex_plus_for_restart(
    stop_codex: impl FnOnce() -> anyhow::Result<()>,
    stop_runtime: impl FnOnce() -> anyhow::Result<()>,
    wait_native: impl FnOnce() -> anyhow::Result<codex_plus_core::native_browser::NativeBrowserShutdown>,
) -> Result<codex_plus_core::native_browser::NativeBrowserShutdown, RestartStopError> {
    // 后台服务持有浏览器恢复任务。停止服务须等待它清理，不能结束主进程。
    stop_codex().map_err(RestartStopError::Codex)?;
    stop_runtime().map_err(RestartStopError::Runtime)?;
    wait_native().map_err(RestartStopError::NativeBrowser)
}

#[derive(Debug)]
enum RestartStopError {
    Codex(anyhow::Error),
    NativeBrowser(anyhow::Error),
    Runtime(anyhow::Error),
}

fn restart_stop_failure_message(error: &RestartStopError) -> String {
    match error {
        RestartStopError::Codex(error) => {
            format!("Codex 进程尚未确认退出，未清理原生浏览器或启动新实例：{error}")
        }
        RestartStopError::NativeBrowser(error) => {
            let summary = if error
                .downcast_ref::<codex_plus_core::native_browser::NativeBrowserCleanupStillRunning>()
                .is_some()
            {
                "仍在恢复"
            } else {
                "恢复失败"
            };
            format!("Codex 已请求停止，但原生浏览器文件{summary}，未启动新实例：{error}")
        }
        RestartStopError::Runtime(error) => {
            format!("Codex 已请求停止，但后台服务尚未清理完成，未启动新实例：{error}")
        }
    }
}

/// 让本地协议代理 helper 常驻（见 core `resident_helper`）。
///
/// helper 过去只随 `launch_and_inject` 的 Codex 会话启动、Codex 退出即关闭；
/// 而 live `config.toml` 里写死了本地代理地址，于是终端 `codex`、IDE 插件等
/// 不经过 Codex++ 启动的客户端会连到一个没人监听的端口。现在只要管理器在跑、
/// 且当前供应商需要本地代理，就把 helper 托管在管理器进程里：Codex 会话退出
/// 不影响它，只有 Codex++ 退出才停止。
///
/// 返回实际监听的端口；当前配置不需要本地代理或启动失败时返回 `None`。
/// 失败只记诊断日志，不打断调用方（启动链路会按旧逻辑自行 bind/重试）。
pub fn sync_resident_helper() -> Option<u16> {
    let home = codex_plus_core::relay_config::default_codex_home_dir();
    let settings = match SettingsStore::default().load() {
        Ok(settings) => Some(settings),
        Err(error) => {
            let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                "manager.resident_helper.settings_failed",
                serde_json::json!({ "message": error.to_string() }),
            );
            None
        }
    };
    // 两个信号取并集：
    // - 设置里当前供应商需要固定协议代理端口（启动流程随后会把 config.toml 指向它）；
    // - live config.toml 已经指向本地代理（Codex 现在就会把请求发过来，哪怕设置
    //   尚未同步/更新）。
    let settings_need_proxy = settings
        .as_ref()
        .and_then(codex_plus_core::launcher::required_fixed_helper_port)
        .is_some();
    let gateway_needs_helper = codex_plus_core::gateway::needs_helper();
    if !settings_need_proxy
        && !gateway_needs_helper
        && !codex_plus_core::relay_config::live_config_uses_managed_protocol_proxy_in_home(&home)
    {
        codex_plus_core::resident_helper::cancel_pending_handover();
        return None;
    }
    let port = codex_plus_core::protocol_proxy::protocol_proxy_port();
    if let Some(settings) = &settings {
        codex_plus_core::launcher::set_http_body_limit_bytes(
            settings.helper_max_request_body_bytes(),
        );
    }
    match codex_plus_core::resident_helper::ensure_resident_helper_with_handover(port) {
        Ok(()) => {
            let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                "manager.resident_helper.ready",
                serde_json::json!({ "port": port }),
            );
            Some(port)
        }
        Err(error) => {
            let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                "manager.resident_helper.failed",
                serde_json::json!({ "port": port, "message": error.to_string() }),
            );
            None
        }
    }
}

fn prepare_fixed_helper_port_for_restart(settings: Option<&BackendSettings>) -> anyhow::Result<()> {
    let loaded;
    let settings = match settings {
        Some(settings) => settings,
        None => match SettingsStore::default().load() {
            Ok(value) => {
                loaded = value;
                &loaded
            }
            // 读不到设置时仍交给 launcher 自己等。这里失败不应把一次普通重启拦死。
            Err(_) => return Ok(()),
        },
    };
    if codex_plus_core::launcher::required_fixed_helper_port(settings).is_none() {
        return Ok(());
    }
    // 与 launcher 启动时同一套迁移：端口落在 Windows 保留区间（10013）时先换端口，
    // 否则下面会对着永远绑不上的旧端口等满超时，重启必然失败（#1163）。
    let port = codex_plus_core::protocol_proxy::ensure_protocol_proxy_port_available();
    // 常驻 helper 占着该端口是预期状态（它归管理器所有），不是「旧 launcher
    // 还没释放」，不能按忙等处理，否则重启会白等到超时。
    if codex_plus_core::resident_helper::resident_helper_port() == Some(port) {
        return Ok(());
    }
    codex_plus_core::launcher::wait_for_fixed_helper_port(
        port,
        codex_plus_core::launcher::protocol_proxy_bind_retry_timeout_ms(),
        codex_plus_core::launcher::helper_bind_retry_interval_ms(),
        probe_loopback_port,
        |interval_ms| std::thread::sleep(std::time::Duration::from_millis(interval_ms)),
    )
}

fn probe_loopback_port(port: u16) -> std::io::Result<()> {
    let _listener = std::net::TcpListener::bind(("127.0.0.1", port))?;
    Ok(())
}

fn spawn_after_provider_guard_release(
    guard: codex_plus_data::ProviderSyncLifecycleGuard,
    request: &LaunchRequest,
    spawn: impl FnOnce(&LaunchRequest) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    guard
        .release()
        .map_err(|error| anyhow::anyhow!("释放历史同步锁失败，未启动新实例：{error}"))?;
    spawn(request)
}

fn restart_codex_plus_after_stop<F>(
    request: &LaunchRequest,
    home: &Path,
    settings: Option<&BackendSettings>,
    spawn: F,
) -> anyhow::Result<Vec<String>>
where
    F: FnOnce(&LaunchRequest) -> anyhow::Result<()>,
{
    let mut warnings = Vec::new();
    let applied = if let Some(settings) = settings {
        let applied = sync_active_relay_to_home(settings, home)?;
        if let Some(warning) =
            codex_plus_core::aggregate_catalog::subagent_conflict_warning(home, settings)
        {
            warnings.push(warning);
        }
        Some(applied)
    } else {
        None
    };

    let mut migration = None;
    let started = (|| {
        if applied.is_some() {
            migration = Some(codex_plus_core::codex_sqlite::ThreadModelMigrationGuard::begin(home)?);
        }
        spawn(request)
    })();
    if let Err(error) = started {
        let error = match migration.map(|guard| guard.rollback()) {
            Some(Err(restore)) => anyhow::anyhow!("{error}；恢复会话模型失败：{restore}"),
            _ => error,
        };
        if let Some(applied) = applied
            && let Err(restore_error) = applied.rollback_live()
        {
            anyhow::bail!("启动 Codex 失败：{error}；回滚 live 配置也失败：{restore_error}");
        }
        return Err(error);
    }
    if let Some(guard) = migration
        && let Err(error) = guard.commit()
    {
        warnings.push(format!("清理已执行的会话模型迁移记录失败：{error}"));
    }
    Ok(warnings)
}

/// 按完整文件写入供应商，并遵守「切换时保留」（`relayPreserveNonproviderSettings`）。
///
/// 切换供应商、网关重写走 core 的 `relay_switch`，早已读这个开关；但重启同步、手动「应用」
/// 这几条管理器自己的写入路径以前直接调不带保留的版本，开关打开也照样用快照覆盖 live
/// 里改过的 MCP 等设置（#3115）。这里统一成同一条规则；开关关闭时与原来完全一致。
fn apply_relay_profile_honoring_preservation(
    home: &Path,
    relay: &RelayProfile,
    settings: &BackendSettings,
) -> anyhow::Result<codex_plus_core::relay_config::RelayApplyResult> {
    codex_plus_core::relay_config::apply_relay_profile_with_preservation_and_settings(
        home,
        relay,
        &relay_combined_common_config(settings),
        codex_plus_core::protocol_proxy::protocol_proxy_port(),
        settings.relay_preserve_nonprovider_settings,
        Some(settings),
    )?
    .ensure_configured_for(relay.relay_mode)
}

fn sync_active_relay_to_home(
    settings: &BackendSettings,
    home: &Path,
) -> anyhow::Result<codex_plus_core::relay_config::RelayApplyResult> {
    if !settings.relay_profiles_enabled {
        anyhow::bail!("供应商配置总开关已关闭，未同步 live 配置");
    }
    let relay = settings.active_relay_profile();
    if relay.relay_mode == codex_plus_core::settings::RelayMode::Aggregate {
        if settings.active_aggregate_relay_profile().is_none() {
            anyhow::bail!("当前聚合供应商配置不完整");
        }
        let aggregate = settings
            .active_aggregate_relay_profile()
            .ok_or_else(|| anyhow::anyhow!("当前聚合供应商配置不完整"))?;
        if aggregate.model_aggregation_enabled {
            return apply_relay_profile_honoring_preservation(home, &relay, settings);
        }
        return codex_plus_core::relay_config::apply_relay_config_to_home_with_session_provider(
            home,
            &codex_plus_core::protocol_proxy::local_responses_proxy_base_url(
                codex_plus_core::protocol_proxy::protocol_proxy_port(),
            ),
            "codex-plus-aggregate",
            codex_plus_core::settings::RelayProtocol::Responses,
            codex_plus_core::protocol_proxy::protocol_proxy_port(),
            aggregate.session_provider,
        );
    }
    // 旧官方档也可能只保存了账号引用或模型设置，统一由 core 解析后应用。
    if codex_plus_core::official_login::is_official_login_profile(&relay)
        || relay_has_complete_files(&relay)
        || (relay.relay_mode == RelayMode::PureApi && !relay.config_contents.trim().is_empty())
    {
        return apply_relay_profile_honoring_preservation(home, &relay, settings);
    }

    let mut base_url = relay.base_url.trim().to_string();
    let mut protocol = relay.protocol;
    if relay.has_model_routes() {
        base_url = codex_plus_core::protocol_proxy::local_responses_proxy_base_url(
            codex_plus_core::protocol_proxy::protocol_proxy_port(),
        );
        protocol = codex_plus_core::settings::RelayProtocol::Responses;
    }
    if relay.relay_mode == codex_plus_core::settings::RelayMode::PureApi {
        return codex_plus_core::relay_config::apply_pure_api_config_to_home_with_session_provider(
            home,
            &base_url,
            &relay.api_key,
            protocol,
            codex_plus_core::protocol_proxy::protocol_proxy_port(),
            codex_plus_core::relay_config::relay_session_provider_from_config(
                &relay.config_contents,
            ),
        )?
        .ensure_configured_for(relay.relay_mode);
    }

    let auth = codex_plus_core::relay_config::chatgpt_auth_status_from_home(home);
    if !auth.authenticated {
        anyhow::bail!("未检测到 ChatGPT 登录状态，已停止同步 live 配置");
    }
    codex_plus_core::relay_config::apply_relay_config_to_home_with_session_provider(
        home,
        &base_url,
        &relay.api_key,
        protocol,
        codex_plus_core::protocol_proxy::protocol_proxy_port(),
        codex_plus_core::relay_config::relay_session_provider_from_config(&relay.config_contents),
    )
}

fn normalize_launch_request(mut request: LaunchRequest) -> LaunchRequest {
    // launcher 收到显式 --app-path 时不会回退自动探测（避免静默启动错误目录），
    // 所以这里先把明显无效的路径摘掉，让它走探测而不是永久失败（#1972）。
    let requested_app_path = request.app_path.trim().to_string();
    if !requested_app_path.is_empty()
        && codex_plus_core::app_paths::normalize_codex_app_path(Path::new(&requested_app_path))
            .is_none()
    {
        let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
            "manager.launch_app_path_rejected",
            json!({ "app_path": requested_app_path }),
        );
        request.app_path = String::new();
    }
    request
}

fn spawn_codex_plus_launch(request: LaunchRequest, accepted_message: &str) -> CommandResult<Value> {
    spawn_codex_plus_launch_with(request, accepted_message, start_embedded_launcher)
}

fn spawn_codex_plus_launch_with(
    request: LaunchRequest,
    accepted_message: &str,
    start: impl FnOnce(&LaunchRequest) -> anyhow::Result<()>,
) -> CommandResult<Value> {
    let request = normalize_launch_request(request);
    let debug_port = request.debug_port;
    let helper_port = request.helper_port;
    let launch_started_at_ms = current_timestamp_ms();
    let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
        "manager.launch_requested",
        json!({
            "debug_port": debug_port,
            "helper_port": helper_port,
            "app_path": request.app_path.trim()
        }),
    );
    if let Err(error) = save_requested_launch_status(
        &request,
        "starting",
        "Codex++ launcher is starting",
        launch_started_at_ms,
    ) {
        return failed(
            &format!("记录启动状态失败，未执行启动：{error}"),
            json!({
                "debugPort": debug_port,
                "helperPort": helper_port
            }),
        );
    }
    match start(&request) {
        Ok(()) => {
            let (debug_port, helper_port, started_at_ms) =
                accepted_launch_identity(&request, launch_started_at_ms);
            CommandResult {
                status: "accepted".to_string(),
                message: accepted_message.to_string(),
                payload: json!({
                    "debugPort": debug_port,
                    "helperPort": helper_port,
                    "launchStartedAtMs": started_at_ms
                }),
            }
        }
        Err(error) => {
            let message = format!("启动 Codex 失败：{error}");
            let _ =
                save_requested_launch_status(&request, "failed", &message, launch_started_at_ms);
            failed(
                &message,
                json!({
                    "debugPort": debug_port,
                    "helperPort": helper_port,
                    "launchStartedAtMs": launch_started_at_ms
                }),
            )
        }
    }
}

fn accepted_launch_identity(request: &LaunchRequest, requested_at: u64) -> (u16, u16, u64) {
    let latest = StatusStore::default().load_latest().ok().flatten();
    launch_identity_from_status(request, requested_at, latest.as_ref())
}

fn launch_identity_from_status(
    request: &LaunchRequest,
    requested_at: u64,
    latest: Option<&LaunchStatus>,
) -> (u16, u16, u64) {
    // 重复启动会激活当前 session，其身份不能被新请求覆盖；端口也可能已自动换位。
    if let Some(latest) =
        latest.filter(|status| matches!(status.status.as_str(), "running" | "running_degraded"))
    {
        (
            latest.debug_port.unwrap_or(request.debug_port),
            latest.helper_port.unwrap_or(request.helper_port),
            latest.started_at_ms,
        )
    } else {
        (request.debug_port, request.helper_port, requested_at)
    }
}

fn save_requested_launch_status(
    request: &LaunchRequest,
    status: &str,
    message: &str,
    started_at_ms: u64,
) -> anyhow::Result<()> {
    StatusStore::default().save_latest(&requested_launch_status(
        request,
        status,
        message,
        started_at_ms,
    ))
}

fn requested_launch_status(
    request: &LaunchRequest,
    status: &str,
    message: &str,
    started_at_ms: u64,
) -> LaunchStatus {
    LaunchStatus {
        status: status.to_string(),
        message: message.to_string(),
        started_at_ms,
        debug_port: Some(request.debug_port),
        helper_port: Some(request.helper_port),
        codex_app: (!request.app_path.trim().is_empty())
            .then(|| request.app_path.trim().to_string()),
        aumid: None,
        phase: None,
        progress: None,
    }
}

/// 停止阶段的状态：带 `phase`/`progress`，让界面在阻塞的十几秒里有明确中间态
/// （issue #2403：此前只有 `starting`，看不出是在处理还是卡死）。
fn requested_launch_status_with_phase(
    request: &LaunchRequest,
    status: &str,
    message: &str,
    started_at_ms: u64,
    phase: &str,
    progress: u8,
) -> LaunchStatus {
    LaunchStatus {
        phase: Some(phase.to_string()),
        progress: Some(progress.min(100)),
        ..requested_launch_status(request, status, message, started_at_ms)
    }
}

fn current_timestamp_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn start_embedded_launcher(request: &LaunchRequest) -> anyhow::Result<()> {
    start_embedded_launcher_with(request, false)
}

/// 「重启 Codex」专用：允许 launcher 结束挡住本次启动的 Windows 商店版主 Codex
/// （已在运行却没带调试端口，issue #2764）。普通启动只提示用户自行退出。
fn start_embedded_launcher_for_restart(request: &LaunchRequest) -> anyhow::Result<()> {
    start_embedded_launcher_with(request, true)
}

fn start_embedded_launcher_with(
    request: &LaunchRequest,
    replace_blocking_main_instance: bool,
) -> anyhow::Result<()> {
    anyhow::ensure!(!crate::app_is_exiting(), "Codex++ 正在退出，未启动 Codex");
    // 先让常驻 helper 占住协议代理端口：启动链路会识别并复用，Codex 会话退出
    // 时就不再关闭它，从而实现「Codex++ 在跑，本地代理就一直可用」。
    sync_resident_helper();
    codex_plus_launcher::start(codex_plus_launcher::LaunchOptions {
        app_dir: (!request.app_path.trim().is_empty())
            .then(|| PathBuf::from(request.app_path.trim())),
        debug_port: request.debug_port,
        helper_port: request.helper_port,
        status_store: StatusStore::default(),
        replace_blocking_main_instance,
        ..Default::default()
    })
}

/// 重新打开管理界面时恢复已有 Codex 的 Helper、代理和注入，不启动官方应用。
pub fn resume_existing_codex_background(app: tauri::AppHandle, start_if_missing: bool) {
    tauri::async_runtime::spawn_blocking(move || {
        if crate::app_is_exiting() {
            return;
        }
        let settings = SettingsStore::default().load().unwrap_or_default();
        let latest = StatusStore::default().load_latest().unwrap_or(None);
        let options = codex_plus_launcher::LaunchOptions {
            app_dir: codex_plus_core::app_paths::resolve_codex_app_dir_with_saved(
                latest
                    .as_ref()
                    .and_then(|status| status.codex_app.as_deref())
                    .map(Path::new),
                Some(settings.codex_app_path.as_str()),
            ),
            debug_port: latest
                .as_ref()
                .and_then(|status| status.debug_port)
                .unwrap_or_else(default_debug_port),
            helper_port: latest
                .as_ref()
                .and_then(|status| status.helper_port)
                .unwrap_or_else(default_helper_port),
            status_store: StatusStore::default(),
            ..Default::default()
        };
        // 自动启动时，网关恢复、供应商配置同步和 launcher 必须保持顺序，
        // 先完成所有可能改写 live 配置的工作，再让 app-server 第一次读取它。
        let resume = if start_if_missing {
            with_relay_switch_lock(|| {
                gateway_commands::start_from_saved_state_without_lock();
                // 必须先于 resume：resume 会走 launch_and_inject，如果它先 bind 了 helper，
                // Codex 退出时就把端口带走了；这里先托管常驻实例，会话会复用同一监听。
                sync_resident_helper();
                if settings.relay_profiles_enabled {
                    if let Err(error) = sync_active_relay_to_home(
                        &settings,
                        &codex_plus_core::relay_config::default_codex_home_dir(),
                    ) {
                        let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                            "manager.autostart_config_sync_failed",
                            json!({ "message": format!("{error:#}") }),
                        );
                        return Err(error);
                    }
                }
                let resumed = codex_plus_launcher::resume_if_running(options.clone())?;
                if !resumed {
                    if let Err(error) = codex_plus_launcher::start(options.clone()) {
                        let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                            "manager.autostart_codex_failed",
                            json!({ "message": error.to_string() }),
                        );
                        return Err(error);
                    }
                }
                Ok(resumed)
            })
        } else {
            // 非自动启动只恢复已有会话，网关启动由 setup 中的后台任务负责。
            sync_resident_helper();
            codex_plus_launcher::resume_if_running(options.clone())
        };

        match resume {
            Ok(true) => {}
            Ok(false) if start_if_missing => {
                let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                    "manager.autostart_codex_started",
                    json!({}),
                );
            }
            Ok(false) => {}
            Err(error) => {
                let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                    "manager.resume_existing_failed",
                    json!({ "message": error.to_string() }),
                );
            }
        }
        let _ = tauri::Emitter::emit(&app, "runtime-health-changed", ());
    });
}

#[tauri::command]
pub fn query_builtin_model_metadata(slug: String) -> CommandResult<Value> {
    match codex_plus_core::model_suffix::builtin_model_metadata(slug.as_str()) {
        Some(metadata) => ok(
            "内置元数据已匹配。",
            json!({
                "matched": true,
                "source": metadata.source,
                "entry": metadata.entry,
            }),
        ),
        None => {
            // 回退值与生成链保持一致：优先同家族模板，否则取 bundled 静态资产首条。
            let (fallback_slug, fallback_window) =
                codex_plus_core::model_suffix::fallback_template_info_for(slug.as_str())
                    .unwrap_or_else(|| ("gpt-5.5".to_string(), 272_000));
            ok(
                "未命中内置元数据，生成时回退官方模板。",
                json!({
                    "matched": false,
                    "fallback": {
                        "slug": fallback_slug,
                        "context_window": fallback_window,
                    },
                }),
            )
        }
    }
}

#[tauri::command]
pub fn builtin_model_metadata_index() -> CommandResult<Value> {
    let index = codex_plus_core::model_suffix::builtin_model_metadata_index();
    let count = index.len();
    ok(
        "内置元数据索引已读取。",
        json!({ "entries": index, "count": count }),
    )
}

#[derive(serde::Serialize)]
pub struct NativeBrowserDiagnostics {
    compatibility: codex_plus_core::native_browser::BrowserStatus,
    connection: codex_plus_core::native_browser_connection::ConnectionStatus,
}

#[tauri::command]
pub async fn native_browser_status() -> NativeBrowserDiagnostics {
    let compatibility =
        tauri::async_runtime::spawn_blocking(codex_plus_core::native_browser::read_status)
            .await
            .unwrap_or_else(|_| codex_plus_core::native_browser::BrowserStatus {
                state: "unavailable".into(),
                detail: String::new(),
            });
    let connection = codex_plus_core::native_browser_connection::check_connection().await;
    NativeBrowserDiagnostics {
        compatibility,
        connection,
    }
}

// 界面会轮询 / 聚焦时读：不占主线程。
#[tauri::command(async)]
pub fn load_settings(window: tauri::WebviewWindow) -> CommandResult<SettingsPayload> {
    if window.label() != crate::MAIN_WINDOW_LABEL {
        return failed("请从管理器主窗口操作。", fallback_settings_payload());
    }
    load_settings_impl()
}

// 供 Rust 端和目录迁移集成测试共用。仅上面的命令对 WebView 开放。
pub fn load_settings_impl() -> CommandResult<SettingsPayload> {
    let Ok(_guard) = relay_switch_mutex().lock() else {
        return failed(
            "供应商切换锁已损坏，请重启管理器后再试。",
            fallback_settings_payload(),
        );
    };
    let store = SettingsStore::default();
    let home = codex_plus_core::relay_config::default_codex_home_dir();
    if let Err(error) =
        codex_plus_core::aggregate_catalog::recover_pending_catalog_refresh(&store, &home)
    {
        return failed(
            &format!("模型目录存在待恢复操作：{error}"),
            fallback_settings_payload(),
        );
    }
    match codex_plus_core::provider_import::initialize_local_config_provider(&store, &home) {
        Ok(_) => {
            let settings = match store.load() {
                Ok(settings) => settings,
                Err(error) => {
                    return failed(
                        &format!("重新读取设置失败：{error}"),
                        fallback_settings_payload(),
                    );
                }
            };
            if let Err(error) =
                codex_plus_core::relay_config::migrate_managed_model_catalog_pointer_in_home(
                    &home, &settings,
                )
            {
                log_manager_event(
                    "manager.model_catalog_migration_failed",
                    json!({ "message": format!("{error:#}") }),
                );
            }
            ok(
                "设置已加载。",
                SettingsPayload {
                    revision: settings.settings_revision.clone(),
                    settings,
                    settings_path: codex_plus_core::paths::default_settings_path()
                        .to_string_lossy()
                        .to_string(),
                    user_scripts: user_script_inventory(),
                },
            )
        }
        Err(error) => failed(
            &format!("读取本机默认供应商失败：{error}"),
            fallback_settings_payload(),
        ),
    }
}

/// 托盘面板只读脱敏后的供应商摘要，不暴露完整设置或用户脚本清单。
#[tauri::command]
pub fn load_tray_settings() -> CommandResult<TraySettingsPayload> {
    match SettingsStore::default().load() {
        Ok(settings) => ok(
            "托盘设置已加载。",
            TraySettingsPayload {
                relay_profiles_enabled: settings.relay_profiles_enabled,
                active_relay_id: settings.active_relay_id,
                relay_profiles: settings
                    .relay_profiles
                    .iter()
                    .map(|profile| TrayRelayProfile {
                        id: profile.id.clone(),
                        name: profile.name.clone(),
                        model: codex_plus_core::relay_config::relay_profile_model(profile),
                        base_url: profile.base_url.trim().to_string(),
                        protocol: profile.protocol,
                        relay_mode: profile.relay_mode,
                    })
                    .collect(),
            },
        ),
        Err(error) => failed(
            &format!("读取托盘设置失败：{error}"),
            TraySettingsPayload {
                relay_profiles_enabled: false,
                active_relay_id: String::new(),
                relay_profiles: Vec::new(),
            },
        ),
    }
}

#[tauri::command]
pub fn save_imported_settings(
    window: tauri::WebviewWindow,
    settings: BackendSettings,
    expected_revision: String,
) -> CommandResult<SettingsPayload> {
    if window.label() != crate::MAIN_WINDOW_LABEL {
        return failed("请从管理器主窗口操作。", fallback_settings_payload());
    }
    save_imported_settings_impl(settings, expected_revision)
}

fn save_imported_settings_impl(
    settings: BackendSettings,
    expected_revision: String,
) -> CommandResult<SettingsPayload> {
    save_settings_inner(settings, Some(expected_revision), true)
}

#[tauri::command]
pub fn save_settings(
    window: tauri::WebviewWindow,
    settings: BackendSettings,
    expected_revision: Option<String>,
    validate_app_path: Option<bool>,
) -> CommandResult<SettingsPayload> {
    if window.label() != crate::MAIN_WINDOW_LABEL {
        return failed("请从管理器主窗口操作。", fallback_settings_payload());
    }
    save_settings_impl(settings, expected_revision, validate_app_path)
}

pub(crate) fn save_settings_impl(
    settings: BackendSettings,
    expected_revision: Option<String>,
    validate_app_path: Option<bool>,
) -> CommandResult<SettingsPayload> {
    // 已保存路径临时离线时仍可修改其他设置；明确选择路径时即使与旧值相同也要检查。
    if validate_app_path == Some(true)
        && !settings.codex_app_path.trim().is_empty()
        && normalized_codex_app_path_for_save(&settings.codex_app_path).is_empty()
    {
        return failed("无效的 Codex 应用路径，请选择已安装的 Codex 应用。", fallback_settings_payload());
    }
    save_settings_inner(settings, expected_revision, false)
}

fn save_settings_inner(
    mut settings: BackendSettings,
    expected_revision: Option<String>,
    importing: bool,
) -> CommandResult<SettingsPayload> {
    if let Some(revision) = expected_revision {
        settings.settings_revision = revision;
    }
    let requested_app_path = settings.codex_app_path.trim().to_owned();
    let mut settings = normalize_settings_before_save(settings);
    // 保存诊断：供应商模型列表被改小/改大时能直接看出「提交上来的到底是什么」。
    // 用户反馈过「删掉一行保存后又变回三行」，只有把每次保存的行数记下来才能区分
    // 「界面没提交改动」和「提交了又被别处覆盖」。
    log_manager_event(
        "manager.save_settings",
        json!({
            "activeRelayId": settings.active_relay_id,
            "relayProfiles": settings.relay_profiles.iter().map(|profile| json!({
                "id": profile.id,
                "modelCount": profile.model_list.lines().filter(|line| !line.trim().is_empty()).count(),
                "models": profile.model_list.lines().filter(|line| !line.trim().is_empty()).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        }),
    );
    let Ok(_guard) = relay_switch_mutex().lock() else {
        return failed(
            "供应商切换锁已损坏，请重启管理器后再试。",
            SettingsPayload {
                revision: settings.settings_revision.clone(),
                settings,
                settings_path: codex_plus_core::paths::default_settings_path()
                    .to_string_lossy()
                    .to_string(),
                user_scripts: user_script_inventory(),
            },
        );
    };
    let store = SettingsStore::default();
    let previous = match store.load() {
        Ok(previous) => previous,
        Err(error) => {
            return failed(
                &format!("读取已保存设置失败：{error}"),
                SettingsPayload {
                    revision: settings.settings_revision.clone(),
                    settings,
                    settings_path: codex_plus_core::paths::default_settings_path()
                        .to_string_lossy()
                        .to_string(),
                    user_scripts: user_script_inventory(),
                },
            );
        }
    };
    if !requested_app_path.is_empty() && settings.codex_app_path.is_empty() {
        if requested_app_path != previous.codex_app_path && !importing {
            return failed("无效的 Codex 应用路径，请选择已安装的 Codex 应用。", fallback_settings_payload());
        }
        // 升级后路径暂时失效或跨机器导入时，保留本机选择。只有显式清空才移除。
        settings.codex_app_path.clone_from(&previous.codex_app_path);
    }
    // 原生登录仅由独立选择命令更新，普通偏好表单不能覆盖刚发布的身份。
    settings.native_auth_selection = previous.native_auth_selection.clone();
    settings.chatgpt_compat_restore = previous.chatgpt_compat_restore;
    // 导入草稿使用预览时的版本，最终由 SettingsStore 在写锁内校验。
    if importing {
        settings.session_retention_policies = previous.session_retention_policies.clone();
    } else {
        settings.session_source_rules = previous.session_source_rules.clone();
    }
    match codex_plus_core::aggregate_catalog::save_with_active_catalog_refresh(
        &store,
        &codex_plus_core::relay_config::default_codex_home_dir(),
        &settings,
    ) {
        Ok(_) => {
            // 能共享的 Codex 直连供应商改了：共享供应商里引用它们的连接资料读取时就是现值，
            // 开着的 Agent 配置里写着的模型列表在后台重写一遍。
            let shared = |settings: &BackendSettings| {
                settings
                    .relay_profiles
                    .iter()
                    .filter(|relay| codex_plus_core::gateway::codex_link::linkable(relay))
                    .cloned()
                    .collect::<Vec<_>>()
            };
            if shared(&previous) != shared(&settings) {
                crate::gateway_commands::refresh_after_codex_profiles_changed();
            }
            codex_plus_launcher::sync_usage_history_capture();
            // 自动接管是常驻行为，保存后立刻生效，不必重启管理器。
            crate::auto_takeover::apply_enabled(settings.codex_app_auto_takeover);
            // 请求体上限是运行期策略：保存后立刻让正在运行的本地代理按新上限收请求，
            // 不必重启 Codex++/Codex。等待下一次 helper 启动的路径也会读到同一设置。
            codex_plus_core::launcher::set_http_body_limit_bytes(
                settings.helper_max_request_body_bytes(),
            );
            settings_payload("设置已保存。", "设置保存后重新读取失败")
        }
        Err(error) => failed(
            &format!("保存设置失败：{error:#}"),
            fallback_settings_payload(),
        ),
    }
}

#[tauri::command]
pub fn load_ccs_providers() -> CommandResult<CcsProvidersPayload> {
    let settings = match SettingsStore::default().load() {
        Ok(settings) => settings,
        Err(error) => return failed(&format!("读取设置失败：{error}"), CcsProvidersPayload::default()),
    };
    let preview = match codex_plus_core::ccs_import::preview_codex_providers(&settings.ccs_db_path) {
        Ok(preview) => preview,
        Err(error) => return failed(
            &format!("读取 cc-switch 供应商配置失败：{error}"),
            CcsProvidersPayload {
                configured_db_path: settings.ccs_db_path,
                ..Default::default()
            },
        ),
    };
    let source = preview.source;
    let imported = codex_plus_core::ccs_import::imported_source_ids(&settings, &source);
    let providers: Vec<_> = source.providers.into_iter().map(|row| CcsProviderEntry {
        source_id: row.source_id,
        name: row.name,
        base_url: row.base_url,
        protocol: row.protocol,
        has_key: !row.api_key.trim().is_empty(),
    }).collect();
    ok(
        &format!("已读取 cc-switch Codex 供应商配置：{} 个。", providers.len()),
        CcsProvidersPayload {
            imported,
            db_path: source.db_path.to_string_lossy().to_string(),
            configured_db_path: source.configured_db_path,
            fallback_reason: source.fallback_reason,
            preview_revision: preview.revision,
            skipped: preview.skipped,
            providers,
        },
    )
}

/// `only` 是导入对话框里勾选的条目（`sourceId`）；不传就是全部（旧行为）。
#[tauri::command(async)]
pub fn import_ccs_providers(
    bindings: Option<std::collections::BTreeMap<String, String>>,
    only: Option<Vec<String>>,
    preview_revision: String,
) -> CommandResult<SettingsPayload> {
    let store = SettingsStore::default();
    let mut settings = match store.load() {
        Ok(settings) => settings,
        Err(error) => {
            return failed(
                &format!("读取设置失败：{error}"),
                fallback_settings_payload(),
            );
        }
    };
    let source = match codex_plus_core::ccs_import::preview_codex_providers(&settings.ccs_db_path)
        .and_then(|preview| preview.select(&preview_revision, only.as_deref()))
    {
        Ok(source) => source,
        Err(error) => return failed(
            &format!("读取 cc-switch 供应商配置失败：{error}"),
            fallback_settings_payload(),
        ),
    };
    let (imported, linked) = match codex_plus_core::ccs_import::import_providers_with_origins(
        &mut settings,
        &source,
        &bindings.unwrap_or_default(),
    ) {
        Ok(counts) => counts,
        Err(error) => {
            return failed(
                &format!("导入 cc-switch 失败：{error}"),
                fallback_settings_payload(),
            );
        }
    };
    if imported == 0 && linked == 0 {
        return settings_payload("供应商均已导入，保留已有配置。", "设置读取失败");
    }
    match store.save(&settings) {
        Ok(()) => settings_payload(
            &format!("已导入 {imported} 个供应商，关联 {linked} 个已有供应商；已有配置未覆盖。"),
            "导入后读取设置失败",
        ),
        Err(error) => failed(
            &format!("保存 cc-switch 供应商失败：{error}"),
            fallback_settings_payload(),
        ),
    }
}

/// 「从第三方导入」的 Magpie 一栏：列出它的供应商（不含 Key），标出已经导入过的。只读 Magpie 的文件。
#[tauri::command(async)]
pub fn load_magpie_providers() -> CommandResult<MagpieProvidersPayload> {
    let path = codex_plus_core::magpie_import::default_providers_path();
    let settings = SettingsStore::default().load().unwrap_or_default();
    let imported = codex_plus_core::magpie_import::imported_ids(&settings, &path);
    let gateway = codex_plus_core::magpie_import::gateway_provider().map(|gateway| MagpieGatewayEntry {
        imported: imported.contains(&gateway.id),
        source_id: gateway.id,
        base_url: gateway.base_url,
    });
    let payload = |providers| MagpieProvidersPayload {
        path: path.to_string_lossy().to_string(),
        found: path.is_file(),
        providers,
        gateway: gateway.clone(),
    };
    match codex_plus_core::magpie_import::list_providers_at(&path) {
        Ok(providers) => {
            let entries: Vec<MagpieProviderEntry> = providers
                .into_iter()
                .map(|provider| MagpieProviderEntry {
                    imported: imported.contains(&provider.id),
                    source_id: provider.id,
                    name: provider.name,
                    base_url: provider.base_url,
                    protocol: provider.protocol,
                    disabled: provider.disabled,
                    has_key: !provider.api_key.is_empty(),
                })
                .collect();
            ok(
                &format!("已读取 Magpie 的供应商：{} 个。", entries.len()),
                payload(entries),
            )
        }
        Err(error) => failed(&format!("读取 Magpie 的供应商失败：{error:#}"), payload(Vec::new())),
    }
}

/// 把勾选的 Magpie 条目导入成直连供应商：各家供应商是复制，`@gateway` 是把 Magpie 本身当作一个上游。
/// 已导入过的跳过，已有配置不覆盖。
#[tauri::command]
pub fn import_magpie_providers(ids: Vec<String>) -> CommandResult<SettingsPayload> {
    let store = SettingsStore::default();
    let mut settings = match store.load() {
        Ok(settings) => settings,
        Err(error) => {
            return failed(
                &format!("读取设置失败：{error}"),
                fallback_settings_payload(),
            );
        }
    };
    let path = codex_plus_core::magpie_import::default_providers_path();
    let (imported, skipped) =
        match codex_plus_core::magpie_import::import_into_settings(&mut settings, &path, &ids) {
            Ok(counts) => counts,
            Err(error) => {
                return failed(
                    &format!("导入 Magpie 失败：{error:#}"),
                    fallback_settings_payload(),
                );
            }
        };
    if imported == 0 {
        return settings_payload("勾选的供应商都已导入，保留已有配置。", "设置读取失败");
    }
    match store.save(&settings) {
        Ok(()) => settings_payload(
            &if skipped > 0 {
                format!("已从 Magpie 导入 {imported} 个供应商，{skipped} 个之前导入过；已有配置未覆盖。")
            } else {
                format!("已从 Magpie 导入 {imported} 个供应商。")
            },
            "导入后读取设置失败",
        ),
        Err(error) => failed(
            &format!("保存 Magpie 供应商失败：{error}"),
            fallback_settings_payload(),
        ),
    }
}

// 界面会轮询 / 聚焦时读：不占主线程。
#[tauri::command(async)]
pub fn load_pending_provider_import() -> CommandResult<PendingProviderImportPayload> {
    match codex_plus_core::provider_import::load_pending_provider_import_with_fingerprint() {
        Ok(pending) => ok(
            "待确认供应商导入已读取。",
            PendingProviderImportPayload::from_pending(pending),
        ),
        Err(error) => failed(
            &format!("读取待确认供应商导入失败：{error}"),
            PendingProviderImportPayload::empty(),
        ),
    }
}

/// `fingerprint` 是弹窗展示时拿到的指纹；pending 期间被新链接覆盖时拒绝写入，让用户重新确认。
/// 导入目标与导入内容取自同一次读取。
#[tauri::command]
pub fn confirm_pending_provider_import(fingerprint: String) -> CommandResult<SettingsPayload> {
    match codex_plus_core::provider_import::confirm_pending_provider_import_matching(&fingerprint) {
        Ok(Some(confirmed)) => {
            let result = confirmed.result;
            let message = match (confirmed.to_pool, result.imported) {
                (true, true) => {
                    crate::gateway_commands::after_url_pool_import(result.profile_id.clone());
                    format!("已加入网关共享供应商：{}，正在从上游获取模型。", result.profile_name)
                }
                (true, false) => format!("共享供应商里已有相同地址和 Key 的供应商：{}。", result.profile_name),
                (false, true) => format!("已导入供应商配置：{}。", result.profile_name),
                (false, false) => format!("供应商配置已存在：{}。", result.profile_name),
            };
            settings_payload(&message, "供应商导入后重新读取设置失败")
        }
        Ok(None) => settings_payload("没有待确认的供应商导入。", "设置读取失败"),
        Err(error)
            if error
                .downcast_ref::<codex_plus_core::provider_import::PendingProviderImportChanged>()
                .is_some() =>
        {
            failed(
                &error.to_string(),
                settings_payload_value().unwrap_or_else(|(_, payload)| payload),
            )
        }
        Err(error) => failed(
            &format!("导入供应商配置失败：{error}"),
            settings_payload_value().unwrap_or_else(|(_, payload)| payload),
        ),
    }
}

/// 只取消用户看到的那一条；期间被新链接覆盖时保留新的，并返回给界面重新展示。
#[tauri::command]
pub fn dismiss_pending_provider_import(
    fingerprint: Option<String>,
) -> CommandResult<PendingProviderImportPayload> {
    match codex_plus_core::provider_import::dismiss_pending_provider_import_matching(
        fingerprint.as_deref(),
    ) {
        Ok(remaining) => ok(
            "已取消供应商导入。",
            PendingProviderImportPayload::from_pending(remaining),
        ),
        Err(error) => failed(
            &format!("取消供应商导入失败：{error}"),
            PendingProviderImportPayload::empty(),
        ),
    }
}

#[tauri::command]
pub async fn list_local_sessions(
    request: Option<ListLocalSessionsRequest>,
) -> CommandResult<LocalSessionsPayload> {
    let offset = request.as_ref().map_or(0, |request| request.offset);
    let limit = request
        .as_ref()
        .map_or(DEFAULT_LOCAL_SESSIONS_PAGE_SIZE, |request| request.limit)
        .clamp(1, MAX_LOCAL_SESSIONS_PAGE_SIZE);
    match tauri::async_runtime::spawn_blocking(move || list_local_sessions_blocking(request)).await
    {
        Ok(result) => result,
        Err(error) => failed(
            &format!("会话查询后台任务失败：{error}"),
            LocalSessionsPayload::empty(offset, limit),
        ),
    }
}

#[tauri::command]
pub async fn list_project_sessions(
    request: ListProjectSessionsRequest,
) -> CommandResult<LocalSessionsPayload> {
    match tauri::async_runtime::spawn_blocking(move || list_project_sessions_blocking(request.cwd))
        .await
    {
        Ok(result) => result,
        Err(error) => failed(
            &format!("项目会话查询后台任务失败：{error}"),
            LocalSessionsPayload::empty(0, 1),
        ),
    }
}

#[tauri::command]
pub async fn list_source_group_sessions(
    request: ListSourceGroupSessionsRequest,
) -> CommandResult<LocalSessionsPayload> {
    match tauri::async_runtime::spawn_blocking(move || {
        let home = codex_plus_core::codex_sqlite::default_codex_home_dir();
        list_source_group_sessions_with_store_and_home(request, &SettingsStore::default(), &home)
    })
    .await
    {
        Ok(result) => result,
        Err(error) => failed(
            &format!("来源组会话查询后台任务失败：{error}"),
            LocalSessionsPayload::empty(0, 1),
        ),
    }
}

fn load_session_source_rules(store: &SettingsStore) -> anyhow::Result<Vec<SessionSourceRule>> {
    let rules = store.load()?.session_source_rules;
    validate_session_source_rules(&rules)?;
    Ok(rules)
}

/// 会话列表和整组查询共用一个分页器：索引按库文件指纹缓存。
fn local_session_page(
    home: &Path,
    db_paths: &[PathBuf],
    filter: &codex_plus_data::LocalSessionFilter,
    offset: usize,
    limit: usize,
    rules: &[SessionSourceRule],
) -> codex_plus_data::LocalSessionPage {
    static PAGER: std::sync::OnceLock<std::sync::Mutex<codex_plus_data::LocalSessionPager>> =
        std::sync::OnceLock::new();
    match PAGER.get_or_init(Default::default).lock() {
        Ok(mut pager) => {
            pager.list_filtered_page_with_rules(home, db_paths, filter, offset, limit, rules)
        }
        Err(_) => codex_plus_data::LocalSessionPage {
            errors: vec!["会话查询缓存不可用，请重启管理窗口。".to_string()],
            ..Default::default()
        },
    }
}

fn local_sessions_payload(
    db_paths: &[PathBuf],
    page: codex_plus_data::LocalSessionPage,
    filter: &codex_plus_data::LocalSessionFilter,
    offset: usize,
    limit: usize,
    source_rules_revision: String,
) -> LocalSessionsPayload {
    LocalSessionsPayload {
        db_path: db_paths
            .first()
            .map(|path| path.to_string_lossy().to_string())
            .unwrap_or_default(),
        db_paths: db_paths
            .iter()
            .map(|path| path.to_string_lossy().to_string())
            .collect(),
        sessions: page.sessions,
        offset,
        limit,
        has_more: page.has_more,
        total_count: page.total_count,
        projects: page
            .projects
            .into_iter()
            .map(|(path, count)| LocalSessionProjectCount { path, count })
            .collect(),
        source_groups: page.source_groups,
        source_group_key: filter.source_group_key.clone(),
        source_rules_revision,
        query: filter.query.clone(),
        archived: filter.archived,
    }
}

fn list_project_sessions_blocking(cwd: String) -> CommandResult<LocalSessionsPayload> {
    let home = codex_plus_core::codex_sqlite::default_codex_home_dir();
    list_project_sessions_with_store_and_home(cwd, &SettingsStore::default(), &home)
}

fn list_project_sessions_with_store_and_home(
    cwd: String,
    store: &SettingsStore,
    home: &Path,
) -> CommandResult<LocalSessionsPayload> {
    let rules = match load_session_source_rules(store) {
        Ok(rules) => rules,
        Err(error) => {
            return failed(
                &format!("读取会话来源规则失败：{error}"),
                LocalSessionsPayload::empty(0, 1),
            );
        }
    };
    let db_paths = codex_plus_core::codex_sqlite::codex_session_db_paths_from_home(home);
    let filter = codex_plus_data::LocalSessionFilter {
        cwd: Some(cwd),
        ..Default::default()
    };
    let page = local_session_page(home, &db_paths, &filter, 0, usize::MAX, &rules);
    let errors = page.errors.clone();
    let mut payload =
        local_sessions_payload(&db_paths, page, &filter, 0, 1, session_source_rules_revision(&rules));
    payload.limit = payload.sessions.len().max(1);
    if errors.is_empty() {
        ok(
            &format!("已读取项目全部 {} 个会话。", payload.total_count),
            payload,
        )
    } else {
        failed(
            &format!("读取项目会话时出现部分错误：{}", errors.join("; ")),
            payload,
        )
    }
}

fn list_local_sessions_blocking(
    request: Option<ListLocalSessionsRequest>,
) -> CommandResult<LocalSessionsPayload> {
    let home = codex_plus_core::codex_sqlite::default_codex_home_dir();
    list_local_sessions_with_store_and_home(request, &SettingsStore::default(), &home)
}

fn list_local_sessions_with_store_and_home(
    request: Option<ListLocalSessionsRequest>,
    store: &SettingsStore,
    home: &Path,
) -> CommandResult<LocalSessionsPayload> {
    let request = request.unwrap_or(ListLocalSessionsRequest {
        offset: 0,
        limit: DEFAULT_LOCAL_SESSIONS_PAGE_SIZE,
        query: String::new(),
        cwd: None,
        archived: None,
        source_group_key: None,
    });
    let offset = request.offset;
    let limit = request.limit.clamp(1, MAX_LOCAL_SESSIONS_PAGE_SIZE);
    let filter = codex_plus_data::LocalSessionFilter {
        query: request.query.trim().to_string(),
        cwd: request.cwd.filter(|cwd| !cwd.trim().is_empty()),
        archived: request.archived,
        source_group_key: request.source_group_key.filter(|key| !key.trim().is_empty()),
    };
    if let Some(key) = &filter.source_group_key
        && validate_source_group_key(key).is_err()
    {
        return failed("无效的会话来源组键。", LocalSessionsPayload::empty(offset, limit));
    }
    let rules = match load_session_source_rules(store) {
        Ok(rules) => rules,
        Err(error) => {
            return failed(
                &format!("读取会话来源规则失败：{error}"),
                LocalSessionsPayload::empty(offset, limit),
            );
        }
    };
    let db_paths = codex_plus_core::codex_sqlite::codex_session_db_paths_from_home(home);
    let page = local_session_page(home, &db_paths, &filter, offset, limit, &rules);
    let errors = page.errors.clone();
    let payload = local_sessions_payload(
        &db_paths, page, &filter, offset, limit, session_source_rules_revision(&rules),
    );
    let page_number = (offset / limit).saturating_add(1);
    if errors.is_empty() {
        ok(
            &format!(
                "已读取第 {page_number} 页，共 {} 个本地会话。",
                payload.sessions.len()
            ),
            payload,
        )
    } else {
        failed(
            &format!("读取部分本地会话失败：{}", errors.join("; ")),
            payload,
        )
    }
}

fn list_source_group_sessions_with_store_and_home(
    request: ListSourceGroupSessionsRequest,
    store: &SettingsStore,
    home: &Path,
) -> CommandResult<LocalSessionsPayload> {
    if validate_source_group_key(&request.source_group_key).is_err() {
        return failed("无效的会话来源组键。", LocalSessionsPayload::empty(0, 1));
    }
    let rules = match load_session_source_rules(store) {
        Ok(rules) => rules,
        Err(error) => {
            return failed(
                &format!("读取会话来源规则失败：{error}"),
                LocalSessionsPayload::empty(0, 1),
            );
        }
    };
    let revision = session_source_rules_revision(&rules);
    let filter = codex_plus_data::LocalSessionFilter {
        query: request.query.trim().to_string(),
        cwd: request.cwd.filter(|cwd| !cwd.trim().is_empty()),
        archived: request.archived,
        source_group_key: Some(request.source_group_key),
    };
    if request.expected_source_rules_revision.as_ref().is_some_and(|expected| expected != &revision) {
        return failed(
            "source_rules_revision_conflict：会话来源规则已更新，请刷新列表后重试。",
            LocalSessionsPayload {
                source_rules_revision: revision,
                source_group_key: filter.source_group_key,
                query: filter.query,
                archived: filter.archived,
                ..LocalSessionsPayload::empty(0, 1)
            },
        );
    }
    let db_paths = match codex_plus_core::codex_sqlite::session_db_paths_for_selection(home) {
        Ok(paths) => paths,
        Err(error) => return failed(
            &format!("读取来源组会话时出现部分错误：{error:#}"),
            LocalSessionsPayload::empty(0, 1),
        ),
    };
    let page = local_session_page(home, &db_paths, &filter, 0, usize::MAX, &rules);
    let errors = page.errors.clone();
    let mut payload = local_sessions_payload(&db_paths, page, &filter, 0, 1, revision);
    payload.limit = payload.sessions.len().max(1);
    if errors.is_empty() {
        ok(&format!("已读取来源组全部 {} 个会话。", payload.total_count), payload)
    } else {
        failed(&format!("读取来源组会话时出现部分错误：{}", errors.join("; ")), payload)
    }
}

#[tauri::command]
pub fn save_session_source_rules(
    request: SaveSessionSourceRulesRequest,
) -> CommandResult<SaveSessionSourceRulesPayload> {
    save_session_source_rules_with_store(request, &SettingsStore::default())
}

fn save_session_source_rules_with_store(
    request: SaveSessionSourceRulesRequest,
    store: &SettingsStore,
) -> CommandResult<SaveSessionSourceRulesPayload> {
    match store.save_session_source_rules_and_sync_retention(
        request.rules,
        request.expected_revision.as_deref(),
    ) {
        Ok((saved, disabled_policy_group_keys)) => ok(
            "已保存会话来源规则。",
            SaveSessionSourceRulesPayload {
                source_rules_revision: session_source_rules_revision(&saved.session_source_rules),
                rules: saved.session_source_rules,
                settings_revision: saved.settings_revision,
                disabled_policy_group_keys,
            },
        ),
        Err(error) => failed(
            &format!("保存会话来源规则失败：{error}"),
            SaveSessionSourceRulesPayload {
                rules: Vec::new(),
                source_rules_revision: String::new(),
                settings_revision: String::new(),
                disabled_policy_group_keys: Vec::new(),
            },
        ),
    }
}

#[tauri::command]
pub fn save_session_retention_policy(
    request: SaveSessionRetentionPolicyRequest,
) -> CommandResult<SaveSessionRetentionPolicyPayload> {
    save_session_retention_policy_with_store(request, &SettingsStore::default())
}

fn save_session_retention_policy_with_store(
    request: SaveSessionRetentionPolicyRequest,
    store: &SettingsStore,
) -> CommandResult<SaveSessionRetentionPolicyPayload> {
    match store.save_session_retention_policy(request.policy, request.expected_revision.as_deref()) {
        Ok((policies, settings_revision)) => ok(
            "已保存会话保留策略。",
            SaveSessionRetentionPolicyPayload {
                policies,
                settings_revision,
            },
        ),
        Err(error) => failed(
            &format!("保存会话保留策略失败：{error:#}"),
            SaveSessionRetentionPolicyPayload::default(),
        ),
    }
}

#[tauri::command]
pub async fn get_session_retention_status() -> CommandResult<SessionRetentionStatusPayload> {
    match tauri::async_runtime::spawn_blocking(session_retention::status).await {
        Ok(payload) => retention_status_result(payload),
        Err(error) => retention_status_result(SessionRetentionStatusPayload {
            state_error: Some(error.to_string()),
            ..SessionRetentionStatusPayload::default()
        }),
    }
}

pub(super) fn retention_status_result(
    payload: SessionRetentionStatusPayload,
) -> CommandResult<SessionRetentionStatusPayload> {
    if let Some(error) = &payload.state_error {
        failed(&format!("读取会话保留状态失败：{error}"), payload)
    } else {
        ok("已读取会话保留状态。", payload)
    }
}

fn failed_retention_undo(
    operation_id: String,
    message: &str,
) -> CommandResult<SessionRetentionUndoPayload> {
    failed(
        message,
        SessionRetentionUndoPayload {
            inspection: UndoInspection {
                operation_id,
                thread_id: String::new(),
                status: UndoStatus::Unverified,
                parts: Vec::new(),
                can_undo: false,
            },
        },
    )
}

#[tauri::command]
pub async fn inspect_session_retention_undo(
    request: SessionRetentionOperationRequest,
) -> CommandResult<SessionRetentionUndoPayload> {
    run_retention_operation(request, inspect_session_retention_undo_with_store).await
}

pub(super) fn inspect_session_retention_undo_with_store(
    request: SessionRetentionOperationRequest,
    home: &Path,
    store: &RetentionStateStore,
) -> CommandResult<SessionRetentionUndoPayload> {
    match codex_plus_data::inspect_retention_undo(home, store, &request.operation_id) {
        Ok(inspection) => ok("已检查撤销记录。", SessionRetentionUndoPayload { inspection }),
        Err(error) => failed_retention_undo(
            request.operation_id,
            &format!("检查撤销记录失败：{error:#}"),
        ),
    }
}

#[tauri::command]
pub async fn undo_session_retention(
    request: SessionRetentionOperationRequest,
) -> CommandResult<SessionRetentionUndoPayload> {
    run_retention_operation(request, undo_session_retention_with_store).await
}

async fn run_retention_operation(
    request: SessionRetentionOperationRequest,
    operation: impl FnOnce(
        SessionRetentionOperationRequest,
        &Path,
        &RetentionStateStore,
    ) -> CommandResult<SessionRetentionUndoPayload>
    + Send
    + 'static,
) -> CommandResult<SessionRetentionUndoPayload> {
    let fallback = request.operation_id.clone();
    match tauri::async_runtime::spawn_blocking(move || {
        let home = codex_plus_core::codex_sqlite::default_codex_home_dir();
        match RetentionStateStore::for_codex_home(&home) {
            Ok(store) => operation(request, &home, &store),
            Err(error) => failed_retention_undo(
                request.operation_id,
                &format!("无法读取撤销记录：{error:#}"),
            ),
        }
    })
    .await
    {
        Ok(result) => result,
        Err(error) => failed_retention_undo(fallback, &format!("会话撤销后台任务失败：{error}")),
    }
}

pub(super) fn undo_session_retention_with_store(
    request: SessionRetentionOperationRequest,
    home: &Path,
    store: &RetentionStateStore,
) -> CommandResult<SessionRetentionUndoPayload> {
    let _mutation = match session_retention::lock_session_mutation() {
        Ok(guard) => guard,
        Err(message) => return failed_retention_undo(request.operation_id, message),
    };
    match codex_plus_data::undo_retention_record(home, store, &request.operation_id) {
        Ok(inspection) if inspection.status == UndoStatus::AlreadyRestored => {
            ok("会话已恢复。", SessionRetentionUndoPayload { inspection })
        }
        Ok(inspection) => failed(
            "未能确认会话完整恢复，请查看撤销记录。",
            SessionRetentionUndoPayload { inspection },
        ),
        Err(error) => {
            let message = format!("恢复会话失败：{error:#}");
            // A failed write can leave an operation partially restored. Read back its real status.
            match codex_plus_data::inspect_retention_undo(home, store, &request.operation_id) {
                Ok(inspection) => failed(&message, SessionRetentionUndoPayload { inspection }),
                Err(_) => failed_retention_undo(request.operation_id, &message),
            }
        }
    }
}

/// 删除一个 Codex 会话（先备份，结果里带撤销用的 token）。在后台线程执行，不卡界面。
#[tauri::command]
pub async fn delete_local_session(
    window: tauri::WebviewWindow,
    request: DeleteLocalSessionRequest,
) -> CommandResult<DeleteResult> {
    if window.label() != crate::MAIN_WINDOW_LABEL {
        return failed_delete_result(
            "请从管理器主窗口操作。".to_string(),
            request.session_id,
            None,
        );
    }
    let session_id = request.session_id.clone();
    match tauri::async_runtime::spawn_blocking(move || delete_local_session_blocking(request)).await
    {
        Ok(result) => result,
        Err(error) => failed_delete_result(
            format!("删除会话后台任务失败：{error}"),
            session_id,
            None,
        ),
    }
}

fn failed_delete_result(
    message: String,
    session_id: String,
    undo_token: Option<String>,
) -> CommandResult<DeleteResult> {
    failed(
        &message,
        DeleteResult {
            status: codex_plus_core::models::DeleteStatus::Failed,
            session_id,
            message: message.clone(),
            undo_token,
            backup_path: None,
        },
    )
}

/// 一次删除多个 Codex 会话：逐个删除并备份，汇总成一条结果；所有备份合成一个撤销 token。
#[tauri::command]
pub async fn delete_local_sessions(
    request: DeleteLocalSessionsRequest,
) -> CommandResult<DeleteLocalSessionsPayload> {
    match tauri::async_runtime::spawn_blocking(move || delete_local_sessions_blocking(request))
        .await
    {
        Ok(result) => result,
        Err(error) => failed(
            &format!("批量删除后台任务失败：{error}"),
            DeleteLocalSessionsPayload {
                results: Vec::new(),
                succeeded: 0,
                failed: 0,
                undo_token: None,
            },
        ),
    }
}

fn delete_local_sessions_blocking(
    request: DeleteLocalSessionsRequest,
) -> CommandResult<DeleteLocalSessionsPayload> {
    let _mutation = match session_retention::lock_session_mutation() {
        Ok(guard) => guard,
        Err(message) => {
            return failed(
                message,
                DeleteLocalSessionsPayload {
                    results: Vec::new(),
                    succeeded: 0,
                    failed: 0,
                    undo_token: None,
                },
            );
        }
    };
    let mut seen = std::collections::HashSet::new();
    let mut results = Vec::new();
    let mut tokens = Vec::new();
    for session in request.sessions {
        if !seen.insert(session.session_id.trim().to_string()) {
            continue;
        }
        let title = if session.title.trim().is_empty() {
            session.session_id.clone()
        } else {
            session.title.clone()
        };
        let result = delete_local_session_under_guard(session);
        if let Some(token) = result.payload.undo_token.as_deref() {
            tokens.extend(
                serde_json::from_str::<Vec<String>>(token)
                    .unwrap_or_else(|_| vec![token.to_string()]),
            );
        }
        results.push(DeletedLocalSession {
            session_id: result.payload.session_id.clone(),
            title,
            deleted: result.status == "ok",
            message: result.message,
        });
    }
    let succeeded = results.iter().filter(|item| item.deleted).count();
    let failed_count = results.len() - succeeded;
    let undo_token = match tokens.len() {
        0 => None,
        1 => tokens.pop(),
        _ => Some(json!(tokens).to_string()),
    };
    let message = if failed_count == 0 {
        format!("已删除 {succeeded} 个会话。")
    } else {
        format!(
            "已删除 {succeeded} 个，失败 {failed_count} 个：{}",
            results
                .iter()
                .filter(|item| !item.deleted)
                .take(3)
                .map(|item| format!("{}（{}）", item.title, item.message))
                .collect::<Vec<_>>()
                .join("；")
        )
    };
    let status = if succeeded > 0 || failed_count == 0 {
        "ok"
    } else {
        "failed"
    };
    CommandResult {
        status: status.to_string(),
        message,
        payload: DeleteLocalSessionsPayload {
            results,
            succeeded,
            failed: failed_count,
            undo_token,
        },
    }
}

/// 撤销刚才的删除：按删除结果里的 token 从备份恢复会话记录、rollout 文件和侧栏索引。
#[tauri::command]
pub async fn undo_delete_local_sessions(token: String) -> CommandResult<DeleteResult> {
    let fallback = token.clone();
    match tauri::async_runtime::spawn_blocking(move || undo_delete_local_sessions_blocking(&token))
        .await
    {
        Ok(result) => result,
        Err(error) => failed_delete_result(
            format!("撤销删除后台任务失败：{error}"),
            String::new(),
            Some(fallback),
        ),
    }
}

fn undo_delete_local_sessions_blocking(token: &str) -> CommandResult<DeleteResult> {
    let _mutation = match session_retention::lock_session_mutation() {
        Ok(guard) => guard,
        Err(message) => {
            return failed_delete_result(message.into(), String::new(), Some(token.into()));
        }
    };
    let home = codex_plus_core::codex_sqlite::default_codex_home_dir();
    let db_paths = codex_plus_core::codex_sqlite::writable_session_db_paths_from_home(&home);
    let Some(primary) = db_paths.first().cloned() else {
        return failed_delete_result(
            "找不到 Codex 会话数据库，无法撤销删除。".to_string(),
            String::new(),
            Some(token.to_string()),
        );
    };
    let adapter = codex_plus_data::SQLiteStorageAdapter::new(
        primary,
        codex_plus_data::BackupStore::new(
            codex_plus_core::paths::default_app_state_dir().join("backups"),
        ),
    )
    .with_allowed_db_paths(db_paths)
    .with_codex_home(&home);
    let mut result = adapter.undo(token);
    log_manager_event(
        "manager.undo_delete_local_sessions",
        json!({ "status": format!("{:?}", result.status), "message": result.message }),
    );
    let undone = matches!(
        result.status,
        codex_plus_core::models::DeleteStatus::Undone
    );
    result.message = if undone {
        "已从备份恢复删除的会话。".to_string()
    } else {
        format!("撤销删除失败：{}", result.message)
    };
    CommandResult {
        status: if undone { "ok" } else { "failed" }.to_string(),
        message: result.message.clone(),
        payload: result,
    }
}

fn delete_local_session_blocking(request: DeleteLocalSessionRequest) -> CommandResult<DeleteResult> {
    let _mutation = match session_retention::lock_session_mutation() {
        Ok(guard) => guard,
        Err(message) => return failed_delete_result(message.into(), request.session_id, None),
    };
    delete_local_session_under_guard(request)
}

fn delete_local_session_under_guard(
    request: DeleteLocalSessionRequest,
) -> CommandResult<DeleteResult> {
    let session_id = request.session_id.trim();
    if session_id.is_empty() {
        return failed(
            "会话 ID 不能为空。",
            DeleteResult {
                status: codex_plus_core::models::DeleteStatus::Failed,
                session_id: String::new(),
                message: "会话 ID 不能为空。".to_string(),
                undo_token: None,
                backup_path: None,
            },
        );
    }
    let session = SessionRef {
        session_id: session_id.to_string(),
        title: request.title,
        host_id: Some("local".into()),
    };
    let home = codex_plus_core::codex_sqlite::default_codex_home_dir();
    let allowed_paths = codex_plus_core::codex_sqlite::writable_session_db_paths_from_home(&home);
    let mut candidate_paths = Vec::new();
    if let Some(path) = request
        .db_path
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty())
    {
        let requested = PathBuf::from(path);
        let requested_canon = fs::canonicalize(&requested).ok();
        let matched = allowed_paths.iter().find(|allowed| {
            *allowed == &requested
                || requested_canon
                    .as_ref()
                    .zip(fs::canonicalize(allowed).ok().as_ref())
                    .is_some_and(|(a, b)| a == b)
        });
        let Some(allowed_path) = matched else {
            return failed_delete_result(
                "指定的会话数据库路径不在 Codex 会话目录范围内，已拒绝操作。".to_string(),
                session_id.to_string(),
                None,
            );
        };
        candidate_paths.push(allowed_path.clone());
    }
    let selected_db = candidate_paths.first().cloned();
    for path in allowed_paths {
        if !candidate_paths.iter().any(|candidate| candidate == &path) {
            candidate_paths.push(path);
        }
    }
    log_manager_event(
        "manager.delete_local_session.start",
        json!({
            "session_id": session_id,
            "title": session.title,
            "requested_db_path": request.db_path,
            "candidate_paths": candidate_paths
                .iter()
                .map(|path| path.to_string_lossy().to_string())
                .collect::<Vec<_>>(),
        }),
    );
    let result = codex_plus_data::storage::delete_selected_local_from_paths(
        candidate_paths.clone(),
        codex_plus_data::BackupStore::new(
            codex_plus_core::paths::default_app_state_dir().join("backups"),
        ),
        &session,
        Some(&home),
        selected_db.as_deref(),
    );
    log_manager_event(
        "manager.delete_local_session.finish",
        json!({
            "session_id": session_id,
            "final_status": format!("{:?}", result.status),
            "final_message": result.message,
            "candidate_paths": candidate_paths
                .iter()
                .map(|path| path.to_string_lossy().to_string())
                .collect::<Vec<_>>(),
        }),
    );
    let status = if matches!(
        result.status,
        codex_plus_core::models::DeleteStatus::LocalDeleted
    ) {
        "ok"
    } else {
        "failed"
    };
    CommandResult {
        status: status.to_string(),
        message: result.message.clone(),
        payload: result,
    }
}

#[tauri::command]
pub async fn archive_local_sessions(request: ArchiveLocalSessionsRequest) -> CommandResult<Value> {
    match tauri::async_runtime::spawn_blocking(move || archive_local_sessions_blocking(request))
        .await
    {
        Ok(result) => result,
        Err(error) => failed(&format!("批量归档后台任务失败：{error}"), json!({})),
    }
}

fn archive_local_sessions_blocking(request: ArchiveLocalSessionsRequest) -> CommandResult<Value> {
    let _mutation = match session_retention::lock_session_mutation() {
        Ok(guard) => guard,
        Err(message) => return failed(message, json!({ "succeeded": 0, "failed": 0 })),
    };
    if request.sessions.is_empty() {
        return failed(
            "没有选择要归档的会话。",
            json!({ "succeeded": 0, "failed": 0 }),
        );
    }
    let home = codex_plus_core::codex_sqlite::default_codex_home_dir();
    let _lifecycle = match codex_plus_data::try_acquire_provider_sync_lifecycle_guard(Some(&home)) {
        Ok(guard) => guard,
        Err(error) => {
            return failed(
                &format!("会话同步正在进行或锁不可用，未归档：{error}"),
                json!({ "succeeded": 0, "failed": 0 }),
            );
        }
    };
    let allowed_paths = match managed_archive_paths(&home) {
        Ok(paths) => paths,
        Err(error) => return failed(&error.to_string(), json!({ "succeeded": 0, "failed": 0 })),
    };
    let mut succeeded_ids = Vec::new();
    let mut failures = Vec::new();
    for session in request.sessions {
        let path = PathBuf::from(&session.db_path);
        let canonical = match std::fs::canonicalize(&path) {
            Ok(path) => path,
            Err(error) => {
                failures.push(format!("{}：数据库不可用：{error}", session.id));
                continue;
            }
        };
        if !allowed_paths.contains(&canonical) {
            failures.push(format!("{}：数据库不属于当前 Codex 会话库", session.id));
            continue;
        }
        match archive_one_local_session(&allowed_paths, &session.id, request.archived) {
            Ok(()) => succeeded_ids.push(session.id),
            Err(error) => failures.push(format!("{}：{error}", session.id)),
        }
    }
    let succeeded = succeeded_ids.len();
    let failed_count = failures.len();
    let status = if failed_count == 0 || succeeded > 0 { "ok" } else { "failed" };
    let message = if failed_count == 0 {
        format!(
            "已{} {} 个会话。",
            if request.archived {
                "归档"
            } else {
                "取消归档"
            },
            succeeded
        )
    } else {
        format!(
            "已{} {} 个，失败 {} 个：{}",
            if request.archived {
                "归档"
            } else {
                "取消归档"
            },
            succeeded,
            failed_count,
            failures
                .iter()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join("；")
        )
    };
    CommandResult {
        status: status.to_string(),
        message,
        payload: json!({ "succeeded": succeeded, "succeededIds": succeeded_ids, "failed": failed_count, "errors": failures }),
    }
}

fn managed_archive_paths(home: &Path) -> anyhow::Result<Vec<PathBuf>> {
    // 不能按只读列表探测结果排除暂时锁定的副本，归档时需在写入前逐库确认表结构。
    let mut paths = Vec::new();
    for path in codex_plus_core::codex_sqlite::retention_writable_db_paths(home)? {
        if path.try_exists()? {
            anyhow::ensure!(
                !path.is_symlink() && !path.parent().is_some_and(Path::is_symlink),
                "受管会话库路径不能是符号链接"
            );
            paths.push(path);
        }
    }
    Ok(paths)
}

fn archive_one_local_session(paths: &[PathBuf], session_id: &str, archived: bool) -> anyhow::Result<()> {
    let (mut db, schemas) = codex_plus_core::codex_sqlite::open_joined_session_dbs(paths)?;
    // 回滚日志模式下共享读锁可让 BEGIN IMMEDIATE 成功却挡住提交。
    // 写入前就锁定所有受管副本，所有更新和回读校验共用一次提交。
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Exclusive)?;
    let archived_at = archived.then(|| (current_timestamp_ms() / 1000) as i64);
    let mut matched = false;
    for schema in schemas {
        let columns = tx.prepare(&format!("PRAGMA {schema}.table_info(threads)"))?
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<std::collections::HashSet<_>>>()?;
        if !columns.contains("id") {
            continue;
        }
        let found: bool = tx.query_row(
            &format!("SELECT EXISTS(SELECT 1 FROM {schema}.threads WHERE id = ?1)"),
            [session_id], |row| row.get(0),
        )?;
        if !found {
            continue;
        }
        matched = true;
        anyhow::ensure!(columns.contains("archived"), "当前数据库不支持归档字段");
        let changed = if columns.contains("archived_at") {
            tx.execute(
                &format!("UPDATE {schema}.threads SET archived = ?1, archived_at = ?2 WHERE id = ?3"),
                (archived, archived_at, session_id),
            )?
        } else {
            tx.execute(
                &format!("UPDATE {schema}.threads SET archived = ?1 WHERE id = ?2"),
                (archived, session_id),
            )?
        };
        anyhow::ensure!(changed == 1, "归档状态更新失败");
        let verified: bool = if columns.contains("archived_at") {
            tx.query_row(
                &format!("SELECT archived IS ?1 AND archived_at IS ?2 FROM {schema}.threads WHERE id = ?3"),
                (archived, archived_at, session_id),
                |row| row.get(0),
            )?
        } else {
            tx.query_row(
                &format!("SELECT archived IS ?1 FROM {schema}.threads WHERE id = ?2"),
                (archived, session_id),
                |row| row.get(0),
            )?
        };
        anyhow::ensure!(verified, "归档状态更新后校验失败");
    }
    anyhow::ensure!(matched, "未找到会话记录");
    tx.commit()?;
    Ok(())
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionRelocationPreviewPayload {
    #[serde(flatten)]
    plan: codex_plus_data::SessionRelocationPlan,
    /// 目标目录在本机是否存在。
    target_exists: bool,
    /// Codex 桌面端在运行时不能执行：它会覆盖全局状态，正在写的 rollout 也不能替换。
    codex_running: bool,
}

fn session_relocation_target(request: &codex_plus_data::SessionRelocationRequest) -> &str {
    match request {
        codex_plus_data::SessionRelocationRequest::Remap { to, .. }
        | codex_plus_data::SessionRelocationRequest::Move { to, .. } => to.trim(),
    }
}

/// 预览会话目录重定位（#1085）：只读，列出会改到新目录的会话和跟着改的项目根路径。
#[tauri::command]
pub async fn preview_session_relocation(
    request: codex_plus_data::SessionRelocationRequest,
) -> CommandResult<SessionRelocationPreviewPayload> {
    tauri::async_runtime::spawn_blocking(move || {
        let home = codex_plus_core::codex_sqlite::default_codex_home_dir();
        match codex_plus_data::plan_session_relocation(&home, &request) {
            Ok(plan) => ok(
                &format!("将把 {} 个会话改到新目录。", plan.items.len()),
                SessionRelocationPreviewPayload {
                    plan,
                    target_exists: Path::new(session_relocation_target(&request)).is_dir(),
                    codex_running: !codex_plus_core::watcher::find_session_index_cleanup_blocking_processes()
                        .is_empty(),
                },
            ),
            Err(error) => failed(&format!("无法移动会话：{error:#}"), Default::default()),
        }
    })
    .await
    .unwrap_or_else(|error| failed(&format!("预览会话移动失败：{error}"), Default::default()))
}

/// 执行会话目录重定位（#1085）：会话库、侧边栏目录库、rollout 和全局状态一起改，改动前的值写进备份目录。
#[tauri::command]
pub async fn apply_session_relocation(
    request: codex_plus_data::SessionRelocationRequest,
    snapshot_sha256: String,
) -> CommandResult<codex_plus_data::SessionRelocationReport> {
    tauri::async_runtime::spawn_blocking(move || apply_session_relocation_blocking(request, &snapshot_sha256))
        .await
        .unwrap_or_else(|error| failed(&format!("移动会话的后台任务失败：{error}"), Default::default()))
}

fn apply_session_relocation_blocking(
    request: codex_plus_data::SessionRelocationRequest,
    snapshot_sha256: &str,
) -> CommandResult<codex_plus_data::SessionRelocationReport> {
    let running = codex_plus_core::watcher::find_session_index_cleanup_blocking_processes();
    if !running.is_empty() {
        return failed("Codex 仍在运行，请完全退出 Codex 后再移动会话。", Default::default());
    }
    let target = session_relocation_target(&request);
    if !Path::new(target).is_dir() {
        return failed(&format!("目标文件夹不存在：{target}"), Default::default());
    }
    let home = codex_plus_core::codex_sqlite::default_codex_home_dir();
    let backups = codex_plus_core::paths::default_app_state_dir().join("backups");
    let report = match codex_plus_data::session_relocate::apply_previewed_session_relocation(
        &home, &request, &backups, snapshot_sha256,
    ) {
        Ok(report) => report,
        Err(error) => return failed(&format!("移动会话失败：{error:#}"), Default::default()),
    };
    log_manager_event(
        "manager.session_relocation.finish",
        json!({
            "moved": report.moved,
            "rollouts_rewritten": report.rollouts_rewritten,
            "rollouts_missing": report.rollouts_missing,
            "project_roots_updated": report.project_roots_updated,
            "global_hints_updated": report.global_hints_updated,
            "backup_updated": report.backup_updated,
            "failures": report.failures.len(),
            "backup_dir": report.backup_dir,
        }),
    );
    if report.backup_dir.is_none() && report.failures.is_empty() {
        return ok("没有需要移动的会话。", report);
    }
    let mut message = if report.moved > 0 {
        format!("已把 {} 个会话改到新目录", report.moved)
    } else if report.project_roots_updated > 0 || report.global_hints_updated > 0 {
        "已更新项目记录".to_string()
    } else if report.backup_updated {
        "已补写 Codex 全局状态备份".to_string()
    } else {
        "会话移动未完成".to_string()
    };
    if report.rollouts_missing > 0 {
        message.push_str(&format!("（其中 {} 个找不到会话文件，只更新了索引）", report.rollouts_missing));
    }
    if report.project_roots_updated > 0 {
        message.push_str(&format!("，更新了 {} 处项目根路径", report.project_roots_updated));
    }
    if report.global_hints_updated > 0 {
        message.push_str(&format!("，更新了 {} 处项目提示或归属", report.global_hints_updated));
    }
    if let Some(backup) = &report.backup_dir {
        message.push_str(&format!("。改动前的记录已备份到 {backup}"));
    }
    if report.failures.is_empty() {
        ok(&format!("{message}。"), report)
    } else {
        let details = report.failures.iter().take(3).cloned().collect::<Vec<_>>().join("；");
        failed(&format!("{message}；{} 项未完成：{details}", report.failures.len()), report)
    }
}

/// 归一化「Codex 应用路径」。**无效路径一律丢弃，不落库。**
///
/// 之前的写法是 normalize 成功才覆盖、失败就原样保留，于是误选的路径会被存进
/// settings.json。而 launcher 拿到显式 --app-path 且无效时不回退自动探测，
/// 结果就是启动永久失败、只能手改配置文件才能恢复（#1972：用户误选了 Codex++
/// 自己的 codex-plus-plus.exe，因为文件选择器只按 exe 扩展名过滤）。
///
/// 清空之后 resolve_codex_app_dir_with_saved 会走自动探测，至少还能起来。
fn normalized_codex_app_path_for_save(raw: &str) -> String {
    if raw.trim().is_empty() {
        return String::new();
    }
    codex_plus_core::app_paths::normalize_codex_app_path(Path::new(raw.trim()))
        .map(|path| path.to_string_lossy().to_string())
        .unwrap_or_default()
}

fn normalize_settings_before_save(mut settings: BackendSettings) -> BackendSettings {
    settings.codex_app_path = normalized_codex_app_path_for_save(&settings.codex_app_path);
    // 请求体上限在落盘前夹取到 32~512 MiB，settings.json 永远是可用值。
    settings.helper_max_request_body_mib =
        codex_plus_core::settings::clamp_helper_max_request_body_mib(
            settings.helper_max_request_body_mib,
        );
    settings.relay_common_config_contents =
        codex_plus_core::relay_config::sanitize_common_config_contents(
            &settings.relay_common_config_contents,
        );
    let (common_without_context, extracted_context) =
        codex_plus_core::relay_config::split_context_config_sections(&settings.relay_common_config_contents);
    settings.relay_common_config_contents = common_without_context;
    settings.relay_context_config_contents =
        relay_join_config_sections(&[&settings.relay_context_config_contents, &extracted_context]);
    settings.relay_context_config_contents =
        codex_plus_core::relay_config::sanitize_common_config_contents(
            &settings.relay_context_config_contents,
        );
    let mut failed_normalization_indices = std::collections::HashSet::new();
    for (index, profile) in settings.relay_profiles.iter_mut().enumerate() {
        let mut normalized = profile.clone();
        if let Err(error) =
            codex_plus_core::relay_config::normalize_relay_profile_for_storage(&mut normalized)
        {
            failed_normalization_indices.insert(index);
            log_manager_event(
                "manager.normalize_relay_profile_for_storage.failed",
                json!({
                    "profileId": profile.id,
                    "profileName": profile.name,
                    "error": error.to_string()
                }),
            );
        } else {
            *profile = normalized;
        }
    }
    let common_config = relay_combined_common_config(&settings);
    if !common_config.trim().is_empty() {
        for (index, profile) in settings.relay_profiles.iter_mut().enumerate() {
            if failed_normalization_indices.contains(&index)
                || !profile.use_common_config
                || profile.config_contents.trim().is_empty()
            {
                continue;
            }
            let goals_override = relay_config_goals_value(&profile.config_contents);
            if let Ok(stripped) = codex_plus_core::relay_config::strip_common_config_from_config(
                &profile.config_contents,
                &common_config,
            ) {
                profile.config_contents = strip_legacy_feature_duplicate(stripped, &common_config);
            }
            if let Some(enabled) = goals_override {
                profile.config_contents =
                    relay_config_set_goals_override(&profile.config_contents, enabled);
            }
        }
    }
    settings.provider_sync_saved_providers =
        normalize_provider_sync_provider_list(settings.provider_sync_saved_providers);
    settings.provider_sync_manual_providers =
        normalize_provider_sync_provider_list(settings.provider_sync_manual_providers);
    settings.provider_sync_last_selected_provider = settings
        .provider_sync_last_selected_provider
        .trim()
        .to_string();
    settings
}

fn relay_config_goals_value(config: &str) -> Option<bool> {
    let doc = config.parse::<toml_edit::DocumentMut>().ok()?;
    doc.get("features")?
        .as_table_like()?
        .get("goals")?
        .as_bool()
}

fn relay_config_set_goals_override(config: &str, enabled: bool) -> String {
    let Ok(mut doc) = config.parse::<toml_edit::DocumentMut>() else {
        return config.to_string();
    };
    if !doc.as_table().contains_key("features")
        || doc
            .get("features")
            .and_then(toml_edit::Item::as_table_like)
            .is_none()
    {
        doc["features"] = toml_edit::table();
    }
    doc["features"]["goals"] = toml_edit::value(enabled);
    codex_plus_core::relay_config::normalize_config_text(&doc.to_string())
}

fn relay_combined_common_config(settings: &BackendSettings) -> String {
    relay_join_config_sections(&[
        &settings.relay_common_config_contents,
        &settings.relay_context_config_contents,
    ])
}

fn relay_join_config_sections(sections: &[&str]) -> String {
    let sections = sections
        .iter()
        .map(|section| section.trim())
        .filter(|section| !section.is_empty())
        .collect::<Vec<_>>();
    if sections.is_empty() {
        String::new()
    } else {
        codex_plus_core::relay_config::normalize_config_text(&format!(
            "{}\n",
            sections.join("\n\n")
        ))
    }
}

/// 早期模板曾把根级推理等级重复写在 features 表里。只清除对应的重复值，
/// 不能再按行删除同名表，否则会误删多行字符串里的示例和用户自己的子项。
fn strip_legacy_feature_duplicate(config: String, common: &str) -> String {
    let (Ok(mut doc), Ok(template)) = (
        config.parse::<toml_edit::DocumentMut>(),
        common.parse::<toml_edit::DocumentMut>(),
    ) else {
        return config;
    };
    let key = "model_reasoning_effort";
    let Some(effort) = template.get(key).and_then(toml_edit::Item::as_str) else {
        return config;
    };
    if let Some(features) = doc.get_mut("features").and_then(toml_edit::Item::as_table_like_mut)
        && features.get(key).and_then(toml_edit::Item::as_str) == Some(effort)
    {
        features.remove(key);
        if features.is_empty() {
            doc.remove("features");
        }
        return doc.to_string();
    }
    config
}

#[tauri::command]
pub async fn load_provider_sync_targets() -> CommandResult<Value> {
    let settings = SettingsStore::default().load().unwrap_or_default();
    let result =
        tauri::async_runtime::spawn_blocking(|| codex_plus_data::load_provider_sync_targets(None))
            .await
            .map_err(|error| anyhow::anyhow!("provider target discovery task failed: {error}"));
    match result {
        Ok(mut targets) => {
            let manual = settings
                .provider_sync_manual_providers
                .iter()
                .chain(settings.provider_sync_saved_providers.iter())
                .filter_map(|value| {
                    let trimmed = value.trim();
                    if trimmed.is_empty() {
                        None
                    } else {
                        Some(trimmed.to_string())
                    }
                })
                .collect::<Vec<_>>();
            merge_manual_provider_sync_targets(&mut targets, &manual, &settings, None);
            ok(
                "Provider 同步目标已加载。",
                serde_json::to_value(targets).unwrap_or_else(|_| json!({})),
            )
        }
        Err(error) => failed(&format!("Provider 同步目标加载失败：{error}"), json!({})),
    }
}

fn merge_manual_provider_sync_targets(
    targets: &mut codex_plus_data::ProviderSyncTargetList,
    manual: &[String],
    settings: &BackendSettings,
    codex_home: Option<&Path>,
) {
    for id in manual {
        // 旧版本可能把内部会话别名存进已保存列表；它不是可选目标，不再补回列表（#2791）。
        if codex_plus_data::is_provider_sync_internal_alias(id) {
            continue;
        }
        if let Some(existing) = targets.targets.iter_mut().find(|target| target.id == *id) {
            if !existing
                .sources
                .contains(&codex_plus_data::ProviderSyncTargetSource::Manual)
            {
                existing
                    .sources
                    .push(codex_plus_data::ProviderSyncTargetSource::Manual);
                existing.sources.sort();
            }
            existing.is_manual = settings.provider_sync_manual_providers.contains(id);
            existing.is_saved = settings.provider_sync_saved_providers.contains(id);
        } else {
            let (is_resolvable, unavailable_reason) =
                match codex_plus_data::validate_provider_sync_target(codex_home, Some(id)) {
                    Ok(_) => (true, None),
                    Err(reason) => (false, Some(reason)),
                };
            targets
                .targets
                .push(codex_plus_data::ProviderSyncTargetOption {
                    id: id.clone(),
                    sources: vec![codex_plus_data::ProviderSyncTargetSource::Manual],
                    is_current_provider: *id == targets.current_provider,
                    is_manual: settings.provider_sync_manual_providers.contains(id),
                    is_saved: settings.provider_sync_saved_providers.contains(id),
                    is_resolvable,
                    unavailable_reason,
                });
        }
    }
    targets.targets.sort_by(|left, right| {
        right
            .is_current_provider
            .cmp(&left.is_current_provider)
            .then_with(|| left.id.cmp(&right.id))
    });
}

#[tauri::command]
pub async fn repair_session_index() -> CommandResult<Value> {
    let debug_port = codex_plus_launcher::session_snapshot().debug_port;
    let result =
        tauri::async_runtime::spawn_blocking(|| codex_plus_data::repair_session_index(None))
            .await
            .map_err(|error| anyhow::anyhow!("session index repair task failed: {error}"))
            .and_then(|result| result);
    match result {
        Ok(report) => {
            codex_plus_core::history_turn_recovery::after_index_repair(
                debug_port,
                report.aborted_reason.is_some(),
                report.checked_at_ms,
            );
            let mut payload = json!(report);
            payload["frontendRecovery"] = json!({
                "status": "pending", "loadedPages": 0, "metadataPages": 0,
            });
            ok(
                &format!("会话索引检查完成，恢复 {} 条消息。", report.repaired_items),
                payload,
            )
        }
        Err(error) => failed(&format!("修复会话索引失败：{error}"), json!({})),
    }
}

#[tauri::command]
pub async fn load_session_index_repair_report() -> CommandResult<Value> {
    let result = tauri::async_runtime::spawn_blocking(|| {
        codex_plus_data::load_session_index_repair_report(None).map(|report| {
            report.map(|report| {
                let frontend = codex_plus_core::history_turn_recovery::load_report(
                    &codex_plus_core::relay_config::default_codex_home_dir(),
                    report.checked_at_ms,
                );
                let mut payload = json!(report);
                payload["frontendRecovery"] = json!(frontend);
                payload
            })
        })
    })
    .await
    .map_err(|error| anyhow::anyhow!("session index report task failed: {error}"))
    .and_then(|result| result);
    match result {
        Ok(report) => ok("已读取会话索引修复报告。", json!({ "report": report })),
        Err(error) => failed(&format!("读取会话索引修复报告失败：{error}"), json!({})),
    }
}

#[tauri::command]
pub async fn preview_session_index_cleanup() -> CommandResult<Value> {
    let result = tauri::async_runtime::spawn_blocking(|| {
        codex_plus_data::preview_session_index_cleanup(None)
    })
    .await
    .map_err(|error| anyhow::anyhow!("session index cleanup preview task failed: {error}"))
    .and_then(|result| result);
    match result {
        Ok(preview) => ok(
            &format!(
                "发现 {} 条仅存在于任务索引中的候选记录。",
                preview.candidates.len()
            ),
            json!({
                "snapshotSha256": preview.snapshot_sha256,
                "candidates": preview.candidates,
            }),
        ),
        Err(error) => failed(&format!("预览失效任务索引失败：{error}"), json!({})),
    }
}

#[tauri::command]
pub async fn apply_session_index_cleanup(
    snapshot_sha256: String,
    thread_ids: Vec<String>,
) -> CommandResult<Value> {
    let result = tauri::async_runtime::spawn_blocking(move || {
        codex_plus_data::apply_session_index_cleanup(None, &snapshot_sha256, &thread_ids)
    })
    .await
    .map_err(|error| anyhow::anyhow!("session index cleanup task failed: {error}"));
    match result {
        Ok(Ok(cleanup)) => ok(
            &format!(
                "已清理 {} 条失效任务索引；原索引已完整备份。",
                cleanup.pruned_entries
            ),
            json!({
                "prunedEntries": cleanup.pruned_entries,
                "backupDir": cleanup.backup_dir,
            }),
        ),
        Ok(Err(error)) => {
            let backup_hint = error
                .backup_dir
                .as_ref()
                .map(|path| format!(" 备份目录：{}。", path.to_string_lossy()))
                .unwrap_or_default();
            failed(
                &format!("清理失效任务索引失败：{}{backup_hint}", error.message),
                json!({ "backupDir": error.backup_dir }),
            )
        }
        Err(error) => failed(&format!("清理失效任务索引失败：{error}"), json!({})),
    }
}

const PROVIDER_SYNC_PROGRESS_EVENT: &str = "provider-sync-progress";

/// issue #240：执行前先给「会动到什么、备份在哪」的只读预览。
///
/// 用户报「修复历史会话后会话从列表消失」，所以真实执行前要先看影响范围。
/// 这条命令不写盘：不开锁、不备份、不改 sqlite，只统计。
#[tauri::command]
pub async fn preview_provider_sync() -> CommandResult<Value> {
    let result = tauri::async_runtime::spawn_blocking(|| {
        codex_plus_data::provider_sync::preview_provider_sync(None)
    })
    .await
    .map_err(|error| anyhow::anyhow!("provider sync preview task failed: {error}"))
    .and_then(|result| result);
    match result {
        Ok(preview) => {
            let audit = &preview.audit;
            let message = if audit.catalog_only_sessions > 0 {
                format!(
                    "预览：审计发现 {} 条仅存在于会话目录的记录，其中 {} 条仍有当前 rollout、{} 条只能从历史备份恢复、{} 条没有恢复来源。执行时的备份目录：{}",
                    audit.catalog_only_sessions,
                    audit.catalog_only_with_current_rollout,
                    audit.catalog_only_with_backup_database,
                    audit.catalog_only_without_recovery_source,
                    preview.backup_root.to_string_lossy(),
                )
            } else {
                format!(
                    "预览：未发现仅存在于会话目录的记录。执行时的备份目录：{}",
                    preview.backup_root.to_string_lossy(),
                )
            };
            ok(
                &message,
                json!({
                    "targetProvider": preview.target_provider,
                    "repairAudit": preview.audit,
                    "backupRoot": preview.backup_root,
                }),
            )
        }
        Err(error) => failed(&format!("预览历史会话修复失败：{error}"), json!({})),
    }
}

#[tauri::command]
pub fn load_provider_sync_recovery() -> CommandResult<Value> {
    let home = codex_plus_core::relay_config::default_codex_home_dir();
    match codex_plus_data::pending_recovery_journal(&home) {
        Some(path) => {
            let recoverable =
                path.file_name().and_then(|name| name.to_str()) == Some("recovery-journal.json");
            ok(
                if recoverable {
                    "发现未完成的历史会话修复，请检查并恢复。"
                } else {
                    "恢复目录不可读取，请检查目录权限或路径；新的修复已停止。"
                },
                json!({
                    "syncStatus": "partial_failure", "recoveryJournalPath": path,
                    "backupDir": if recoverable { path.parent() } else { None },
                    "recoveryAvailable": recoverable,
                }),
            )
        }
        None => ok("没有待恢复的历史会话修复。", json!({"syncStatus":"none"})),
    }
}

#[tauri::command]
pub async fn recover_provider_sync(backup_dir: String) -> CommandResult<Value> {
    let home = codex_plus_core::relay_config::default_codex_home_dir();
    match tauri::async_runtime::spawn_blocking(move || {
        codex_plus_data::recover_provider_sync_from_backup(&home, Path::new(&backup_dir))
    })
    .await
    {
        Ok(Ok(report)) => {
            let payload = json!({
                "syncStatus": if report.completed { "recovered" } else { "partial_failure" },
                "recoveryJournalPath": report.recovery_journal_path,
                "backupDir": report.recovery_journal_path.parent(),
                "recoveryErrors": report.recovery_errors,
                "databaseOutcomes": report.database_outcomes.iter().map(|item| json!({
                    "database": item.database, "attemptedRows": item.attempted_rows,
                    "restoredRows": item.restored_rows, "remainingRows": item.remaining_rows,
                })).collect::<Vec<_>>(),
                "changedSessionFiles": report.remaining_rollout_files,
                "sqliteRowsUpdated": report.database_outcomes.iter().map(|item| item.remaining_rows).sum::<usize>(),
            });
            if report.completed {
                ok("未完成修复已恢复。", payload)
            } else {
                failed(
                    "部分改动存在冲突，已保留后来写入的数据，请查看恢复记录。",
                    payload,
                )
            }
        }
        Ok(Err(error)) => failed(&format!("恢复失败：{error}"), json!({})),
        Err(error) => failed(&format!("恢复任务失败：{error}"), json!({})),
    }
}

#[tauri::command]
pub async fn sync_providers_now(
    window: tauri::WebviewWindow,
    target_provider: Option<String>,
) -> CommandResult<Value> {
    let target_provider = target_provider
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let target_for_validation = target_provider.clone();
    match tauri::async_runtime::spawn_blocking(move || {
        codex_plus_data::validate_provider_sync_target(None, target_for_validation.as_deref())
    })
    .await
    {
        // Keep None as "use current" so the sync reads the live selection again.
        Ok(Ok(_)) => {}
        Ok(Err(message)) => return provider_sync_preflight_failure(&message),
        Err(error) => {
            return provider_sync_preflight_failure(&format!(
                "provider target validation task failed: {error}"
            ));
        }
    };
    let target_for_settings = target_provider.clone();
    let home = codex_plus_core::relay_config::default_codex_home_dir();
    let progress_window = window.clone();
    let before_home = home.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        // issue #1341：快照要读整份 app state 文件，属阻塞 IO，必须留在阻塞线程里，
        // 否则同步一跑起来就把 async 运行时的那条工作线程占住，界面卡死。
        prepare_codex_app_state_before_provider_switch(
            &before_home,
            "manager.sync_providers_now.before",
        );
        codex_plus_data::run_provider_sync_with_target_and_progress(
            None,
            target_provider.as_deref(),
            |progress| {
                let _ = progress_window.emit_to(
                    progress_window.label(),
                    PROVIDER_SYNC_PROGRESS_EVENT,
                    progress,
                );
            },
        )
    })
    .await
    .map_err(|error| anyhow::anyhow!("provider sync task failed: {error}"));
    match result {
        Ok(sync) => {
            let mut selection_error = None;
            if is_success_sync_status(&sync.status) {
                selection_error = SettingsStore::default().save_provider_sync_selection(
                    target_for_settings
                        .as_deref()
                        .unwrap_or(&sync.target_provider),
                ).err();
                finish_codex_app_state_after_provider_switch(
                    &home,
                    "manager.sync_providers_now.after",
                );
            }
            let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                "manager.provider_sync.completed",
                json!({
                    "status": sync.status.clone(),
                    "changedSessionFiles": sync.changed_session_files,
                    "sqliteRowsUpdated": sync.sqlite_rows_updated,
                    "sqliteCatalogRowsInserted": sync.sqlite_catalog_rows_inserted,
                    "sqliteCatalogRowsRemoved": sync.sqlite_catalog_rows_removed,
                    "skippedLockedRolloutFiles": sync.skipped_locked_rollout_files.len(),
                }),
            );
            let mut response = provider_sync_command_result(sync);
            if let Some(error) = selection_error {
                response.message.push_str(&format!(" 未能保存本次同步目标：{error}"));
            }
            response
        }
        Err(error) => {
            let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
                "manager.provider_sync.failed",
                json!({ "message": error.to_string() }),
            );
            failed(&format!("供应商同步失败：{error}"), json!({}))
        }
    }
}

fn provider_sync_preflight_failure(message: &str) -> CommandResult<Value> {
    failed(
        &format!("供应商同步未执行：{message}"),
        json!({
            "syncStatus": "skipped",
            "targetProvider": "",
            "syncMessage": message,
        }),
    )
}

fn is_success_sync_status(status: &codex_plus_data::ProviderSyncStatus) -> bool {
    matches!(status, codex_plus_data::ProviderSyncStatus::Synced)
}

fn provider_sync_command_result(sync: codex_plus_data::ProviderSyncResult) -> CommandResult<Value> {
    let succeeded = is_success_sync_status(&sync.status);
    let success_message = format!(
        "供应商已同步一次：{} 个会话文件，{} 行索引，跳过 {} 个占用文件。{}",
        sync.changed_session_files,
        sync.sqlite_rows_updated,
        sync.skipped_locked_rollout_files.len(),
        if sync.repair_audit.catalog_only_sessions > 0 {
            format!(
                " 审计发现 {} 条仅存在于会话目录的记录，其中 {} 条没有可用恢复来源。",
                sync.repair_audit.catalog_only_sessions,
                sync.repair_audit.catalog_only_without_recovery_source,
            )
        } else {
            String::new()
        }
    );
    // issue #240：改动了记录就把备份位置一并告诉用户，出事时能自己找回。
    let success_message = match sync.backup_dir.as_ref() {
        Some(path) if sync.changed_session_files > 0 || sync.sqlite_catalog_rows_inserted > 0 => {
            format!("{success_message} 备份目录：{}", path.to_string_lossy())
        }
        _ => success_message,
    };
    let failure_message = if matches!(
        sync.status,
        codex_plus_data::ProviderSyncStatus::PartialFailure
    ) {
        format!("历史会话修复部分失败，仍有改动需处理：{}", sync.message)
    } else if matches!(sync.status, codex_plus_data::ProviderSyncStatus::Failed) {
        format!("历史会话修复失败：{}", sync.message)
    } else {
        format!("历史会话修复未执行：{}", sync.message)
    };
    let payload = json!({
        "operationId": sync.backup_dir.as_ref().and_then(|path| path.file_name()).map(|name| name.to_string_lossy()),
        "syncStatus": sync.status,
        "targetProvider": sync.target_provider,
        "changedSessionFiles": sync.changed_session_files,
        "skippedLockedRolloutFiles": sync.skipped_locked_rollout_files,
        "sqliteRowsUpdated": sync.sqlite_rows_updated,
        "sqliteProviderRowsUpdated": sync.sqlite_provider_rows_updated,
        "sqliteUserEventRowsUpdated": sync.sqlite_user_event_rows_updated,
        "sqliteCwdRowsUpdated": sync.sqlite_cwd_rows_updated,
        "sqliteCatalogRowsInserted": sync.sqlite_catalog_rows_inserted,
        "sqliteCatalogRowsRemoved": sync.sqlite_catalog_rows_removed,
        "updatedWorkspaceRoots": sync.updated_workspace_roots,
        "encryptedContentWarning": sync.encrypted_content_warning,
        "repairAudit": sync.repair_audit,
        "backupDir": sync.backup_dir,
        "syncMessage": sync.message,
        "recoveryJournalPath": sync.recovery_journal_path,
        "recoveryAvailable": sync.recovery_journal_path.as_ref().is_some_and(|path| path.file_name().and_then(|name| name.to_str()) == Some("recovery-journal.json")),
        "recoveryErrors": sync.recovery_errors,
        "databaseOutcomes": sync.database_outcomes.iter().map(|item| json!({
            "database": item.database, "attemptedRows": item.attempted_rows,
            "restoredRows": item.restored_rows, "remainingRows": item.remaining_rows,
        })).collect::<Vec<_>>(),
    });
    if succeeded {
        ok(&success_message, payload)
    } else {
        failed(&failure_message, payload)
    }
}

#[tauri::command]
pub async fn list_native_installed_plugins() -> Result<Vec<Value>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        codex_plus_core::plugin_market::native_installed_plugins(
            &codex_plus_core::codex_home::default_codex_home_dir(),
        )
        .map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn refresh_plugin_market(source: String, refresh: bool) -> Value {
    match codex_plus_core::plugin_market::list_plugins(
        &codex_plus_core::codex_home::default_codex_home_dir(),
        &source,
        refresh,
    )
    .await
    {
        Ok(payload) => payload,
        Err(error) => json!({"status": "failed", "message": error.to_string(), "plugins": []}),
    }
}

#[tauri::command]
pub async fn install_plugin_market_item(
    source: String,
    id: String,
    config_key: Option<String>,
) -> Value {
    match codex_plus_core::plugin_market::install_plugin_checked(
        &codex_plus_core::codex_home::default_codex_home_dir(),
        &source,
        &id,
        config_key.as_deref(),
    )
    .await
    {
        Ok(payload) => payload,
        Err(error) => json!({"status": "failed", "message": error.to_string()}),
    }
}

#[tauri::command]
pub async fn uninstall_plugin_market_item(
    source: String,
    id: String,
    config_key: Option<String>,
) -> Value {
    // 只撤销插件市场安装时写入的目录与配置条目（#2701）；删目录放到阻塞线程，避免卡住界面。
    match tauri::async_runtime::spawn_blocking(move || {
        codex_plus_core::plugin_market::uninstall_plugin_checked(
            &codex_plus_core::codex_home::default_codex_home_dir(),
            &source,
            &id,
            config_key.as_deref(),
        )
    })
    .await
    {
        Ok(Ok(payload)) => payload,
        Ok(Err(error)) => json!({"status": "failed", "message": error.to_string()}),
        Err(error) => json!({"status": "failed", "message": format!("插件卸载失败：{error}")}),
    }
}

#[tauri::command]
pub fn plugin_market_install_status(source: String, id: String) -> Value {
    match codex_plus_core::plugin_market::install_status(
        &codex_plus_core::codex_home::default_codex_home_dir(),
        &source,
        &id,
    ) {
        Ok(payload) => payload,
        Err(error) => json!({"status": "failed", "message": error.to_string(), "busy": false}),
    }
}

#[tauri::command]
pub async fn refresh_user_script_inventory() -> CommandResult<SettingsPayload> {
    let debug_port = StatusStore::default()
        .load_latest()
        .ok()
        .flatten()
        .and_then(|status| status.debug_port)
        .unwrap_or_else(default_debug_port);
    let manager = default_user_script_manager();
    let (user_scripts, message) = match codex_plus_core::user_scripts::live_runtime_status(
        debug_port,
    )
    .await
    {
        Ok(runtime_status) => (
            manager
                .inventory_with_runtime_status(Some(&runtime_status))
                .unwrap_or_else(
                    |error| json!({ "enabled": true, "scripts": [], "error": error.to_string() }),
                ),
            "已同步 Codex 用户脚本运行状态。",
        ),
        Err(_) => (
            manager.inventory().unwrap_or_else(
                |error| json!({ "enabled": true, "scripts": [], "error": error.to_string() }),
            ),
            "Codex 未运行或暂不可连接，已显示本地脚本状态。",
        ),
    };
    ok(
        message,
        SettingsPayload {
            revision: SettingsStore::default().revision().unwrap_or_default(),
            settings: SettingsStore::default().load().unwrap_or_default(),
            settings_path: codex_plus_core::paths::default_settings_path()
                .to_string_lossy()
                .to_string(),
            user_scripts,
        },
    )
}

fn with_extension_sync(mut result: CommandResult<SettingsPayload>, report: Value) -> CommandResult<SettingsPayload> {
    if let Some(error) = report["error"].as_str() {
        result.payload.user_scripts["sync_error"] = json!(error);
        if result.status == "ok" {
            result.status = "warning".to_owned();
        }
        result.message.push_str(&format!("资源同步未完成：{error}。修复后请热重载拓展重试。"));
    }
    result
}

#[tauri::command]
pub async fn reload_user_scripts() -> CommandResult<SettingsPayload> {
    let debug_port = StatusStore::default()
        .load_latest()
        .ok()
        .flatten()
        .and_then(|status| status.debug_port)
        .unwrap_or_else(default_debug_port);
    let manager = default_user_script_manager();
    // 手动改过拓展文件后热重载：顺带让 Codex 钩子条目与拓展声明一致。
    codex_plus_core::extension_hooks::sync_default(&manager);
    match codex_plus_core::user_scripts::reload_live_scripts(debug_port, &manager).await {
        Ok(user_scripts) => {
            let page_reload = user_scripts["reload_mode"] == "page";
            let script_failed = user_scripts["scripts"]
                .as_array()
                .is_some_and(|scripts| scripts.iter().any(|script| script["status"] == "failed"));
            let payload = SettingsPayload {
                revision: SettingsStore::default().revision().unwrap_or_default(),
                settings: SettingsStore::default().load().unwrap_or_default(),
                settings_path: codex_plus_core::paths::default_settings_path()
                    .to_string_lossy()
                    .to_string(),
                user_scripts,
            };
            if script_failed {
                failed("部分脚本执行失败，请查看本地脚本状态。", payload)
            } else {
                ok(
                    if page_reload {
                        "已请求刷新 Codex 页面以安全重载旧脚本。"
                    } else {
                        "用户脚本已热重载。"
                    },
                    payload,
                )
            }
        }
        Err(error) if error.is::<codex_plus_core::user_scripts::ReloadOutcomeUnknown>() => {
            let mut payload = fallback_settings_payload();
            codex_plus_core::user_scripts::mark_inventory_runtime_unknown(&mut payload.user_scripts);
            CommandResult {
                status: "warning".to_string(),
                message: error.to_string(),
                payload,
            }
        }
        Err(error) => failed(
            &format!("用户脚本热重载失败：{error}"),
            fallback_settings_payload(),
        ),
    }
}

#[tauri::command(async)]
pub fn set_user_scripts_enabled(enabled: bool, host: Option<String>) -> CommandResult<SettingsPayload> {
    if !matches!(host.as_deref(), None | Some("codex")) {
        return failed("不支持的拓展宿主。", fallback_settings_payload());
    }
    let manager = default_user_script_manager();
    let result = manager.set_global_enabled(enabled);
    // 拓展声明的 Codex 钩子跟着拓展开关走：同步 Codex 配置里的分发条目（失败只记日志）。
    let report = codex_plus_core::extension_hooks::sync_default(&manager);
    let response = match result {
        Ok(_) => settings_payload(
            if enabled {
                "本地拓展整体已开启。"
            } else {
                "本地拓展整体已关闭。"
            },
            "本地拓展整体开关设置失败",
        ),
        Err(error) => failed(
            &format!("本地拓展整体开关设置失败：{error}"),
            fallback_settings_payload(),
        ),
    };
    with_extension_sync(response, report)
}

/// 记下管理器的启动引导已经出现过（#2902）：页面本地存储之外再在设置文件里留个记号，本地存储丢了也不会重复弹。
/// 这个字段原来记的是使用模式（已取消，所有功能始终显示），所以取值还是那三个模式名，前端现在只写 "all"、只看非空。
#[tauri::command]
pub fn set_manager_agent_focus(mode: String) -> CommandResult<SettingsPayload> {
    let mode = mode.trim();
    if !matches!(mode, "codex" | "enhance" | "all") {
        return failed(&format!("未知的使用模式：{mode}"), fallback_settings_payload());
    }
    match SettingsStore::default().update(serde_json::json!({ "managerAgentFocus": mode })) {
        Ok(_) => settings_payload("已记下使用模式。", "记下使用模式失败"),
        Err(error) => failed(&format!("记下使用模式失败：{error}"), fallback_settings_payload()),
    }
}

#[tauri::command]
pub fn set_user_scripts_skip_next_start(skip: bool) -> CommandResult<SettingsPayload> {
    let manager = default_user_script_manager();
    match manager.set_skip_next_start(skip) {
        Ok(_) => settings_payload(
            if skip {
                "下次启动将跳过本地拓展。"
            } else {
                "已取消下次启动跳过本地拓展。"
            },
            "设置下次启动安全模式失败",
        ),
        Err(error) => failed(
            &format!("设置下次启动安全模式失败：{error}"),
            fallback_settings_payload(),
        ),
    }
}

/// 拓展的管理器面板（codexpp.json 的 `manager.page`）或设置页（`settings.page`，`kind` 为 "settings"）：
/// 设置页在拓展停用时也能打开。新版前端预留独立文档，旧调用仍可取得原始 HTML。
#[tauri::command]
pub(crate) fn extension_manager_page(
    key: String,
    kind: Option<String>,
    document: Option<crate::extension_panel::PanelInit>,
    documents: tauri::State<'_, crate::extension_panel::PanelDocuments>,
) -> Result<Value, String> {
    let manager = default_user_script_manager();
    let page = if kind.as_deref() == Some("settings") {
        manager.extension_settings_page(key.trim())
    } else {
        manager.extension_manager_page(key.trim())
    };
    let (title, html) = page.map_err(|error| format!("{error:#}"))?;
    if let Some(document) = document {
        documents.prepare(document, &html)?;
        return Ok(serde_json::json!({ "title": title }));
    }
    Ok(serde_json::json!({ "title": title, "html": html }))
}

/// 只解析本地清单声明的图片引用，不按前端传来的路径读文件。
#[tauri::command]
pub async fn extension_manager_preview(src: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || default_user_script_manager().extension_preview(&src))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| format!("{error:#}"))
}

#[tauri::command]
pub async fn extension_manager_readme(key: String) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || default_user_script_manager().extension_readme(&key))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| format!("{error:#}"))
}

/// 管理器面板的 `codexPlusManager.asset(path)`：只读本拓展包 assets/ 里的资源（设置页在拓展停用时也能取）。
#[tauri::command]
pub fn extension_manager_asset(key: String, path: String, kind: Option<String>) -> Result<String, String> {
    default_user_script_manager()
        .extension_asset_for(key.trim(), &path, kind.as_deref() != Some("settings"))
        .map_err(|error| format!("{error:#}"))
}
/// 设置页 / 管理器面板的 `codexPlusManager.call(route, payload)`：只认开放给拓展页面、且本拓展清单声明过的数据路由。
#[tauri::command]
pub async fn extension_page_call(key: String, route: String, payload: Value) -> Result<Value, String> {
    default_user_script_manager()
        .extension_page_route(key.trim(), route.trim(), &payload)
        .await
        .map_err(|error| format!("{error:#}"))
}

/// 新增管理器公共数据出口：后端复核声明、逐字段投影，不转发任意命令或内部配置。
#[tauri::command]
pub async fn extension_manager_data(key: String, name: String, params: Option<Value>) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        default_user_script_manager().authorize_manager_data(key.trim(), &name)
            .map_err(|_| "拓展未启用、清单无效或未声明这项管理器数据".to_string())?;
        let _ = params;
        let read = || -> anyhow::Result<Value> {
            use codex_plus_core::{extension_manager_data as public, gateway};
            match name.as_str() {
                "gatewayProviders" | "gatewayRouting" | "gatewayHealth" | "gatewayQuota" => {
                    let gateway = gateway::store::GatewayStore::default().load()?;
                    Ok(match name.as_str() {
                        "gatewayProviders" => public::gateway_providers(&gateway),
                        "gatewayRouting" => public::gateway_routing(&gateway),
                        "gatewayHealth" => public::gateway_health(&gateway, &gateway::key_pool::snapshot(std::time::Instant::now()), &gateway::speed::snapshot(), &gateway::activity::snapshot()),
                        _ => public::gateway_quota(&gateway, gateway::quota::get),
                    })
                }
                "installedSkills" => Ok(public::installed_skills(&default_skills_manager()?.try_local_inventory()?)),
                "installedPlugins" => codex_plus_core::plugin_market::installed_summary(&codex_plus_core::codex_home::default_codex_home_dir()),
                _ => anyhow::bail!("未开放的数据源"),
            }
        };
        // 不把底层错误中的配置路径、上游响应或原始文件内容带进 iframe。
        read().map_err(|_| "无法读取管理器数据".to_string())
    }).await.map_err(|_| "管理器数据读取任务失败".to_string())?
}

/// 管理器面板的 `codexPlusManager.backend.call(method, params)`：只调本拓展自己的常驻后台。
#[tauri::command]
pub async fn extension_manager_backend_call(key: String, method: String, params: Value) -> Result<Value, String> {
    let manager = default_user_script_manager();
    codex_plus_core::extension_backend::call(
        &manager,
        key.trim(),
        method.trim(),
        params,
        std::time::Duration::from_secs(30),
        Some("manager"),
    )
    .await
    .map_err(|error| format!("{error:#}"))
}

/// 保存拓展包的配置（清单 config 里声明的项）。页面侧要热重载后才读到新值，由前端随后触发。
/// `merge`：只覆盖给出的项、其余已存的值保留。拓展自己的面板调 `codexPlusManager.config.set(values)` 时用，
/// 它常常只传改动的那一项；设置表单提交的是整份，照旧整份替换。
#[tauri::command(async)]
pub fn set_extension_config(key: String, values: serde_json::Map<String, Value>, merge: Option<bool>) -> CommandResult<SettingsPayload> {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return failed("拓展 key 不能为空。", fallback_settings_payload());
    }
    let manager = default_user_script_manager();
    let saved = if merge.unwrap_or(false) {
        manager.update_extension_config(trimmed, &values)
    } else {
        manager.set_extension_config(trimmed, &values)
    };
    match saved {
        Ok(_) => {
            let report = codex_plus_core::extension_hooks::sync_default(&manager);
            with_extension_sync(settings_payload("拓展配置已保存。", "拓展配置保存失败"), report)
        }
        Err(error) => failed(&format!("拓展配置保存失败：{error:#}"), fallback_settings_payload()),
    }
}

/// 保存配置后先试着在 Codex 页面里原地生效（拓展用 ctx.onConfigUpdate 接住时不必热重载）。返回 "applied" 或 "reload"。
#[tauri::command]
pub async fn update_extension_config_live(key: String) -> Result<String, String> {
    let debug_port = StatusStore::default()
        .load_latest()
        .ok()
        .flatten()
        .and_then(|status| status.debug_port)
        .unwrap_or_else(default_debug_port);
    let manager = default_user_script_manager();
    Ok(codex_plus_core::user_scripts::update_live_config(debug_port, &manager, key.trim())
        .await
        .unwrap_or_else(|_| "reload".to_string()))
}

#[tauri::command(async)]
pub fn set_user_script_enabled(key: String, enabled: bool, host: Option<String>) -> CommandResult<SettingsPayload> {
    if !matches!(host.as_deref(), None | Some("codex")) {
        return failed("不支持的拓展宿主。", fallback_settings_payload());
    }
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return failed("脚本 key 不能为空。", fallback_settings_payload());
    }
    let manager = default_user_script_manager();
    let result = manager.set_script_enabled(trimmed, enabled);
    let report = codex_plus_core::extension_hooks::sync_default(&manager);
    let response = match result {
        Ok(_) => settings_payload(
            if enabled {
                "脚本已启用。"
            } else {
                "脚本已禁用。"
            },
            "脚本启停失败",
        ),
        Err(error) => failed(
            &format!("脚本启停失败：{error}"),
            fallback_settings_payload(),
        ),
    };
    with_extension_sync(response, report)
}

#[tauri::command(async)]
pub fn delete_user_script(key: String) -> CommandResult<SettingsPayload> {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return failed("脚本 key 不能为空。", fallback_settings_payload());
    }
    let manager = default_user_script_manager();
    let result = manager.delete_user_script(trimmed);
    match result {
        Ok(_) => {
            let report = codex_plus_core::extension_hooks::sync_default(&manager);
            with_extension_sync(settings_payload("脚本已删除。", "脚本删除失败"), report)
        }
        Err(error) => failed(
            &format!("脚本删除失败：{error}"),
            fallback_settings_payload(),
        ),
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillCatalogPayload {
    pub catalog: Vec<codex_plus_core::skills::RemoteSkill>,
    pub repos: Vec<codex_plus_core::skills::SkillRepo>,
    pub repo_errors: Vec<String>,
    pub repo_counts: std::collections::BTreeMap<String, usize>,
}

/// 发现只发布仓库快照，不重新扫描本地安装和备份，也不携带可能过期的开关状态。
///
/// 单个仓库失败（限流、网络、仓库删了）不影响其它仓库，错误单独收集回前端。
#[tauri::command]
pub async fn refresh_skill_catalog() -> Result<CommandResult<SkillCatalogPayload>, String> {
    let manager = default_skills_manager().map_err(|error| format!("{error:#}"))?;
    let repos = manager.list_repos();
    let mut repo_errors = Vec::new();

    for repo in repos.iter().filter(|repo| repo.enabled) {
        let (guard, snapshot) = {
            let _guard = skills_repo_coordination();
            let Ok(guard) = manager.capture_repo_guard(&repo.key()) else {
                continue;
            };
            if guard.repo != *repo || !guard.repo.enabled {
                continue;
            }
            (guard, repo_skill_cache_snapshot(&repo.key()))
        };
        match codex_plus_core::skills::resolve_repo_skills(repo.clone(), &snapshot.skills).await {
            Ok((resolved, skills)) => {
                let _coordination = skills_repo_coordination();
                if !manager.repo_guard_is_current(&guard).unwrap_or(false) {
                    continue;
                }
                if resolved.key() != repo.key() {
                    match manager.save_resolved_repo_if_unchanged(&guard, resolved.clone()) {
                        Ok(true) => {
                            forget_repo_skills(&repo.key());
                            store_repo_skills(&resolved.key(), &skills);
                        }
                        Ok(false) => continue,
                        Err(error) => {
                            repo_errors.push(format!("{}/{}：{error:#}", repo.owner, repo.name));
                        }
                    }
                } else {
                    store_repo_skills_if_current(&resolved.key(), &skills, &snapshot);
                }
            }
            Err(error) => {
                let _coordination = skills_repo_coordination();
                if manager.repo_guard_is_current(&guard).unwrap_or(false) {
                    repo_errors.push(format!("{}/{}：{error:#}", repo.owner, repo.name));
                }
            }
        }
    }

    let message = if repo_errors.is_empty() {
        "Skills 列表已刷新。".to_string()
    } else {
        format!("Skills 列表已刷新，{} 个仓库拉取失败。", repo_errors.len())
    };
    tauri::async_runtime::spawn_blocking(move || {
        let repos = manager.list_repos();
        let cache = repo_skill_cache().lock().unwrap_or_else(|e| e.into_inner());
        let mut catalog = Vec::new();
        let mut repo_counts = std::collections::BTreeMap::new();
        for repo in &repos {
            let key = repo.key();
            if let Some(skills) = cache.entries.get(&key) {
                repo_counts.insert(key, skills.len());
                catalog.extend(skills.values().cloned());
            }
        }
        let payload = SkillCatalogPayload { catalog, repos, repo_errors, repo_counts };
        if payload.repo_errors.is_empty() {
            ok(&message, payload)
        } else {
            failed(&message, payload)
        }
    }).await.map_err(|error| format!("读取 Skill 目录失败：{error}"))
}

/// 只读本地状态，不联网。切到 Skills 页时先用它把已装的列出来。
#[tauri::command]
pub async fn list_installed_skills(
    initial_only: Option<bool>,
    id: Option<String>,
    include_backups: Option<bool>,
) -> Result<CommandResult<SkillsPayload>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let manager = default_skills_manager().map_err(|error| format!("{error:#}"))?;
        let payload = if let Some(id) = id.as_deref() {
            collect_skills_payload(&manager, Some(&all_cached_repo_skills()), Vec::new(), Some(id), include_backups == Some(true))
        } else if initial_only == Some(true) {
            skills_payload(&manager, None, Vec::new())
        } else {
            current_skills_payload(&manager)
        };
        Ok(if payload.inventory_ok {
            ok("已加载本地 Skills。", payload)
        } else {
            failed(&format!("读取本地 Skills 失败：{}", payload.repo_errors.join("；")), payload)
        })
    }).await.map_err(|error| format!("读取本地 Skills 失败：{error}"))?
}

#[tauri::command]
pub async fn list_skill_file_times(id: String, root_kind: String, backup_id: Option<String>) -> Result<Vec<codex_plus_core::skills::SkillFileTime>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        default_skills_manager().and_then(|manager| manager.skill_file_times(&id, &root_kind, backup_id.as_deref()))
            .map_err(|error| format!("读取 Skill 文件时间失败：{error:#}"))
    }).await.map_err(|error| format!("读取 Skill 文件时间失败：{error}"))?
}

async fn resolve_skill_repo_for_operation(
    manager: &codex_plus_core::skills::SkillsManager,
    repo_key: &str,
) -> anyhow::Result<Vec<codex_plus_core::skills::RemoteSkill>> {
    let (guard, snapshot) = {
        let _coordination = skills_repo_coordination();
        (manager.capture_repo_guard(repo_key)?, repo_skill_cache_snapshot(repo_key))
    };
    let (resolved, skills) =
        codex_plus_core::skills::resolve_repo_skills(guard.repo.clone(), &snapshot.skills).await?;
    anyhow::ensure!(resolved.key() == repo_key, "仓库分支已变化，请先重新检查仓库");
    let _coordination = skills_repo_coordination();
    anyhow::ensure!(manager.repo_guard_is_current(&guard)?, "仓库在检查期间已改变，请重试");
    store_repo_skills_if_current(repo_key, &skills, &snapshot);
    Ok(skills)
}

#[tauri::command]
pub async fn find_skill_repository_matches(
    repo_key: String,
    id: Option<String>,
    local_path: Option<String>,
    just_saved: Option<bool>,
) -> CommandResult<codex_plus_core::skills::SkillRepositoryMatchPreview> {
    let result = async {
        let manager = default_skills_manager()?;
        // 新增仓库时已验证并发布过完整目录。只在这一次预览复用，提交关联仍重新验证。
        let skills = if just_saved == Some(true) {
            repo_skill_cache_snapshot(&repo_key).skills.into_values().collect()
        } else {
            resolve_skill_repo_for_operation(&manager, &repo_key).await?
        };
        let repo = manager.list_repos().into_iter().find(|repo| repo.key() == repo_key)
            .ok_or_else(|| anyhow::anyhow!("仓库已不存在"))?;
        tauri::async_runtime::spawn_blocking(move || {
            match (id.as_deref(), local_path.as_deref()) {
                (Some(id), Some(path)) => manager.preview_repository_matches_for_instance(
                    &repo, &skills, id, std::path::Path::new(path),
                ),
                (None, Some(_)) => anyhow::bail!("选择安装位置时必须指定 Skill"),
                (_, None) => manager.preview_repository_matches(&repo, &skills, id.as_deref()),
            }
        }).await?
    }.await;
    match result {
        Ok(preview) => ok("来源候选已检查，请确认后关联。", preview),
        Err(error) => failed(
            &format!("匹配 Skill 来源失败：{error:#}"),
            codex_plus_core::skills::SkillRepositoryMatchPreview::default(),
        ),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillRepositoryApplyPayload {
    #[serde(flatten)]
    skills: SkillsPayload,
    applied: Vec<codex_plus_core::skills::SkillRepositoryMatchApplied>,
    errors: Vec<String>,
}

#[tauri::command]
pub async fn apply_skill_repository_matches(
    selections: Vec<codex_plus_core::skills::SkillRepositoryMatchSelection>,
) -> Result<CommandResult<SkillRepositoryApplyPayload>, String> {
    let manager = default_skills_manager().map_err(|error| format!("{error:#}"))?;
    let keys: std::collections::BTreeSet<_> = selections.iter()
        .map(|selection| selection.repo_key.clone()).collect();
    let mut remote = Vec::new();
    let mut errors = Vec::new();
    let mut available = std::collections::BTreeSet::new();
    for key in keys {
        match resolve_skill_repo_for_operation(&manager, &key).await {
            Ok(skills) => {
                available.insert(key);
                remote.extend(skills);
            }
            Err(error) => errors.push(format!("{key}：{error:#}")),
        }
    }
    let valid: Vec<_> = selections.into_iter()
        .filter(|selection| available.contains(&selection.repo_key)).collect();
    tauri::async_runtime::spawn_blocking(move || {
        let applied = match manager.apply_repository_matches(&valid, &remote) {
            Ok(outcome) => {
                errors.extend(outcome.errors);
                outcome.applied
            }
            Err(error) => {
                errors.push(format!("{error:#}"));
                Vec::new()
            }
        };
        let payload = SkillRepositoryApplyPayload {
            skills: current_skills_payload(&manager),
            applied,
            errors,
        };
        if payload.errors.is_empty() {
            ok("已关联所选来源，更新方式未改变。", payload)
        } else {
            failed(&format!("部分来源未关联：{}", payload.errors.join("；")), payload)
        }
    }).await.map_err(|error| format!("关联 Skill 来源失败：{error}"))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillSourceEvidencePayload {
    evidence: Vec<codex_plus_core::skills::SkillSourceEvidence>,
}

#[tauri::command]
pub async fn discover_skill_source_evidence(id: String, local_path: Option<String>) -> Result<CommandResult<SkillSourceEvidencePayload>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let evidence = default_skills_manager().and_then(|manager| match local_path.as_deref() {
            Some(path) => manager.discover_skill_source_evidence_for_instance(id.trim(), std::path::Path::new(path)),
            None => manager.discover_skill_source_evidence(id.trim()),
        });
        match evidence {
            Ok(evidence) => ok("已检查本地来源线索。", SkillSourceEvidencePayload { evidence }),
            Err(error) => failed(
                &format!("检查来源线索失败：{error:#}"),
                SkillSourceEvidencePayload { evidence: Vec::new() },
            ),
        }
    }).await.map_err(|error| format!("检查来源线索失败：{error}"))
}

#[tauri::command]
pub async fn preview_skill_duplicates() -> Result<CommandResult<codex_plus_core::skills::SkillDuplicatePreview>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        match default_skills_manager().and_then(|manager| manager.preview_skill_duplicates()) {
            Ok(preview) => ok("重复副本已检查。", preview),
            Err(error) => failed(
                &format!("检查重复副本失败：{error:#}"),
                codex_plus_core::skills::SkillDuplicatePreview {
                    preview_id: String::new(),
                    candidates: Vec::new(),
                },
            ),
        }
    }).await.map_err(|error| format!("检查重复副本失败：{error}"))
}

#[tauri::command]
pub async fn archive_skill_duplicate(preview_id: String, id: String, kind: Option<String>) -> Result<CommandResult<SkillsPayload>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let manager = match default_skills_manager() {
            Ok(manager) => manager,
            Err(error) => return failed(&format!("{error:#}"), SkillsPayload::default()),
        };
        let result = match kind.as_deref() {
            None | Some("shared") => manager.archive_skill_duplicate(&preview_id, &id),
            Some("source") => manager.archive_skill_managed_source(&preview_id, &id),
            Some(_) => Err(anyhow::anyhow!("未知的重复副本类型")),
        };
        match result {
            Ok(_) => ok("重复副本已归档，可恢复至原位置。", current_skills_payload(&manager)),
            Err(error) => failed(&format!("归档重复副本失败：{error:#}"), current_skills_payload(&manager)),
        }
    }).await.map_err(|error| format!("归档重复副本失败：{error}"))
}

#[tauri::command]
pub async fn preview_skill_in_place_update(
    id: String,
    repo_key: String,
    local_path: Option<String>,
) -> CommandResult<codex_plus_core::skills::SkillInPlaceUpdatePreview> {
    let result = async {
        let (manager, id, local_path, repo_path, guard, snapshot) = tauri::async_runtime::spawn_blocking(move || {
            let manager = default_skills_manager()?;
            let local_path = local_path.map(PathBuf::from);
            let repo_path = manager.in_place_update_repo_path(&id, local_path.as_deref(), &repo_key)?;
            let _coordination = skills_repo_coordination();
            let guard = manager.capture_repo_guard(&repo_key)?;
            let normalized = codex_plus_core::skills::normalize_repo(guard.repo.clone())?;
            anyhow::ensure!(normalized.key() == repo_key, "仓库配置已变化，请先重新检查仓库");
            Ok::<_, anyhow::Error>((manager, id, local_path, repo_path, guard, repo_skill_cache_snapshot(&repo_key)))
        }).await??;
        // 预览本就需要压缩包；直接从同一份内容读取目录与版本，避免先查整棵树、再抓取逐个清单。
        let zip = codex_plus_core::skills::download_repo_zip(&guard.repo).await?;
        tauri::async_runtime::spawn_blocking(move || {
            let skills = codex_plus_core::skills::parse_skills_from_zip(&guard.repo, &zip, &snapshot.skills)?;
            {
                let _coordination = skills_repo_coordination();
                anyhow::ensure!(manager.repo_guard_is_current(&guard)?, "仓库在检查期间已改变，请重试");
                store_repo_skills_if_current(&guard.repo.key(), &skills, &snapshot);
            }
            let remote = skills.into_iter().find(|skill| skill.repo_path == repo_path)
                .ok_or_else(|| anyhow::anyhow!("仓库中已找不到该 Skill 路径"))?;
            match local_path {
                Some(path) => manager.preview_skill_in_place_update_for_instance(&id, &path, remote, zip),
                None => manager.preview_skill_in_place_update(&id, remote, zip),
            }
        }).await?
    }.await;
    match result {
        Ok(preview) => ok("请检查原目录及更新版本。", preview),
        Err(error) => failed(
            &format!("预览原位更新失败：{error:#}"),
            codex_plus_core::skills::SkillInPlaceUpdatePreview::default(),
        ),
    }
}

#[tauri::command]
pub fn discard_skill_in_place_update_preview(preview_id: String) {
    codex_plus_core::skills::SkillsManager::discard_in_place_update_preview(&preview_id);
}

#[tauri::command]
pub async fn execute_skill_in_place_update(
    preview_id: String,
    allow_local_changes: Option<bool>,
    scoped: Option<bool>,
) -> Result<CommandResult<SkillsPayload>, String> {
    static EXECUTING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
    let manager = tauri::async_runtime::spawn_blocking(default_skills_manager)
        .await.map_err(|error| format!("初始化 Skill 管理器失败：{error}"))?
        .map_err(|error| format!("{error:#}"))?;
    let mut scoped_id = None;
    let result = async {
        let permit = EXECUTING.try_acquire().map_err(|_| anyhow::anyhow!("已有 4 个更新在执行，请稍后重试"))?;
        let worker = manager.clone();
        let (expected, update) = tauri::async_runtime::spawn_blocking(move ||
            worker.take_in_place_update_preview(&preview_id)
        ).await??;
        if scoped == Some(true) { scoped_id = Some(update.local_id().to_owned()); }
        let observed = resolve_skill_repo_for_operation(&manager, &expected.repo_key).await?
            .into_iter().find(|skill| skill.repo_path == expected.repo_path)
            .ok_or_else(|| anyhow::anyhow!("预览后仓库中已找不到该 Skill，请重新预览"))?;
        let worker = manager.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let _permit = permit;
            with_current_skill_paths(&worker, |current| {
                current.execute_claimed_skill_update(update, &observed, allow_local_changes == Some(true))
            })
        }).await.map_err(|error| anyhow::anyhow!("原位更新任务失败：{error}"))??;
        Ok::<_, anyhow::Error>(())
    }.await;
    let payload = tauri::async_runtime::spawn_blocking(move || refreshed_skill_write_payload(scoped_id.as_deref()))
        .await.map_err(|error| format!("读取更新后的 Skill 列表失败：{error}"))??;
    Ok(match result {
        Ok(()) => ok("Skill 已原位更新，原版本已备份。", payload),
        Err(error) => failed(&format!("原位更新失败：{error:#}"), payload),
    })
}

/// 导入 cc-switch 已安装的 Skills。cc-switch 的 Skill 文件位于
/// `%USERPROFILE%/.cc-switch/skills/<id>/SKILL.md`，不在其 SQLite 数据库中。
#[tauri::command]
pub fn import_ccs_skills() -> CommandResult<SkillsPayload> {
    let manager = match default_skills_manager() {
        Ok(manager) => manager,
        Err(error) => return failed(&format!("{error:#}"), SkillsPayload::default()),
    };
    let root = codex_plus_core::ccs_import::default_ccs_skills_dir();
    let Ok(dir) = std::fs::read_dir(&root) else {
        return failed(
            &format!("未找到 cc-switch Skills 目录：{}", root.display()),
            current_skills_payload(&manager),
        );
    };
    let mut imported = 0usize;
    let mut errors = Vec::new();
    for entry in dir.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(id) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        match manager.import_from_directory(&id, &path) {
            Ok(_) => imported += 1,
            Err(error) => errors.push(format!("{id}：{error}")),
        }
    }
    let payload = current_skills_payload(&manager);
    if errors.is_empty() {
        ok(
            &format!("已从 cc-switch 导入 {imported} 个 Skill。"),
            payload,
        )
    } else {
        failed(
            &format!(
                "已从 cc-switch 导入 {imported} 个 Skill，{} 个失败：{}",
                errors.len(),
                errors.join("；")
            ),
            payload,
        )
    }
}

/// 从用户选择的本地目录导入 Skills（#511）。选中的目录本身含 `SKILL.md` 时导入这一个；
/// 否则把它当作一组 Skills 的父目录，导入其中含 `SKILL.md` 的子目录。导入是复制，默认停用。
#[tauri::command]
pub async fn import_local_skills(path: String) -> CommandResult<SkillsPayload> {
    tauri::async_runtime::spawn_blocking(move || import_local_skills_blocking(&path))
        .await
        .unwrap_or_else(|error| {
            failed(
                &format!("本地导入 Skill 失败：{error}"),
                SkillsPayload::default(),
            )
        })
}

fn import_local_skills_blocking(path: &str) -> CommandResult<SkillsPayload> {
    let manager = match default_skills_manager() {
        Ok(manager) => manager,
        Err(error) => return failed(&format!("{error:#}"), SkillsPayload::default()),
    };
    let dir = std::path::PathBuf::from(path.trim());
    let candidates = match codex_plus_core::skills::local_skill_import_candidates(&dir) {
        Ok(candidates) => candidates,
        Err(error) => {
            return failed(
                &format!("本地导入 Skill 失败：{error}"),
                current_skills_payload(&manager),
            );
        }
    };
    let mut imported = 0usize;
    let mut errors = Vec::new();
    for (id, path) in candidates {
        match manager.import_from_local_directory(&id, &path) {
            Ok(_) => imported += 1,
            Err(error) => errors.push(format!("{id}：{error:#}")),
        }
    }
    let payload = current_skills_payload(&manager);
    if errors.is_empty() {
        ok(
            &format!("已从本地导入 {imported} 个 Skill，默认停用，可在列表中勾选启用。"),
            payload,
        )
    } else {
        failed(
            &format!(
                "已从本地导入 {imported} 个 Skill，{} 个失败：{}",
                errors.len(),
                errors.join("；")
            ),
            payload,
        )
    }
}

/// 把选中的 Skill 连同分组、各 Agent 的启用状态导出成迁移包（#2852）。
#[tauri::command]
pub async fn export_skill_bundle(
    path: String,
    skills: Vec<codex_plus_core::skills::SkillBundleSelection>,
    groups: Vec<String>,
    versions: Option<BTreeMap<String, codex_plus_core::skills::SkillBundleVersionChoice>>,
) -> CommandResult<codex_plus_core::skills::SkillBundleExport> {
    tauri::async_runtime::spawn_blocking(move || {
        let destination = std::path::PathBuf::from(path.trim());
        match default_skills_manager().and_then(|manager| {
            manager.export_skill_bundle_with_versions(&skills, &groups, &destination, &versions.unwrap_or_default())
        }) {
            Ok(outcome) if outcome.errors.is_empty() => ok(
                &format!("已导出 {} 个 Skill：{}", outcome.exported.len(), destination.display()),
                outcome,
            ),
            Ok(outcome) => failed(
                &format!(
                    "已导出 {} 个 Skill，{} 个未导出：{}",
                    outcome.exported.len(),
                    outcome.errors.len(),
                    outcome.errors.join("；")
                ),
                outcome,
            ),
            Err(error) => failed(&format!("导出 Skill 迁移包失败：{error:#}"), Default::default()),
        }
    })
    .await
    .unwrap_or_else(|error| failed(&format!("导出 Skill 迁移包失败：{error}"), Default::default()))
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillBundleImportPayload {
    #[serde(flatten)]
    skills: SkillsPayload,
    bundle: codex_plus_core::skills::SkillBundleImport,
}

/// 导入 Skill 迁移包（#2852）。本机已有的同名 Skill 不覆盖文件；分组由界面按返回的清单恢复。
#[tauri::command]
pub async fn import_skill_bundle(path: String) -> CommandResult<SkillBundleImportPayload> {
    tauri::async_runtime::spawn_blocking(move || {
        let manager = match default_skills_manager() {
            Ok(manager) => manager,
            Err(error) => return failed(&format!("{error:#}"), SkillBundleImportPayload::default()),
        };
        let result = manager.import_skill_bundle(std::path::Path::new(path.trim()));
        let skills = current_skills_payload(&manager);
        match result {
            Ok(bundle) => {
                let summary = format!(
                    "已导入 {} 个 Skill，{} 个本机已有（未覆盖文件）",
                    bundle.imported.len(),
                    bundle.existing.len()
                );
                if bundle.errors.is_empty() {
                    ok(&format!("{summary}。"), SkillBundleImportPayload { skills, bundle })
                } else {
                    let message = format!("{summary}；{} 项失败：{}", bundle.errors.len(), bundle.errors.join("；"));
                    failed(&message, SkillBundleImportPayload { skills, bundle })
                }
            }
            Err(error) => failed(
                &format!("导入 Skill 迁移包失败：{error:#}"),
                SkillBundleImportPayload { skills, bundle: Default::default() },
            ),
        }
    })
    .await
    .unwrap_or_else(|error| {
        failed(
            &format!("导入 Skill 迁移包失败：{error}"),
            SkillBundleImportPayload::default(),
        )
    })
}

#[tauri::command]
pub async fn install_skill(repo_key: String, id: String, scoped: Option<bool>) -> Result<CommandResult<SkillsPayload>, String> {
    install_or_update_skill(repo_key, id, "Skill 已安装。", "安装 Skill 失败", true, scoped == Some(true)).await
}

#[tauri::command]
pub async fn update_skill(repo_key: String, id: String, scoped: Option<bool>) -> Result<CommandResult<SkillsPayload>, String> {
    install_or_update_skill(repo_key, id, "Skill 已更新。", "更新 Skill 失败", false, scoped == Some(true)).await
}

fn skill_install_failure_message(failure_prefix: &str, error: &anyhow::Error) -> String {
    format!("{failure_prefix}：{error:#}")
}

async fn install_or_update_skill(
    repo_key: String,
    id: String,
    success_message: &str,
    failure_prefix: &str,
    install_only: bool,
    scoped: bool,
) -> Result<CommandResult<SkillsPayload>, String> {
    let manager = tauri::async_runtime::spawn_blocking(default_skills_manager)
        .await.map_err(|error| format!("初始化 Skill 管理器失败：{error}"))?
        .map_err(|error| format!("{error:#}"))?;
    let result = async {
        anyhow::ensure!(codex_plus_core::skills::parse_repo_key(&repo_key).is_some(), "仓库标识无法解析（{repo_key}）。");
        let worker = manager.clone();
        let check_id = id.clone();
        let (guard, cache_snapshot) = tauri::async_runtime::spawn_blocking(move || {
            let guard = worker.capture_download_guard(&check_id, &repo_key, install_only)?;
            Ok::<_, anyhow::Error>((guard, repo_skill_cache_snapshot(&repo_key)))
        }).await??;
        let zip = codex_plus_core::skills::download_repo_zip(&guard.repo).await?;
        let worker = manager.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let skill = with_current_skill_paths(&worker, |current| {
                current.install_downloaded_zip(&zip, &guard)
            })?;
            // 只发布已读取目标；不能用部分结果清空同仓库的其他 Skill。
            store_installed_skill_if_current(&skill, &cache_snapshot);
            Ok::<_, anyhow::Error>(())
        }).await?
    }.await;
    let payload = tauri::async_runtime::spawn_blocking(move || refreshed_skill_write_payload(scoped.then_some(id.as_str())))
        .await.map_err(|error| format!("读取操作后的 Skill 列表失败：{error}"))??;
    Ok(match result {
        Ok(()) => ok(success_message, payload),
        Err(error) => failed(&skill_install_failure_message(failure_prefix, &error), payload),
    })
}

#[tauri::command]
pub async fn set_skill_enabled(id: String, enabled: bool) -> Result<CommandResult<SkillsPayload>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let manager = match default_skills_manager() {
            Ok(manager) => manager,
            Err(error) => return failed(&format!("{error:#}"), SkillsPayload::default()),
        };
        match manager.set_enabled(id.trim(), enabled) {
            Ok(()) => ok(
                if enabled {
                    "Skill 已启用，下次对话生效。"
                } else {
                    "Skill 已停用。"
                },
                current_skills_payload(&manager),
            ),
            Err(error) => failed(
                &format!("Skill 启停失败：{error}"),
                current_skills_payload(&manager),
            ),
        }
    }).await.map_err(|error| format!("Skill 启停任务失败：{error}"))
}

#[tauri::command]
pub fn uninstall_skill(id: String) -> CommandResult<SkillsPayload> {
    let manager = match default_skills_manager() {
        Ok(manager) => manager,
        Err(error) => return failed(&format!("{error:#}"), SkillsPayload::default()),
    };
    match manager.uninstall(id.trim()) {
        Ok(_) => ok(
            "Skill 已卸载，源目录已备份，可随时恢复。",
            current_skills_payload(&manager),
        ),
        Err(error) => failed(
            &format!("卸载 Skill 失败：{error}"),
            current_skills_payload(&manager),
        ),
    }
}

#[tauri::command]
pub async fn list_skill_versions(id: String) -> Result<Vec<codex_plus_core::skills::LocalSkillVersion>, String> {
    tauri::async_runtime::spawn_blocking(move || default_skills_manager().and_then(|manager| manager.local_versions(&id)).map_err(|e| format!("{e:#}")))
        .await.map_err(|e| e.to_string())?
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SkillVersionAction {
    Backup { id: String, root: String, revision: String },
    RestoreTo { backup: String, root: String, revision: Option<String> },
    Unify { id: String, root: String, revisions: BTreeMap<String, String> },
    Separate { id: String, revisions: BTreeMap<String, String> },
    Archive { id: String, root: String, revision: String },
    Enable { id: String, root: String, revision: String, agent: String },
    Reconcile { id: String, root: String, revisions: BTreeMap<String, String> },
    SyncCopies { id: String, revisions: BTreeMap<String, String> },
    KeepLocal { id: String, revisions: BTreeMap<String, String> },
    Export { backup: String, directory: PathBuf },
}

#[tauri::command]
pub async fn manage_skill_version(action: SkillVersionAction) -> Result<CommandResult<SkillsPayload>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let manager = match default_skills_manager() {
            Ok(manager) => manager,
            Err(error) => return failed(&format!("{error:#}"), SkillsPayload::default()),
        };
        let message = match &action {
            SkillVersionAction::Backup { .. } => "已创建 Skill 备份。",
            SkillVersionAction::RestoreTo { .. } => "已恢复到所选位置，备份仍保留。",
            SkillVersionAction::Unify { .. } => "已同步各位置的内容和更新来源。",
            SkillVersionAction::Separate { .. } => "各安装位置已独立管理。",
            _ => "Skill 版本操作已完成。",
        };
        let result = match action {
            SkillVersionAction::Backup { id, root, revision } => manager.backup_local_version(&id, &root, &revision),
            SkillVersionAction::RestoreTo { backup, root, revision } => manager.restore_skill_backup_to(&backup, &root, revision.as_deref()),
            SkillVersionAction::Unify { id, root, revisions } => manager.unify_local_versions(&id, &root, revisions),
            SkillVersionAction::Separate { id, revisions } => manager.separate_local_versions(&id, revisions),
            SkillVersionAction::Archive { id, root, revision } => manager.archive_local_version(&id, &root, &revision),
            SkillVersionAction::Enable { id, root, revision, agent } => manager.enable_local_version(&id, &root, &revision, &agent),
            SkillVersionAction::Reconcile { id, root, revisions } => manager.reconcile_managed_versions(&id, &root, revisions),
            SkillVersionAction::SyncCopies { id, revisions } => manager.sync_installed_copies(&id, revisions),
            SkillVersionAction::KeepLocal { id, revisions } => manager.keep_local_versions(&id, revisions),
            SkillVersionAction::Export { backup, directory } => manager.export_skill_backup(&backup, &directory),
        };
        let payload = current_skills_payload(&manager);
        match result { Ok(()) => ok(message, payload), Err(e) => failed(&format!("Skill 版本操作失败：{e:#}"), payload) }
    }).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn restore_skill_backup(backup_id: String) -> Result<CommandResult<SkillsPayload>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let manager = match default_skills_manager() {
            Ok(manager) => manager,
            Err(error) => return failed(&format!("{error:#}"), SkillsPayload::default()),
        };
        match manager.restore_backup(backup_id.trim()) {
            Ok(_) => ok("Skill 已从备份恢复。", current_skills_payload(&manager)),
            Err(error) => failed(
                &format!("从备份恢复失败：{error:#}"),
                current_skills_payload(&manager),
            ),
        }
    }).await.map_err(|error| format!("从备份恢复失败：{error}"))
}

#[tauri::command]
pub async fn delete_skill_backup(backup_id: String, missing_only: Option<bool>) -> Result<CommandResult<SkillsPayload>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let manager = match default_skills_manager() {
            Ok(manager) => manager,
            Err(error) => return failed(&format!("{error:#}"), SkillsPayload::default()),
        };
        let missing_only = missing_only.unwrap_or(false);
        let result = if missing_only {
            manager.delete_missing_backup(backup_id.trim())
        } else {
            manager.delete_backup(backup_id.trim())
        };
        match result {
            Ok(_) => ok(
                if missing_only { "已清除丢失的备份记录。" } else { "备份已删除。" },
                current_skills_payload(&manager),
            ),
            Err(error) => failed(
                &format!("删除备份失败：{error:#}"),
                current_skills_payload(&manager),
            ),
        }
    }).await.map_err(|error| format!("删除备份失败：{error}"))
}

#[tauri::command]
pub async fn upsert_skill_repo(
    repo: codex_plus_core::skills::SkillRepo,
    previous_key: Option<String>,
) -> CommandResult<SkillsPayload> {
    let manager = match default_skills_manager() {
        Ok(manager) => manager,
        Err(error) => return failed(&format!("{error:#}"), SkillsPayload::default()),
    };
    let repo_key = repo.key();
    let (repo_guard, snapshot) = {
        let _coordination = skills_repo_coordination();
        match manager.update_repo_enabled_if_unchanged(&repo, previous_key.as_deref()) {
            Ok(true) => return ok("仓库启用状态已保存。", current_skills_payload(&manager)),
            Ok(false) => {}
            Err(error) => {
                return failed(
                    &format!("保存仓库状态失败：{error}"),
                    current_skills_payload(&manager),
                );
            }
        }
        let previous = previous_key.as_deref().unwrap_or(&repo_key);
        let guard = manager.capture_repo_guard(previous).ok();
        if previous_key.is_some() && guard.is_none() {
            return failed("原仓库已不存在，请刷新后重试。", current_skills_payload(&manager));
        }
        (guard, repo_skill_cache_snapshot(&repo_key))
    };
    let (repo, skills) = match codex_plus_core::skills::resolve_repo_skills(repo, &snapshot.skills).await {
        Ok(result) => result,
        Err(error) => {
            return failed(
                &format!("仓库验证失败，未保存：{error:#}"),
                current_skills_payload(&manager),
            );
        }
    };
    let resolved_key = repo.key();
    let _coordination = skills_repo_coordination();
    if let Some(guard) = &repo_guard {
        if !manager.repo_guard_is_current(guard).unwrap_or(false) {
            return failed("仓库在验证期间已改变，请重新检查。", current_skills_payload(&manager));
        }
    } else if manager.list_repos().iter().any(|item| item.key() == repo_key) {
        return failed("仓库在验证期间已添加，请刷新后重试。", current_skills_payload(&manager));
    }
    let old_key = previous_key.as_deref().or_else(|| repo_guard.as_ref().map(|_| repo_key.as_str()));
    if skill_repo_target_conflicts(&manager.list_repos(), &resolved_key, old_key) {
        return failed("目标仓库已存在，请刷新后重试。", current_skills_payload(&manager));
    }
    match manager.save_repo(repo, old_key) {
        Ok(_) => {
            if let Some(old_key) = old_key {
                if old_key != resolved_key {
                    forget_repo_skills(old_key);
                }
            }
            if resolved_key == repo_key {
                store_repo_skills_if_current(&resolved_key, &skills, &snapshot);
            } else {
                store_repo_skills(&resolved_key, &skills);
            }
            let count = skills.len();
            ok(
                &format!("仓库已验证并保存，发现 {count} 个 Skill。"),
                current_skills_payload(&manager),
            )
        }
        Err(error) => failed(
            &format!("保存仓库源失败：{error}"),
            current_skills_payload(&manager),
        ),
    }
}

fn skill_repo_target_conflicts(
    repos: &[codex_plus_core::skills::SkillRepo],
    resolved_key: &str,
    previous_key: Option<&str>,
) -> bool {
    previous_key != Some(resolved_key) && repos.iter().any(|repo| repo.key() == resolved_key)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillRepositoryPayload {
    repo: codex_plus_core::skills::SkillRepo,
    skills: Vec<codex_plus_core::skills::SkillEntry>,
    skill_count: usize,
}

#[tauri::command]
pub async fn inspect_skill_repo(
    repo: codex_plus_core::skills::SkillRepo,
) -> CommandResult<SkillRepositoryPayload> {
    let manager = match default_skills_manager() {
        Ok(manager) => manager,
        Err(error) => return failed(&format!("{error:#}"), SkillRepositoryPayload { repo, skills: Vec::new(), skill_count: 0 }),
    };
    let (guard, snapshot) = {
        let _coordination = skills_repo_coordination();
        (manager.capture_repo_guard(&repo.key()).ok(), repo_skill_cache_snapshot(&repo.key()))
    };
    match codex_plus_core::skills::resolve_repo_skills(repo.clone(), &snapshot.skills).await {
        Ok((resolved, skills)) => {
            let count = skills.len();
            let worker_manager = manager.clone();
            let worker_skills = skills.clone();
            let entries = match tauri::async_runtime::spawn_blocking(move || {
                worker_manager.try_merge_entries(&worker_skills)
            }).await.map_err(|error| format!("读取 Skill 状态任务失败：{error}"))
                .and_then(|result| result.map_err(|error| format!("{error:#}"))) {
                Ok(entries) => entries,
                Err(error) => return failed(
                    &format!("读取 Skill 状态失败：{error}"),
                    SkillRepositoryPayload { repo: resolved, skills: Vec::new(), skill_count: count },
                ),
            };
            // 预览未保存仓库不会修改仓库设置。
            {
                let _coordination = skills_repo_coordination();
                if resolved.key() == repo.key()
                    && guard.as_ref().is_some_and(|guard| manager.repo_guard_is_current(guard).unwrap_or(false))
                {
                    store_repo_skills_if_current(&resolved.key(), &skills, &snapshot);
                }
            }
            let repository_skills = skill_catalog_entries(&skills, &entries);
            ok(
                &format!("已解析仓库，发现 {count} 个 Skill。"),
                SkillRepositoryPayload {
                    repo: resolved,
                    skills: repository_skills,
                    skill_count: count,
                },
            )
        }
        Err(error) => failed(
            &format!("解析仓库失败：{error:#}"),
            SkillRepositoryPayload {
                repo,
                skills: Vec::new(),
                skill_count: 0,
            },
        ),
    }
}

#[tauri::command]
pub fn delete_skill_repo(key: String) -> CommandResult<SkillsPayload> {
    let manager = match default_skills_manager() {
        Ok(manager) => manager,
        Err(error) => return failed(&format!("{error:#}"), SkillsPayload::default()),
    };
    let _coordination = skills_repo_coordination();
    match manager.delete_repo(key.trim()) {
        Ok(_) => {
            forget_repo_skills(key.trim());
            ok("仓库源已删除。", current_skills_payload(&manager))
        }
        Err(error) => failed(
            &format!("删除仓库源失败：{error}"),
            current_skills_payload(&manager),
        ),
    }
}

// 本地目录可保留安装前的名字，仓库与子目录才是发现列表中的稳定身份。
fn skill_catalog_entries(
    remote: &[codex_plus_core::skills::RemoteSkill],
    entries: &[codex_plus_core::skills::SkillEntry],
) -> Vec<codex_plus_core::skills::SkillEntry> {
    use codex_plus_core::skills::SkillEntry;
    let mut installed = std::collections::HashMap::new();
    for entry in entries.iter().filter(|s| s.installed && !s.bundled) {
        // 多副本可能只有具体安装位置绑定了仓库。展示分组不能当成安装来源。
        for location in &entry.locations {
            if !location.repo_key.is_empty() && !location.repo_path.is_empty() {
                installed.entry((&location.repo_key, &location.repo_path)).or_insert(entry);
            }
        }
        if !entry.repo_key.is_empty() && !entry.repo_path.is_empty() {
            installed.insert((&entry.repo_key, &entry.repo_path), entry);
        }
    }
    remote.iter().map(|item| {
        let mut entry = match installed.get(&(&item.repo_key, &item.repo_path)) {
            Some(local) => (*local).clone(),
            None => SkillEntry {
                id: item.id.clone(),
                instance_key: item.id.clone(),
                remote_hash: item.content_hash.clone(),
                ..Default::default()
            },
        };
        entry.name.clone_from(&item.name);
        entry.description.clone_from(&item.description);
        entry.repo_key.clone_from(&item.repo_key);
        entry.repo_path.clone_from(&item.repo_path);
        entry.display_group_repo_key = None;
        entry
    }).collect()
}

fn skills_payload(
    manager: &codex_plus_core::skills::SkillsManager,
    catalog: Option<&[codex_plus_core::skills::RemoteSkill]>,
    repo_errors: Vec<String>,
) -> SkillsPayload {
    collect_skills_payload(manager, catalog, repo_errors, None, catalog.is_some())
}

fn collect_skills_payload(
    manager: &codex_plus_core::skills::SkillsManager,
    catalog: Option<&[codex_plus_core::skills::RemoteSkill]>,
    mut repo_errors: Vec<String>,
    scoped_id: Option<&str>,
    include_backups: bool,
) -> SkillsPayload {
    let repos = manager.list_repos();
    // 首屏不触碰持久化发现缓存。完整读取时两个视图使用同一份仓库快照。
    let all_remote = catalog.unwrap_or_default();
    let enabled = repos.iter().filter(|repo| repo.enabled).map(|repo| repo.key())
        .collect::<std::collections::HashSet<_>>();
    let filtered;
    let remote = if all_remote.iter().all(|skill| enabled.contains(&skill.repo_key)) {
        all_remote
    } else {
        filtered = all_remote.iter().filter(|skill| enabled.contains(&skill.repo_key)).cloned().collect::<Vec<_>>();
        &filtered
    };
    let mut reused_inventory = None;
    let repository_skills = if scoped_id.is_some() || all_remote.is_empty() {
        Vec::new()
    } else {
        match manager.try_merge_entries(all_remote) {
            Ok(entries) => {
                let repository = skill_catalog_entries(all_remote, &entries);
                if remote == all_remote {
                    reused_inventory = Some(Ok(entries));
                }
                repository
            }
            Err(error) => {
                if remote == all_remote {
                    reused_inventory = Some(Err(error));
                } else {
                    repo_errors.push(format!("读取 Skill 状态失败：{error:#}"));
                }
                Vec::new()
            }
        }
    };
    let repo_counts = catalog.filter(|_| scoped_id.is_none())
        .map(|_| {
            let cache = repo_skill_cache().lock().unwrap_or_else(|e| e.into_inner());
            repos
                .iter()
                .filter_map(|repo| {
                    cache
                        .entries
                        .get(&repo.key())
                        .map(|skills| (repo.key(), skills.len()))
                })
                .collect()
        })
        .unwrap_or_default();
    let skills = reused_inventory.unwrap_or_else(|| {
        if let Some(id) = scoped_id {
            manager.try_installed_skill(id, remote)
        } else if catalog.is_none() {
            manager.try_local_overview()
        } else if remote.is_empty() {
            manager.try_local_inventory()
        } else {
            manager.try_merge_entries(remote)
        }
    });
    let inventory_ok = skills.is_ok();
    let skills = match skills {
        Ok(skills) => skills,
        Err(error) => {
            let message = format!("读取 Skill 状态失败：{error:#}");
            if !repo_errors.contains(&message) {
                repo_errors.push(message);
            }
            Vec::new()
        }
    };
    let backups = if include_backups { manager.try_list_backups_for(scoped_id) } else { Ok(Vec::new()) };
    let backups_ok = include_backups && backups.is_ok();
    let backups = match backups {
        Ok(backups) => backups,
        Err(error) => {
            repo_errors.push(format!("读取 Skill 备份失败：{error:#}"));
            Vec::new()
        }
    };
    SkillsPayload {
        overview_only: catalog.is_none(),
        scoped_id: scoped_id.map(str::to_owned),
        skills,
        inventory_ok,
        repos,
        repository_skills,
        repo_counts,
        backups,
        backups_ok,
        repo_errors,
        skills_dir: manager.source_dir().to_string_lossy().to_string(),
        codex_skills_dir: manager.linked_dir().to_string_lossy().to_string(),
        shared_skills_dir: manager.shared_skills_dir().map(Path::to_path_buf),
        agent_skills_dirs: manager
            .agent_dirs()
            .iter()
            .map(|(agent, dir)| (agent.clone(), dir.to_string_lossy().to_string()))
            .collect(),
    }
}

fn current_skills_payload(manager: &codex_plus_core::skills::SkillsManager) -> SkillsPayload {
    skill_write_payload(manager, None)
}

fn skill_write_payload(manager: &codex_plus_core::skills::SkillsManager, scoped_id: Option<&str>) -> SkillsPayload {
    collect_skills_payload(manager, Some(&all_cached_repo_skills()), Vec::new(), scoped_id, true)
}

fn refreshed_skill_write_payload(scoped_id: Option<&str>) -> Result<SkillsPayload, String> {
    let manager = default_skills_manager().map_err(|error| format!("{error:#}"))?;
    Ok(skill_write_payload(&manager, scoped_id))
}

fn check_skill_update_paths(
    previous: &codex_plus_core::skills::SkillsManager,
    current: &codex_plus_core::skills::SkillsManager,
) -> anyhow::Result<()> {
    anyhow::ensure!(previous.agent_dirs() == current.agent_dirs()
        && previous.shared_skills_dir() == current.shared_skills_dir()
        && previous.linked_dir() == current.linked_dir() && previous.source_dir() == current.source_dir(),
        "Agent 路径在更新期间已改变，请刷新后重试");
    Ok(())
}

// 下载期间不持锁，提交前重新核对 Codex 和共享目录。
fn with_current_skill_paths<T>(
    previous: &codex_plus_core::skills::SkillsManager,
    commit: impl FnOnce(&codex_plus_core::skills::SkillsManager) -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    let current = default_skills_manager()?;
    check_skill_update_paths(previous, &current)?;
    commit(&current)
}

pub(crate) fn default_skills_manager() -> anyhow::Result<codex_plus_core::skills::SkillsManager> {
    let manager = codex_plus_core::skills::SkillsManager::new(
        codex_plus_core::paths::default_skills_source_dir(),
        codex_plus_core::paths::default_skill_backups_dir(),
        codex_plus_core::paths::default_skills_state_path(),
        codex_plus_core::codex_home::default_codex_home_dir(),
    );
    let shared = std::env::var_os("CODEX_PLUS_SHARED_SKILLS_DIR")
        .map(std::path::PathBuf::from)
        .or_else(|| codex_plus_core::user_dirs::BaseDirs::new().map(|dirs| dirs.home_dir().join(".agents").join("skills")));
    Ok(match shared {
        Some(path) => manager.with_shared_skills_dir(path),
        None => manager,
    })
}

/// 为 Codex 启用或停用 Skill。
#[tauri::command]
pub async fn set_skill_enabled_for(
    agent: String,
    id: String,
    enabled: bool,
    include_inventory: Option<bool>,
    expected_skills_dir: Option<String>,
) -> Result<CommandResult<Option<SkillsPayload>>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if agent.trim() != "codex" {
            return failed("仅支持 Codex。", None);
        }
        let manager = match default_skills_manager() {
            Ok(manager) => manager,
            Err(error) => return failed(&format!("{error:#}"), None),
        };
        if expected_skills_dir.as_deref().is_some_and(|path| Path::new(path) != manager.linked_dir()) {
            return failed("Codex Skills 目录已改变，请刷新后重试。", None);
        }
        let name = "Codex";
        let result = manager.set_enabled_for(agent.trim(), id.trim(), enabled);
        let payload = include_inventory.unwrap_or(true).then(|| current_skills_payload(&manager));
        match result {
            Ok(()) => ok(
                &if enabled {
                    format!("已启用到 {name}，下次对话生效。")
                } else {
                    format!("已在 {name} 停用。")
                },
                payload,
            ),
            Err(error) => failed(
                &format!("Skill 启停失败：{error:#}"),
                payload,
            ),
        }
    }).await.map_err(|error| format!("Skill 启停失败：{error}"))
}

/// 上一次成功拉取的远端清单，按仓库 key 存。
///
/// 两个用途：拉取时传给 `fetch_repo_skills` 跳过没变的 SKILL.md 请求；
/// 以及在只读命令里还原出完整视图，不必每次都联网。进程内缓存，重启即失效。
fn skills_repo_coordination() -> std::sync::MutexGuard<'static, ()> {
    static COORDINATION: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    COORDINATION
        .get_or_init(std::sync::Mutex::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

type RepoSkillEntries = std::collections::HashMap<
    String,
    std::collections::BTreeMap<String, codex_plus_core::skills::RemoteSkill>,
>;

#[derive(Default)]
struct RepoSkillCache {
    entries: RepoSkillEntries,
    generations: std::collections::HashMap<String, u64>,
    last_published: std::collections::HashMap<String, u64>,
    last_skill_published: std::collections::HashMap<(String, String), u64>,
    next_request: u64,
}

struct RepoSkillCacheSnapshot {
    generation: u64,
    request: u64,
    skills: std::collections::BTreeMap<String, codex_plus_core::skills::RemoteSkill>,
}

impl RepoSkillCache {
    fn snapshot(&mut self, repo_key: &str) -> RepoSkillCacheSnapshot {
        self.next_request = self.next_request.saturating_add(1);
        RepoSkillCacheSnapshot {
            generation: self.generations.get(repo_key).copied().unwrap_or_default(),
            request: self.next_request,
            skills: self.entries.get(repo_key).cloned().unwrap_or_default(),
        }
    }

    fn invalidate(&mut self, repo_key: &str) {
        let generation = self.generations.entry(repo_key.to_string()).or_default();
        *generation = generation.wrapping_add(1);
    }

    fn publish_installed_skill(
        &mut self, skill: &codex_plus_core::skills::RemoteSkill, snapshot: &RepoSkillCacheSnapshot,
    ) -> bool {
        let key = (&skill.repo_key, &skill.repo_path);
        if self.generations.get(key.0).copied().unwrap_or_default() != snapshot.generation
            || self.last_published.get(key.0).copied().unwrap_or_default() > snapshot.request
            || self.last_skill_published.get(&(key.0.clone(), key.1.clone())).copied().unwrap_or_default() > snapshot.request
        { return false; }
        let entries = self.entries.entry(skill.repo_key.clone()).or_default();
        // core 返回可重新安装的稳定远端 ID；同路径旧 ID 一并替换。
        entries.retain(|_, entry| entry.repo_path != skill.repo_path);
        entries.insert(skill.id.clone(), skill.clone());
        self.last_skill_published.insert((skill.repo_key.clone(), skill.repo_path.clone()), snapshot.request);
        true
    }

    fn publish_download(
        &mut self,
        repo_key: &str,
        skills: &[codex_plus_core::skills::RemoteSkill],
        snapshot: &RepoSkillCacheSnapshot,
    ) -> bool {
        if self.generations.get(repo_key).copied().unwrap_or_default() != snapshot.generation
            || self.last_published.get(repo_key).copied().unwrap_or_default() > snapshot.request
        {
            return false;
        }
        let mut entries: std::collections::BTreeMap<_, _> = skills.iter()
            .map(|skill| (skill.id.clone(), skill.clone())).collect();
        if let Some(current) = self.entries.get(repo_key) {
            for skill in current.values() {
                if self.last_skill_published.get(&(repo_key.to_string(), skill.repo_path.clone()))
                    .copied().unwrap_or_default() > snapshot.request {
                    entries.retain(|_, entry| entry.repo_path != skill.repo_path);
                    entries.insert(skill.id.clone(), skill.clone());
                }
            }
        }
        self.entries.insert(repo_key.to_string(), entries);
        self.last_published.insert(repo_key.to_string(), snapshot.request);
        true
    }
}

fn repo_skill_cache() -> &'static std::sync::Mutex<RepoSkillCache> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<RepoSkillCache>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| {
        let cache = std::fs::read(
            codex_plus_core::paths::default_app_state_dir().join("skill-catalog.json"),
        )
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
        std::sync::Mutex::new(RepoSkillCache {
            entries: cache,
            ..Default::default()
        })
    })
}

fn store_installed_skill_if_current(
    skill: &codex_plus_core::skills::RemoteSkill, snapshot: &RepoSkillCacheSnapshot,
) {
    if let Ok(mut cache) = repo_skill_cache().lock() {
        if cache.publish_installed_skill(skill, snapshot) { persist_repo_skill_cache(&cache.entries); }
    }
}

fn repo_skill_cache_snapshot(repo_key: &str) -> RepoSkillCacheSnapshot {
    repo_skill_cache()
        .lock()
        .map(|mut cache| cache.snapshot(repo_key))
        .unwrap_or_else(|_| RepoSkillCache::default().snapshot(repo_key))
}

fn all_cached_repo_skills() -> Vec<codex_plus_core::skills::RemoteSkill> {
    repo_skill_cache()
        .lock()
        .ok()
        .map(|cache| {
            cache
                .entries
                .values()
                .flat_map(|skills| skills.values().cloned())
                .collect()
        })
        .unwrap_or_default()
}

fn store_repo_skills(repo_key: &str, skills: &[codex_plus_core::skills::RemoteSkill]) {
    if let Ok(mut cache) = repo_skill_cache().lock() {
        cache.invalidate(repo_key);
        cache.entries.insert(
            repo_key.to_string(),
            skills
                .iter()
                .map(|skill| (skill.id.clone(), skill.clone()))
                .collect(),
        );
        persist_repo_skill_cache(&cache.entries);
    }
}

fn store_repo_skills_if_current(
    repo_key: &str,
    skills: &[codex_plus_core::skills::RemoteSkill],
    snapshot: &RepoSkillCacheSnapshot,
) -> bool {
    if let Ok(mut cache) = repo_skill_cache().lock() {
        if cache.publish_download(repo_key, skills, snapshot) {
            persist_repo_skill_cache(&cache.entries);
            return true;
        }
    }
    false
}

fn forget_repo_skills(repo_key: &str) {
    if let Ok(mut cache) = repo_skill_cache().lock() {
        cache.invalidate(repo_key);
        cache.entries.remove(repo_key);
        persist_repo_skill_cache(&cache.entries);
    }
}

fn persist_repo_skill_cache(cache: &RepoSkillEntries) {
    if let Ok(bytes) = serde_json::to_vec(cache) {
        let path = codex_plus_core::paths::default_app_state_dir().join("skill-catalog.json");
        let _ = codex_plus_core::settings::atomic_write(&path, &bytes);
    }
}

#[tauri::command]
pub async fn open_local_project_thread(project: String) -> CommandResult<Value> {
    match tauri::async_runtime::spawn_blocking(move || {
        let path = std::path::Path::new(&project);
        anyhow::ensure!(path.is_absolute() && path.is_dir(), "请选择存在的本地项目目录。");
        let mut link = tauri::Url::parse("codex://threads/new?mode=codex")?;
        link.query_pairs_mut().append_pair("path", &project);
        open_url(link.as_str())
    })
    .await
    {
        Ok(Ok(())) => ok("", json!({})),
        Ok(Err(error)) => failed(&error.to_string(), json!({})),
        Err(error) => failed(&error.to_string(), json!({})),
    }
}

#[tauri::command]
pub fn open_external_url(url: String) -> CommandResult<Value> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return failed("只允许打开 http 或 https 链接。", json!({}));
    }
    match open_url(trimmed) {
        Ok(()) => ok("已在系统浏览器打开链接。", json!({ "url": trimmed })),
        Err(error) => failed(&format!("打开链接失败：{error}"), json!({ "url": trimmed })),
    }
}

#[tauri::command]
pub async fn repair_shortcuts() -> InstallActionResult {
    tauri::async_runtime::spawn_blocking(install::repair_shortcuts)
        .await
        .unwrap_or_else(|error| install_background_failure("修复快捷方式", error))
}

#[tauri::command]
pub fn load_watcher_state() -> CommandResult<WatcherPayload> {
    ok("开机启动状态已加载。", watcher_payload())
}

/// 界面上的「开机打开 Codex++」开关：开启 = 注册并启用，关闭 = 注销并禁用。
#[tauri::command]
pub fn set_watcher_enabled(
    window: tauri::WebviewWindow,
    enabled: bool,
) -> CommandResult<WatcherPayload> {
    if window.label() != crate::MAIN_WINDOW_LABEL {
        return failed("请从管理器主窗口操作。", watcher_payload());
    }
    let launcher_path =
        codex_plus_core::install::companion_binary_path(codex_plus_core::install::SILENT_BINARY);
    match codex_plus_core::watcher::set_watcher_enabled(
        enabled,
        &launcher_path,
        default_debug_port(),
    ) {
        Ok(()) if enabled => ok("开机启动已开启。", watcher_payload()),
        Ok(()) => ok("开机启动已关闭。", watcher_payload()),
        Err(error) if enabled => failed(&format!("开启开机启动失败：{error}"), watcher_payload()),
        Err(error) => failed(&format!("关闭开机启动失败：{error}"), watcher_payload()),
    }
}

#[tauri::command]
pub fn set_watcher_start_minimized(minimized: bool) -> CommandResult<WatcherPayload> {
    match codex_plus_core::watcher::set_watcher_start_minimized(minimized) {
        Ok(()) if minimized => ok("开机启动时将自动最小化。", watcher_payload()),
        Ok(()) => ok("已取消开机启动自动最小化。", watcher_payload()),
        Err(error) => failed(
            &format!("设置开机启动自动最小化失败：{error}"),
            watcher_payload(),
        ),
    }
}

#[tauri::command]
pub fn set_watcher_start_codex(start_codex: bool) -> CommandResult<WatcherPayload> {
    match codex_plus_core::watcher::set_watcher_start_codex(start_codex) {
        Ok(()) if start_codex => ok("登录时将自动启动 Codex。", watcher_payload()),
        Ok(()) => ok("已取消登录时自动启动 Codex。", watcher_payload()),
        Err(error) => failed(
            &format!("设置登录时自动启动 Codex 失败：{error}"),
            watcher_payload(),
        ),
    }
}

#[tauri::command]
pub fn set_watcher_start_codex_on_open(enabled: bool) -> CommandResult<WatcherPayload> {
    match codex_plus_core::watcher::set_watcher_start_codex_on_open(enabled) {
        Ok(()) if enabled => ok("打开 Codex++ 时将自动启动 Codex。", watcher_payload()),
        Ok(()) => ok("已取消打开 Codex++ 时自动启动 Codex。", watcher_payload()),
        Err(error) => failed(
            &format!("设置打开 Codex++ 时自动启动失败：{error}"),
            watcher_payload(),
        ),
    }
}

#[tauri::command]
pub fn load_relay_proxy(profile_id: String) -> CommandResult<Value> {
    let profile_id = profile_id.trim().to_string();
    let (proxy, configured) = match codex_plus_core::relay_proxy::read_profile_proxy(&profile_id) {
        Ok(value) => value,
        Err(error) => return failed(&format!("供应商代理读取失败：{error}"), json!({ "profileId": profile_id })),
    };
    ok(
        "供应商代理已读取。",
        json!({
            "profileId": profile_id,
            "proxyUrl": proxy.unwrap_or_default(),
            "configured": configured
        }),
    )
}

/// 仅允许管理器主窗口控制 SSH。此命令不注册到注入、脚本或远程控制路由。
#[tauri::command]
pub async fn ssh_provider_session(
    window: tauri::WebviewWindow,
    action: String,
    destination: Option<String>,
    port: Option<u16>,
) -> Result<codex_plus_core::ssh_provider::Status, String> {
    if window.label() != "main" {
        return Err("请从管理器主窗口操作".into());
    }
    codex_plus_core::ssh_provider::control(&action, destination.as_deref().unwrap_or_default(), port)
        .await.map_err(str::to_string)
}

/// 仅供管理器的自管模式使用。与手动切换共用锁，确认时重读设置与文件。
#[tauri::command]
pub async fn release_codex_model_catalog(
    window: tauri::WebviewWindow,
    revision: Option<String>,
) -> CommandResult<Value> {
    if window.label() != "main" {
        return failed("请从管理器主窗口操作", json!({}));
    }
    tauri::async_runtime::spawn_blocking(move || {
        let run = || -> anyhow::Result<_> {
            let _guard = relay_switch_mutex().lock()
                .map_err(|_| anyhow::anyhow!("供应商切换锁已损坏，请重启管理器后再试。"))?;
            let settings = SettingsStore::default().load()
                .map_err(|_| anyhow::anyhow!("无法读取供应商配置。"))?;
            codex_plus_core::relay_config::release_managed_catalog_in_home(
                &codex_plus_core::relay_config::default_codex_home_dir(),
                &settings,
                revision.as_deref(),
            )
        };
        match run() {
            Ok(None) if revision.is_some() => failed("配置或目录已变更，请重新预览。", json!({})),
            Ok(preview) => ok("", json!({ "preview": preview })),
            Err(error) => failed(&error.to_string(), json!({})),
        }
    }).await.unwrap_or_else(|_| failed("无法检查 Codex 配置文件。", json!({})))
}

/// 一次读出多个供应商的独立代理（「Codex 连接 → 高级」里的供应商列表用），不再每个供应商单独请求一次。
#[tauri::command]
pub fn load_relay_proxies(profile_ids: Vec<String>) -> CommandResult<Value> {
    let proxies: serde_json::Map<String, Value> = profile_ids
        .iter()
        .map(|id| id.trim())
        .filter(|id| !id.is_empty())
        .map(|id| {
            (
                id.to_string(),
                json!({
                    "proxyUrl": codex_plus_core::relay_proxy::proxy_for_profile(id).unwrap_or_default(),
                    "configured": codex_plus_core::relay_proxy::configured_proxy_for_profile(id).is_some()
                }),
            )
        })
        .collect();
    ok("供应商代理已读取。", json!({ "proxies": proxies }))
}

// 下面两个读请求日志的命令都被页面定时轮询：放到阻塞线程池里做，读文件、查会话库期间不卡界面线程。
/// 实时请求流：托盘「流量」页签和总览拓扑图的光点动画每秒轮询它。
/// 只读日志末尾和进行中的请求，不补会话标题和费用，保持轻量。
#[tauri::command]
pub async fn load_request_flow(limit: Option<usize>, include_thread_titles: Option<bool>) -> CommandResult<Value> {
    let limit = limit.unwrap_or(30).clamp(1, 200);
    let result = tauri::async_runtime::spawn_blocking(move || {
        let entries = codex_plus_core::request_log::read_recent_request_logs(limit)?;
        let count = entries.len();
        let entries = if include_thread_titles.unwrap_or(false) {
            json!(decorate_request_log_entries(&entries))
        } else {
            json!(entries)
        };
        Ok::<_, std::io::Error>((count, entries))
    })
    .await
    .unwrap_or_else(|error| Err(std::io::Error::other(error.to_string())));
    match result {
        Ok((count, entries)) => ok(
            &format!("已读取 {count} 条请求。"),
            json!({ "entries": entries }),
        ),
        Err(error) => failed(
            &format!("读取请求日志失败：{error}"),
            json!({ "entries": [] }),
        ),
    }
}

/// 读请求日志。带上次返回的 `cursor` 时只读之后新写入的记录（自动刷新用），
/// 返回 `incremental: true`，前端把新记录并进已有列表；游标对不上（清空、裁剪过）时照常整页返回。
#[tauri::command]
pub async fn load_request_logs(
    limit: Option<usize>,
    since_ms: Option<u64>,
    until_ms: Option<u64>,
    agent: Option<String>,
    relay_id: Option<String>,
    relay_unknown: Option<bool>,
    model: Option<String>,
    model_unknown: Option<bool>,
    cursor: Option<codex_plus_core::request_log::RequestLogCursor>,
) -> CommandResult<Value> {
    tauri::async_runtime::spawn_blocking(move || {
        load_request_logs_blocking(
            limit, (since_ms, until_ms), agent, relay_id, relay_unknown, (model, model_unknown), cursor,
        )
    })
    .await
    .unwrap_or_else(|error| {
        failed(
            &format!("读取请求日志失败：{error}"),
            json!({ "entries": [] }),
        )
    })
}

fn load_request_logs_blocking(
    limit: Option<usize>,
    (since_ms, until_ms): (Option<u64>, Option<u64>),
    agent: Option<String>,
    relay_id: Option<String>,
    relay_unknown: Option<bool>,
    (model, model_unknown): (Option<String>, Option<bool>),
    cursor: Option<codex_plus_core::request_log::RequestLogCursor>,
) -> CommandResult<Value> {
    if agent.as_deref().is_some_and(|id| id != "codex" && !id.is_empty()) {
        return failed("仅支持 Codex。", json!({ "entries": [] }));
    }
    let limit = limit.unwrap_or(200).clamp(1, 1000);
    let present = |value: Option<String>| value.filter(|value| !value.trim().is_empty());
    let filter = codex_plus_core::request_log::RequestLogFilter {
        since_ms,
        until_ms,
        agent: Some("codex".into()),
        relay_id: present(relay_id),
        relay_unknown: relay_unknown.unwrap_or(false),
        model: if model_unknown == Some(true) { Some(String::new()) } else { present(model) },
    };
    if let Some(cursor) = cursor {
        match codex_plus_core::request_log::read_request_logs_after(&filter, &cursor) {
            Ok(Some(delta)) => {
                let entries = decorate_request_log_entries(&delta.entries);
                return ok(
                    &format!("已读取 {} 条新请求日志。", entries.len()),
                    json!({ "entries": entries, "incremental": true, "cursor": delta.cursor, "oldestMs": delta.oldest_ms }),
                );
            }
            // 游标失效：落到下面整页重读。
            Ok(None) => {}
            Err(error) => {
                return failed(
                    &format!("读取请求日志失败：{error}"),
                    json!({ "entries": [] }),
                );
            }
        }
    }
    match codex_plus_core::request_log::read_request_log_page(limit, &filter) {
        Ok(page) => {
            let entries = decorate_request_log_entries(&page.entries);
            ok(
                &format!("已读取 {} 条请求日志。", entries.len()),
                json!({ "entries": entries, "more": page.more, "oldestMs": page.oldest_ms, "cursor": page.cursor }),
            )
        }
        Err(error) => failed(
            &format!("读取请求日志失败：{error}"),
            json!({ "entries": [] }),
        ),
    }
}

/// 给请求日志补上展示用的会话标题和估算费用；没有记录时不读网关配置、不开会话库。
fn decorate_request_log_entries(
    entries: &[codex_plus_core::request_log::RequestLogEntry],
) -> Vec<Value> {
    if entries.is_empty() {
        return Vec::new();
    }
    // 费用按供应商里现在填的价格估算，和用量统计一致。
    let gateway = codex_plus_core::gateway::store::GatewayStore::default()
        .load()
        .unwrap_or_default();
    // 会话标题来自 Codex 本地会话库，只用于展示；查不到时前端退回短 id。
    let thread_ids: Vec<String> = entries
        .iter()
        .filter_map(|entry| entry.thread_id.clone())
        .collect();
    let titles = if thread_ids.is_empty() {
        std::collections::HashMap::new()
    } else {
        let home = codex_plus_core::codex_sqlite::default_codex_home_dir();
        let db_paths = codex_plus_core::codex_sqlite::codex_session_db_paths_from_home(&home);
        codex_plus_data::local_session_titles(&db_paths, &thread_ids)
    };
    let captured_ids = codex_plus_core::gateway::capture::captured_ids();
    entries
        .iter()
        .map(|entry| {
            let mut value = serde_json::to_value(entry).unwrap_or_else(|_| json!({}));
            if let Some(title) = entry
                .thread_id
                .as_ref()
                .and_then(|thread_id| titles.get(thread_id))
                && let Some(object) = value.as_object_mut()
            {
                object.insert("threadTitle".to_string(), json!(title));
            }
            if let Some(cost) = codex_plus_core::gateway::usage::entry_cost(entry, &gateway)
                && let Some(object) = value.as_object_mut()
            {
                object.insert("cost".to_string(), json!(cost));
            }
            if captured_ids.contains(&entry.id)
                && let Some(object) = value.as_object_mut()
            {
                object.insert("hasCapture".to_string(), json!(true));
            }
            value
        })
        .collect()
}

#[tauri::command]
pub fn clear_request_logs() -> CommandResult<Value> {
    match codex_plus_core::request_log::clear_request_logs() {
        Ok(()) => ok("请求日志已清空。", json!({})),
        Err(error) => failed(&format!("清空请求日志失败：{error}"), json!({})),
    }
}

/// 在文件管理器里显示日志文件（#3567）：`request` 是请求日志，`diagnostic` 是诊断日志（codex-plus.log）。
/// 报问题时要附日志片段，用户常常不知道文件在哪。
#[tauri::command]
pub fn reveal_log_file(kind: String) -> CommandResult<Value> {
    let path = match kind.as_str() {
        "request" => codex_plus_core::request_log::request_log_path(),
        "diagnostic" => codex_plus_core::diagnostic_log::diagnostic_log_path(),
        _ => return failed("未知的日志类型。", json!({ "kind": kind })),
    };
    let result = (|| -> anyhow::Result<()> {
        // 文件还没写过时打开所在目录。
        let target = if path.exists() {
            path.clone()
        } else {
            path.parent()
                .filter(|dir| dir.exists())
                .map(std::path::Path::to_path_buf)
                .ok_or_else(|| anyhow::anyhow!("{} 还不存在", path.display()))?
        };
        #[cfg(target_os = "macos")]
        {
            let mut command = std::process::Command::new("open");
            if target.is_file() {
                command.arg("-R");
            }
            command.arg(&target).status()?;
        }
        #[cfg(target_os = "windows")]
        {
            let native: std::path::PathBuf = target.components().collect();
            use std::os::windows::process::CommandExt;
            let mut command = std::process::Command::new("explorer");
            command.creation_flags(codex_plus_core::windows_create_no_window());
            if native.is_file() {
                command.arg("/select,");
            }
            command.arg(native).status()?;
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let dir = if target.is_file() { target.parent().unwrap_or(&target) } else { &target };
            std::process::Command::new("xdg-open").arg(dir).status()?;
        }
        Ok(())
    })();
    let payload = json!({ "kind": kind, "path": path.display().to_string() });
    match result {
        Ok(()) => ok("已在文件管理器中显示。", payload),
        Err(error) => failed(&format!("打开日志位置失败：{error}"), payload),
    }
}

#[tauri::command]
pub fn cancel_request_log_live(id: String) -> CommandResult<Value> {
    if codex_plus_core::request_log::cancel_live_request(&id) {
        ok("已发送取消信号，正在中断上游请求。", json!({ "id": id, "cancelled": true }))
    } else {
        failed("该请求已结束或不存在。", json!({ "id": id, "cancelled": false }))
    }
}

#[tauri::command]
pub fn set_relay_proxy(
    profile_id: String,
    proxy_url: String,
    linked_proxy: Option<codex_plus_core::gateway::apply::LinkedProxyChange>,
    expected_proxy: Option<String>,
) -> CommandResult<Value> {
    let result = match linked_proxy {
        Some(change) => codex_plus_core::gateway::apply::set_linked_provider_proxies(
            &codex_plus_core::gateway::store::GatewayStore::default(),
            &profile_id,
            &proxy_url,
            &change,
        ),
        None => codex_plus_core::relay_proxy::set_proxy_if_current(
            &profile_id, &proxy_url, expected_proxy.as_deref(),
        ),
    };
    match result {
        Ok(()) => ok(
            if proxy_url.trim().is_empty() {
                "供应商独立代理已清除。请保存并重新应用该供应商，然后重启 Codex 使会话请求生效。"
            } else {
                "供应商独立代理已保存。请保存并重新应用该供应商，然后重启 Codex 使会话请求生效。"
            },
            json!({
                "profileId": profile_id.trim(),
                "proxyUrl": proxy_url.trim(),
                "configured": codex_plus_core::relay_proxy::configured_proxy_for_profile(&profile_id).is_some()
            }),
        ),
        Err(error) => failed(&format!("保存供应商代理失败：{error}"), json!({})),
    }
}

#[tauri::command]
pub fn load_relay_feature(profile_id: String) -> CommandResult<Value> {
    let profile_id = profile_id.trim().to_string();
    let enabled = match codex_plus_core::relay_features::read_stabilize_prompt_prefix(&profile_id) {
        Ok(value) => value,
        Err(error) => return failed(&format!("供应商功能开关读取失败：{error}"), json!({ "profileId": profile_id })),
    };
    ok(
        "供应商功能开关已读取。",
        json!({
            "profileId": profile_id,
            "stabilizePromptPrefix": enabled
        }),
    )
}

#[tauri::command]
pub fn set_relay_feature(
    profile_id: String,
    stabilize_prompt_prefix: bool,
) -> CommandResult<Value> {
    match codex_plus_core::relay_features::set_stabilize_prompt_prefix(
        &profile_id,
        stabilize_prompt_prefix,
    ) {
        Ok(()) => ok(
            if stabilize_prompt_prefix {
                "供应商前缀稳定层已开启。"
            } else {
                "供应商前缀稳定层已关闭。"
            },
            json!({
                "profileId": profile_id.trim(),
                "stabilizePromptPrefix": stabilize_prompt_prefix
            }),
        ),
        Err(error) => failed(&format!("保存供应商功能开关失败：{error}"), json!({})),
    }
}

// 同步 tauri 命令跑在主线程上，Windows 下主线程就是 WebView2 的界面线程：读日志、
// 生成诊断报告（要枚举进程、探 helper 和调试端口，各带 1 秒超时）期间整个窗口都不响应，
// 进「日志与诊断」时就会卡一下（#2922）。这几个命令都放到阻塞线程池里做。
#[tauri::command]
pub async fn read_latest_logs(request: LogRequest) -> CommandResult<LogsPayload> {
    let path = codex_plus_core::paths::default_diagnostic_log_path();
    let lines = request.lines;
    let task_path = path.clone();
    match tauri::async_runtime::spawn_blocking(move || read_latest_logs_at(&task_path, request))
        .await
    {
        Ok(result) => result,
        Err(error) => failed(
            &format!("读取日志失败：{error}"),
            LogsPayload {
                path: path.to_string_lossy().to_string(),
                text: String::new(),
                lines,
                truncated: false,
                file_size: 0,
            },
        ),
    }
}

fn read_latest_logs_at(path: &Path, request: LogRequest) -> CommandResult<LogsPayload> {
    match read_tail(path, request.lines) {
        Ok(tail) => ok(
            "日志已读取。",
            LogsPayload {
                path: path.to_string_lossy().to_string(),
                text: tail.text,
                lines: request.lines,
                truncated: tail.truncated,
                file_size: tail.file_size,
            },
        ),
        Err(error) => failed(
            &format!("读取日志失败：{error}"),
            LogsPayload {
                path: path.to_string_lossy().to_string(),
                text: String::new(),
                lines: request.lines,
                truncated: false,
                file_size: 0,
            },
        ),
    }
}

#[tauri::command]
pub async fn clear_logs() -> CommandResult<LogsPayload> {
    let path = codex_plus_core::paths::default_diagnostic_log_path();
    // 清理要拿日志全局锁，别在界面线程上等。
    let cleared =
        tauri::async_runtime::spawn_blocking(codex_plus_core::diagnostic_log::clear_diagnostic_log)
            .await
            .unwrap_or_else(|error| Err(std::io::Error::other(error.to_string())));
    match cleared {
        Ok(()) => ok(
            "日志已清理。",
            LogsPayload {
                path: path.to_string_lossy().to_string(),
                text: String::new(),
                lines: 0,
                truncated: false,
                file_size: 0,
            },
        ),
        Err(error) => failed(
            &format!("清理日志失败：{error}"),
            LogsPayload {
                path: path.to_string_lossy().to_string(),
                text: String::new(),
                lines: 0,
                truncated: false,
                file_size: 0,
            },
        ),
    }
}

#[tauri::command]
pub async fn copy_diagnostics(
    include_windows_crashes: Option<bool>,
    include_layout: Option<bool>,
) -> CommandResult<DiagnosticsPayload> {
    let layout = if include_layout == Some(true) {
        Some(crate::layout_snapshot::collect().await)
    } else {
        None
    };
    #[cfg(windows)]
    let crashes = if include_windows_crashes == Some(true) {
        Some(crate::windows_crash_summary::collect().await)
    } else {
        None
    };
    #[cfg(not(windows))]
    let crashes = {
        let _ = include_windows_crashes;
        None
    };
    match tauri::async_runtime::spawn_blocking(move || diagnostics_report(crashes, layout)).await {
        Ok(report) => ok("诊断报告已生成。", DiagnosticsPayload { report }),
        Err(error) => failed(
            &format!("生成诊断报告失败：{error}"),
            DiagnosticsPayload {
                report: String::new(),
            },
        ),
    }
}

#[tauri::command]
pub fn export_settings(
    window: tauri::WebviewWindow,
    path: String,
    settings: BackendSettings,
) -> CommandResult<Value> {
    if window.label() != crate::MAIN_WINDOW_LABEL {
        return failed("请从管理器主窗口操作。", json!({}));
    }
    let path = PathBuf::from(path.trim());
    if path.as_os_str().is_empty() {
        return failed("导出路径为空。", json!({}));
    }
    let contents = match encode_settings_backup(settings) {
        Ok(contents) => contents,
        Err(error) => return failed(&format!("序列化配置失败：{error}"), json!({})),
    };
    match SettingsStore::default().export_backup(&path, &contents) {
        Ok(()) => ok(
            "配置已导出。导出文件包含供应商密钥等敏感信息，请妥善保管。",
            json!({ "path": path.to_string_lossy() }),
        ),
        Err(error) => failed(&format!("写入配置导出文件失败：{error}"), json!({})),
    }
}

fn encode_settings_backup(mut settings: BackendSettings) -> anyhow::Result<Vec<u8>> {
    settings.settings_revision.clear();
    settings.sync_tool_shards();
    settings.validate_backup_size()?;
    let bytes = serde_json::to_vec_pretty(&SettingsExportDocument {
        schema: SETTINGS_BACKUP_SCHEMA,
        exported_at_ms: current_timestamp_ms(),
        settings,
    })?;
    anyhow::ensure!(bytes.len() <= MAX_SETTINGS_BACKUP_BYTES, "配置备份超过大小上限。");
    Ok(bytes)
}

fn read_settings_backup(path: &Path) -> anyhow::Result<(BackendSettings, bool)> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX_SETTINGS_BACKUP_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    anyhow::ensure!(bytes.len() <= MAX_SETTINGS_BACKUP_BYTES, "配置备份超过大小上限。");
    let mut document: Value = serde_json::from_slice(&bytes)?;
    if let Some(version) = document.get("schema") {
        anyhow::ensure!(
            version.as_u64() == Some(SETTINGS_BACKUP_SCHEMA.into()) && document.get("settings").is_some(),
            "不支持此配置备份版本。"
        );
    }
    // 旧版既有裸 settings.json，也有无 schema 的包装。必须先辨认字段组合，
    // 否则 serde(default) 会把任意 JSON 对象（例如 MCP 清单）解成整套默认设置。
    let value = match document.get_mut("settings") {
        Some(inner) => inner.take(),
        None => document,
    };
    let recognizable = value.get("relayProfiles").and_then(Value::as_array).is_some_and(|profiles| {
        !profiles.is_empty() && profiles.iter().all(|profile| {
            profile.get("id").and_then(Value::as_str).is_some_and(|id| !id.trim().is_empty())
                && ["name", "baseUrl", "configContents", "authContents", "relayMode"]
                    .iter().any(|key| profile.get(key).is_some_and(Value::is_string))
        })
    })
        || (value.get("relayBaseUrl").is_some_and(Value::is_string)
            && value.get("relayApiKey").is_some_and(Value::is_string))
        || (value.get("enhancementsEnabled").is_some_and(Value::is_boolean)
            && value.get("codexAppAutoTakeover").is_some_and(Value::is_boolean));
    anyhow::ensure!(recognizable, "请选择 Codex++ 导出的配置备份或旧版 settings.json。");
    let has_rules = value.get("sessionSourceRules").is_some();
    let settings = serde_json::from_value(value)
        .map_err(|_| anyhow::anyhow!("配置备份中的设置格式无效。"))?;
    Ok((settings, has_rules))
}

#[tauri::command]
pub fn preview_import_settings(
    window: tauri::WebviewWindow,
    path: String,
) -> CommandResult<SettingsPayload> {
    if window.label() != crate::MAIN_WINDOW_LABEL {
        return failed("请从管理器主窗口操作。", fallback_settings_payload());
    }
    preview_import_settings_inner(path)
}

fn preview_import_settings_inner(path: String) -> CommandResult<SettingsPayload> {
    let (mut settings, has_rules) = match read_settings_backup(Path::new(path.trim())) {
        Ok(backup) => backup,
        Err(error) => {
            return failed(
                &format!("读取配置导入文件失败：{error}"),
                fallback_settings_payload(),
            );
        }
    };
    let current = match SettingsStore::default().load() {
        Ok(current) => current,
        Err(error) => {
            return failed(
                &format!("读取当前设置失败：{error}"),
                fallback_settings_payload(),
            );
        }
    };
    // 清理授权仅在本机有效，导入其他配置时保留本机策略，规则变化由保存流程撤销授权。
    settings.session_retention_policies = current.session_retention_policies;
    if !has_rules {
        settings.session_source_rules = current.session_source_rules;
    }
    settings.settings_revision = current.settings_revision;
    settings.sync_tool_shards();
    if let Err(error) = SettingsStore::default().validate_save(&settings) {
        return failed(&format!("配置备份无法写入：{error}"), fallback_settings_payload());
    }
    ok(
        "配置预览已就绪，自动清理策略保留本机设置。",
        SettingsPayload {
            revision: settings.settings_revision.clone(),
            settings,
            settings_path: codex_plus_core::paths::default_settings_path()
                .to_string_lossy()
                .to_string(),
            user_scripts: user_script_inventory(),
        },
    )
}

#[tauri::command]
pub fn set_settings_path(
    window: tauri::WebviewWindow,
    path: String,
) -> CommandResult<SettingsPayload> {
    if window.label() != crate::MAIN_WINDOW_LABEL {
        return failed("请从管理器主窗口操作。", fallback_settings_payload());
    }
    let target = PathBuf::from(path.trim());
    if let Err(error) = SettingsStore::default().relocate(Some(&target)) {
        return failed(&format!("更改配置路径失败：{error:#}"), fallback_settings_payload());
    }
    codex_plus_launcher::sync_usage_history_capture();
    let message = if codex_plus_core::agent_cache::in_managed_cache(&target) {
        "配置已移至缓存或临时目录。其他清理工具可能删除此文件，建议改用长期保存的目录。重新打开管理器后所有组件都会使用新路径。"
    } else {
        "配置文件路径已更新；重新打开管理器后所有组件都会使用新路径。"
    };
    settings_payload(message, "路径更新后重新读取失败")
}

#[tauri::command]
pub fn reset_settings_path() -> CommandResult<SettingsPayload> {
    if let Err(error) = SettingsStore::default().relocate(None) {
        return failed(&format!("恢复默认配置路径失败：{error:#}"), fallback_settings_payload());
    }
    codex_plus_launcher::sync_usage_history_capture();
    settings_payload("已恢复默认配置文件路径。", "恢复默认路径后重新读取失败")
}

#[tauri::command]
pub fn reset_settings() -> CommandResult<SettingsPayload> {
    let store = SettingsStore::default();
    let mut settings = BackendSettings::default();
    let reset = store.load().and_then(|current| {
        settings.settings_revision = current.settings_revision;
        store.save(&settings)
    });
    match reset {
        Ok(()) => {
            codex_plus_launcher::sync_usage_history_capture();
            settings_payload("设置已重置为默认值。", "设置重置后重新读取失败")
        }
        Err(error) => failed(
            &format!("重置设置失败：{error}"),
            SettingsPayload {
                revision: settings.settings_revision.clone(),
                settings,
                settings_path: codex_plus_core::paths::default_settings_path()
                    .to_string_lossy()
                    .to_string(),
                user_scripts: user_script_inventory(),
            },
        ),
    }
}

#[tauri::command]
pub fn relay_status() -> CommandResult<RelayPayload> {
    let status = codex_plus_core::relay_config::default_relay_status();
    let message = if status.authenticated {
        "已检测到 ChatGPT 登录状态。"
    } else {
        "未检测到 ChatGPT 登录状态，请先在 Codex/ChatGPT 中正常登录。"
    };
    ok(message, relay_payload(status, None))
}

#[tauri::command]
pub fn read_relay_files(window: tauri::WebviewWindow) -> CommandResult<RelayFilesPayload> {
    if window.label() != crate::MAIN_WINDOW_LABEL {
        return failed(
            "请从管理器主窗口操作。",
            RelayFilesPayload {
                config_path: String::new(),
                auth_path: String::new(),
                config_contents: String::new(),
                auth_contents: String::new(),
            },
        );
    }
    let home = codex_plus_core::relay_config::default_codex_home_dir();
    match relay_files_payload_from_home(&home) {
        Ok(payload) => ok("配置文件内容已读取。", payload),
        Err(error) => failed(
            &format!("读取配置文件失败：{error}"),
            RelayFilesPayload {
                config_path: home.join("config.toml").to_string_lossy().to_string(),
                auth_path: home.join("auth.json").to_string_lossy().to_string(),
                config_contents: String::new(),
                auth_contents: String::new(),
            },
        ),
    }
}

#[tauri::command]
pub fn check_env_conflicts() -> CommandResult<EnvConflictsPayload> {
    let codex_home = codex_plus_core::relay_config::default_codex_home_dir();
    let conflicts = codex_plus_core::env_conflicts::detect_env_conflicts_for_home(&codex_home);
    // Codex++ 不往 SSH 远端写配置；远端 Codex 若沿用本机 127.0.0.1 中转地址会连到服务器自己，
    // 这里只读检测并把 ssh -R 转发做法交给供应商页提示。
    let ssh_remote_loopback =
        codex_plus_core::ssh_remote_loopback::inspect_ssh_remote_loopback_for_home(&codex_home);
    let message = if conflicts.is_empty() {
        "未检测到会覆盖 Codex 供应商配置的 OPENAI 环境变量。"
    } else {
        "检测到可能覆盖 Codex 供应商配置的 OPENAI 环境变量。"
    };
    ok(
        message,
        EnvConflictsPayload {
            conflicts,
            ssh_remote_loopback,
        },
    )
}

#[tauri::command]
pub fn check_relay_environment() -> CommandResult<RelayEnvironmentReport> {
    let report = codex_plus_core::relay_environment::inspect_relay_environment();
    let message = if report.all_passed() {
        "中转站环境配置检测全部通过。"
    } else {
        "检测到可能影响中转站配置的环境问题。"
    };
    ok(message, report)
}

#[tauri::command]
pub fn remove_env_conflicts(
    request: RemoveEnvConflictsRequest,
) -> CommandResult<RemoveEnvConflictsPayload> {
    let backup_dir = codex_plus_core::paths::default_app_state_dir().join("backups");
    match codex_plus_core::env_conflicts::remove_env_conflicts(&request.names, backup_dir) {
        Ok(result) => {
            let remaining = codex_plus_core::env_conflicts::detect_env_conflicts_for_home(
                &codex_plus_core::relay_config::default_codex_home_dir(),
            );
            ok(
                "环境变量已按确认项删除；重新启动 Codex 后生效。",
                RemoveEnvConflictsPayload {
                    removed: result.removed,
                    backup_path: result.backup_path,
                    remaining,
                },
            )
        }
        Err(error) => failed(
            &format!("删除环境变量失败：{error}"),
            RemoveEnvConflictsPayload {
                removed: Vec::new(),
                backup_path: None,
                remaining: codex_plus_core::env_conflicts::detect_env_conflicts_for_home(
                    &codex_plus_core::relay_config::default_codex_home_dir(),
                ),
            },
        ),
    }
}

#[tauri::command]
pub fn save_relay_file(
    window: tauri::WebviewWindow,
    request: SaveRelayFileRequest,
) -> CommandResult<RelayFilesPayload> {
    if window.label() != crate::MAIN_WINDOW_LABEL {
        return failed(
            "请从管理器主窗口操作。",
            RelayFilesPayload {
                config_path: String::new(),
                auth_path: String::new(),
                config_contents: String::new(),
                auth_contents: String::new(),
            },
        );
    }
    let home = codex_plus_core::relay_config::default_codex_home_dir();
    let Ok(_guard) = relay_switch_mutex().lock() else {
        return failed(
            "供应商切换锁已损坏，请重启管理器后再试。",
            relay_files_payload_from_home(&home).unwrap_or_else(|_| RelayFilesPayload {
                config_path: home.join("config.toml").to_string_lossy().to_string(),
                auth_path: home.join("auth.json").to_string_lossy().to_string(),
                config_contents: String::new(),
                auth_contents: String::new(),
            }),
        );
    };
    let active_profile = SettingsStore::default()
        .load()
        .unwrap_or_default()
        .active_relay_profile();
    let contents =
        match prepare_relay_file_contents(&request.kind, &request.contents, &active_profile) {
            Ok(contents) => contents,
            Err(error) => {
                return failed(
                    &format!("保存配置文件失败：{error}"),
                    relay_files_payload_from_home(&home).unwrap_or_else(|_| RelayFilesPayload {
                        config_path: home.join("config.toml").to_string_lossy().to_string(),
                        auth_path: home.join("auth.json").to_string_lossy().to_string(),
                        config_contents: String::new(),
                        auth_contents: String::new(),
                    }),
                );
            }
        };
    match save_relay_file_in_home(&home, &request.kind, &contents)
        .and_then(|_| relay_files_payload_from_home(&home))
    {
        Ok(payload) => ok("配置文件已保存。", payload),
        Err(error) => failed(
            &format!("保存配置文件失败：{error}"),
            relay_files_payload_from_home(&home).unwrap_or_else(|_| RelayFilesPayload {
                config_path: home.join("config.toml").to_string_lossy().to_string(),
                auth_path: home.join("auth.json").to_string_lossy().to_string(),
                config_contents: String::new(),
                auth_contents: String::new(),
            }),
        ),
    }
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayProfileSwitchRequest {
    pub settings: BackendSettings,
    #[serde(default)]
    pub previous_active_relay_id: String,
    /// 用户在冲突弹窗里的选择；不传等于照旧停下。
    #[serde(default)]
    pub live_conflict_resolution: codex_plus_core::relay_switch::LiveConflictResolution,
}

#[tauri::command]
pub fn switch_relay_profile(
    request: RelayProfileSwitchRequest,
) -> CommandResult<RelaySwitchPayload> {
    let Ok(_guard) = relay_switch_mutex().lock() else {
        let status = codex_plus_core::relay_config::default_relay_status();
        return failed(
            "供应商切换锁已损坏，请重启管理器后再试。",
            relay_switch_payload(
                SettingsStore::default().load().unwrap_or_default(),
                status,
                None,
            ),
        );
    };
    let home = codex_plus_core::relay_config::default_codex_home_dir();
    let store = SettingsStore::default();
    let previous_active_relay_id = request.previous_active_relay_id;
    let settings = normalize_settings_before_save(request.settings);
    let resolution = request.live_conflict_resolution;
    // Codex 被网关接管时不能在这里直接切走：先断开并还原，网关才能把接入前的配置恢复干净。
    if codex_plus_core::gateway::apply::codex_switch_blocked_by_gateway(
        &store,
        &settings.active_relay_id,
    ) {
        return failed(
            "Codex 正由 Codex++ 本地服务接管：先在「供应商配置」顶部或「Agent 接入」里点「断开并还原」，再切换供应商。",
            relay_switch_payload(
                store.load().unwrap_or_default(),
                codex_plus_core::relay_config::relay_status_from_home(&home),
                None,
            ),
        );
    }
    log_manager_event(
        "manager.switch_relay_profile.start",
        json!({
            "previousActiveRelayId": previous_active_relay_id,
            "targetRelayId": settings.active_relay_id,
            "liveConflictResolution": format!("{resolution:?}")
        }),
    );
    match codex_plus_core::relay_switch::switch_relay_profile_in_home_resolving_conflict(
        &store,
        &home,
        settings,
        &previous_active_relay_id,
        resolution,
    ) {
        Ok((result, outcome)) => {
            let status = codex_plus_core::relay_config::relay_status_from_home(&home);
            log_manager_event(
                "manager.switch_relay_profile.ok",
                json!({
                    "targetRelayId": result.settings.active_relay_id,
                    "configured": status.configured,
                    "backupPath": result.backup_path.as_ref(),
                    "importedProfileId": outcome.imported_profile_id.as_ref(),
                    "liveBackupPath": outcome.live_backup_path.as_ref()
                }),
            );
            // 在 Codex 供应商页切到别的供应商等于断开网关，切回「Codex++ 本地服务」等于重新接入。
            let binding_update = codex_plus_core::gateway::apply::note_codex_switched(
                &codex_plus_core::gateway::store::GatewayStore::default(),
                &result.settings.active_relay_id,
                &previous_active_relay_id,
            );
            // 新配置已经写进 config.toml：需要本地代理时立即让它常驻，
            // 这样不经过 Codex++ 启动的客户端也能直接用。
            let helper = sync_resident_helper();
            if result.settings.active_relay_id == codex_plus_core::gateway::apply::CODEX_GATEWAY_RELAY_ID {
                if let Err(error) = binding_update {
                    return failed(
                        &format!("供应商已切换，但网关绑定更新失败：{error:#}"),
                        relay_switch_payload(result.settings, status, result.backup_path),
                    );
                }
                if helper.is_none() {
                    return failed(
                        "供应商已切换，但本地网关没能启动，请查看诊断日志",
                        relay_switch_payload(result.settings, status, result.backup_path),
                    );
                }
                if let Err(error) = codex_plus_core::gateway::connection_generation::publish(&home) {
                    return failed(
                        &format!("供应商已切换，但通知网关重新连接失败：{error:#}"),
                        relay_switch_payload(result.settings, status, result.backup_path),
                    );
                }
            }
            let imported_name = outcome.imported_profile_id.as_ref().and_then(|id| {
                result
                    .settings
                    .relay_profiles
                    .iter()
                    .find(|profile| &profile.id == id)
                    .map(|profile| profile.name.clone())
            });
            let message = match (imported_name, outcome.live_backup_path.as_ref()) {
                (Some(name), _) => format!("已把实时配置导入为新供应商「{name}」，并完成切换。"),
                (None, Some(path)) => {
                    format!("供应商已切换。实时配置的改动已放弃，原文件备份在：{path}")
                }
                (None, None) => "供应商已切换。".to_string(),
            };
            // 切到官方登录 / 内置 OpenAI 供应商后本地账号用不了：关掉「解锁更多入口」并说一声。
            let (message, settings) = match codex_plus_core::chatgpt_compat_apply::fall_back_when_blocked(&home, &store) {
                Ok(true) => {
                    crate::gateway_commands::notify_settings_changed();
                    (
                        format!("{message}{}", codex_plus_core::chatgpt_compat_apply::FELL_BACK_NOTICE),
                        store.load().unwrap_or(result.settings),
                    )
                }
                _ => (message, result.settings),
            };
            ok(
                &message,
                relay_switch_payload(settings, status, result.backup_path),
            )
        }
        Err(error) => {
            let status = codex_plus_core::relay_config::relay_status_from_home(&home);
            let settings = store.load().unwrap_or_default();
            let live_conflict = error
                .downcast_ref::<codex_plus_core::relay_switch::LiveEndpointConflict>()
                .map(|conflict| LiveConflictPayload {
                    profile_name: settings
                        .relay_profiles
                        .iter()
                        .find(|profile| profile.id == conflict.profile_id)
                        .map(|profile| profile.name.clone())
                        .unwrap_or_else(|| conflict.profile_id.clone()),
                    profile_id: conflict.profile_id.clone(),
                });
            log_manager_event(
                "manager.switch_relay_profile.failed",
                json!({
                    "previousActiveRelayId": previous_active_relay_id,
                    "activeRelayId": settings.active_relay_id,
                    // `{:#}` 带上完整错误链：只取最外层会只剩「保存供应商设置失败」，
                    // 看不到真正原因（#2651）。
                    "error": format!("{error:#}"),
                    "liveConflict": live_conflict.is_some()
                }),
            );
            let mut payload = relay_switch_payload(settings, status, None);
            payload.live_conflict = live_conflict;
            failed(&format!("供应商切换失败：{error:#}"), payload)
        }
    }
}

/// Codex 页面里「供应商」页的宿主实现（见 core `provider_page`）：直接复用管理器自己的
/// 保存与切换命令，页面和管理器走同一条路径（归一化、切换锁、live 文件、网关绑定、常驻 helper）。
pub fn provider_page_host() -> codex_plus_core::provider_page::ProviderPageHost {
    use codex_plus_core::provider_page::{ProviderLiveConflict, ProviderPageHost, ProviderSwitchResult};
    ProviderPageHost {
        save: std::sync::Arc::new(|settings, revision| {
            let result = save_settings_impl(settings, revision, None);
            if result.status == "failed" { Err(result.message) } else { Ok(result.message) }
        }),
        switch: std::sync::Arc::new(|settings, previous_active_relay_id, live_conflict_resolution| {
            let result = switch_relay_profile(RelayProfileSwitchRequest {
                settings,
                previous_active_relay_id,
                live_conflict_resolution,
            });
            ProviderSwitchResult {
                ok: result.status != "failed",
                message: result.message,
                live_conflict: result.payload.live_conflict.map(|conflict| ProviderLiveConflict {
                    profile_id: conflict.profile_id,
                    profile_name: conflict.profile_name,
                }),
            }
        }),
        gateway: std::sync::Arc::new(crate::gateway_commands::provider_page_gateway_call),
    }
}

const MAX_DIAGNOSTIC_DETAIL_BYTES: usize = 32 * 1024;

#[tauri::command]
pub fn write_diagnostic_event(event: String, detail: Value) -> CommandResult<Value> {
    let event = sanitize_manager_event(&event);
    let detail = match serde_json::to_string(&detail) {
        Ok(serialized) if serialized.len() > MAX_DIAGNOSTIC_DETAIL_BYTES => {
            let mut preview_limit = 1024.min(serialized.len());
            while preview_limit > 0 && !serialized.is_char_boundary(preview_limit) {
                preview_limit -= 1;
            }
            json!({
                "truncated": true,
                "originalBytes": serialized.len(),
                "maxBytes": MAX_DIAGNOSTIC_DETAIL_BYTES,
                "preview": &serialized[..preview_limit],
            })
        }
        _ => detail,
    };
    match codex_plus_core::diagnostic_log::append_diagnostic_log(&event, detail) {
        Ok(()) => ok("诊断日志已写入。", json!({})),
        Err(error) => failed(&format!("写入诊断日志失败：{error}"), json!({})),
    }
}

/// 预检 live config.toml 能否被回填流程解析（issue #618）。
///
/// core 侧的 `backfill_relay_profile_from_home_with_common` 会先做重复表头/重复
/// 根键的语义归一化（`normalize_duplicate_toml_text`，公开入口是
/// `normalize_config_text`），再对归一化结果做整份 TOML 解析。所以这里必须走同一
/// 条归一化路径，否则会对「只是有重复表头」的文件误报语法错误。
///
/// 返回 `Some(错误描述)` 表示回填注定失败：要么读文件失败，要么归一化后仍不是合法
/// TOML。返回 `None` 表示可以继续回填。文件不存在等同于空文件，属可回填。
fn live_config_backfill_blocking_error(home: &Path) -> Option<String> {
    let config_path = home.join("config.toml");
    let contents = match fs::read_to_string(&config_path) {
        Ok(contents) => contents,
        // 不存在按空文件处理，与 core 的 read_optional_text 一致。
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(error) => return Some(format!("读取 {} 失败：{error}", config_path.display())),
    };
    // 与 core 的 parse_toml_document 一样先剥掉 BOM。
    let contents = contents.trim_start_matches('\u{feff}');
    if contents.trim().is_empty() {
        return None;
    }
    let normalized = codex_plus_core::relay_config::normalize_config_text(contents);
    match normalized.parse::<toml_edit::DocumentMut>() {
        Ok(_) => None,
        Err(error) => Some(format!("{error}")),
    }
}

#[tauri::command]
pub fn backfill_relay_profile_from_live(
    request: BackfillRelayProfileRequest,
) -> CommandResult<SettingsBackfillPayload> {
    let home = codex_plus_core::relay_config::default_codex_home_dir();
    let mut settings = request.settings;
    let requested_profile_id = request.profile_id.clone();
    log_manager_event(
        "manager.backfill_relay_profile_from_live.start",
        json!({
            "profileId": requested_profile_id,
            "activeRelayId": settings.active_relay_id
        }),
    );
    let Some(profile_index) = settings
        .relay_profiles
        .iter()
        .position(|profile| profile.id == request.profile_id)
    else {
        log_manager_event(
            "manager.backfill_relay_profile_from_live.missing_profile",
            json!({
                "profileId": requested_profile_id
            }),
        );
        return failed(
            "当前供应商已不在配置列表中，已停止切换以避免覆盖用户改动。",
            SettingsBackfillPayload {
                settings,
                live_conflict: false,
            },
        );
    };

    // live 的 config.toml 只要有一处手写语法错误，core 的整份 TOML 解析就会失败
    // （relay_config.rs 的 parse_toml_document），回填因此无法进行。但「回填」只是
    // 切换前的一次快照采集，不是切换到新供应商的必要条件；让整条切换流程失败会
    // 把用户卡死在中转态（issue #618）。这里比照同文件 2089 / 2350 两处既有写法，
    // 在解析失败时降级：保留原 settings 不动、只提示用户先修 config.toml 语法。
    if let Some(error) = live_config_backfill_blocking_error(&home) {
        log_manager_event(
            "manager.backfill_relay_profile_from_live.degraded",
            json!({
                "profileId": requested_profile_id,
                "error": error
            }),
        );
        return degraded(
            &format!("config.toml 有语法错误，已跳过回填并保留原有配置（切换照常进行）：{error}"),
            SettingsBackfillPayload {
                settings,
                live_conflict: false,
            },
        );
    }

    if !request.adopt_provider_identity {
        match codex_plus_core::relay_config::live_config_matches_other_profile_in_home(
            &home,
            &settings,
            &request.profile_id,
        ) {
            Ok(true) => {
                return ok(
                    "实时配置属于其它已保存供应商，已保留原快照。",
                    SettingsBackfillPayload {
                        settings,
                        live_conflict: false,
                    },
                );
            }
            Ok(false) => {}
            Err(error) => {
                return failed(
                    &format!("读取实时配置归属失败，已保留原配置：{error}"),
                    SettingsBackfillPayload {
                        settings,
                        live_conflict: false,
                    },
                );
            }
        }
    }

    // 回填会就地改写 profile 与公共配置。先在副本上跑，成功才提交，避免中途
    // 失败时留下「改了一半」的 profile 被后续切换流程用上。
    let mut next_profile = settings.relay_profiles[profile_index].clone();
    let mut next_context = settings.relay_context_config_contents.clone();
    match codex_plus_core::relay_config::backfill_relay_profile_from_home_with_common_and_policy(
        &home,
        &mut next_profile,
        &mut next_context,
        if request.adopt_provider_identity {
            codex_plus_core::relay_config::RelayBackfillPolicy::AdoptLiveIdentity
        } else {
            codex_plus_core::relay_config::RelayBackfillPolicy::PreserveIdentity
        },
    ) {
        Ok(()) => {
            let changed = next_profile != settings.relay_profiles[profile_index]
                || next_context != settings.relay_context_config_contents;
            settings.relay_profiles[profile_index] = next_profile;
            settings.relay_context_config_contents = next_context;
            log_manager_event(
                "manager.backfill_relay_profile_from_live.ok",
                json!({
                    "profileId": requested_profile_id
                }),
            );
            ok(
                if !changed {
                    "实时配置没有需要回填的内容，已保留当前供应商快照。"
                } else if request.adopt_provider_identity {
                    "已采纳当前 URL 与认证，并重置旧自定义请求头。"
                } else {
                    "当前供应商配置已从 live 文件回填。"
                },
                SettingsBackfillPayload {
                    settings,
                    live_conflict: false,
                },
            )
        }
        Err(error) => {
            let live_conflict = codex_plus_core::relay_config::is_live_endpoint_conflict(&error);
            log_manager_event(
                "manager.backfill_relay_profile_from_live.failed",
                json!({
                    "profileId": requested_profile_id,
                    "error": error.to_string(),
                    "liveConflict": live_conflict
                }),
            );
            failed(
                &format!("回填当前供应商配置失败：{error}"),
                SettingsBackfillPayload {
                    settings,
                    live_conflict,
                },
            )
        }
    }
}

#[tauri::command]
pub fn list_context_entries(
    request: ContextSettingsRequest,
) -> CommandResult<ContextEntriesPayload> {
    match codex_plus_core::relay_config::list_context_entries_from_common_config(
        &request.settings.relay_context_config_contents,
    ) {
        Ok(entries) => ok(
            "MCP&插件列表已读取。",
            ContextEntriesPayload {
                settings: request.settings,
                entries,
            },
        ),
        Err(error) => failed(
            &format!("读取MCP&插件列表失败：{error}"),
            ContextEntriesPayload {
                settings: request.settings,
                entries: empty_context_entries(),
            },
        ),
    }
}

#[tauri::command]
pub fn read_live_context_entries() -> CommandResult<LiveContextEntriesPayload> {
    let home = codex_plus_core::relay_config::default_codex_home_dir();
    let config_path = home.join("config.toml");
    match read_optional_text_file(&config_path).and_then(|config| {
        codex_plus_core::relay_config::list_context_entries_from_common_config(&config)
    }) {
        Ok(entries) => ok(
            "live MCP&插件已读取。",
            LiveContextEntriesPayload { entries },
        ),
        Err(error) => failed(
            &format!("读取 live MCP&插件失败（{}）：{error}", config_path.display()),
            LiveContextEntriesPayload {
                entries: empty_context_entries(),
            },
        ),
    }
}

/// 纯文本换算，但设置可能很大，放到后台线程，不占主线程。
#[tauri::command]
pub async fn upsert_context_entry(
    request: ContextEntryRequest,
) -> CommandResult<ContextEntriesPayload> {
    let fallback = request.settings.clone();
    tauri::async_runtime::spawn_blocking(move || upsert_context_entry_blocking(request))
        .await
        .unwrap_or_else(|error| {
            failed(
                &format!("保存MCP&插件后台任务失败：{error}"),
                ContextEntriesPayload {
                    settings: fallback,
                    entries: empty_context_entries(),
                },
            )
        })
}

fn upsert_context_entry_blocking(
    request: ContextEntryRequest,
) -> CommandResult<ContextEntriesPayload> {
    let mut settings = request.settings;
    if request.kind == "mcp" && !matches!(codex_plus_core::resource_import_link::is_sse(&request.toml_body), Ok(false)) {
        return failed("Codex 无法无损写入 SSE 或无法解析的服务，未修改配置。",
            ContextEntriesPayload { settings, entries: empty_context_entries() });
    }
    match codex_plus_core::relay_config::upsert_context_entry_in_common_config(
        &settings.relay_context_config_contents,
        &request.kind,
        &request.id,
        &request.toml_body,
    ) {
        Ok(common) => {
            settings.relay_context_config_contents = common;
            list_context_entries(ContextSettingsRequest { settings })
        }
        Err(error) => failed(
            &format!("保存MCP&插件失败：{error}"),
            ContextEntriesPayload {
                settings,
                entries: empty_context_entries(),
            },
        ),
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpFormPayload {
    pub form: codex_plus_core::mcp_config::McpServerForm,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpTomlPayload {
    pub toml_body: String,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpImportRequest {
    pub settings: BackendSettings,
    pub json: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpImportPreviewPayload {
    pub entries: Vec<codex_plus_core::mcp_config::McpJsonEntry>,
    pub warnings: Vec<String>,
}

/// 把 TOML 表体拆成表单字段。纯转换，不碰 settings——
/// 打开编辑器时解析一次即可，不必每次按键都往返后端。
#[tauri::command]
pub fn parse_mcp_entry(toml_body: String) -> CommandResult<McpFormPayload> {
    match codex_plus_core::mcp_config::parse_mcp_toml_body(&toml_body) {
        Ok(form) => ok("已解析 MCP 配置。", McpFormPayload { form }),
        Err(error) => failed(
            &format!("解析 MCP 配置失败：{error}"),
            McpFormPayload {
                form: Default::default(),
            },
        ),
    }
}

/// 按需检查已知入口，后台执行且有时限；不启动 MCP、不写配置。
#[tauri::command]
pub async fn inspect_mcp_startup(
    form: codex_plus_core::mcp_config::McpServerForm,
) -> CommandResult<codex_plus_core::mcp_config::McpCommandInspection> {
    match codex_plus_core::mcp_config::inspect_current_mcp_startup(form).await {
        Ok(result) => {
            let message = result.message.clone();
            ok(&message, result)
        }
        Err(error) => failed(&error.to_string(), Default::default()),
    }
}

/// 表单字段拼回 TOML 表体。同样是纯转换。
#[tauri::command]
pub fn build_mcp_entry(
    form: codex_plus_core::mcp_config::McpServerForm,
) -> CommandResult<McpTomlPayload> {
    match codex_plus_core::mcp_config::build_mcp_toml_body(&form) {
        Ok(toml_body) => ok("已生成 MCP 配置。", McpTomlPayload { toml_body }),
        Err(error) => failed(
            &format!("生成 MCP 配置失败：{error}"),
            McpTomlPayload {
                toml_body: String::new(),
            },
        ),
    }
}

/// 只解析不写入，让用户先看清会导入哪几条、有哪些字段被改写。
#[tauri::command]
pub fn preview_mcp_servers_json(json: String) -> CommandResult<McpImportPreviewPayload> {
    match codex_plus_core::mcp_config::parse_codex_mcp_servers_json(&json) {
        Ok(import) => {
            let message = if import.warnings.is_empty() {
                format!("解析出 {} 个 MCP 服务器。", import.entries.len())
            } else {
                format!(
                    "解析出 {} 个 MCP 服务器，{} 处需要注意。",
                    import.entries.len(),
                    import.warnings.len()
                )
            };
            ok(
                &message,
                McpImportPreviewPayload {
                    entries: import.entries,
                    warnings: import.warnings,
                },
            )
        }
        Err(error) => failed(
            &format!("解析 JSON 失败：{error}"),
            McpImportPreviewPayload {
                entries: Vec::new(),
                warnings: Vec::new(),
            },
        ),
    }
}

/// 批量写入。一次性更新 settings，避免 N 条 MCP 就往返 N 次。
#[tauri::command]
pub fn import_mcp_servers_json(request: McpImportRequest) -> CommandResult<ContextEntriesPayload> {
    let mut settings = request.settings;
    let import = match codex_plus_core::mcp_config::parse_codex_mcp_servers_json(&request.json) {
        Ok(import) => import,
        Err(error) => {
            return failed(
                &format!("解析 JSON 失败：{error}"),
                ContextEntriesPayload {
                    settings,
                    entries: empty_context_entries(),
                },
            );
        }
    };

    let total = import.entries.len();
    let mut common = settings.relay_context_config_contents.clone();
    for entry in &import.entries {
        match codex_plus_core::relay_config::upsert_context_entry_in_common_config(
            &common,
            "mcp",
            &entry.id,
            &entry.toml_body,
        ) {
            Ok(updated) => common = updated,
            Err(error) => {
                return failed(
                    &format!("导入 {} 失败：{error}", entry.id),
                    ContextEntriesPayload {
                        settings,
                        entries: empty_context_entries(),
                    },
                );
            }
        }
    }

    settings.relay_context_config_contents = common;
    let mut result = list_context_entries(ContextSettingsRequest { settings });
    if result.status != "ok" {
        return result;
    }
    result.message = if import.warnings.is_empty() {
        format!("已导入 {total} 个 MCP 服务器。")
    } else {
        format!(
            "已导入 {total} 个 MCP 服务器：{}",
            import.warnings.join("；")
        )
    };
    result
}

/// 读写 live config.toml 并先做备份，放到后台线程执行。
#[tauri::command]
pub async fn sync_live_context_entries(
    request: ContextSettingsRequest,
) -> CommandResult<LiveContextEntriesPayload> {
    tauri::async_runtime::spawn_blocking(move || sync_live_context_entries_blocking(request, None))
        .await
        .unwrap_or_else(|error| {
            failed(
                &format!("同步 live MCP&插件后台任务失败：{error}"),
                LiveContextEntriesPayload {
                    entries: empty_context_entries(),
                },
            )
        })
}

enum ContextSync {
    // 公共配置已无该条目，普通合并会把它当成用户手写的实时条目保留（#3923）。
    Remove { kind: String, id: String },
    TogglePlugin { id: String, enabled: bool },
}

fn sync_live_context_entries_blocking(
    request: ContextSettingsRequest,
    change: Option<ContextSync>,
) -> CommandResult<LiveContextEntriesPayload> {
    use codex_plus_core::relay_config;
    let sync = || -> anyhow::Result<_> {
        let path = relay_config::default_codex_home_dir().join("config.toml");
        let submitted = &request.settings;
        SettingsStore::default().with_revision_lock(|revision, committed| {
            let common = &committed.relay_context_config_contents;
            // 旧调用方可能没有 revision，仍必须和当前已保存的模板一致。
            anyhow::ensure!(
                (submitted.settings_revision.is_empty() || submitted.settings_revision == revision)
                    && submitted.relay_context_config_contents == *common,
                "公共配置已变化，请刷新后重新检查 MCP 和插件配置。"
            );
            relay_config::update_live_context_config(&path, |current| match change {
                Some(ContextSync::TogglePlugin { id, enabled }) => {
                    let entries = relay_config::list_context_entries_from_common_config(common)?;
                    anyhow::ensure!(
                        entries
                            .plugins
                            .iter()
                            .any(|entry| entry.id == id && entry.enabled == enabled),
                        "插件配置已变化，请刷新插件列表重试"
                    );
                    relay_config::set_plugin_enabled_in_common_config(current, &id, common, enabled)
                }
                Some(ContextSync::Remove { kind, id }) => {
                    relay_config::ensure_context_entry_absent(common, &kind, &id)?;
                    let updated = relay_config::sync_live_config_context_entries(current, common)?;
                    relay_config::delete_context_entry_from_common_config(&updated, &kind, &id)
                }
                None => relay_config::sync_live_config_context_entries(current, common),
            })
        })
    };
    match sync() {
        Ok(entries) => ok(
            "live MCP&插件已同步。",
            LiveContextEntriesPayload { entries },
        ),
        Err(error) => failed(
            &format!("同步 live MCP&插件失败：{error:#}"),
            LiveContextEntriesPayload {
                entries: empty_context_entries(),
            },
        ),
    }
}

/// 新建和跨列复制具有“必须不存在”语义。实时文件已有同名项时一并撤销公共配置的新增。
fn create_context_entry(
    submitted: &BackendSettings,
    kind: &str,
    id: &str,
    body: &str,
) -> anyhow::Result<AppliedContextEntryPayload> {
    use codex_plus_core::relay_config;
    let path = relay_config::default_codex_home_dir().join("config.toml");
    let store = SettingsStore::default();
    let mut settings = store.load()?;
    anyhow::ensure!(
        submitted.settings_revision == settings.settings_revision
            || (submitted.settings_revision.is_empty() && settings.settings_revision == "missing"),
        "settings_revision_conflict：公共配置已变化，请刷新后重新检查 MCP 和插件配置。"
    );
    relay_config::ensure_context_entry_absent(&submitted.relay_context_config_contents, kind, id)?;
    relay_config::ensure_context_entry_absent(&settings.relay_context_config_contents, kind, id)?;
    settings.relay_context_config_contents = relay_config::upsert_context_entry_in_common_config(
        &submitted.relay_context_config_contents,
        kind,
        id,
        body,
    )?;
    let added = relay_config::upsert_context_entry_in_common_config("", kind, id, body)?;
    let mut live_entries = None;
    store.save_with_commit(&settings, |_| {
        live_entries = Some(relay_config::update_live_context_config(&path, |live| {
            relay_config::ensure_context_entry_absent(live, kind, id)?;
            relay_config::sync_live_config_context_entries(live, &added)
        })?);
        Ok(())
    })?;
    let saved = settings_payload_value().map_err(|(error, _)| error)?;
    Ok(AppliedContextEntryPayload {
        saved: Some(saved),
        live_entries,
    })
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyContextEntryRequest {
    pub settings: BackendSettings,
    pub kind: String,
    pub id: String,
    /// 新的表体；为 None 表示删除这一条。
    #[serde(default)]
    pub toml_body: Option<String>,
    /// MCP 按 Agent 指定启停，插件只在切换开关时使用该字段。
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub toggle_only: bool,
    #[serde(default)]
    pub create_only: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppliedContextEntryPayload {
    /// 保存后的设置；改动没能写进设置时为 None。
    pub saved: Option<SettingsPayload>,
    /// 同步后 live config.toml 里的条目；没同步成功时为 None。
    pub live_entries: Option<codex_plus_core::relay_config::CodexContextEntries>,
}

/// MCP 页的一次开关 / 编辑 / 删除：改公共配置 → 保存设置 → 同步到 live config.toml，
/// 一次往返在后台线程里做完（原来前端要串行调三个命令）。
#[tauri::command]
pub async fn apply_context_entry(
    request: ApplyContextEntryRequest,
) -> CommandResult<AppliedContextEntryPayload> {
    tauri::async_runtime::spawn_blocking(move || apply_context_entry_blocking(request))
        .await
        .unwrap_or_else(|error| {
            failed(
                &format!("保存MCP&插件后台任务失败：{error}"),
                AppliedContextEntryPayload {
                    saved: None,
                    live_entries: None,
                },
            )
        })
}

fn apply_context_entry_blocking(
    mut request: ApplyContextEntryRequest,
) -> CommandResult<AppliedContextEntryPayload> {
    let unsaved = |message: &str| {
        failed(
            message,
            AppliedContextEntryPayload {
                saved: None,
                live_entries: None,
            },
        )
    };
    if request.create_only && (request.toggle_only || request.toml_body.is_none()) {
        return unsaved("新建条目需要完整配置");
    }
    let sync_change = match (&request.toml_body, request.toggle_only, request.enabled) {
        (None, _, _) => Some(ContextSync::Remove {
            kind: request.kind.clone(),
            id: request.id.clone(),
        }),
        (_, true, Some(enabled)) if request.kind == "plugin" => Some(ContextSync::TogglePlugin {
            id: request.id.clone(),
            enabled,
        }),
        _ => None,
    };
    let changed = match (request.toggle_only, request.toml_body, request.enabled) {
        (true, Some(body), Some(enabled)) if request.kind == "mcp" => {
            match codex_plus_core::relay_config::set_mcp_enabled_in_common_config(
                &request.settings.relay_context_config_contents,
                &request.id,
                &body,
                enabled,
            ) {
                Ok(contents) => request.settings.relay_context_config_contents = contents,
                Err(error) => return unsaved(&error.to_string()),
            }
            list_context_entries(ContextSettingsRequest {
                settings: request.settings,
            })
        }
        (true, Some(_), Some(enabled)) if request.kind == "plugin" => {
            let home = codex_plus_core::relay_config::default_codex_home_dir();
            let live = match read_optional_text_file(&home.join("config.toml")) {
                Ok(contents) => contents,
                Err(error) => return unsaved(&format!("读取 live config.toml 失败：{error}")),
            };
            match codex_plus_core::relay_config::set_plugin_enabled_in_common_config(
                &request.settings.relay_context_config_contents,
                &request.id,
                &live,
                enabled,
            ) {
                Ok(contents) => request.settings.relay_context_config_contents = contents,
                Err(error) => return unsaved(&error.to_string()),
            }
            list_context_entries(ContextSettingsRequest {
                settings: request.settings,
            })
        }
        (true, _, _) => return unsaved("缺少 MCP 或插件配置或启停状态"),
        (false, Some(mut toml_body), enabled) => {
            if request.kind == "mcp"
                && let Some(enabled) = enabled
            {
                match codex_plus_core::mcp_config::set_mcp_body_enabled(&toml_body, enabled) {
                    Ok(contents) => toml_body = contents,
                    Err(error) => return unsaved(&error.to_string()),
                }
            }
            if request.create_only {
                return match create_context_entry(&request.settings, &request.kind, &request.id, &toml_body) {
                    Ok(payload) => ok("MCP&插件已保存并同步。", payload),
                    Err(error) => unsaved(&format!("保存 MCP&插件失败：{error:#}")),
                };
            }
            upsert_context_entry_blocking(ContextEntryRequest {
                settings: request.settings,
                kind: request.kind,
                id: request.id,
                toml_body,
            })
        }
        (false, None, _) => delete_context_entry(ContextDeleteRequest {
            settings: request.settings,
            kind: request.kind,
            id: request.id,
        }),
    };
    if changed.status != "ok" {
        return unsaved(&changed.message);
    }
    let saved = save_settings_impl(changed.payload.settings, None, None);
    if saved.status != "ok" {
        return unsaved(&saved.message);
    }
    let synced = sync_live_context_entries_blocking(
        ContextSettingsRequest {
            settings: saved.payload.settings.clone(),
        },
        sync_change,
    );
    let synced_ok = synced.status == "ok";
    CommandResult {
        status: synced.status,
        message: if synced_ok {
            "MCP&插件已保存并同步。".to_string()
        } else {
            synced.message
        },
        payload: AppliedContextEntryPayload {
            saved: Some(saved.payload),
            live_entries: synced_ok.then_some(synced.payload.entries),
        },
    }
}

#[tauri::command]
pub fn delete_context_entry(request: ContextDeleteRequest) -> CommandResult<ContextEntriesPayload> {
    let mut settings = request.settings;
    match codex_plus_core::relay_config::delete_context_entry_from_settings(
        &mut settings,
        &request.kind,
        &request.id,
    ) {
        Ok(()) => {
            list_context_entries(ContextSettingsRequest { settings })
        }
        Err(error) => failed(
            &format!("删除MCP&插件失败：{error}"),
            ContextEntriesPayload {
                settings,
                entries: empty_context_entries(),
            },
        ),
    }
}

#[tauri::command]
pub fn extract_relay_common_config(
    request: ExtractRelayCommonConfigRequest,
) -> CommandResult<ExtractRelayCommonConfigPayload> {
    match codex_plus_core::relay_config::extract_common_config_from_config(&request.config_contents)
        .and_then(|common_config_contents| {
            let profile_config_contents =
                codex_plus_core::relay_config::strip_common_config_from_config(
                    &request.config_contents,
                    &common_config_contents,
                )?;
            Ok(ExtractRelayCommonConfigPayload {
                common_config_contents,
                profile_config_contents,
            })
        }) {
        Ok(payload) => ok("通用配置已按兼容切换规则提取。", payload),
        Err(error) => failed(
            &format!("提取通用配置失败：{error}"),
            ExtractRelayCommonConfigPayload {
                common_config_contents: String::new(),
                profile_config_contents: request.config_contents,
            },
        ),
    }
}

#[tauri::command]
pub async fn test_relay_profile(
    window: tauri::WebviewWindow,
    profile: RelayProfile,
) -> CommandResult<RelayProfileTestPayload> {
    if window.label() != crate::MAIN_WINDOW_LABEL {
        return failed(
            "请从管理器主窗口操作。",
            RelayProfileTestPayload {
                http_status: 0,
                endpoint: String::new(),
                response_preview: String::new(),
                protocol_valid: false,
                completion_status: "client_error".to_string(),
            },
        );
    }
    test_relay_profile_impl(profile).await
}

async fn test_relay_profile_impl(profile: RelayProfile) -> CommandResult<RelayProfileTestPayload> {
    let profile_name = if profile.name.trim().is_empty() {
        "未命名供应商"
    } else {
        profile.name.trim()
    };
    let test_model = codex_plus_core::relay_config::relay_profile_test_model(&profile);
    match codex_plus_core::relay_config::test_relay_profile(&profile, &test_model).await {
        Ok(result) => {
            let status = if !result.protocol_valid {
                "failed"
            } else if result.completion_status != "completed" {
                "warning"
            } else {
                "ok"
            };
            let preview = result.response_preview.trim();
            let mut detail = if preview.is_empty() {
                "响应内容为空".to_string()
            } else {
                format!("响应：{preview}")
            };
            // #2754：鉴权失败时说明本次用的是哪个 Key，用户才能和上游报错里的尾号比对。
            if let Some(hint) = codex_plus_core::relay_config::relay_test_auth_failure_hint(
                &profile,
                result.http_status,
            ) {
                detail = format!("{detail} {hint}");
            }
            CommandResult {
                status: status.to_string(),
                message: format!(
                    "已向「{profile_name}」用模型「{test_model}」发送 hi，HTTP {}。{detail}",
                    result.http_status
                ),
                payload: RelayProfileTestPayload {
                    http_status: result.http_status,
                    endpoint: result.endpoint,
                    response_preview: result.response_preview,
                    protocol_valid: result.protocol_valid,
                    completion_status: result.completion_status,
                },
            }
        }
        Err(error) => failed(
            &format!("测试「{profile_name}」失败：{error}"),
            RelayProfileTestPayload {
                http_status: 0,
                endpoint: String::new(),
                response_preview: String::new(),
                protocol_valid: false,
                completion_status: "failed".into(),
            },
        ),
    }
}

#[tauri::command]
pub async fn fetch_relay_profile_models(
    profile: RelayProfile,
) -> CommandResult<RelayProfileModelsPayload> {
    let profile_name = if profile.name.trim().is_empty() {
        "未命名供应商"
    } else {
        profile.name.trim()
    };
    match codex_plus_core::model_catalog::fetch_relay_profile_model_ids(&profile).await {
        Ok((models, endpoint)) => ok(
            &format!("已从「{profile_name}」获取 {} 个模型。", models.len()),
            RelayProfileModelsPayload { models, endpoint },
        ),
        Err(error) => failed(
            &format!("从「{profile_name}」获取模型失败：{error}"),
            RelayProfileModelsPayload {
                models: Vec::new(),
                endpoint: String::new(),
            },
        ),
    }
}

/// 识别供应商是哪种中转站（sub2api / new-api），并顺带取回倍率和余额。供应商卡片在后台静默调用，
/// 识别不出也返回 ok，前端按 `platform` 决定是否显示。
#[tauri::command]
pub async fn probe_relay_billing(
    profile: RelayProfile,
) -> CommandResult<codex_plus_core::relay_billing::RelayBillingProbe> {
    let probe = codex_plus_core::relay_billing::probe_relay_billing(&profile).await;
    let message = match (&probe.platform, &probe.rate) {
        (Some(platform), Some(rate)) => format!(
            "已识别为 {platform}，倍率 {}x。",
            format_multiplier(rate.multiplier)
        ),
        (Some(platform), None) => format!("已识别为 {platform}。"),
        (None, _)
            if probe.outcome
                == codex_plus_core::relay_billing::RelayBillingOutcome::Unavailable =>
        {
            "暂时获取不到倍率和余额。".to_string()
        }
        (None, _) => "不是已知的中转站。".to_string(),
    };
    ok(&message, probe)
}

fn format_multiplier(value: f64) -> String {
    let mut text = format!("{value:.4}");
    while text.contains('.') && text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    text
}

#[tauri::command]
pub async fn diagnose_relay_profile(profile: RelayProfile) -> CommandResult<ProviderDoctorPayload> {
    let profile_name = if profile.name.trim().is_empty() {
        "未命名供应商".to_string()
    } else {
        profile.name.trim().to_string()
    };
    let test_model = codex_plus_core::relay_config::relay_profile_test_model(&profile);
    let mut checks = Vec::new();

    if profile.relay_mode == codex_plus_core::settings::RelayMode::Official
        && !profile.official_mix_api_key
    {
        checks.push(ProviderDoctorCheck {
            id: "config".to_string(),
            title: "配置完整性".to_string(),
            status: "ok".to_string(),
            detail: "官方登录供应商不需要 Base URL / API Key。".to_string(),
        });
        let payload = ProviderDoctorPayload {
            profile_name,
            model: test_model,
            summary: "官方登录供应商无需 API 诊断。".to_string(),
            recommendation: "如果 Codex 官方账号可用，直接使用官方登录模式即可。".to_string(),
            checks,
        };
        return ok("Provider Doctor：官方登录供应商无需 API 诊断。", payload);
    }

    if codex_plus_core::relay_config::relay_profile_base_url(&profile)
        .trim()
        .is_empty()
        || (!profile.uses_no_auth()
            && codex_plus_core::relay_config::relay_profile_api_key(&profile)
                .trim()
                .is_empty())
    {
        checks.push(ProviderDoctorCheck {
            id: "config".to_string(),
            title: "配置完整性".to_string(),
            status: "failed".to_string(),
            detail: "Base URL 为空，或需要认证但 API Key 为空。".to_string(),
        });
        let payload = ProviderDoctorPayload {
            profile_name,
            model: test_model,
            summary: "配置不完整，无法发起上游诊断。".to_string(),
            recommendation:
                "先填写 Base URL，并填写 API Key 或为可信上游开启无需认证；如果是官方账号，请切换到官方登录模式。"
                    .to_string(),
            checks,
        };
        return failed("Provider Doctor：配置不完整。", payload);
    }

    checks.push(ProviderDoctorCheck {
        id: "config".to_string(),
        title: "配置完整性".to_string(),
        status: "ok".to_string(),
        detail: format!(
            "{} / {}",
            codex_plus_core::relay_config::relay_profile_base_url(&profile),
            match profile.protocol {
                codex_plus_core::settings::RelayProtocol::Responses => "Responses API",
                codex_plus_core::settings::RelayProtocol::ChatCompletions => "Chat Completions",
                codex_plus_core::settings::RelayProtocol::AnthropicMessages => {
                    "Anthropic Messages"
                }
                codex_plus_core::settings::RelayProtocol::Gemini => "Google Gemini",
            }
        ),
    });

    match codex_plus_core::model_catalog::fetch_relay_profile_model_ids(&profile).await {
        Ok((models, endpoint)) => {
            let contains_model = !test_model.trim().is_empty()
                && models.iter().any(|model| model == test_model.trim());
            let status = if models.is_empty() {
                "failed"
            } else if contains_model || test_model.trim().is_empty() {
                "ok"
            } else {
                "warning"
            };
            let detail = if models.is_empty() {
                format!("{endpoint} 返回 0 个模型。")
            } else if contains_model || test_model.trim().is_empty() {
                format!("{endpoint} 返回 {} 个模型。", models.len())
            } else {
                format!(
                    "{endpoint} 返回 {} 个模型，但未看到测试模型「{}」。",
                    models.len(),
                    test_model
                )
            };
            checks.push(ProviderDoctorCheck {
                id: "models".to_string(),
                title: "模型列表".to_string(),
                status: status.to_string(),
                detail,
            });
        }
        Err(error) => checks.push(ProviderDoctorCheck {
            id: "models".to_string(),
            title: "模型列表".to_string(),
            status: "failed".to_string(),
            detail: error.to_string(),
        }),
    }

    match codex_plus_core::relay_config::test_relay_profile(&profile, &test_model).await {
        Ok(result) => {
            let status = if !result.protocol_valid {
                "failed"
            } else if result.completion_status != "completed" {
                "warning"
            } else {
                "ok"
            };
            let preview = result.response_preview.trim();
            checks.push(ProviderDoctorCheck {
                id: "request".to_string(),
                title: "真实请求".to_string(),
                status: status.to_string(),
                detail: {
                    let detail = if preview.is_empty() {
                        format!(
                            "{} 返回 HTTP {}，响应内容为空。",
                            result.endpoint, result.http_status
                        )
                    } else {
                        format!(
                            "{} 返回 HTTP {}：{}",
                            result.endpoint, result.http_status, preview
                        )
                    };
                    match codex_plus_core::relay_config::relay_test_auth_failure_hint(
                        &profile,
                        result.http_status,
                    ) {
                        Some(hint) => format!("{detail} {hint}"),
                        None => detail,
                    }
                },
            });
        }
        Err(error) => checks.push(ProviderDoctorCheck {
            id: "request".to_string(),
            title: "真实请求".to_string(),
            status: "failed".to_string(),
            detail: error.to_string(),
        }),
    }

    let failed_count = checks
        .iter()
        .filter(|check| check.status == "failed")
        .count();
    let warning_count = checks
        .iter()
        .filter(|check| check.status == "warning")
        .count();
    let status = if failed_count > 0 {
        "failed"
    } else if warning_count > 0 {
        "ok"
    } else {
        "ok"
    };
    let summary = if failed_count > 0 {
        format!("发现 {failed_count} 项失败，Codex 可能无法使用该供应商。")
    } else if warning_count > 0 {
        format!("基础连接可用，但有 {warning_count} 项需要确认。")
    } else {
        "供应商基础诊断通过。".to_string()
    };
    let recommendation = provider_doctor_recommendation(&checks);
    let message = format!("Provider Doctor：{summary}");
    CommandResult {
        status: status.to_string(),
        message,
        payload: ProviderDoctorPayload {
            profile_name,
            model: test_model,
            summary,
            recommendation,
            checks,
        },
    }
}

fn provider_doctor_recommendation(checks: &[ProviderDoctorCheck]) -> String {
    if checks
        .iter()
        .any(|check| check.id == "config" && check.status == "failed")
    {
        return "先补齐 Base URL 和 API Key；如果使用官方账号，请切换到官方登录模式。".to_string();
    }
    if checks
        .iter()
        .any(|check| check.id == "models" && check.status == "failed")
    {
        return "优先检查 Base URL 是否包含正确的 /v1 前缀，以及供应商是否支持 /v1/models。"
            .to_string();
    }
    if checks
        .iter()
        .any(|check| check.id == "request" && check.status == "failed")
    {
        return "优先检查测试模型名称、上游协议选择和 Key 权限；如果 Chat Completions 可用，请切到对应协议。".to_string();
    }
    // 只有模型列表告警才是「测试模型不在列表里」，其他告警不能套用这句（#2638）
    if checks
        .iter()
        .any(|check| check.id == "models" && check.status == "warning")
    {
        return "连接可用，但测试模型没有出现在模型列表里；建议改用上游返回的模型名。".to_string();
    }
    if checks.iter().any(|check| check.status == "warning") {
        return "连接可用，但上游返回了未完成的响应；请查看「真实请求」一项的详情，并在真实对话里确认是否正常。".to_string();
    }
    "可以作为 Codex 供应商使用；如果真实对话仍失败，请查看协议代理日志里的上游响应。".to_string()
}

#[tauri::command]
pub fn apply_relay_injection() -> CommandResult<RelayPayload> {
    let home = codex_plus_core::relay_config::default_codex_home_dir();
    let Ok(_guard) = relay_switch_mutex().lock() else {
        let status = codex_plus_core::relay_config::relay_status_from_home(&home);
        return failed(
            "供应商切换锁已损坏，请重启管理器后再试。",
            relay_payload(status, None),
        );
    };
    let settings = SettingsStore::default().load().unwrap_or_default();
    if !settings.relay_profiles_enabled {
        let status = codex_plus_core::relay_config::relay_status_from_home(&home);
        return failed(
            "供应商配置总开关已关闭，未写入 config.toml / auth.json。",
            relay_payload(status, None),
        );
    }
    prepare_codex_app_state_before_provider_switch(&home, "manager.apply_relay_injection.before");
    let relay = settings.active_relay_profile();
    log_relay_apply_request("manager.apply_relay_injection", &settings, &relay);
    if let Some(aggregate) = settings.active_aggregate_relay_profile() {
        let response = apply_aggregate_relay_injection_to_home(&home, aggregate.session_provider);
        if response.status == "ok" {
            finish_codex_app_state_after_provider_switch(
                &home,
                "manager.apply_relay_injection.aggregate",
            );
            // 聚合也走本地代理：配置写好后立即常驻，供外部客户端直接使用。
            sync_resident_helper();
        }
        return response;
    }
    if relay_has_complete_files(&relay) {
        return match apply_relay_profile_honoring_preservation(&home, &relay, &settings) {
            Ok(result) => {
                finish_codex_app_state_after_provider_switch(
                    &home,
                    "manager.apply_relay_injection.profile",
                );
                let status = codex_plus_core::relay_config::relay_status_from_home(&home);
                log_relay_apply_result(
                    "manager.apply_relay_injection.ok",
                    &relay,
                    &status,
                    result.backup_path.as_ref(),
                    None,
                );
                sync_resident_helper();
                ok(
                    "已按兼容切换规则切换供应商。",
                    relay_payload(status, result.backup_path),
                )
            }
            Err(error) => {
                let status = codex_plus_core::relay_config::relay_status_from_home(&home);
                log_relay_apply_result(
                    "manager.apply_relay_injection.failed",
                    &relay,
                    &status,
                    None,
                    Some(error.to_string()),
                );
                failed(
                    &format!("切换完整中转配置失败：{error}"),
                    relay_payload(status, None),
                )
            }
        };
    }

    let auth = codex_plus_core::relay_config::chatgpt_auth_status_from_home(&home);
    if !auth.authenticated {
        let status = codex_plus_core::relay_config::relay_status_from_home(&home);
        log_relay_apply_result(
            "manager.apply_relay_injection.failed",
            &relay,
            &status,
            None,
            Some("未检测到 ChatGPT 登录状态".to_string()),
        );
        return failed(
            "未检测到 ChatGPT 登录状态，已停止写入中转配置。",
            relay_payload(status, None),
        );
    }

    match codex_plus_core::relay_config::apply_relay_config_to_home_with_session_provider(
        &home,
        &relay.base_url,
        &relay.api_key,
        relay.protocol,
        codex_plus_core::protocol_proxy::protocol_proxy_port(),
        codex_plus_core::relay_config::relay_session_provider_from_config(&relay.config_contents),
    ) {
        Ok(result) => {
            finish_codex_app_state_after_provider_switch(
                &home,
                "manager.apply_relay_injection.generated",
            );
            let status = codex_plus_core::relay_config::relay_status_from_home(&home);
            log_relay_apply_result(
                "manager.apply_relay_injection.ok",
                &relay,
                &status,
                result.backup_path.as_ref(),
                None,
            );
            sync_resident_helper();
            ok(
                "中转配置已写入，密钥未在界面明文显示。",
                relay_payload(status, result.backup_path),
            )
        }
        Err(error) => {
            let status = codex_plus_core::relay_config::relay_status_from_home(&home);
            log_relay_apply_result(
                "manager.apply_relay_injection.failed",
                &relay,
                &status,
                None,
                Some(error.to_string()),
            );
            failed(
                &format!("写入中转配置失败：{error}"),
                relay_payload(status, None),
            )
        }
    }
}

fn apply_aggregate_relay_injection_to_home(
    home: &Path,
    session_provider: RelaySessionProvider,
) -> CommandResult<RelayPayload> {
    // 模型聚合需要和普通供应商切换共用 catalog 写盘链路；旧的直接代理
    // 写入路径保留给未开启模型聚合的旧配置和无 settings 测试调用。
    if let Ok(settings) = SettingsStore::default().load() {
        let profile = settings.active_relay_profile();
        if profile.relay_mode == RelayMode::Aggregate
            && settings
                .active_aggregate_relay_profile()
                .is_some_and(|aggregate| aggregate.model_aggregation_enabled)
        {
            match apply_relay_profile_honoring_preservation(home, &profile, &settings) {
                Ok(result) => {
                    let status = codex_plus_core::relay_config::relay_status_from_home(home);
                    let mut message =
                        "聚合供应商配置和模型目录已写入，选中的模型会固定发送到对应成员。"
                            .to_string();
                    if let Some(warning) =
                        codex_plus_core::aggregate_catalog::subagent_conflict_warning(
                            home, &settings,
                        )
                    {
                        message.push_str("\n\n");
                        message.push_str(&warning);
                    }
                    return ok(&message, relay_payload(status, result.backup_path));
                }
                Err(error) => {
                    let status = codex_plus_core::relay_config::relay_status_from_home(home);
                    return failed(
                        &format!("写入聚合供应商配置失败：{error}"),
                        relay_payload(status, None),
                    );
                }
            }
        }
    }
    match codex_plus_core::relay_config::apply_relay_config_to_home_with_session_provider(
        home,
        &codex_plus_core::protocol_proxy::local_responses_proxy_base_url(
            codex_plus_core::protocol_proxy::protocol_proxy_port(),
        ),
        "codex-plus-aggregate",
        codex_plus_core::settings::RelayProtocol::Responses,
        codex_plus_core::protocol_proxy::protocol_proxy_port(),
        session_provider,
    ) {
        Ok(result) => {
            let status = codex_plus_core::relay_config::relay_status_from_home(home);
            ok(
                "聚合供应商配置已写入，真实请求会由本地代理按策略轮转。",
                relay_payload(status, result.backup_path),
            )
        }
        Err(error) => {
            let status = codex_plus_core::relay_config::relay_status_from_home(home);
            failed(
                &format!("写入聚合供应商配置失败：{error}"),
                relay_payload(status, None),
            )
        }
    }
}

#[tauri::command]
pub fn apply_pure_api_injection() -> CommandResult<RelayPayload> {
    let home = codex_plus_core::relay_config::default_codex_home_dir();
    let Ok(_guard) = relay_switch_mutex().lock() else {
        let status = codex_plus_core::relay_config::relay_status_from_home(&home);
        return failed(
            "供应商切换锁已损坏，请重启管理器后再试。",
            relay_payload(status, None),
        );
    };
    let settings = SettingsStore::default().load().unwrap_or_default();
    if !settings.relay_profiles_enabled {
        let status = codex_plus_core::relay_config::relay_status_from_home(&home);
        return failed(
            "供应商配置总开关已关闭，未写入 config.toml / auth.json。",
            relay_payload(status, None),
        );
    }
    prepare_codex_app_state_before_provider_switch(
        &home,
        "manager.apply_pure_api_injection.before",
    );
    let relay = settings.active_relay_profile();
    log_relay_apply_request("manager.apply_pure_api_injection", &settings, &relay);
    if relay_has_complete_files(&relay) {
        return match apply_relay_profile_honoring_preservation(&home, &relay, &settings) {
            Ok(result) => {
                finish_codex_app_state_after_provider_switch(
                    &home,
                    "manager.apply_pure_api_injection.profile",
                );
                let status = codex_plus_core::relay_config::relay_status_from_home(&home);
                log_relay_apply_result(
                    "manager.apply_pure_api_injection.ok",
                    &relay,
                    &status,
                    result.backup_path.as_ref(),
                    None,
                );
                if !status.configured {
                    return failed(
                        "纯 API 配置写入后未检测到完整 custom provider，请检查 config.toml 和供应商 API Key。",
                        relay_payload(status, result.backup_path),
                    );
                }
                sync_resident_helper();
                ok(
                    "已按兼容切换规则切换供应商。",
                    relay_payload(status, result.backup_path),
                )
            }
            Err(error) => {
                let status = codex_plus_core::relay_config::relay_status_from_home(&home);
                log_relay_apply_result(
                    "manager.apply_pure_api_injection.failed",
                    &relay,
                    &status,
                    None,
                    Some(error.to_string()),
                );
                failed(
                    &format!("切换纯 API 配置失败：{error}"),
                    relay_payload(status, None),
                )
            }
        };
    }

    match codex_plus_core::relay_config::apply_pure_api_config_to_home_with_session_provider(
        &home,
        &relay.base_url,
        &relay.api_key,
        relay.protocol,
        codex_plus_core::protocol_proxy::protocol_proxy_port(),
        codex_plus_core::relay_config::relay_session_provider_from_config(&relay.config_contents),
    ) {
        Ok(result) => {
            finish_codex_app_state_after_provider_switch(
                &home,
                "manager.apply_pure_api_injection.generated",
            );
            let status = codex_plus_core::relay_config::relay_status_from_home(&home);
            log_relay_apply_result(
                "manager.apply_pure_api_injection.ok",
                &relay,
                &status,
                result.backup_path.as_ref(),
                None,
            );
            if !status.configured {
                return failed(
                    "纯 API 配置写入后未检测到完整 custom provider，请检查 config.toml 和供应商 API Key。",
                    relay_payload(status, result.backup_path),
                );
            }
            sync_resident_helper();
            ok(
                "纯 API 模式已写入：config.toml 已写入 custom provider，auth.json 已切换为当前供应商。",
                relay_payload(status, result.backup_path),
            )
        }
        Err(error) => {
            let status = codex_plus_core::relay_config::relay_status_from_home(&home);
            log_relay_apply_result(
                "manager.apply_pure_api_injection.failed",
                &relay,
                &status,
                None,
                Some(error.to_string()),
            );
            failed(
                &format!("写入纯 API 模式失败：{error}"),
                relay_payload(status, None),
            )
        }
    }
}

#[tauri::command]
pub fn clear_relay_injection() -> CommandResult<RelayPayload> {
    let home = codex_plus_core::relay_config::default_codex_home_dir();
    let Ok(_guard) = relay_switch_mutex().lock() else {
        let status = codex_plus_core::relay_config::relay_status_from_home(&home);
        return failed(
            "供应商切换锁已损坏，请重启管理器后再试。",
            relay_payload(status, None),
        );
    };
    let settings = SettingsStore::default().load().unwrap_or_default();
    let relay = settings.active_relay_profile();
    log_manager_event("manager.clear_relay_injection.start", json!({}));
    prepare_codex_app_state_before_provider_switch(&home, "manager.clear_relay_injection.before");
    let auth_contents = (relay.relay_mode == codex_plus_core::settings::RelayMode::Official
        && !relay.official_mix_api_key
        && !relay.auth_contents.trim().is_empty())
    .then_some(relay.auth_contents.as_str());
    match codex_plus_core::relay_config::clear_relay_config_to_home_with_auth(&home, auth_contents)
    {
        Ok(result) => {
            finish_codex_app_state_after_provider_switch(
                &home,
                "manager.clear_relay_injection.after",
            );
            let status = codex_plus_core::relay_config::relay_status_from_home(&home);
            log_manager_event(
                "manager.clear_relay_injection.ok",
                json!({
                    "configured": status.configured,
                    "backupPath": result.backup_path.as_ref()
                }),
            );
            ok(
                "已清除 custom 中转 API 模式，并切换到官方 ChatGPT 登录模式。",
                relay_payload(status, result.backup_path),
            )
        }
        Err(error) => {
            let status = codex_plus_core::relay_config::relay_status_from_home(&home);
            log_manager_event(
                "manager.clear_relay_injection.failed",
                json!({
                    "configured": status.configured,
                    "error": error.to_string()
                }),
            );
            failed(
                &format!("清除中转配置失败：{error}"),
                relay_payload(status, None),
            )
        }
    }
}

fn prepare_codex_app_state_before_provider_switch(home: &Path, source: &str) {
    codex_plus_core::codex_app_state::capture_app_state_snapshot_nonfatal(home, source);
}

fn finish_codex_app_state_after_provider_switch(home: &Path, source: &str) {
    codex_plus_core::codex_app_state::sync_app_state_after_provider_switch_nonfatal(home, source);
}

fn relay_has_complete_files(relay: &codex_plus_core::settings::RelayProfile) -> bool {
    if relay.relay_mode == codex_plus_core::settings::RelayMode::Official
        && relay.official_mix_api_key
    {
        return !relay.config_contents.trim().is_empty();
    }
    !relay.config_contents.trim().is_empty() && !relay.auth_contents.trim().is_empty()
}

fn log_relay_apply_request(
    event: &str,
    settings: &BackendSettings,
    relay: &codex_plus_core::settings::RelayProfile,
) {
    let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(
        event,
        json!({
            "activeRelayId": settings.active_relay_id,
            "relayId": relay.id,
            "relayName": relay.name,
            "relayMode": relay.relay_mode,
            "protocol": relay.protocol,
            "baseUrl": relay.base_url,
            "hasConfigContents": !relay.config_contents.trim().is_empty(),
            "hasAuthContents": !relay.auth_contents.trim().is_empty(),
            "configContainsProxy": relay.config_contents.contains("127.0.0.1:57321")
        }),
    );
}

fn log_relay_apply_result(
    event: &str,
    relay: &codex_plus_core::settings::RelayProfile,
    status: &codex_plus_core::relay_config::RelayStatus,
    backup_path: Option<&String>,
    error: Option<String>,
) {
    log_manager_event(
        event,
        json!({
            "relayId": relay.id,
            "relayName": relay.name,
            "relayMode": relay.relay_mode,
            "protocol": relay.protocol,
            "configured": status.configured,
            "requiresOpenaiAuth": status.requires_openai_auth,
            "hasBearerToken": status.has_bearer_token,
            "backupPath": backup_path,
            "error": error
        }),
    );
}

fn log_manager_event(event: &str, detail: Value) {
    let _ = codex_plus_core::diagnostic_log::append_diagnostic_log(event, detail);
}

fn sanitize_manager_event(event: &str) -> String {
    let suffix = event
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.') {
                ch
            } else {
                '_'
            }
        })
        .collect::<String>();
    let suffix = suffix.trim_matches(['.', '_', '-']).trim();
    if suffix.is_empty() {
        "manager.ui.event".to_string()
    } else if suffix.starts_with("manager.") {
        suffix.to_string()
    } else {
        format!("manager.ui.{suffix}")
    }
}

fn relay_payload(
    status: codex_plus_core::relay_config::RelayStatus,
    backup_path: Option<String>,
) -> RelayPayload {
    RelayPayload {
        authenticated: status.authenticated,
        auth_source: status.auth_source,
        account_label: status.account_label,
        config_path: status.config_path,
        configured: status.configured,
        requires_openai_auth: status.requires_openai_auth,
        has_bearer_token: status.has_bearer_token,
        backup_path,
    }
}

fn relay_switch_payload(
    settings: BackendSettings,
    status: codex_plus_core::relay_config::RelayStatus,
    backup_path: Option<String>,
) -> RelaySwitchPayload {
    RelaySwitchPayload {
        settings,
        relay: relay_payload(status, backup_path),
        settings_path: codex_plus_core::paths::default_settings_path()
            .to_string_lossy()
            .to_string(),
        user_scripts: user_script_inventory(),
        live_conflict: None,
    }
}

fn relay_switch_mutex() -> &'static Mutex<()> {
    static RELAY_SWITCH_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    RELAY_SWITCH_LOCK.get_or_init(|| Mutex::new(()))
}

/// 串行化会改写 Codex live 配置的后台启动流程与用户发起的切换 / 重启。
///
/// 管理器启动时网关恢复和 Codex 自动启动可能同时进行。两条路径都可能写
/// `config.toml`，若没有同一把锁，app-server 可能在配置落盘前已经读取旧配置。
pub(crate) fn with_relay_switch_lock<T>(action: impl FnOnce() -> T) -> T {
    let guard = relay_switch_mutex()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let result = action();
    drop(guard);
    result
}

fn empty_context_entries() -> codex_plus_core::relay_config::CodexContextEntries {
    codex_plus_core::relay_config::CodexContextEntries {
        mcp_servers: Vec::new(),
        skills: Vec::new(),
        plugins: Vec::new(),
    }
}

fn relay_files_payload_from_home(home: &std::path::Path) -> anyhow::Result<RelayFilesPayload> {
    let config_path = home.join("config.toml");
    let auth_path = home.join("auth.json");
    Ok(RelayFilesPayload {
        config_path: config_path.to_string_lossy().to_string(),
        auth_path: auth_path.to_string_lossy().to_string(),
        config_contents: read_optional_text_file(&config_path)?,
        auth_contents: read_optional_text_file(&auth_path)?,
    })
}

fn save_relay_file_in_home(
    home: &std::path::Path,
    kind: &str,
    contents: &str,
) -> anyhow::Result<()> {
    let path = match kind {
        "config" => home.join("config.toml"),
        "auth" => home.join("auth.json"),
        other => anyhow::bail!("未知配置文件类型：{other}"),
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // 与供应商切换同一写法：原子替换，避免运行中的 Codex 读到半截文件（#2621）。
    codex_plus_core::settings::atomic_write_secret(&path, contents.as_bytes())?;
    Ok(())
}

fn prepare_relay_file_contents(
    kind: &str,
    contents: &str,
    profile: &RelayProfile,
) -> anyhow::Result<String> {
    if kind == "config" {
        return codex_plus_core::relay_config::apply_deepseek_responses_compatibility(
            profile, contents,
        );
    }
    Ok(contents.to_string())
}

pub(crate) fn read_optional_text_file(path: &std::path::Path) -> anyhow::Result<String> {
    match std::fs::read_to_string(path) {
        Ok(contents) => Ok(contents),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(error.into()),
    }
}

fn open_url(url: &str) -> anyhow::Result<()> {
    #[cfg(windows)]
    {
        codex_plus_core::windows_open_url(url)
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|error| anyhow::anyhow!("启动系统浏览器失败：{error}"))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|error| anyhow::anyhow!("启动系统浏览器失败：{error}"))
    }
}

fn settings_payload(message: &str, failure_context: &str) -> CommandResult<SettingsPayload> {
    match settings_payload_value() {
        Ok(payload) => ok(message, payload),
        Err((error, payload)) => failed(&format!("{failure_context}：{error}"), payload),
    }
}

fn settings_payload_value() -> Result<SettingsPayload, (anyhow::Error, SettingsPayload)> {
    let store = SettingsStore::default();
    let settings_path = codex_plus_core::paths::default_settings_path()
        .to_string_lossy()
        .to_string();
    match store.load() {
        Ok(settings) => Ok(SettingsPayload {
            revision: settings.settings_revision.clone(),
            settings,
            settings_path,
            user_scripts: user_script_inventory(),
        }),
        Err(error) => Err((
            error,
            SettingsPayload {
                revision: String::new(),
                settings: BackendSettings::default(),
                settings_path,
                user_scripts: user_script_inventory(),
            },
        )),
    }
}

fn fallback_settings_payload() -> SettingsPayload {
    SettingsPayload {
        revision: SettingsStore::default().revision().unwrap_or_default(),
        settings: SettingsStore::default().load().unwrap_or_default(),
        settings_path: codex_plus_core::paths::default_settings_path()
            .to_string_lossy()
            .to_string(),
        user_scripts: user_script_inventory(),
    }
}

fn user_script_inventory() -> Value {
    default_user_script_manager().inventory().unwrap_or_else(inventory_read_error)
}

fn inventory_read_error(error: anyhow::Error) -> Value {
    json!({ "scripts": [], "error": error.to_string() })
}

pub(crate) fn default_user_script_manager() -> UserScriptManager {
    // 目录算法统一在 core，启动器、本地代理、钩子分发共用同一份。
    codex_plus_core::user_scripts::default_user_script_manager()
}

fn diagnostics_report(windows_crashes: Option<Value>, layout: Option<Value>) -> String {
    let (codex_app_path, entrypoints, latest_launch, runtime_health) = load_overview_payload();
    let overview = ok(
        "概览已加载。",
        OverviewPayload {
            codex_version: codex_app_path
                .as_deref()
                .and_then(codex_plus_core::app_paths::codex_app_version),
            codex_app: path_state(codex_app_path),
            silent_shortcut: shortcut_state(entrypoints.silent_shortcut),
            management_shortcut: shortcut_state(entrypoints.management_shortcut),
            latest_launch,
            runtime_health,
            current_version: codex_plus_core::version::VERSION.to_string(),
            update_status: "not_checked".to_string(),
            settings_path: codex_plus_core::paths::default_settings_path()
                .to_string_lossy()
                .to_string(),
            logs_path: codex_plus_core::paths::default_diagnostic_log_path()
                .to_string_lossy()
                .to_string(),
        },
    );
    let settings = SettingsStore::default().load().unwrap_or_default();
    let generated_at_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let mut report = json!({
        "generatedAtMs": generated_at_ms,
        "version": codex_plus_core::version::VERSION,
        "overview": overview.payload,
        // 报告会被整段贴进 issue：设置里的 Key、登录 token 一律打码（#3129）。
        "settings": codex_plus_core::diagnostic_redaction::redact_report_value(
            serde_json::to_value(&settings).unwrap_or_default()
        ),
        "logs": {
            "diagnosticLogPath": codex_plus_core::paths::default_diagnostic_log_path(),
            "latestStatusPath": codex_plus_core::paths::default_latest_status_path()
        },
        "platform": {
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH
        }
    });
    if let Some(summary) = windows_crashes {
        report["windowsCrashes"] = summary;
    }
    if let Some(snapshot) = layout {
        report["codexLayout"] = snapshot;
    }
    serde_json::to_string_pretty(&report)
        .unwrap_or_else(|error| format!("诊断报告序列化失败：{error}"))
}

fn load_overview_payload() -> (
    Option<PathBuf>,
    install::EntryPointState,
    Option<LaunchStatus>,
    crate::runtime_health::RuntimeHealth,
) {
    let settings = SettingsStore::default().load().unwrap_or_default();
    let latest = StatusStore::default().load_latest().unwrap_or(None);
    let runtime_health = crate::runtime_health::inspect(&settings, latest.as_ref());
    (
        codex_plus_core::app_paths::resolve_codex_app_dir_with_saved(
            None,
            Some(settings.codex_app_path.as_str()),
        ),
        install::inspect_entrypoints(),
        latest,
        runtime_health,
    )
}

fn install_background_failure(action: &str, error: impl std::fmt::Display) -> InstallActionResult {
    let state = install::inspect_entrypoints();
    InstallActionResult {
        status: "failed".to_string(),
        message: format!("{action}后台任务失败：{error}"),
        silent_shortcut: state.silent_shortcut,
        management_shortcut: state.management_shortcut,
    }
}

fn watcher_payload() -> WatcherPayload {
    let flag = codex_plus_core::watcher::default_watcher_disabled_flag();
    WatcherPayload {
        enabled: codex_plus_core::watcher::watcher_is_installed() && !flag.exists(),
        disabled_flag: flag.to_string_lossy().to_string(),
        start_minimized: codex_plus_core::watcher::watcher_start_minimized(),
        start_codex: codex_plus_core::watcher::watcher_start_codex(),
        start_codex_on_open: codex_plus_core::watcher::watcher_start_codex_on_open(),
    }
}

const MAX_LOG_TAIL_READ_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Clone)]
struct TailRead {
    text: String,
    truncated: bool,
    file_size: u64,
}

fn read_tail(path: &Path, max_lines: usize) -> std::io::Result<TailRead> {
    let mut file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(TailRead {
                text: String::new(),
                truncated: false,
                file_size: 0,
            });
        }
        Err(error) => return Err(error),
    };
    let file_size = file.metadata()?.len();
    if max_lines == 0 || file_size == 0 {
        return Ok(TailRead {
            text: String::new(),
            truncated: false,
            file_size,
        });
    }

    let read_len = MAX_LOG_TAIL_READ_BYTES.min(file_size);
    let start = file_size - read_len;
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::with_capacity(read_len as usize);
    file.read_to_end(&mut bytes)?;
    let truncated = start > 0;
    if truncated {
        if let Some(pos) = bytes.iter().position(|byte| *byte == b'\n') {
            bytes.drain(..=pos);
        }
    }

    let contents = String::from_utf8_lossy(&bytes);
    let mut lines = contents.lines().rev().take(max_lines).collect::<Vec<_>>();
    lines.reverse();
    Ok(TailRead {
        text: lines.join("\n"),
        truncated,
        file_size,
    })
}

fn path_state(path: Option<PathBuf>) -> PathState {
    match path {
        Some(path) => PathState {
            status: "found".to_string(),
            path: Some(path.to_string_lossy().to_string()),
        },
        None => PathState {
            status: "missing".to_string(),
            path: None,
        },
    }
}

fn shortcut_state(shortcut: install::ShortcutState) -> PathState {
    PathState {
        status: if shortcut.installed {
            "installed".to_string()
        } else {
            "missing".to_string()
        },
        path: shortcut.path,
    }
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestVlmRequest {
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub provider_id: String,
    #[serde(default)]
    pub protocol: String,
    #[serde(default)]
    pub image_encoding: String,
    pub image_data_url: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestVlmResult {
    pub vlm_status: String,
    pub http_code: Option<u16>,
    pub duration_ms: u64,
    pub error: Option<String>,
    pub description: Option<String>,
    pub model: String,
    pub raw_request: Option<String>,
    pub raw_response: Option<String>,
}

/// 用表单当前 VLM 配置 + 用户上传图片（data URL 或 HTTP 图片 URL）测试 VLM 可用性。
/// 支持复用已配置供应商、指定 VLM 协议（Chat/Anthropic/Responses）与图片编码方式；
/// 失败也返回结构化 payload 供前端渲染精确诊断。
#[tauri::command]
pub async fn test_vlm(
    window: tauri::WebviewWindow,
    request: TestVlmRequest,
) -> CommandResult<TestVlmResult> {
    if window.label() != crate::MAIN_WINDOW_LABEL {
        return failed(
            "请从管理器主窗口操作。",
            TestVlmResult {
                vlm_status: "client_error".to_string(),
                http_code: None,
                duration_ms: 0,
                error: Some("请从管理器主窗口操作。".to_string()),
                description: None,
                model: request.model,
                raw_request: None,
                raw_response: None,
            },
        );
    }
    test_vlm_impl(request).await
}

async fn test_vlm_impl(request: TestVlmRequest) -> CommandResult<TestVlmResult> {
    // 所有编码都接受 HTTP(S) 输入。Data URL / Base64 由真实请求共用的准备步骤下载并转码。
    if let Err(reason) =
        codex_plus_core::vision::validate_vlm_test_image(&request.image_data_url, true)
    {
        return failed(
            "VLM 测试失败：invalid_image",
            TestVlmResult {
                vlm_status: "invalid_image".to_string(),
                http_code: None,
                duration_ms: 0,
                error: Some(reason),
                description: None,
                model: request.model,
                raw_request: None,
                raw_response: None,
            },
        );
    }
    let config = codex_plus_core::vision::resolve_vlm_config_from_input(
        codex_plus_core::vision::VlmConfigInput {
            provider_id: &request.provider_id,
            protocol: &request.protocol,
            image_encoding: &request.image_encoding,
            api_key: &request.api_key,
            model: &request.model,
            base_url: &request.base_url,
        },
    );
    let effective_model = config.model.clone();
    if !config.is_complete() {
        let reason = config
            .resolution_error
            .unwrap_or_else(|| "VLM 配置不完整：请补充模型、地址或复用已配置的供应商".to_string());
        return failed(
            "VLM 测试失败：client_error",
            TestVlmResult {
                vlm_status: "client_error".to_string(),
                http_code: None,
                duration_ms: 0,
                error: Some(reason),
                description: None,
                model: effective_model,
                raw_request: None,
                raw_response: None,
            },
        );
    }
    let user_agent = config.user_agent.as_str();
    let client = match codex_plus_core::http_client::vlm_http_client_for(
        std::time::Duration::from_secs(5),
        std::time::Duration::from_secs(30),
        user_agent,
        config.proxy.as_deref(),
    ) {
        Ok(c) => c,
        Err(e) => {
            // 加固 spec §4.2：client_error 路径的顶层 message 和 error 字段均过脱敏，全仓库一条规则
            let redacted =
                codex_plus_core::vision::redact_secrets(&e.to_string(), &config.api_key);
            return failed(
                &format!("VLM HTTP 客户端构建失败：{redacted}"),
                TestVlmResult {
                    vlm_status: "client_error".to_string(),
                    http_code: None,
                    duration_ms: 0,
                    error: Some(redacted),
                    description: None,
                    model: effective_model,
                    raw_request: None,
                    raw_response: None,
                },
            );
        }
    };
    let outcome =
        codex_plus_core::vision::test_vlm_once(&config, &request.image_data_url, &client).await;
    let result = TestVlmResult {
        vlm_status: outcome.status.clone(),
        http_code: outcome.http_code,
        duration_ms: outcome.duration_ms,
        error: outcome.error,
        description: outcome.text,
        model: effective_model,
        raw_request: outcome.raw_request,
        raw_response: outcome.raw_response,
    };
    if outcome.status == "ok" {
        ok("VLM 测试成功。", result)
    } else {
        failed(&format!("VLM 测试失败：{}", outcome.status), result)
    }
}

pub(crate) fn ok<T: Serialize>(message: &str, payload: T) -> CommandResult<T> {
    CommandResult {
        status: "ok".to_string(),
        message: message.to_string(),
        payload,
    }
}

pub(crate) fn failed<T: Serialize>(message: &str, payload: T) -> CommandResult<T> {
    CommandResult {
        status: "failed".to_string(),
        message: message.to_string(),
        payload,
    }
}

/// 「功能降级但流程可继续」：与 `failed` 区分开，让调用方能继续走后面的步骤，
/// 同时仍然把原因提示给用户（issue #618 的回填跳过即属此列）。
fn degraded<T: Serialize>(message: &str, payload: T) -> CommandResult<T> {
    CommandResult {
        status: "degraded".to_string(),
        message: message.to_string(),
        payload,
    }
}

// Hold ownership across stop and config sync, then release before the successor starts.
fn ensure_provider_sync_is_idle_before_stop()
-> Result<codex_plus_data::ProviderSyncLifecycleGuard, String> {
    codex_plus_data::try_acquire_provider_sync_lifecycle_guard(None)
        .map_err(|error| format!("历史会话同步正在进行或锁不可用，未执行重启；请稍后重试：{error}"))
}

pub(crate) fn default_debug_port() -> u16 {
    9229
}

fn default_helper_port() -> u16 {
    57321
}

/// 查询主 Codex 窗口「锁定完全访问权限」（机器级 requirements.toml）状态（#3448）。
#[tauri::command]
pub fn get_full_access_lock_status() -> CommandResult<codex_plus_core::requirements_lock::RequirementsLockStatus> {
    let path = codex_plus_core::requirements_lock::default_requirements_path();
    let state_dir = codex_plus_core::paths::default_app_state_dir();
    let status = codex_plus_core::requirements_lock::status_at(&path, &state_dir);
    CommandResult {
        status: "ok".to_string(),
        message: "已读取权限锁定状态".to_string(),
        payload: status,
    }
}

/// 开启或关闭主 Codex 窗口「锁定完全访问权限」（机器级 requirements.toml，#3448）。
#[tauri::command]
pub fn set_full_access_lock(
    window: tauri::WebviewWindow,
    enabled: bool,
) -> CommandResult<codex_plus_core::requirements_lock::RequirementsLockStatus> {
    let path = codex_plus_core::requirements_lock::default_requirements_path();
    let state_dir = codex_plus_core::paths::default_app_state_dir();
    if window.label() != crate::MAIN_WINDOW_LABEL {
        let status = codex_plus_core::requirements_lock::status_at(&path, &state_dir);
        return CommandResult {
            status: "failed".to_string(),
            message: "请从管理器主窗口操作。".to_string(),
            payload: status,
        };
    }
    let result = if enabled {
        codex_plus_core::requirements_lock::enable_at(&path, &state_dir)
    } else {
        codex_plus_core::requirements_lock::disable_at(&path, &state_dir)
    };
    match result {
        Ok(status) => CommandResult {
            status: "ok".to_string(),
            message: if enabled {
                "已写入机器级 requirements.toml 锁定完全访问权限，重启 Codex 后生效。"
            } else if status.locked {
                "当前机器级策略由用户设置，默认权限仍为完全访问。"
            } else {
                "已解除完全访问权限锁定并还原策略文件，重启 Codex 后生效。"
            }
            .to_string(),
            payload: status,
        },
        Err(error) => {
            let status = codex_plus_core::requirements_lock::status_at(&path, &state_dir);
            CommandResult {
                status: "failed".to_string(),
                message: error.to_string(),
                payload: status,
            }
        }
    }
}

fn default_log_lines() -> usize {
    200
}

#[cfg(test)]
mod tests {
    #[test]
    fn vlm_data_url_encoding_accepts_remote_image_input() {
        // 留空模型和地址，让 IPC 校验通过后停在配置检查，不访问网络。
        for (url, expected) in [
            ("https://example.test/image.png", "client_error"),
            ("ftp://example.test/image.png", "invalid_image"),
        ] {
            let request = serde_json::from_value(serde_json::json!({
                "imageEncoding": "dataUrl",
                "imageDataUrl": url,
            }))
            .unwrap();
            let result = tauri::async_runtime::block_on(super::test_vlm_impl(request));
            assert_eq!(result.payload.vlm_status, expected);
        }
    }

    #[test]
    fn multi_instance_user_data_respects_explicit_electron_root() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("electron data");
        let state = temp.path().join("manager state");
        let first = multi_instance_user_data_dir_with_root(
            "instance-a",
            Some(root.clone()),
            Some(state.clone()),
        );
        let second = multi_instance_user_data_dir_with_root(
            "instance-b",
            Some(root.clone()),
            Some(state.clone()),
        );
        let multi_root = root.parent().unwrap().join("electron data-multi");
        assert_eq!(first, multi_root.join("instance-a"));
        assert_eq!(second, multi_root.join("instance-b"));
        assert_ne!(first, second);
        assert!(!first.exists());
        assert!(!state.exists());
    }

    #[test]
    fn multi_instance_user_data_uses_explicit_state_before_legacy_layout() {
        let temp = tempfile::tempdir().unwrap();
        let state = temp.path().join("manager state");
        let expected = state.join("codex-multi/instance-a/user-data");
        assert_eq!(
            multi_instance_user_data_dir_with_root("instance-a", None, Some(state.clone())),
            expected
        );
        assert!(!state.exists());
    }

    #[test]
    fn multi_instance_roots_cover_every_layout_and_never_the_main_user_data() {
        // #3160：停止主实例时按这些根跳过多开窗口；三种布局下每个实例目录都要落在某个根之下。
        let temp = tempfile::tempdir().unwrap();
        let electron = temp.path().join("Codex");
        let state = temp.path().join("state");
        for (electron_root, state_root) in [
            (Some(electron.clone()), None),
            (None, Some(state.clone())),
            (None, None),
        ] {
            let roots =
                multi_instance_user_data_roots_with(electron_root.clone(), state_root.clone());
            let dir = multi_instance_user_data_dir_with_root("relay-a", electron_root, state_root);
            assert!(
                roots.iter().any(|root| dir.starts_with(root) && dir != *root),
                "{dir:?} 不在 {roots:?} 之下"
            );
            // 主实例 userData 与多开根同级，不能被当成多开。
            assert!(roots.iter().all(|root| !electron.starts_with(root)), "{roots:?}");
        }
        assert!(
            multi_instance_user_data_roots_with(Some(electron.clone()), None)
                .contains(&temp.path().join("Codex-multi"))
        );
    }

    #[test]
    fn multi_instance_user_data_without_override_keeps_default_layout() {
        let expected = codex_plus_core::user_dirs::BaseDirs::new()
            .map(|dirs| {
                dirs.data_local_dir()
                    .join("CodexPlusPlus")
                    .join("multi")
                    .join("instance-a")
            })
            .unwrap_or_else(|| {
                codex_plus_core::paths::default_app_state_dir()
                    .join("user-data")
                    .join("instance-a")
            });
        assert_eq!(
            multi_instance_user_data_dir_with_root("instance-a", None, None),
            expected
        );
        assert_eq!(
            multi_instance_user_data_dir_with_root(
                "instance-a",
                Some(PathBuf::new()),
                Some(PathBuf::new())
            ),
            expected
        );
    }

    use super::*;

    #[test]
    fn skill_update_rejects_changed_paths() {
        let temp = tempfile::tempdir().unwrap();
        let base = codex_plus_core::skills::SkillsManager::new(
            temp.path().join("source"), temp.path().join("backups"),
            temp.path().join("state.json"), temp.path().join("home"),
        );
        let a = base.clone().with_agent_dirs(vec![("pencil".into(), temp.path().join("a/skills"))]);
        let b = base.clone().with_agent_dirs(vec![("pencil".into(), temp.path().join("b/skills"))]);
        assert!(check_skill_update_paths(&a, &a).is_ok());
        assert!(check_skill_update_paths(&a, &b).is_err());
        assert!(check_skill_update_paths(&a, &base).is_err());
    }

    #[test]
    fn skill_install_failure_message_preserves_the_error_chain() {
        let error = anyhow::anyhow!("root cause")
            .context("download context")
            .context("repository context");
        assert_eq!(
            skill_install_failure_message("update failed", &error),
            "update failed：repository context: download context: root cause"
        );
    }

    #[test]
    fn skill_repo_fallback_does_not_replace_an_existing_target() {
        let repo = codex_plus_core::skills::parse_repo_key("acme/kit@master").unwrap();
        let repos = [repo];
        assert!(skill_repo_target_conflicts(&repos, "acme/kit@master", None));
        assert!(skill_repo_target_conflicts(&repos, "acme/kit@master", Some("acme/kit@main")));
        assert!(!skill_repo_target_conflicts(&repos, "acme/kit@master", Some("acme/kit@master")));
        assert!(!skill_repo_target_conflicts(&repos, "acme/kit@main", None));
    }

    #[test]
    fn skill_catalog_downloads_do_not_replace_newer_or_invalidated_results() {
        let mut cache = RepoSkillCache::default();
        let repo_key = "acme/kit@main";
        let skill = |hash: &str| codex_plus_core::skills::RemoteSkill {
            id: "alpha".into(),
            name: "Alpha".into(),
            description: String::new(),
            repo_key: repo_key.into(),
            repo_path: "alpha".into(),
            content_hash: hash.into(),
        };

        let older = cache.snapshot(repo_key);
        let newer = cache.snapshot(repo_key);
        assert!(cache.publish_download(repo_key, &[skill("newer")], &newer));
        assert!(!cache.publish_download(repo_key, &[skill("older")], &older));
        assert_eq!(cache.entries[repo_key]["alpha"].content_hash, "newer");

        let stale = cache.snapshot(repo_key);
        cache.invalidate(repo_key);
        cache.entries.remove(repo_key);
        assert!(!cache.publish_download(repo_key, &[skill("deleted")], &stale));
        assert!(!cache.entries.contains_key(repo_key));
    }

    #[test]
    fn skill_catalog_partial_installs_preserve_other_paths_and_newer_results() {
        let mut cache = RepoSkillCache::default();
        let repo = "acme/kit@main";
        let skill = |id: &str, hash: &str| codex_plus_core::skills::RemoteSkill {
            id: id.into(), name: id.into(), description: String::new(),
            repo_key: repo.into(), repo_path: id.into(), content_hash: hash.into(),
        };
        let initial = cache.snapshot(repo);
        cache.publish_download(repo, &[skill("alpha", "old"), skill("beta", "old")], &initial);
        let refresh = cache.snapshot(repo);
        let alpha = cache.snapshot(repo);
        let beta = cache.snapshot(repo);
        assert!(cache.publish_installed_skill(&skill("beta", "new"), &beta));
        assert!(cache.publish_installed_skill(&skill("alpha", "new"), &alpha));
        assert_eq!(cache.entries[repo].len(), 2);
        assert!(cache.publish_download(repo, &[skill("alpha", "old"), skill("beta", "old")], &refresh));
        assert!(cache.entries[repo].values().all(|entry| entry.content_hash == "new"));
        assert!(!cache.publish_installed_skill(&skill("alpha", "stale"), &initial));
        cache.invalidate(repo);
        assert!(!cache.publish_installed_skill(&skill("alpha", "stale"), &alpha));
    }

    #[test]
    fn skill_catalog_older_success_is_kept_when_newer_request_fails() {
        let mut cache = RepoSkillCache::default();
        let repo_key = "acme/kit@main";
        let older = cache.snapshot(repo_key);
        let _failed = cache.snapshot(repo_key);
        let skill = codex_plus_core::skills::RemoteSkill {
            id: "alpha".into(),
            name: "Alpha".into(),
            description: String::new(),
            repo_key: repo_key.into(),
            repo_path: "alpha".into(),
            content_hash: "older".into(),
        };
        assert!(cache.publish_download(repo_key, &[skill], &older));
        assert_eq!(cache.entries[repo_key]["alpha"].content_hash, "older");
    }

    #[test]
    fn skills_payload_first_paint_only_lists_local_installations() {
        let temp = tempfile::tempdir().unwrap();
        let claude = temp.path().join("claude");
        let manager = codex_plus_core::skills::SkillsManager::new(
            temp.path().join("skills"),
            temp.path().join("backups"),
            temp.path().join("skills.json"),
            temp.path().join("home"),
        ).with_agent_dirs(vec![("claude".into(), claude.clone())]);
        let repo = codex_plus_core::skills::parse_repo_key("acme/kit@main").unwrap();
        manager.upsert_repo(repo.clone()).unwrap();
        let local = manager.linked_dir().join("local-only");
        std::fs::create_dir_all(&local).unwrap();
        std::fs::write(local.join("SKILL.md"), "---\nname: local-only\n---\n").unwrap();
        let other = claude.join("local-only");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("SKILL.md"), "---\nname: local-only\n---\nedit").unwrap();
        let first = skills_payload(&manager, None, Vec::new());
        assert!(first.inventory_ok && first.overview_only && !first.backups_ok);
        assert!(first.backups.is_empty());
        assert!(first.skills[0].enabled);
        let verified = skills_payload(&manager, Some(&[]), Vec::new());
        assert!(!verified.overview_only && verified.backups_ok);
        assert_eq!(first.skills[0].agents, ["codex", "claude"]);
        assert!(first.skills[0].conflict_kind.is_none());
        assert_eq!(verified.skills.len(), 2);
        assert!(verified.skills.iter().all(|s| s.conflict_kind.as_deref() == Some("different-copies")));
        assert!(first.repo_counts.is_empty() && first.repository_skills.is_empty());
        assert!(first.repos.iter().any(|item| item.key() == repo.key()));
        assert_eq!(first.skills.len(), 1);
        assert!(first.skills[0].installed);
        assert_eq!(first.skills[0].id, "local-only");
    }

    #[test]
    fn scoped_skills_payload_matches_local_id_and_includes_only_requested_backups_after_writes() {
        use std::fs;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let manager = codex_plus_core::skills::SkillsManager::new(
            root.join("skills"), root.join("backups"), root.join("skills.json"), root.join("home"),
        );
        let repo = codex_plus_core::skills::parse_repo_key("acme/kit@main").unwrap();
        let remote = vec![codex_plus_core::skills::RemoteSkill {
            id: "remote-id".into(), name: "alpha".into(), description: String::new(),
            repo_key: repo.key(), repo_path: "nested/alpha".into(), content_hash: "new".into(),
        }];
        let state = serde_json::json!({
            "repos": [repo],
            "installed": {"local-id": {"id":"local-id","repoKey":"acme/kit@main","repoPath":"nested/alpha","contentHash":"old"}}
        });
        fs::write(root.join("skills.json"), serde_json::to_vec(&state).unwrap()).unwrap();
        for dir in ["home/skills/other", "backups/local-id-123", "backups/other-124"] {
            fs::create_dir_all(root.join(dir)).unwrap();
            fs::write(root.join(dir).join("SKILL.md"), "content").unwrap();
        }
        let read = collect_skills_payload(&manager, Some(&remote), Vec::new(), Some("local-id"), false);
        assert!(read.inventory_ok && !read.overview_only && !read.backups_ok);
        assert!(read.backups.is_empty() && read.repository_skills.is_empty() && read.repo_counts.is_empty());
        assert_eq!(read.skills.len(), 1);
        assert_eq!(read.skills[0].id, "local-id");
        assert!(read.skills[0].update_available);
        assert_eq!(serde_json::to_value(&read).unwrap()["scopedId"], "local-id");
        let write = collect_skills_payload(&manager, Some(&remote), Vec::new(), Some("local-id"), true);
        assert!(write.backups_ok);
        assert_eq!(write.backups.len(), 1);
        assert_eq!(write.backups[0].id, "local-id-123");
        assert_eq!(write.skills, read.skills);
        let full = skills_payload(&manager, Some(&remote), Vec::new());
        assert_eq!(full.backups.len(), 2);
        assert_eq!(full.repository_skills, read.skills);
        assert!(serde_json::to_value(&full).unwrap().get("scopedId").is_none());
    }

    #[test]
    fn cached_skill_catalog_preserves_a_location_binding_across_independent_installs() {
        use codex_plus_core::skills::{parse_repo_key, RemoteSkill, SkillsManager};
        use std::fs;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let manager = SkillsManager::new(
            root.join("skills"), root.join("backups"), root.join("skills.json"), root.join("home"),
        ).with_agent_dirs(vec![("claude".into(), root.join("claude"))]);
        let repo = parse_repo_key("acme/kit@main").unwrap();
        let original = manager.linked_dir().join("alpha");
        for (dir, version) in [(&original, "2"), (&root.join("claude/alpha"), "1")] {
            fs::create_dir_all(dir).unwrap();
            fs::write(dir.join("SKILL.md"), format!("---\nname: alpha\n---\n{version}")).unwrap();
        }
        let state = serde_json::json!({
            "repos": [repo],
            "installed": {"alpha": {"id":"alpha","repoKey":repo.key(),"repoPath":"nested/alpha",
                "originalDir": original, "installChannel":"local","updateOwner":"in_place","contentHash":"old"}}
        });
        fs::write(root.join("skills.json"), serde_json::to_vec(&state).unwrap()).unwrap();
        let remote = ["alpha", "other"].map(|id| RemoteSkill {
            id: id.into(), name: id.into(), description: "published".into(),
            repo_key: repo.key(), repo_path: format!("nested/{id}"), content_hash: "new".into(),
        });
        let full = skills_payload(&manager, Some(&remote), Vec::new());
        assert!(full.inventory_ok);
        assert_eq!(full.skills.iter().filter(|s| s.id == "alpha").count(), 2);
        assert_eq!(full.repository_skills.len(), 2);
        let first = &full.repository_skills[0];
        assert_eq!(first.repo_key, repo.key());
        assert_eq!(first.description, "published");
        assert!(first.installed && first.locations[0].update_available);
        assert_eq!(first.agents, ["codex"]);
        assert!(!full.repository_skills[1].installed);
    }

    #[test]
    fn skills_payload_hides_disabled_repository_catalog() {
        let temp = tempfile::tempdir().unwrap();
        let manager = codex_plus_core::skills::SkillsManager::new(
            temp.path().join("skills"),
            temp.path().join("backups"),
            temp.path().join("skills.json"),
            temp.path().join("home"),
        );
        let mut repo = codex_plus_core::skills::parse_repo_key("acme/kit@main").unwrap();
        let remote = vec![codex_plus_core::skills::RemoteSkill {
            id: "alpha".to_string(),
            name: "alpha".to_string(),
            description: String::new(),
            repo_key: repo.key(),
            repo_path: "alpha".to_string(),
            content_hash: "v1".to_string(),
        }];
        manager.upsert_repo(repo.clone()).unwrap();
        assert_eq!(
            skills_payload(&manager, Some(&remote), Vec::new()).skills.len(),
            1
        );
        repo.enabled = false;
        manager.upsert_repo(repo).unwrap();
        assert!(
            skills_payload(&manager, Some(&remote), Vec::new())
                .skills
                .is_empty()
        );
    }

    #[test]
    fn skills_payload_distinguishes_local_read_errors_from_repository_errors() {
        let temp = tempfile::tempdir().unwrap();
        let state_path = temp.path().join("skills.json");
        let manager = codex_plus_core::skills::SkillsManager::new(
            temp.path().join("skills"),
            temp.path().join("backups"),
            &state_path,
            temp.path().join("home"),
        );
        let partial = skills_payload(&manager, Some(&[]), vec!["仓库读取失败".into()]);
        assert!(partial.inventory_ok);
        assert!(partial.backups_ok);
        assert!(partial.skills.is_empty());

        std::fs::write(state_path, "{invalid").unwrap();
        let failed = skills_payload(&manager, None, Vec::new());
        assert!(!failed.inventory_ok);
        assert!(!failed.backups_ok);
        assert!(!failed.repo_errors.is_empty());
    }

    #[test]
    fn optional_skill_payload_keeps_the_existing_flattened_response() {
        let temp = tempfile::tempdir().unwrap();
        let manager = codex_plus_core::skills::SkillsManager::new(
            temp.path().join("skills"),
            temp.path().join("backups"),
            temp.path().join("skills.json"),
            temp.path().join("home"),
        );
        let full = serde_json::to_value(ok("done", Some(skills_payload(&manager, Some(&[]), Vec::new())))).unwrap();
        assert_eq!(full["status"], "ok");
        assert!(full["skills"].is_array());
        assert_eq!(full["inventoryOk"], true);
        assert!(full.get("payload").is_none());

        let light = serde_json::to_value(ok("done", None::<SkillsPayload>)).unwrap();
        assert_eq!(light, serde_json::json!({ "status": "ok", "message": "done" }));
    }

    /// 进程级全局状态的测试锁。
    ///
    /// 不止保护 `CODEX_HOME`：`paths::set_settings_path_for_tests`、
    /// `GROK_HOME` 同样是进程级的，两个测试并行跑就会互相把对方的值冲掉
    /// （表现为「单独跑过、全量跑挂」）。凡是动这几样的测试都必须先拿这把锁。
    static GLOBAL_STATE_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn lock_codex_home_for_test() -> std::sync::MutexGuard<'static, ()> {
        GLOBAL_STATE_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    #[test]
    fn reset_settings_uses_the_existing_revision_and_preserves_unreadable_data() {
        let _guard = lock_codex_home_for_test();
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("settings.json");
        struct Restore(Option<std::path::PathBuf>);
        impl Drop for Restore {
            fn drop(&mut self) {
                codex_plus_core::paths::set_settings_path_for_tests(self.0.take());
            }
        }
        let _restore = Restore(codex_plus_core::paths::set_settings_path_for_tests(Some(
            path.clone(),
        )));
        let store = SettingsStore::default();
        let previous = store
            .save_versioned(&BackendSettings {
                enhancements_enabled: false,
                ..BackendSettings::default()
            })
            .unwrap();

        let result = super::reset_settings();
        assert_eq!(result.status, "ok", "{}", result.message);
        let saved = store.load().unwrap();
        assert!(saved.enhancements_enabled);
        assert_ne!(saved.settings_revision, previous);
        assert_eq!(result.payload.revision, saved.settings_revision);

        fs::write(&path, b"{").unwrap();
        assert_eq!(super::reset_settings().status, "failed");
        assert_eq!(fs::read(path).unwrap(), b"{");
    }

    #[test]
    fn native_browser_diagnostics_keeps_connection_independent_from_patch_status() {
        let result = NativeBrowserDiagnostics {
            compatibility: codex_plus_core::native_browser::BrowserStatus {
                state: "runtime_unverified".into(),
                detail: "Legacy runtime mismatch".into(),
            },
            connection: codex_plus_core::native_browser_connection::ConnectionStatus {
                state: "available".into(),
                failed_checks: 0,
                browsers: vec![
                    codex_plus_core::native_browser_connection::ConnectedBrowser {
                        family: "edge".into(),
                        header_enabled: Some(true),
                        recognized: true,
                    },
                ],
            },
        };
        let json = serde_json::to_value(result).unwrap();
        assert_eq!(json["compatibility"]["state"], "runtime_unverified");
        assert_eq!(json["connection"]["state"], "available");
        assert_eq!(json["connection"]["browsers"][0]["headerEnabled"], true);
        assert_eq!(json["connection"]["failedChecks"], 0);
    }

    #[test]
    fn requested_launch_status_identifies_the_current_request() {
        let request = LaunchRequest {
            app_path: "C:/Program Files/Codex".to_string(),
            debug_port: 9333,
            helper_port: 57322,
            sync_active_relay: false,
        };

        let status = requested_launch_status(&request, "starting", "starting", 12345);

        assert_eq!(status.status, "starting");
        assert_eq!(status.message, "starting");
        assert_eq!(status.started_at_ms, 12345);
        assert_eq!(status.debug_port, Some(9333));
        assert_eq!(status.helper_port, Some(57322));
        assert_eq!(status.codex_app.as_deref(), Some("C:/Program Files/Codex"));
    }

    #[test]
    fn repeated_activation_returns_the_current_session_identity_and_actual_ports() {
        let request = launch_request(false);
        let current = LaunchStatus {
            status: "running".into(),
            started_at_ms: 123,
            debug_port: Some(9333),
            helper_port: Some(57322),
            ..LaunchStatus::default()
        };
        assert_eq!(
            launch_identity_from_status(&request, 456, Some(&current)),
            (9333, 57322, 123)
        );
        let starting = LaunchStatus {
            status: "starting".into(),
            ..current
        };
        assert_eq!(
            launch_identity_from_status(&request, 456, Some(&starting)),
            (request.debug_port, request.helper_port, 456)
        );
    }

    #[test]
    fn requested_launch_status_omits_an_unresolved_app_path() {
        let request = LaunchRequest {
            app_path: "  ".to_string(),
            debug_port: 9229,
            helper_port: 57321,
            sync_active_relay: false,
        };

        let status = requested_launch_status(&request, "starting", "starting", 1);

        assert_eq!(status.codex_app, None);
    }

    /// issue #2403：停止阶段要给出可判断的中间态（phase + progress），
    /// 否则十几秒的阻塞等待在界面上和「卡死」无法区分。
    #[test]
    fn stopping_status_carries_phase_and_progress() {
        let request = launch_request(false);

        let status = requested_launch_status_with_phase(
            &request,
            "stopping",
            "正在停止旧实例",
            12345,
            "restart_stopping",
            10,
        );

        assert_eq!(status.status, "stopping");
        assert_eq!(status.phase.as_deref(), Some("restart_stopping"));
        assert_eq!(status.progress, Some(10));
        // 中间态仍要带上请求标识，供「最近启动」判断是否属于本次重启。
        assert_eq!(status.started_at_ms, 12345);
        assert_eq!(status.debug_port, Some(request.debug_port));
        assert_eq!(status.helper_port, Some(request.helper_port));
    }

    /// 进度百分比必须收敛到 0~100，越界值不能写进状态文件。
    #[test]
    fn stop_failure_restores_previous_status_or_clears_stopping_without_overwriting_newer_state() {
        let temp = tempfile::tempdir().unwrap();
        let store = StatusStore::new(temp.path().join("latest-status.json"));
        let request = launch_request(false);
        let running = requested_launch_status(&request, "running", "ready", 1);
        for phase in ["restart_stopping", "user_stopping"] {
            let stopping = requested_launch_status_with_phase(
                &request, "stopping", "stopping", 2, phase, 10,
            );
            store.save_latest(&stopping).unwrap();
            recover_stopping_status(&store, &stopping, Some(running.clone()), "stop failed");
            assert_eq!(store.load_latest().unwrap().unwrap(), running);
            for previous in [None, Some(stopping.clone())] {
                store.save_latest(&stopping).unwrap();
                recover_stopping_status(&store, &stopping, previous, "stop failed");
                let saved = store.load_latest().unwrap().unwrap();
                assert_eq!(saved.status, "failed");
                assert_eq!(saved.message, "stop failed");
                assert_eq!((saved.phase, saved.progress), (None, None));
            }
            let newer = LaunchStatus {
                started_at_ms: 3,
                ..stopping.clone()
            };
            store.save_latest(&newer).unwrap();
            recover_stopping_status(&store, &stopping, Some(running.clone()), "stop failed");
            assert_eq!(store.load_latest().unwrap().unwrap(), newer);
        }
    }

    #[test]
    fn stopping_status_clamps_progress() {
        let request = launch_request(false);

        let status =
            requested_launch_status_with_phase(&request, "stopping", "msg", 1, "phase", 250);

        assert_eq!(status.progress, Some(100));
    }

    /// 普通启动状态不带阶段信息，保持既有行为（进度字段为 None）。
    #[test]
    fn plain_launch_status_has_no_phase() {
        let status = requested_launch_status(&launch_request(false), "starting", "starting", 1);

        assert_eq!(status.phase, None);
        assert_eq!(status.progress, None);
    }

    /// issue #618：live config.toml 有语法错误时必须被判成「可降级」，而不是让
    /// 整条供应商切换流程失败。缺失文件等同于空文件，同样不阻断。
    #[test]
    fn live_config_backfill_blocking_error_only_flags_unparseable_toml() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();

        // 文件不存在（全新安装）→ 不阻断。
        assert_eq!(live_config_backfill_blocking_error(home), None);

        // 空文件 / 只有空白 → 不阻断。
        std::fs::write(home.join("config.toml"), "  \n").unwrap();
        assert_eq!(live_config_backfill_blocking_error(home), None);

        // 正常 TOML → 不阻断。
        std::fs::write(
            home.join("config.toml"),
            "model_provider = \"custom\"\n\n[model_providers.custom]\nbase_url = \"https://relay.example/v1\"\n",
        )
        .unwrap();
        assert_eq!(live_config_backfill_blocking_error(home), None);

        // 手写坏掉的 TOML（未闭合数组）→ 必须阻断并带上位置信息。
        std::fs::write(
            home.join("config.toml"),
            "model_provider = \"custom\"\nmodel_list = [\"a\", \n",
        )
        .unwrap();
        let error = live_config_backfill_blocking_error(home)
            .expect("unparseable live config must be reported as blocking");
        assert!(!error.is_empty(), "error detail must not be empty");
    }

    /// 重复表头/重复根键属于 core 归一层能修好的形态，预检不能误报成语法错误——
    /// 否则 #618 的降级路径会吃掉本来能成功的回填。
    #[test]
    fn live_config_backfill_blocking_error_tolerates_duplicate_tables_and_root_keys() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(
            temp.path().join("config.toml"),
            "\
model = \"a\"
model = \"b\"

[mcp_servers.node_repl]
command = \"node\"

[mcp_servers.node_repl]
cwd = \"/tmp\"
",
        )
        .unwrap();

        assert_eq!(live_config_backfill_blocking_error(temp.path()), None);
    }

    /// 预检必须与 core 的读取路径同样剥掉 BOM，否则带 BOM 的正常文件会被误判。
    #[test]
    fn live_config_backfill_blocking_error_ignores_utf8_bom() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(
            temp.path().join("config.toml"),
            "\u{feff}model_provider = \"openai\"\n",
        )
        .unwrap();

        assert_eq!(live_config_backfill_blocking_error(temp.path()), None);
    }

    #[test]
    fn provider_switch_state_helpers_restore_only_safe_state() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("codex-home");
        std::fs::create_dir(&home).unwrap();
        let state_path = home.join(".codex-global-state.json");
        std::fs::write(
            &state_path,
            json!({
                "electron-saved-workspace-roots": ["C:/work/app"],
                "thread-writable-roots": {"thread-1": ["C:/work/app"]},
                "electron-persisted-atom-state": {
                    "default-service-tier": "priority",
                    "electron:onboarding-workspace-autolaunch-applied": true,
                    "heartbeat-thread-permissions-by-id": {"thread-1": "do-not-copy"},
                    "prompt-history": ["do-not-copy"]
                },
                "provider-token-cache": "do-not-copy"
            })
            .to_string(),
        )
        .unwrap();

        prepare_codex_app_state_before_provider_switch(&home, "test.before");
        std::fs::write(
            &state_path,
            json!({"electron-saved-workspace-roots": ["D:/fresh/app"]}).to_string(),
        )
        .unwrap();
        finish_codex_app_state_after_provider_switch(&home, "test.after");

        let state: Value =
            serde_json::from_str(&std::fs::read_to_string(&state_path).unwrap()).unwrap();
        assert_eq!(
            state["electron-saved-workspace-roots"],
            json!(["D:\\fresh\\app", "C:\\work\\app"])
        );
        assert_eq!(
            state["thread-writable-roots"]["thread-1"],
            json!(["C:/work/app"])
        );
        assert_eq!(
            state["electron-persisted-atom-state"]["default-service-tier"],
            "priority"
        );
        assert_eq!(
            state["electron-persisted-atom-state"]["electron:onboarding-workspace-autolaunch-applied"],
            true
        );
        assert!(state.get("provider-token-cache").is_none());
        assert!(
            state["electron-persisted-atom-state"]
                .get("heartbeat-thread-permissions-by-id")
                .is_none()
        );
        assert!(
            state["electron-persisted-atom-state"]
                .get("prompt-history")
                .is_none()
        );
    }

    #[test]
    fn backend_version_returns_structured_payload() {
        let result = backend_version();

        assert_eq!(result.status, "ok");
        assert!(!result.payload.version.is_empty());
    }

    fn provider_sync_result_for_test(
        status: codex_plus_data::ProviderSyncStatus,
        message: &str,
    ) -> codex_plus_data::ProviderSyncResult {
        codex_plus_data::ProviderSyncResult {
            status,
            message: message.to_string(),
            target_provider: "custom".to_string(),
            backup_dir: None,
            changed_session_files: 0,
            skipped_locked_rollout_files: Vec::new(),
            sqlite_rows_updated: 0,
            sqlite_provider_rows_updated: 0,
            sqlite_user_event_rows_updated: 0,
            sqlite_cwd_rows_updated: 0,
            sqlite_catalog_rows_inserted: 0,
            sqlite_catalog_rows_removed: 0,
            updated_workspace_roots: 0,
            encrypted_content_warning: None,
            repair_audit: codex_plus_data::ProviderSyncAudit::default(),
            recovery_journal_path: None,
            recovery_errors: Vec::new(),
            database_outcomes: Vec::new(),
        }
    }

    #[test]
    fn partial_provider_sync_exposes_residual_counts_and_recovery_path() {
        let mut sync = provider_sync_result_for_test(
            codex_plus_data::ProviderSyncStatus::PartialFailure,
            "concurrent update preserved",
        );
        sync.backup_dir = Some(PathBuf::from("/artificial/operation-1"));
        sync.recovery_journal_path = Some(PathBuf::from(
            "/artificial/operation-1/recovery-journal.json",
        ));
        sync.sqlite_rows_updated = 3;
        sync.recovery_errors = vec!["人工冲突".into()];
        let result = provider_sync_command_result(sync);
        assert_eq!(result.status, "failed");
        assert!(result.message.contains("部分失败"));
        assert_eq!(result.payload["sqliteRowsUpdated"], 3);
        assert_eq!(result.payload["operationId"], "operation-1");
        assert_eq!(
            result.payload["recoveryJournalPath"],
            "/artificial/operation-1/recovery-journal.json"
        );
    }

    #[test]
    fn settings_backup_rejects_unrelated_or_unsupported_json_and_accepts_legacy_shapes() {
        let temp = tempfile::tempdir().unwrap();
        let input = temp.path().join("backup.json");
        for document in [
            json!({}), json!({"mcpServers":{}}), json!({"settings":{"theme":"dark"}}),
            json!({"relayProfiles":[]}), json!({"relayProfiles":[{}]}),
            json!({"schema":2, "settings":BackendSettings::default()}),
            json!({"schema":"1", "settings":BackendSettings::default()}),
            json!({"schema":1,"settings":{"mcpServers":{}}}),
            json!({"schema":1, "relayBaseUrl":"", "relayApiKey":""}),
        ] {
            fs::write(&input, document.to_string()).unwrap();
            assert!(read_settings_backup(&input).is_err());
        }
        for document in [
            json!({"relayBaseUrl":"https://example.invalid", "relayApiKey":""}),
            json!({"relayProfiles":[{"id":"demo","name":"Demo"}]}),
            json!({"settings":{"enhancementsEnabled":false,"codexAppAutoTakeover":false}}),
        ] {
            fs::write(&input, document.to_string()).unwrap();
            read_settings_backup(&input).unwrap();
        }
    }

    #[test]
    fn settings_backup_round_trips_above_eight_mib_and_checks_both_size_limits() {
        let temp = tempfile::tempdir().unwrap();
        let input = temp.path().join("backup.json");
        let mut settings = BackendSettings::default();
        settings.relay_common_config_contents = format!("# {}\n", "x".repeat(4 * 1024 * 1024));
        let backup = encode_settings_backup(settings.clone()).unwrap();
        assert!(backup.len() > 8 * 1024 * 1024);
        fs::write(&input, backup).unwrap();
        let (loaded, _) = read_settings_backup(&input).unwrap();
        let store = SettingsStore::new(temp.path().join("local.json"));
        store.save(&loaded).unwrap();
        assert_eq!(store.load().unwrap().relay_common_config_contents.len(), settings.relay_common_config_contents.len());

        let boundary_path = temp.path().join("boundary.json");
        let boundary_store = SettingsStore::new(boundary_path.clone());
        boundary_store.save(&BackendSettings::default()).unwrap();
        let mut boundary = boundary_store.load().unwrap();
        let base = fs::metadata(&boundary_path).unwrap().len() as usize;
        boundary.ccs_db_path = "a".repeat(codex_plus_core::settings::MAX_SETTINGS_FILE_BYTES - base);
        let bytes = encode_settings_backup(boundary.clone()).unwrap();
        fs::write(&input, bytes).unwrap();
        let (mut loaded, _) = read_settings_backup(&input).unwrap();
        assert!(loaded.settings_revision.is_empty());
        loaded.settings_revision = boundary_store.revision().unwrap();
        boundary_store.validate_save(&loaded).unwrap();
        boundary_store.save(&loaded).unwrap();
        assert_eq!(fs::metadata(&boundary_path).unwrap().len() as usize, codex_plus_core::settings::MAX_SETTINGS_FILE_BYTES);
        encode_settings_backup(boundary_store.load().unwrap()).unwrap();
        boundary.ccs_db_path.push('b');
        assert!(encode_settings_backup(boundary).is_err());
        fs::File::create(&input).unwrap().set_len(MAX_SETTINGS_BACKUP_BYTES as u64 + 1).unwrap();
        assert!(read_settings_backup(&input).unwrap_err().to_string().contains("上限"));
    }

    #[test]
    fn manager_manual_app_path_rejects_invalid_input_without_clearing_previous_path() {
        let _guard = lock_codex_home_for_test();
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("settings.json");
        let previous = codex_plus_core::paths::set_settings_path_for_tests(Some(path.clone()));
        let store = SettingsStore::default();
        let app = temp.path().join("Codex.app");
        fs::create_dir(&app).unwrap();
        let initial = BackendSettings { codex_app_path: app.to_string_lossy().into_owned(), ..BackendSettings::default() };
        store.save(&initial).unwrap();
        let before = fs::read(&path).unwrap();
        let mut request = store.load().unwrap();
        request.codex_app_path = temp.path().join("missing.app").to_string_lossy().into_owned();
        let failed = save_settings_impl(request, None, Some(true));
        let after = fs::read(&path).unwrap();
        let mut clear = store.load().unwrap();
        clear.codex_app_path.clear();
        let cleared = save_settings_impl(clear, None, Some(true));
        let saved = store.load().unwrap();
        codex_plus_core::paths::set_settings_path_for_tests(previous);
        assert_eq!(failed.status, "failed");
        assert_eq!(before, after);
        assert_eq!(cleared.status, "ok", "{}", cleared.message);
        assert!(saved.codex_app_path.is_empty());
    }

    #[test]
    fn manager_imports_session_source_rules_only_at_preview_revision() {
        let _guard = lock_codex_home_for_test();
        let temp = tempfile::tempdir().unwrap();
        let previous = codex_plus_core::paths::set_settings_path_for_tests(
            Some(temp.path().join("settings.json")),
        );
        let store = SettingsStore::default();
        let input = temp.path().join("import.json");
        let rules = vec![session_source_test_rule()];
        let mut foreign = session_retention_test_policy();
        foreign.enabled = false;
        fs::write(&input, json!({"settings": {"sessionSourceRules": rules,
            "sessionRetentionPolicies": [foreign],
            "enhancementsEnabled": false, "codexAppAutoTakeover": false}}).to_string()).unwrap();
        let preview = || preview_import_settings_inner(input.to_string_lossy().into_owned()).payload;
        let initial = preview();
        let saved = save_imported_settings_impl(initial.settings, initial.revision);
        let loaded = store.load().unwrap();
        let stale = preview();
        store.update(json!({"sessionSourceRules": []})).unwrap();
        let conflict = save_imported_settings_impl(stale.settings, stale.revision);
        let latest = store.load().unwrap();
        codex_plus_core::paths::set_settings_path_for_tests(previous);
        assert_eq!(saved.status, "ok", "{}", saved.message);
        assert_eq!(loaded.session_source_rules, rules);
        assert!(loaded.session_retention_policies.is_empty());
        assert!(conflict.message.contains("revision_conflict"));
        assert!(latest.session_source_rules.is_empty());
    }

    #[test]
    fn manager_stale_save_returns_latest_snapshot_without_overwriting_patch() {
        let _guard = lock_codex_home_for_test();
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("settings.json");
        let previous = codex_plus_core::paths::set_settings_path_for_tests(Some(path));
        let store = SettingsStore::default();
        store
            .save(&BackendSettings {
                enhancements_enabled: false,
                ..BackendSettings::default()
            })
            .unwrap();
        let stale = store.load().unwrap();
        let revision = stale.settings_revision.clone();
        store.update(json!({"providerSyncEnabled":true})).unwrap();
        let current_revision = store.revision().unwrap();
        let result = save_settings_impl(stale, Some(revision), None);
        codex_plus_core::paths::set_settings_path_for_tests(previous);
        assert_eq!(result.status, "failed");
        assert!(result.message.contains("revision_conflict"));
        assert!(result.payload.settings.provider_sync_enabled);
        assert_eq!(result.payload.revision, current_revision);
    }

    #[test]
    fn mcp_json_import_keeps_failed_batches_out_of_the_candidate_settings() {
        let original = "[mcp_servers.kept]\ncommand = 'existing'\n";
        let import = |json: &str| {
            import_mcp_servers_json(McpImportRequest {
                settings: BackendSettings {
                    relay_context_config_contents: original.into(),
                    ..BackendSettings::default()
                },
                json: json.into(),
            })
        };
        for invalid in [
            "{",
            r#"{"bad":{"command":"invalid","disabled":"yes"}}"#,
            r#"{"mcpServers":{"one":{"command":"valid"}," ":{"command":"invalid"}}}"#,
            r#"{"mcpServers":{" one ":{"command":"first"},"one":{"command":"second"}}}"#,
            r#"{"events":{"type":"sse","url":"https://example.invalid/events"}}"#,
        ] {
            assert_eq!(preview_mcp_servers_json(invalid.into()).status, "failed");
            let result = import(invalid);
            assert_eq!(result.status, "failed");
            assert!(!result.message.contains("已导入"));
            assert_eq!(
                result.payload.settings.relay_context_config_contents,
                original
            );
        }
        let mixed = r#"{"mcpServers":{
            "one":{"command":"valid","disabled_tools":["write"]},
            "events":{"type":"sse","url":"https://example.invalid/events"}
        }}"#;
        let preview = preview_mcp_servers_json(mixed.into());
        assert_eq!(preview.status, "ok");
        assert_eq!(preview.payload.entries.len(), 1);
        assert_eq!(preview.payload.entries[0].id, "one");
        assert!(preview.payload.warnings.iter().any(|text| text.contains("SSE")));
        let staged = import(mixed);
        assert_eq!(staged.status, "ok");
        let contents = staged.payload.settings.relay_context_config_contents;
        let doc = contents.parse::<toml_edit::DocumentMut>().unwrap();
        assert!(doc["mcp_servers"].get("events").is_none());
        assert_eq!(
            doc["mcp_servers"]["kept"]["command"].as_str(),
            Some("existing")
        );
        assert_eq!(
            doc["mcp_servers"]["one"]["disabled_tools"][0].as_str(),
            Some("write")
        );
    }

    #[test]
    fn toggling_a_plugin_edits_only_the_root_switch_in_each_config() {
        let _guard = lock_codex_home_for_test();
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("codex-home");
        fs::create_dir(&home).unwrap();
        struct Restore(Option<std::ffi::OsString>, Option<std::path::PathBuf>);
        impl Drop for Restore {
            fn drop(&mut self) {
                codex_plus_core::paths::set_settings_path_for_tests(self.1.take());
                restore_codex_home(self.0.take());
            }
        }
        let _restore = Restore(
            std::env::var_os("CODEX_HOME"),
            codex_plus_core::paths::set_settings_path_for_tests(Some(
                temp.path().join("settings.json"),
            )),
        );
        unsafe { std::env::set_var("CODEX_HOME", &home) };
        let live = home.join("config.toml");
        let common = r#"[plugins."notes@demo"]
enabled = true # switch
description = """
enabled = false
"""
[plugins."notes@demo".tools.search]
enabled = false # keep
"#;
        fs::write(
            &live,
            common
                .replace("true # switch", "false # live")
                .replace("# keep", "# live only"),
        )
        .unwrap();
        let store = SettingsStore::default();
        store
            .save(&BackendSettings {
                enhancements_enabled: false,
                codex_app_auto_takeover: false,
                relay_context_config_contents: common.into(),
                ..BackendSettings::default()
            })
            .unwrap();

        for enabled in [true, false] {
            let request = serde_json::from_value(json!({
                "settings": store.load().unwrap(), "kind": "plugin", "id": "notes@demo",
                "tomlBody": "enabled = false", "toggleOnly": true, "enabled": enabled, "createOnly": false,
            })).unwrap();
            let result = apply_context_entry_blocking(request);
            assert_eq!(result.status, "ok", "{}", result.message);
            assert_eq!(
                result.payload.live_entries.unwrap().plugins[0].enabled,
                enabled
            );
            for (text, comment) in [
                (
                    store.load().unwrap().relay_context_config_contents,
                    "# keep",
                ),
                (fs::read_to_string(&live).unwrap(), "# live only"),
            ] {
                let doc = text.parse::<toml_edit::DocumentMut>().unwrap();
                let plugin = &doc["plugins"]["notes@demo"];
                assert_eq!(plugin["enabled"].as_bool(), Some(enabled));
                assert_eq!(plugin["tools"]["search"]["enabled"].as_bool(), Some(false));
                assert_eq!(plugin["description"].as_str(), Some("enabled = false\n"));
                assert!(text.contains(comment));
            }
        }
    }

    #[test]
    fn toggling_an_mcp_server_preserves_tools_and_never_syncs_a_rejected_save() {
        let _guard = lock_codex_home_for_test();
        let temp = tempfile::tempdir().unwrap();
        let codex_home = temp.path().join("codex-home");
        fs::create_dir_all(&codex_home).unwrap();
        let live = codex_home.join("config.toml");
        let common = "[mcp_servers.one]\ncommand = 'kept'\n[mcp_servers.one.tools.search]\nenabled = false # keep\ndisabled = true\n";
        fs::write(&live, common).unwrap();
        struct RestorePaths(Option<std::ffi::OsString>, Option<std::path::PathBuf>);
        impl Drop for RestorePaths {
            fn drop(&mut self) {
                codex_plus_core::paths::set_settings_path_for_tests(self.1.take());
                match self.0.take() {
                    Some(value) => unsafe { std::env::set_var("CODEX_HOME", value) },
                    None => unsafe { std::env::remove_var("CODEX_HOME") },
                }
            }
        }
        let _restore = RestorePaths(
            std::env::var_os("CODEX_HOME"),
            codex_plus_core::paths::set_settings_path_for_tests(Some(
                temp.path().join("settings.json"),
            )),
        );
        unsafe { std::env::set_var("CODEX_HOME", &codex_home) };
        let store = SettingsStore::default();
        store
            .save(&BackendSettings {
                enhancements_enabled: false,
                codex_app_auto_takeover: false,
                relay_context_config_contents: common.into(),
                ..BackendSettings::default()
            })
            .unwrap();
        let toggle = |settings, enabled| {
            apply_context_entry_blocking(ApplyContextEntryRequest {
                settings,
                kind: "mcp".into(),
                id: "one".into(),
                toml_body: Some("command = 'stale'".into()),
                enabled: Some(enabled),
                toggle_only: true,
                create_only: false,
            })
        };
        let initial = store.load().unwrap();
        assert_eq!(toggle(initial.clone(), false).status, "ok");
        let off = fs::read_to_string(&live).unwrap();
        assert!(!off.contains("command ="));
        let late = sync_live_context_entries_blocking(
            ContextSettingsRequest { settings: initial.clone() }, None,
        );
        assert_eq!(late.status, "failed");
        assert_eq!(fs::read_to_string(&live).unwrap(), off);
        let conflict = toggle(initial, true);
        assert_eq!(conflict.status, "failed");
        assert!(conflict.payload.saved.is_none());
        assert_eq!(fs::read_to_string(&live).unwrap(), off);
        assert_eq!(toggle(store.load().unwrap(), true).status, "ok");
        for text in [
            store.load().unwrap().relay_context_config_contents,
            fs::read_to_string(&live).unwrap(),
        ] {
            let doc = text.parse::<toml_edit::DocumentMut>().unwrap();
            let server = &doc["mcp_servers"]["one"];
            assert_eq!(server["command"].as_str(), Some("kept"));
            assert_eq!(server["enabled"].as_bool(), Some(true));
            assert_eq!(server["tools"]["search"]["enabled"].as_bool(), Some(false));
            assert_eq!(server["tools"]["search"]["disabled"].as_bool(), Some(true));
            assert!(text.contains("# keep"));
        }
    }

    #[test]
    fn mcp_new_entries_require_absence_in_both_files_and_live_read_errors_are_visible() {
        let _guard = lock_codex_home_for_test();
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("codex-home");
        fs::create_dir_all(&home).unwrap();
        let live = home.join("config.toml");
        struct Restore(Option<std::ffi::OsString>, Option<std::path::PathBuf>);
        impl Drop for Restore {
            fn drop(&mut self) {
                codex_plus_core::paths::set_settings_path_for_tests(self.1.take());
                restore_codex_home(self.0.take());
            }
        }
        let _restore = Restore(
            std::env::var_os("CODEX_HOME"),
            codex_plus_core::paths::set_settings_path_for_tests(Some(
                temp.path().join("settings.json"),
            )),
        );
        unsafe { std::env::set_var("CODEX_HOME", &home) };
        let store = SettingsStore::default();
        assert_eq!(read_live_context_entries().status, "ok");
        fs::write(&live, [0xff]).unwrap();
        let read = read_live_context_entries();
        assert_eq!(read.status, "failed");
        assert!(read.message.contains("config.toml"));
        let create = |id: &str| {
            apply_context_entry_blocking(ApplyContextEntryRequest {
                settings: store.load().unwrap(),
                kind: "mcp".into(),
                id: id.into(),
                toml_body: Some("command = 'new'".into()),
                enabled: Some(true),
                toggle_only: false,
                create_only: true,
            })
        };
        assert_eq!(create("one").status, "failed");
        assert_eq!(fs::read(&live).unwrap(), [0xff]);
        let original = "mcp_servers = { one = { command = 'local' } }\n";
        fs::write(&live, original).unwrap();
        let common = list_context_entries(
            serde_json::from_value(json!({
                "settings": { "relayContextConfigContents": original }
            }))
            .unwrap(),
        );
        assert_eq!(common.status, "ok");
        assert_eq!(common.payload.entries.mcp_servers[0].id, "one");
        assert_eq!(
            read_live_context_entries().payload.entries.mcp_servers[0].id,
            "one"
        );
        assert_eq!(create("one").status, "failed");
        assert_eq!(fs::read_to_string(&live).unwrap(), original);
        assert!(!temp.path().join("settings.json").exists());
        let mut settings = store.load().unwrap();
        let stale = settings.clone();
        settings.relay_context_config_contents =
            "[mcp_servers]\ntwo = { command = 'common', enabled = false }\n".into();
        store.save(&settings).unwrap();
        assert!(create_context_entry(&stale, "mcp", "three", "command='new'").is_err());
        assert_eq!(create("two").status, "failed");
        assert_eq!(fs::read_to_string(&live).unwrap(), original);
        let added = create("three");
        assert_eq!(added.status, "ok", "{}", added.message);
        let saved = store
            .load()
            .unwrap()
            .relay_context_config_contents
            .parse::<toml_edit::DocumentMut>()
            .unwrap();
        let current = fs::read_to_string(&live)
            .unwrap()
            .parse::<toml_edit::DocumentMut>()
            .unwrap();
        assert_eq!(
            saved["mcp_servers"]["two"]["command"].as_str(),
            Some("common")
        );
        assert_eq!(
            current["mcp_servers"]["one"]["command"].as_str(),
            Some("local")
        );
        for doc in [saved, current] {
            assert_eq!(doc["mcp_servers"]["three"]["command"].as_str(), Some("new"));
        }
    }

    /// #3923：删掉的 MCP 要从 live config.toml 和各供应商配置里一起消失，用户自己写的其它条目不动。
    #[test]
    fn deleting_an_mcp_server_removes_it_from_the_live_codex_config() {
        let _guard = lock_codex_home_for_test();
        let temp = tempfile::tempdir().unwrap();
        let codex_home = temp.path().join("codex-home");
        fs::create_dir_all(&codex_home).unwrap();
        let live = codex_home.join("config.toml");
        fs::write(
            &live,
            "model = \"gpt-5\"\n\n[mcp_servers.gone]\ncommand = \"npx\"\n\n[mcp_servers.gone.env]\nA = \"1\"\n\n[mcp_servers.mine]\ncommand = \"uvx\"\n",
        )
        .unwrap();
        let previous_home = std::env::var_os("CODEX_HOME");
        unsafe { std::env::set_var("CODEX_HOME", &codex_home) };
        let previous = codex_plus_core::paths::set_settings_path_for_tests(Some(
            temp.path().join("settings.json"),
        ));
        let store = SettingsStore::default();
        store
            .save(&BackendSettings {
                enhancements_enabled: false,
                codex_app_auto_takeover: false,
                relay_context_config_contents: "[mcp_servers.gone]\ncommand = \"npx\"\n".into(),
                ..BackendSettings::default()
            })
            .unwrap();
        let result = apply_context_entry_blocking(ApplyContextEntryRequest {
            settings: store.load().unwrap(),
            kind: "mcp".into(),
            id: "gone".into(),
            toml_body: None,
            enabled: None,
            toggle_only: false,
            create_only: false,
        });
        let stored = store.load().unwrap();
        let config = fs::read_to_string(&live).unwrap();
        codex_plus_core::paths::set_settings_path_for_tests(previous);
        match previous_home {
            Some(value) => unsafe { std::env::set_var("CODEX_HOME", value) },
            None => unsafe { std::env::remove_var("CODEX_HOME") },
        }
        assert_eq!(result.status, "ok", "{}", result.message);
        assert!(!stored.relay_context_config_contents.contains("gone"));
        assert!(!config.contains("gone"), "{config}");
        assert!(config.contains("[mcp_servers.mine]"), "{config}");
        assert!(config.contains("model = \"gpt-5\""), "{config}");
    }

    #[test]
    fn deleting_an_mcp_server_without_codex_installed_does_not_create_its_config() {
        let _guard = lock_codex_home_for_test();
        let temp = tempfile::tempdir().unwrap();
        let codex_home = temp.path().join("missing-codex-home");
        let previous_home = std::env::var_os("CODEX_HOME");
        unsafe { std::env::set_var("CODEX_HOME", &codex_home) };
        let previous = codex_plus_core::paths::set_settings_path_for_tests(Some(
            temp.path().join("settings.json"),
        ));
        let result = apply_context_entry_blocking(ApplyContextEntryRequest {
            settings: BackendSettings {
                enhancements_enabled: false,
                codex_app_auto_takeover: false,
                relay_context_config_contents: "[mcp_servers.gone]\ncommand = \"npx\"\n".into(),
                ..BackendSettings::default()
            },
            kind: "mcp".into(),
            id: "gone".into(),
            toml_body: None,
            enabled: None,
            toggle_only: false,
            create_only: false,
        });
        let stored = SettingsStore::default().load().unwrap();
        codex_plus_core::paths::set_settings_path_for_tests(previous);
        match previous_home {
            Some(value) => unsafe { std::env::set_var("CODEX_HOME", value) },
            None => unsafe { std::env::remove_var("CODEX_HOME") },
        }
        assert_eq!(result.status, "ok", "{}", result.message);
        assert!(!stored.relay_context_config_contents.contains("gone"));
        assert!(!codex_home.join("config.toml").exists());
    }

    #[test]
    fn manager_preferences_save_preserves_the_latest_explicit_native_login() {
        let _guard = lock_codex_home_for_test();
        let temp = tempfile::tempdir().unwrap();
        let previous = codex_plus_core::paths::set_settings_path_for_tests(
            Some(temp.path().join("settings.json")),
        );
        let store = SettingsStore::default();
        store.save(&BackendSettings {
            enhancements_enabled: false,
            codex_app_auto_takeover: false,
            ..BackendSettings::default()
        }).unwrap();
        let stale = store.load().unwrap();
        let mut outcomes = Vec::new();
        for selection in [
            Some(codex_plus_core::settings::NativeAuthSelection::Account { account_ref: "fixture-a".into() }),
            Some(codex_plus_core::settings::NativeAuthSelection::None),
        ] {
            let mut current = store.load().unwrap();
            current.native_auth_selection = selection.clone();
            store.save(&current).unwrap();
            let revision = store.revision().unwrap();
            let result = save_settings_impl(stale.clone(), Some(revision), None);
            outcomes.push((result.status, store.load().unwrap().native_auth_selection, selection));
        }
        codex_plus_core::paths::set_settings_path_for_tests(previous);
        for (status, actual, expected) in outcomes {
            assert_eq!(status, "ok");
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn provider_sync_success_reports_backup_directory_when_something_changed() {
        let mut sync = provider_sync_result_for_test(
            codex_plus_data::ProviderSyncStatus::Synced,
            "Provider sync complete",
        );
        sync.changed_session_files = 3;
        sync.backup_dir = Some(std::path::PathBuf::from("/tmp/backups/provider-sync/run-1"));

        let result = provider_sync_command_result(sync);

        assert_eq!(result.status, "ok");
        assert!(
            result.message.contains("/tmp/backups/provider-sync/run-1"),
            "有改动时应告知备份目录：{}",
            result.message
        );
    }

    /// 什么都没改的时候不该多出一行备份目录，避免噪音。
    #[test]
    fn provider_sync_success_omits_backup_hint_without_changes() {
        let sync = provider_sync_result_for_test(
            codex_plus_data::ProviderSyncStatus::Synced,
            "Provider sync already up to date",
        );

        let result = provider_sync_command_result(sync);

        assert_eq!(result.status, "ok");
        assert!(
            !result.message.contains("备份目录："),
            "无改动时不该提示备份目录：{}",
            result.message
        );
    }

    #[test]
    fn provider_sync_skipped_is_reported_as_command_failure() {
        let result = provider_sync_command_result(provider_sync_result_for_test(
            codex_plus_data::ProviderSyncStatus::Skipped,
            "Provider sync lock exists",
        ));

        assert_eq!(result.status, "failed");
        assert!(result.message.contains("Provider sync lock exists"));
        assert_eq!(result.payload["syncStatus"], "skipped");
    }

    #[test]
    fn provider_sync_preflight_failure_is_structured_as_skipped() {
        let result = provider_sync_preflight_failure("target is not resolvable");

        assert_eq!(result.status, "failed");
        assert_eq!(result.payload["syncStatus"], "skipped");
        assert_eq!(result.payload["targetProvider"], "");
        assert_eq!(result.payload["syncMessage"], "target is not resolvable");
    }

    #[test]
    fn manual_provider_sync_targets_keep_unresolvable_history_visible() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(
            temp.path().join("config.toml"),
            r#"model_provider = "relay-live"

[model_providers.relay-live]
base_url = "https://example.invalid/v1"
"#,
        )
        .unwrap();
        let mut settings = BackendSettings::default();
        settings.provider_sync_manual_providers =
            vec!["relay-live".to_string(), "relay-history".to_string()];
        let manual = settings.provider_sync_manual_providers.clone();
        let mut targets = codex_plus_data::ProviderSyncTargetList {
            current_provider: "relay-live".to_string(),
            targets: Vec::new(),
        };

        merge_manual_provider_sync_targets(&mut targets, &manual, &settings, Some(temp.path()));

        let live = targets
            .targets
            .iter()
            .find(|target| target.id == "relay-live")
            .unwrap();
        assert!(live.is_resolvable);
        assert!(live.unavailable_reason.is_none());
        let history = targets
            .targets
            .iter()
            .find(|target| target.id == "relay-history")
            .unwrap();
        assert!(!history.is_resolvable);
        assert!(history.unavailable_reason.is_some());
    }

    #[test]
    fn saved_internal_session_alias_is_not_merged_back_into_sync_targets() {
        // #2791：旧版本存下的内部别名不能再以「选不了」的选项挂回同步目标。
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(
            temp.path().join("config.toml"),
            "model_provider = \"custom\"\n\n[model_providers.custom]\nname = \"custom\"\n",
        )
        .unwrap();
        let mut settings = BackendSettings::default();
        settings.provider_sync_saved_providers =
            vec!["custom".to_string(), "codex_plus_managed".to_string()];
        let manual = settings.provider_sync_saved_providers.clone();
        let mut targets = codex_plus_data::ProviderSyncTargetList {
            current_provider: "custom".to_string(),
            targets: Vec::new(),
        };

        merge_manual_provider_sync_targets(&mut targets, &manual, &settings, Some(temp.path()));

        assert_eq!(
            targets
                .targets
                .iter()
                .map(|target| target.id.as_str())
                .collect::<Vec<_>>(),
            vec!["custom"]
        );
    }

    #[test]
    fn provider_sync_synced_is_reported_as_command_success() {
        let result = provider_sync_command_result(provider_sync_result_for_test(
            codex_plus_data::ProviderSyncStatus::Synced,
            "Provider sync complete",
        ));

        assert_eq!(result.status, "ok");
        assert_eq!(result.payload["syncStatus"], "synced");
    }

    #[test]
    fn restart_absent_app_uses_launch_but_explicit_sync_still_restarts() {
        assert_eq!(
            restart_disposition(false, false, false),
            RestartDisposition::LaunchOnly
        );
        for (sync, running) in [(true, false), (false, true), (true, true)] {
            assert_eq!(
                restart_disposition(sync, running, false),
                RestartDisposition::StopAndRestart
            );
        }
        for (sync, running) in [(false, false), (true, false), (false, true), (true, true)] {
            assert_eq!(
                restart_disposition(sync, running, true),
                RestartDisposition::StopAndRestart
            );
        }
    }

    /// 首选端口和托管端口可以不同，主页面暂时不可见时也不能走直接启动。
    #[test]
    fn running_port_follows_the_owned_session_when_it_moved_off_the_requested_port() {
        let running = main_codex_needs_process_check(true, 9229, |_| false);
        assert!(running);
        assert_eq!(
            restart_disposition(false, running, false),
            RestartDisposition::StopAndRestart
        );
        assert!(!main_codex_needs_process_check(false, 9229, |_| false));
        assert!(main_codex_needs_process_check(false, 9229, |port| port == 9229));
    }

    #[test]
    fn restart_and_launch_share_a_single_flight_guard() {
        let first = try_acquire_launch_guard().unwrap();
        assert!(try_acquire_launch_guard().is_err());
        drop(first);
        assert!(try_acquire_launch_guard().is_ok());
    }

    #[test]
    fn restart_provider_guard_is_held_until_spawn_and_released_first() {
        let temp = tempfile::tempdir().unwrap();
        let guard =
            codex_plus_data::try_acquire_provider_sync_lifecycle_guard(Some(temp.path())).unwrap();
        assert!(
            codex_plus_data::try_acquire_provider_sync_lifecycle_guard(Some(temp.path())).is_err()
        );
        let spawned = std::cell::Cell::new(false);
        spawn_after_provider_guard_release(guard, &launch_request(false), |_| {
            let next =
                codex_plus_data::try_acquire_provider_sync_lifecycle_guard(Some(temp.path()))?;
            next.release()?;
            spawned.set(true);
            Ok(())
        })
        .unwrap();
        assert!(spawned.get());
    }

    #[test]
    fn restart_provider_guard_release_failure_blocks_spawn() {
        let temp = tempfile::tempdir().unwrap();
        let guard =
            codex_plus_data::try_acquire_provider_sync_lifecycle_guard(Some(temp.path())).unwrap();
        fs::write(
            temp.path().join("tmp/provider-sync.lock/owner.json"),
            json!({"pid": std::process::id(), "startedAt":1, "lockId":"replacement"}).to_string(),
        )
        .unwrap();
        let spawned = std::cell::Cell::new(false);
        assert!(
            spawn_after_provider_guard_release(guard, &launch_request(false), |_| {
                spawned.set(true);
                Ok(())
            })
            .is_err()
        );
        assert!(!spawned.get());
    }

    #[test]
    fn overview_contains_expected_operational_fields() {
        let result = tauri::async_runtime::block_on(load_overview());

        assert_eq!(result.status, "ok");
        assert!(!result.payload.current_version.is_empty());
        assert!(
            result.payload.codex_version.is_none()
                || result
                    .payload
                    .codex_version
                    .as_deref()
                    .is_some_and(|version| !version.is_empty())
        );
        assert!(matches!(
            result.payload.codex_app.status.as_str(),
            "found" | "missing"
        ));
        assert!(matches!(
            result.payload.silent_shortcut.status.as_str(),
            "installed" | "missing"
        ));
    }

    #[test]
    fn watcher_state_returns_disabled_flag_path() {
        let result = load_watcher_state();

        assert_eq!(result.status, "ok");
        assert!(result.payload.disabled_flag.contains("watcher.disabled"));
    }

    #[test]
    fn read_latest_logs_after_clear_returns_empty_success() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("codex-plus.log");
        std::fs::write(&path, "old log\n").unwrap();
        std::fs::remove_file(&path).unwrap();

        let result = read_latest_logs_at(&path, LogRequest { lines: 25 });

        assert_eq!(result.status, "ok");
        assert_eq!(result.message, "日志已读取。");
        assert_eq!(result.payload.path, path.to_string_lossy());
        assert!(result.payload.text.is_empty());
        assert_eq!(result.payload.file_size, 0);
    }

    #[test]
    fn tray_menu_only_has_show_and_quit_in_both_languages() {
        let source =
            std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs")).unwrap();

        assert!(source.contains("Menu::with_items(app, &[&show_item, &quit_item])"));
        assert!(source.contains("Menu::with_items(&app, &[&show, &quit])"));
        assert!(!source.contains("tray_apply_dream_skin"));
        assert!(!source.contains("apply_dream_skin_from_tray"));
    }

    #[test]
    fn read_tail_returns_requested_lines_from_file_end() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("codex-plus.log");
        std::fs::write(&path, "one\ntwo\nthree\nfour\n").unwrap();

        let result = read_tail(&path, 2).unwrap();

        assert_eq!(result.text, "three\nfour");
        assert_eq!(result.file_size, 19);
        assert!(!result.truncated);
    }

    #[test]
    fn read_tail_does_not_load_prefix_when_log_is_large() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("codex-plus.log");
        let mut contents = String::from("prefix-should-not-appear\n");
        contents.push_str(&"x".repeat((MAX_LOG_TAIL_READ_BYTES as usize) + 128));
        contents.push_str("\nlast-1\nlast-2\n");
        std::fs::write(&path, contents).unwrap();

        let result = read_tail(&path, 2).unwrap();

        assert_eq!(result.text, "last-1\nlast-2");
        assert!(result.truncated);
        assert!(!result.text.contains("prefix-should-not-appear"));
    }

    #[test]
    fn relay_payload_does_not_expose_token_text() {
        let payload = relay_payload(
            codex_plus_core::relay_config::RelayStatus {
                authenticated: true,
                auth_source: "registry.json".to_string(),
                account_label: Some("user@example.test".to_string()),
                config_path: "config.toml".to_string(),
                configured: true,
                requires_openai_auth: true,
                has_bearer_token: true,
            },
            None,
        );
        let text = serde_json::to_string(&payload).unwrap();

        assert!(!text.contains("sk-"));
        assert!(text.contains("hasBearerToken"));
    }

    #[test]
    fn provider_doctor_recommendation_prioritizes_actionable_failures() {
        let recommendation = provider_doctor_recommendation(&[
            ProviderDoctorCheck {
                id: "models".to_string(),
                title: "模型列表".to_string(),
                status: "failed".to_string(),
                detail: "上游不支持 /v1/models".to_string(),
            },
            ProviderDoctorCheck {
                id: "request".to_string(),
                title: "真实请求".to_string(),
                status: "failed".to_string(),
                detail: "HTTP 404".to_string(),
            },
        ]);

        assert!(recommendation.contains("/v1/models"));
    }

    #[test]
    fn provider_doctor_recommendation_does_not_blame_model_list_for_request_warning() {
        let recommendation = provider_doctor_recommendation(&[
            ProviderDoctorCheck {
                id: "models".to_string(),
                title: "模型列表".to_string(),
                status: "ok".to_string(),
                detail: "已看到测试模型".to_string(),
            },
            ProviderDoctorCheck {
                id: "request".to_string(),
                title: "真实请求".to_string(),
                status: "warning".to_string(),
                detail: "incomplete".to_string(),
            },
        ]);

        assert!(!recommendation.contains("模型列表"));
        assert!(recommendation.contains("未完成"));
    }

    #[test]
    fn provider_doctor_recommendation_reports_model_warning() {
        let recommendation = provider_doctor_recommendation(&[
            ProviderDoctorCheck {
                id: "config".to_string(),
                title: "配置完整性".to_string(),
                status: "ok".to_string(),
                detail: "https://example.test/v1 / Responses API".to_string(),
            },
            ProviderDoctorCheck {
                id: "models".to_string(),
                title: "模型列表".to_string(),
                status: "warning".to_string(),
                detail: "未看到测试模型".to_string(),
            },
            ProviderDoctorCheck {
                id: "request".to_string(),
                title: "真实请求".to_string(),
                status: "ok".to_string(),
                detail: "HTTP 200".to_string(),
            },
        ]);

        assert!(recommendation.contains("测试模型"));
    }

    #[test]
    fn aggregate_relay_injection_writes_local_proxy_without_chatgpt_auth() {
        let _guard = lock_codex_home_for_test();
        let temp = tempfile::tempdir().unwrap();
        // 只验证旧聚合链路，不读取运行中管理器的真实聚合设置和登录快照。
        // 本地主线的同名单测（e0cb49cd）与远端（eb241dbf）做的是同一件事，
        // 这里采用远端版本：额外写入一份默认 settings.json，隔离更彻底。
        let settings_path = temp.path().join("settings.json");
        std::fs::write(
            &settings_path,
            serde_json::to_vec(&BackendSettings::default()).unwrap(),
        )
        .unwrap();
        let previous = codex_plus_core::paths::set_settings_path_for_tests(Some(settings_path));

        let result = apply_aggregate_relay_injection_to_home(
            temp.path(),
            codex_plus_core::settings::RelaySessionProvider::Custom,
        );
        codex_plus_core::paths::set_settings_path_for_tests(previous);
        let config = std::fs::read_to_string(temp.path().join("config.toml")).unwrap();

        assert_eq!(result.status, "ok");
        assert!(result.payload.configured);
        assert!(!result.payload.authenticated);
        assert!(config.contains(r#"base_url = "http://127.0.0.1:57321/v1""#));
        assert!(config.contains(r#"experimental_bearer_token = "codex-plus-aggregate""#));
    }

    fn launch_request(sync_active_relay: bool) -> LaunchRequest {
        LaunchRequest {
            app_path: String::new(),
            debug_port: 9229,
            helper_port: 57321,
            sync_active_relay,
        }
    }

    fn routed_pure_api_settings() -> BackendSettings {
        BackendSettings {
            active_relay_id: "source".to_string(),
            relay_profiles: vec![RelayProfile {
                id: "source".to_string(),
                name: "Source".to_string(),
                base_url: "https://source.example/v1".to_string(),
                upstream_base_url: "https://source.example/v1".to_string(),
                api_key: "sk-source".to_string(),
                protocol: codex_plus_core::settings::RelayProtocol::Responses,
                relay_mode: codex_plus_core::settings::RelayMode::PureApi,
                config_contents: "model_provider = \"custom\"\n\n[model_providers.custom]\nname = \"custom\"\nwire_api = \"responses\"\nbase_url = \"https://source.example/v1\"\n"
                    .to_string(),
                auth_contents: "{\"OPENAI_API_KEY\":\"sk-source\"}\n".to_string(),
                model_routes: vec![codex_plus_core::settings::RelayModelRoute {
                    model: "gpt-5.6-luna".to_string(),
                    target_relay_id: "target".to_string(),
                    target_model: String::new(),
                }],
                ..RelayProfile::default()
            }],
            ..BackendSettings::default()
        }
    }

    #[test]
    fn launch_request_defaults_active_relay_sync_to_false() {
        let request: LaunchRequest = serde_json::from_value(json!({})).unwrap();
        let requested: LaunchRequest =
            serde_json::from_value(json!({ "syncActiveRelay": true })).unwrap();

        assert!(!request.sync_active_relay);
        assert!(requested.sync_active_relay);
    }

    #[test]
    fn active_routed_pure_api_sync_writes_local_proxy() {
        let temp = tempfile::tempdir().unwrap();

        sync_active_relay_to_home(&routed_pure_api_settings(), temp.path()).unwrap();

        let config = std::fs::read_to_string(temp.path().join("config.toml")).unwrap();
        assert!(config.contains(r#"base_url = "http://127.0.0.1:57321/v1""#));
        assert!(!config.contains(r#"base_url = "https://source.example/v1""#));
    }

    /// #3115：重启时的同步也要遵守「切换时保留」——live 里改过的 MCP 条目（路径、超时、env）
    /// 不被供应商快照里的旧条目顶掉；不开时仍按快照写，默认行为不变。
    #[test]
    fn active_relay_sync_honors_preserve_nonprovider_setting() {
        for preserve in [true, false] {
            let temp = tempfile::tempdir().unwrap();
            std::fs::write(
                temp.path().join("config.toml"),
                "model = \"gpt-5\"\n\n[mcp_servers.my_tool]\ncommand = \"/new/my-tool\"\ntool_timeout_sec = 120\n\n[mcp_servers.my_tool.env]\nMY_TOKEN = \"live-token\"\n",
            )
            .unwrap();
            let settings = BackendSettings {
                active_relay_id: "relay".to_string(),
                relay_preserve_nonprovider_settings: preserve,
                relay_profiles: vec![RelayProfile {
                    id: "relay".to_string(),
                    relay_mode: RelayMode::PureApi,
                    base_url: "https://relay.example/v1".to_string(),
                    api_key: "sk-relay".to_string(),
                    config_contents: "model = \"qwen3-coder\"\nmodel_provider = \"custom\"\n\n[model_providers.custom]\nname = \"custom\"\nbase_url = \"https://relay.example/v1\"\nwire_api = \"responses\"\nexperimental_bearer_token = \"sk-relay\"\n\n[mcp_servers.my_tool]\ncommand = \"/old/my-tool\"\n".to_string(),
                    auth_contents: "{\"OPENAI_API_KEY\":\"sk-relay\"}\n".to_string(),
                    ..RelayProfile::default()
                }],
                ..BackendSettings::default()
            };

            sync_active_relay_to_home(&settings, temp.path()).unwrap();

            let config = std::fs::read_to_string(temp.path().join("config.toml")).unwrap();
            assert!(config.contains("https://relay.example/v1"), "{config}");
            // 开：live 的新路径、超时、env 胜出；关：快照里的旧条目胜出（与切换路径一致）。
            assert_eq!(config.contains("/new/my-tool"), preserve, "preserve={preserve}：{config}");
            assert_eq!(config.contains("/old/my-tool"), !preserve, "preserve={preserve}：{config}");
            if preserve {
                assert!(config.contains("tool_timeout_sec = 120") && config.contains("live-token"), "{config}");
            }
        }
    }

    #[test]
    fn active_official_sync_preserves_newer_desktop_login() {
        use base64::Engine;

        let dir = tempfile::tempdir().unwrap();
        let auth = dir.path().join("auth.json");
        let subject = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(br#"{"sub":"fixture"}"#);
        let login = |stamp: &str, generation: &str| {
            json!({
                "auth_mode": "chatgpt",
                "last_refresh": stamp,
                "tokens": {
                    "account_id": "workspace",
                    "id_token": format!("e30.{subject}."),
                    "access_token": format!("access-{generation}"),
                    "refresh_token": format!("refresh-{generation}"),
                }
            })
        };
        let saved = login("2026-10-01T00:00:00Z", "old");
        let current = login("2026-10-02T00:00:00Z", "new");
        std::fs::write(&auth, current.to_string()).unwrap();
        let settings = BackendSettings {
            active_relay_id: "official".into(),
            native_auth_selection: None,
            relay_profiles: vec![RelayProfile {
                id: "official".into(),
                relay_mode: RelayMode::Official,
                official_mix_api_key: false,
                auth_contents: saved.to_string(),
                ..RelayProfile::default()
            }],
            ..BackendSettings::default()
        };
        sync_active_relay_to_home(&settings, dir.path()).unwrap();
        let restored: Value = serde_json::from_slice(&std::fs::read(auth).unwrap()).unwrap();
        assert_eq!(restored, current);
    }

    #[test]
    fn active_official_sync_applies_edited_catalog_and_window_before_restart() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let mut settings = BackendSettings {
            active_relay_id: "official".into(),
            relay_profiles: vec![RelayProfile {
                id: "official".into(),
                relay_mode: RelayMode::Official,
                official_mix_api_key: false,
                config_contents: "model = 'custom-one'\n".into(),
                model_list: "custom-one\ncustom-two".into(),
                context_window: "200000".into(),
                auto_compact_limit: "150000".into(),
                ..RelayProfile::default()
            }],
            ..BackendSettings::default()
        };
        sync_active_relay_to_home(&settings, home).unwrap();
        settings.relay_profiles[0].context_window = "300000".into();
        settings.relay_profiles[0].auto_compact_limit = "210000".into();
        settings.relay_profiles[0].model_list = "custom-one\ncustom-three".into();
        restart_codex_plus_after_stop(&launch_request(true), home, Some(&settings), |_| {
            let config = std::fs::read_to_string(home.join("config.toml"))?
                .parse::<toml_edit::DocumentMut>()?;
            assert_eq!(config["model_context_window"].as_integer(), Some(300000));
            assert_eq!(config["model_auto_compact_token_limit"].as_integer(), Some(210000));
            let catalog = std::fs::read_to_string(config["model_catalog_json"].as_str().unwrap())?;
            assert!(catalog.contains("custom-three"));
            assert!(!catalog.contains("custom-two"));
            Ok(())
        }).unwrap();
    }

    #[test]
    fn restart_rejects_incomplete_api_credentials_before_spawn_and_restores_live_files() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let config = "model = 'previous'\n";
        let auth = r#"{"OPENAI_API_KEY":"previous-provider","custom":{"keep":true}}"#;
        std::fs::write(home.join("config.toml"), config).unwrap();
        std::fs::write(home.join("auth.json"), auth).unwrap();
        for contents in ["{}", "", "   "] {
            let mut settings = routed_pure_api_settings();
            let target = &mut settings.relay_profiles[0];
            target.api_key.clear();
            target.model_routes.clear();
            target.auth_contents = contents.into();
            target.model_list = "new-one\nnew-two".into();
            let error = restart_codex_plus_after_stop(
                &launch_request(true), home, Some(&settings),
                |_| panic!("缺少 Key 时不能启动 Codex"),
            ).unwrap_err();
            assert!(error.to_string().contains("纯 API 配置写入后未检测到完整"));
            assert_eq!(std::fs::read_to_string(home.join("config.toml")).unwrap(), config);
            assert_eq!(std::fs::read_to_string(home.join("auth.json")).unwrap(), auth);
            assert!(!home.join("model-catalogs/source.json").exists());
        }
    }

    #[test]
    fn active_official_sync_clears_custom_provider_selection() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(
            temp.path().join("config.toml"),
            "model_provider = \"custom\"\n\n[model_providers.custom]\nbase_url = \"https://old.example/v1\"\n",
        )
        .unwrap();
        std::fs::write(
            temp.path().join("auth.json"),
            "{\"OPENAI_API_KEY\":\"sk-old\",\"auth_mode\":\"chatgpt\"}\n",
        )
        .unwrap();
        let settings = BackendSettings {
            active_relay_id: "official".to_string(),
            relay_profiles: vec![RelayProfile {
                id: "official".to_string(),
                relay_mode: codex_plus_core::settings::RelayMode::Official,
                official_mix_api_key: false,
                ..RelayProfile::default()
            }],
            ..BackendSettings::default()
        };

        sync_active_relay_to_home(&settings, temp.path()).unwrap();

        let config = std::fs::read_to_string(temp.path().join("config.toml")).unwrap();
        let parsed = config.parse::<toml_edit::DocumentMut>().unwrap();
        let auth = std::fs::read_to_string(temp.path().join("auth.json")).unwrap();
        assert!(parsed.get("model_provider").is_none());
        // 切回官方后残留的 base_url 会让请求继续发往中转站（issue #2216），
        // 所以整段中转站 provider 都要清掉，而不是只清掉「选择」。
        assert!(
            parsed
                .get("model_providers")
                .and_then(|providers| providers.get("custom"))
                .is_none(),
            "leftover relay provider must be removed: {config}"
        );
        assert!(!config.contains("old.example/v1"));
        assert!(!auth.contains("OPENAI_API_KEY"));
        assert!(auth.contains("auth_mode"));
    }

    #[test]
    fn active_aggregate_sync_writes_local_proxy() {
        let temp = tempfile::tempdir().unwrap();
        let settings = BackendSettings {
            active_relay_id: "aggregate".to_string(),
            active_aggregate_relay_id: "aggregate".to_string(),
            relay_profiles: vec![RelayProfile {
                id: "aggregate".to_string(),
                relay_mode: codex_plus_core::settings::RelayMode::Aggregate,
                ..RelayProfile::default()
            }],
            aggregate_relay_profiles: vec![codex_plus_core::settings::AggregateRelayProfile {
                id: "aggregate".to_string(),
                name: "Aggregate".to_string(),
                session_provider: codex_plus_core::settings::RelaySessionProvider::Custom,
                model_aggregation_enabled: false,
                strategy: codex_plus_core::settings::AggregateRelayStrategy::Failover,
                members: Vec::new(),
                routes: Vec::new(),
                default_relay_id: String::new(),
                sync_default_member_login: false,
                auto_review_relay_id: String::new(),
                memory_relay_id: String::new(),
                memory_extract_model: String::new(),
                memory_consolidation_model: String::new(),
                title_relay_id: String::new(),
                title_model: String::new(),
            }],
            ..BackendSettings::default()
        };

        sync_active_relay_to_home(&settings, temp.path()).unwrap();

        let config = std::fs::read_to_string(temp.path().join("config.toml")).unwrap();
        assert!(config.contains(r#"base_url = "http://127.0.0.1:57321/v1""#));
        assert!(config.contains(r#"experimental_bearer_token = "codex-plus-aggregate""#));
    }

    #[test]
    /// 回归（issue #1604）：用户点「重启 Codex」走的就是这条同步路径。
    /// 现场遗留的 0 字节 auth.json 必须被修复成合法 JSON，否则仍然停在登录页。
    fn active_aggregate_sync_repairs_empty_auth_json() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(temp.path().join("auth.json"), "").unwrap();
        let settings = BackendSettings {
            active_relay_id: "aggregate".to_string(),
            active_aggregate_relay_id: "aggregate".to_string(),
            relay_profiles: vec![RelayProfile {
                id: "aggregate".to_string(),
                relay_mode: codex_plus_core::settings::RelayMode::Aggregate,
                ..RelayProfile::default()
            }],
            aggregate_relay_profiles: vec![codex_plus_core::settings::AggregateRelayProfile {
                id: "aggregate".to_string(),
                name: "Aggregate".to_string(),
                session_provider: codex_plus_core::settings::RelaySessionProvider::Custom,
                model_aggregation_enabled: false,
                strategy: codex_plus_core::settings::AggregateRelayStrategy::Failover,
                members: Vec::new(),
                routes: Vec::new(),
                default_relay_id: String::new(),
                sync_default_member_login: false,
                auto_review_relay_id: String::new(),
                memory_relay_id: String::new(),
                memory_extract_model: String::new(),
                memory_consolidation_model: String::new(),
                title_relay_id: String::new(),
                title_model: String::new(),
            }],
            ..BackendSettings::default()
        };

        sync_active_relay_to_home(&settings, temp.path()).unwrap();

        let raw = std::fs::read_to_string(temp.path().join("auth.json")).unwrap();
        let auth: serde_json::Value =
            serde_json::from_str(&raw).expect("重启同步后 auth.json 必须是合法 JSON");
        assert_eq!(
            auth.get("OPENAI_API_KEY").and_then(|item| item.as_str()),
            Some("codex-plus-aggregate")
        );
    }

    /// 模型聚合 + `[features] multi_agent_v2` 时，重启同步要带回冲突提示，
    /// 否则跨供应商子代理会在加密任务上静默失败（issue：feature flag 优先于目录）。
    #[test]
    fn model_aggregation_restart_reports_multi_agent_v2_conflict() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(
            temp.path().join("config.toml"),
            "model = \"old\"\n[features]\nmulti_agent_v2 = true\n",
        )
        .unwrap();
        let settings = BackendSettings {
            active_relay_id: "aggregate".to_string(),
            active_aggregate_relay_id: "aggregate".to_string(),
            relay_profiles: vec![
                RelayProfile {
                    id: "deepseek".to_string(),
                    name: "DeepSeek".to_string(),
                    model: "deepseek-chat".to_string(),
                    base_url: "https://deepseek.example/v1".to_string(),
                    api_key: "sk-test-redacted".to_string(),
                    relay_mode: codex_plus_core::settings::RelayMode::PureApi,
                    ..RelayProfile::default()
                },
                RelayProfile {
                    id: "aggregate".to_string(),
                    relay_mode: codex_plus_core::settings::RelayMode::Aggregate,
                    ..RelayProfile::default()
                },
            ],
            aggregate_relay_profiles: vec![codex_plus_core::settings::AggregateRelayProfile {
                id: "aggregate".to_string(),
                name: "Aggregate".to_string(),
                session_provider: codex_plus_core::settings::RelaySessionProvider::Custom,
                model_aggregation_enabled: true,
                strategy: codex_plus_core::settings::AggregateRelayStrategy::Failover,
                members: vec![codex_plus_core::settings::AggregateRelayMember {
                    relay_id: "deepseek".to_string(),
                    weight: 1,
                }],
                routes: Vec::new(),
                default_relay_id: String::new(),
                sync_default_member_login: false,
                auto_review_relay_id: String::new(),
                memory_relay_id: String::new(),
                memory_extract_model: String::new(),
                memory_consolidation_model: String::new(),
                title_relay_id: String::new(),
                title_model: String::new(),
            }],
            ..BackendSettings::default()
        };

        let warnings = restart_codex_plus_after_stop(
            &launch_request(true),
            temp.path(),
            Some(&settings),
            |_| Ok(()),
        )
        .unwrap();

        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("multi_agent_v2"), "{warnings:?}");
    }

    #[test]
    fn failed_active_relay_sync_does_not_spawn_or_change_live_files() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(temp.path().join("config.toml"), "model = \"old\"\n").unwrap();
        std::fs::write(temp.path().join("auth.json"), "{\"old\":true}\n").unwrap();
        let settings = BackendSettings {
            active_relay_id: "broken".to_string(),
            relay_profiles: vec![RelayProfile {
                id: "broken".to_string(),
                base_url: String::new(),
                api_key: String::new(),
                relay_mode: codex_plus_core::settings::RelayMode::PureApi,
                ..RelayProfile::default()
            }],
            ..BackendSettings::default()
        };
        let spawned = std::cell::Cell::new(false);

        let result = restart_codex_plus_after_stop(
            &launch_request(true),
            temp.path(),
            Some(&settings),
            |_| {
                spawned.set(true);
                Ok(())
            },
        );

        assert!(result.is_err());
        assert!(!spawned.get());
        assert_eq!(
            std::fs::read_to_string(temp.path().join("config.toml")).unwrap(),
            "model = \"old\"\n"
        );
        assert_eq!(
            std::fs::read_to_string(temp.path().join("auth.json")).unwrap(),
            "{\"old\":true}\n"
        );
    }

    #[test]
    fn restart_stops_codex_then_runtime_before_checking_native_cleanup() {
        let events = std::cell::RefCell::new(Vec::new());
        stop_codex_plus_for_restart(
            || {
                events.borrow_mut().push("codex");
                Ok(())
            },
            || {
                events.borrow_mut().push("runtime");
                Ok(())
            },
            || {
                events.borrow_mut().push("cleanup");
                Ok(codex_plus_core::native_browser::NativeBrowserShutdown::Ready)
            },
        )
        .unwrap();
        assert_eq!(*events.borrow(), ["codex", "runtime", "cleanup"]);
    }

    #[test]
    fn restore_failure_is_reported_after_runtime_has_stopped() {
        let stopped = std::cell::Cell::new(false);
        let shutdown = stop_codex_plus_for_restart(
            || Ok(()),
            || {
                stopped.set(true);
                Ok(())
            },
            || Ok(codex_plus_core::native_browser::NativeBrowserShutdown::RestoreFailed),
        )
        .unwrap();
        assert!(stopped.get());
        assert_eq!(
            shutdown,
            codex_plus_core::native_browser::NativeBrowserShutdown::RestoreFailed
        );
    }

    #[test]
    fn restart_stop_errors_name_the_step_that_failed() {
        let browser = restart_stop_failure_message(&RestartStopError::NativeBrowser(
            anyhow::Error::new(codex_plus_core::native_browser::NativeBrowserCleanupStillRunning),
        ));
        let runtime = restart_stop_failure_message(&RestartStopError::Runtime(anyhow::anyhow!(
            "runtime still exiting"
        )));
        assert!(browser.contains("原生浏览器文件仍在恢复"));
        assert!(runtime.contains("后台服务尚未清理完成"));
        assert!(!runtime.contains("原生浏览器文件仍在恢复"));
        let codex = restart_stop_failure_message(&RestartStopError::Codex(anyhow::anyhow!(
            "app remains running"
        )));
        assert!(codex.contains("Codex 进程尚未确认退出"));
        let failed = restart_stop_failure_message(&RestartStopError::NativeBrowser(
            anyhow::anyhow!("Invalid native cleanup receipt"),
        ));
        assert!(failed.contains("原生浏览器文件恢复失败"));
    }

    #[test]
    fn stop_errors_name_the_step_without_mentioning_a_new_instance() {
        // 侧栏「停止 Codex」不会启动新实例，提示里不能出现「未启动新实例」这类重启用语。
        let codex = stop_failure_message(&RestartStopError::Codex(anyhow::anyhow!(
            "app remains running"
        )));
        let runtime = stop_failure_message(&RestartStopError::Runtime(anyhow::anyhow!(
            "runtime still exiting"
        )));
        let browser =
            stop_failure_message(&RestartStopError::NativeBrowser(anyhow::anyhow!("receipt")));
        assert!(codex.contains("Codex 进程尚未确认退出"));
        assert!(runtime.contains("后台服务尚未清理完成"));
        assert!(browser.contains("原生浏览器文件尚未恢复"));
        for message in [codex, runtime, browser] {
            assert!(!message.contains("新实例"), "{message}");
        }
    }

    #[test]
    fn restart_does_not_continue_when_runtime_cleanup_fails() {
        let result = stop_codex_plus_for_restart(
            || Ok(()),
            || anyhow::bail!("runtime still running"),
            || panic!("must not continue before runtime cleanup"),
        );
        assert!(matches!(result, Err(RestartStopError::Runtime(_))));
    }

    #[test]
    fn restart_does_not_cleanup_if_app_stop_fails() {
        let result = stop_codex_plus_for_restart(
            || anyhow::bail!("app remains running"),
            || panic!("must not stop runtime"),
            || panic!("must not wait on cleanup"),
        );
        assert!(matches!(result, Err(RestartStopError::Codex(_))));
    }

    #[test]
    fn failed_spawn_rolls_back_synced_live_files_for_retry() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(temp.path().join("config.toml"), "model = \"old\"\n").unwrap();
        std::fs::write(temp.path().join("auth.json"), "{\"old\":true}\n").unwrap();

        let result = restart_codex_plus_after_stop(
            &launch_request(true),
            temp.path(),
            Some(&routed_pure_api_settings()),
            |_| anyhow::bail!("synthetic spawn failure"),
        );

        assert!(result.is_err());
        assert_eq!(
            std::fs::read_to_string(temp.path().join("config.toml")).unwrap(),
            "model = \"old\"\n"
        );
        assert_eq!(
            std::fs::read_to_string(temp.path().join("auth.json")).unwrap(),
            "{\"old\":true}\n"
        );
    }

    #[test]
    fn failed_spawn_rolls_back_only_unchanged_writes_and_restores_prior_migration() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let config = home.join("config.toml");
        let auth = home.join("auth.json");
        let edited = r#"{"external":true}"#;
        std::fs::write(&config, "model = 'old'\n").unwrap();
        codex_plus_core::codex_sqlite::record_pending_thread_model_migration(home, "prior", "old").unwrap();
        let mut settings = routed_pure_api_settings();
        settings.relay_profiles[0]
            .config_contents
            .insert_str(0, "model = 'new'\n");
        let error = restart_codex_plus_after_stop(&launch_request(true), home, Some(&settings), |_| {
            assert_eq!(
                codex_plus_core::codex_sqlite::peek_pending_thread_model_migration_to(home).as_deref(),
                Some("new")
            );
            std::fs::write(&auth, edited)?;
            anyhow::bail!("synthetic spawn failure")
        })
        .unwrap_err();
        assert!(error.to_string().contains("已被其他程序修改"));
        assert_eq!(std::fs::read_to_string(config).unwrap(), "model = 'old'\n");
        assert_eq!(std::fs::read_to_string(auth).unwrap(), edited);
        assert_eq!(
            codex_plus_core::codex_sqlite::peek_pending_thread_model_migration_to(home).as_deref(),
            Some("old")
        );
    }

    #[test]
    fn failed_spawn_restores_only_the_rows_migrated_in_this_launch_and_the_prior_record() {
        use codex_plus_core::codex_sqlite::{
            ThreadModelMigrationGuard, apply_pending_thread_model_migration,
            peek_pending_thread_model_migration_to, record_pending_thread_model_migration,
        };
        for (enabled, prior, success) in [
            (true, true, false),
            (true, false, false),
            (false, true, false),
            (true, true, true),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let home = dir.path();
            let db = rusqlite::Connection::open(home.join("state_5.sqlite")).unwrap();
            db.execute_batch(
                "CREATE TABLE threads(id INTEGER PRIMARY KEY, model TEXT);
                 INSERT INTO threads(model) VALUES('prior'),('old'),('custom'),('new'),('old');",
            ).unwrap();
            std::fs::write(home.join("config.toml"), "model = 'old'\n").unwrap();
            if prior {
                record_pending_thread_model_migration(home, "prior", "old").unwrap();
            }
            let mut settings = routed_pure_api_settings();
            settings.thread_model_follow_switch_enabled = enabled;
            settings.relay_profiles[0].config_contents.insert_str(0, "model = 'new'\n");
            let result = restart_codex_plus_after_stop(&launch_request(true), home, Some(&settings), |_| {
                // 内嵌 launcher 在独立线程完成迁移，管理器收到就绪回执后才提交。
                std::thread::scope(|scope| scope.spawn(|| -> anyhow::Result<()> {
                    let guard = ThreadModelMigrationGuard::begin(home)?;
                    let updated = apply_pending_thread_model_migration(home, enabled)?;
                    assert_eq!(updated, if enabled { 2 + usize::from(prior) } else { 0 });
                    guard.commit()
                }).join().unwrap())?;
                assert_eq!(peek_pending_thread_model_migration_to(home).as_deref(), Some("new"));
                db.execute("UPDATE threads SET model='edited' WHERE id=5", [])?;
                anyhow::ensure!(success, "synthetic helper failure");
                Ok(())
            });
            if success {
                result.unwrap();
            } else {
                assert_eq!(result.unwrap_err().to_string(), "synthetic helper failure");
                assert_eq!(std::fs::read_to_string(home.join("config.toml")).unwrap(), "model = 'old'\n");
            }
            assert_eq!(
                peek_pending_thread_model_migration_to(home).as_deref(),
                (prior && !success).then_some("old")
            );
            let rows = db.prepare("SELECT model FROM threads ORDER BY id").unwrap()
                .query_map([], |row| row.get::<_, String>(0)).unwrap()
                .collect::<rusqlite::Result<Vec<_>>>().unwrap();
            if success {
                assert_eq!(rows, ["new", "new", "custom", "new", "edited"]);
            } else {
                assert_eq!(rows, ["prior", "old", "custom", "new", "edited"]);
            }
        }
    }

    #[test]
    fn ordinary_restart_does_not_read_or_change_live_relay_files() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(temp.path().join("config.toml"), "model = \"old\"\n").unwrap();
        std::fs::write(temp.path().join("auth.json"), "{\"old\":true}\n").unwrap();
        let spawned = std::cell::Cell::new(false);

        restart_codex_plus_after_stop(&launch_request(false), temp.path(), None, |_| {
            spawned.set(true);
            Ok(())
        })
        .unwrap();

        assert!(spawned.get());
        assert_eq!(
            std::fs::read_to_string(temp.path().join("config.toml")).unwrap(),
            "model = \"old\"\n"
        );
        assert_eq!(
            std::fs::read_to_string(temp.path().join("auth.json")).unwrap(),
            "{\"old\":true}\n"
        );
    }

    #[test]
    fn relay_files_payload_reads_config_and_auth_contents() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(
            temp.path().join("config.toml"),
            "model_provider = \"custom\"\n",
        )
        .unwrap();
        std::fs::write(
            temp.path().join("auth.json"),
            "{\"OPENAI_API_KEY\":\"sk-test\"}\n",
        )
        .unwrap();

        let payload = relay_files_payload_from_home(temp.path()).unwrap();

        assert!(payload.config_path.ends_with("config.toml"));
        assert!(payload.auth_path.ends_with("auth.json"));
        assert_eq!(payload.config_contents, "model_provider = \"custom\"\n");
        assert_eq!(payload.auth_contents, "{\"OPENAI_API_KEY\":\"sk-test\"}\n");
    }

    #[test]
    fn env_conflict_commands_ignore_codex_home_and_remove_openai_vars() {
        let _codex_home_guard = lock_codex_home_for_test();
        let test_openai_name = "OPENAI_CODEX_PLUS_ENV_CONFLICT_TEST";
        let previous_openai = std::env::var_os(test_openai_name);
        let previous_codex_home = std::env::var_os("CODEX_HOME");
        let temp = tempfile::tempdir().unwrap();
        unsafe {
            std::env::set_var(test_openai_name, "sk-test");
            std::env::set_var("CODEX_HOME", temp.path());
        }

        let check = check_env_conflicts();
        assert_eq!(check.status, "ok");
        assert!(
            check
                .payload
                .conflicts
                .iter()
                .any(|item| item.name == test_openai_name)
        );
        assert!(
            !check
                .payload
                .conflicts
                .iter()
                .any(|item| item.name == "CODEX_HOME")
        );

        codex_plus_core::env_conflicts::remove_process_env_conflicts_for_tests(
            &[test_openai_name.to_string(), "CODEX_HOME".to_string()],
            codex_plus_core::paths::default_app_state_dir().join("test-backups"),
        )
        .unwrap();
        let after = check_env_conflicts();
        assert_eq!(after.status, "ok");
        assert!(
            !after
                .payload
                .conflicts
                .iter()
                .any(|item| item.name == test_openai_name)
        );
        assert_eq!(
            std::env::var_os("CODEX_HOME"),
            Some(temp.path().as_os_str().to_os_string())
        );

        unsafe {
            match previous_openai {
                Some(value) => std::env::set_var(test_openai_name, value),
                None => std::env::remove_var(test_openai_name),
            }
            match previous_codex_home {
                Some(value) => std::env::set_var("CODEX_HOME", value),
                None => std::env::remove_var("CODEX_HOME"),
            }
        }
    }

    #[test]
    fn delete_local_session_falls_back_when_requested_db_no_longer_contains_thread() {
        let _codex_home_guard = lock_codex_home_for_test();
        let temp = tempfile::tempdir().unwrap();
        let previous_codex_home = std::env::var_os("CODEX_HOME");
        let codex_home = temp.path().join("codex-home");
        let sqlite_dir = codex_home.join("sqlite");
        std::fs::create_dir_all(&sqlite_dir).unwrap();
        let stale_db = sqlite_dir.join("codex-dev.db");
        let active_db = sqlite_dir.join("state_5.sqlite");
        let rollout_path = temp.path().join("rollout.jsonl");
        std::fs::write(&rollout_path, "{\"type\":\"message\"}\n").unwrap();
        let stale = rusqlite::Connection::open(&stale_db).unwrap();
        stale
            .execute(
                "CREATE TABLE threads (id TEXT PRIMARY KEY, rollout_path TEXT, title TEXT)",
                [],
            )
            .unwrap();
        drop(stale);
        let active = rusqlite::Connection::open(&active_db).unwrap();
        active
            .execute(
                "CREATE TABLE threads (id TEXT PRIMARY KEY, rollout_path TEXT, title TEXT)",
                [],
            )
            .unwrap();
        active
            .execute(
                "INSERT INTO threads VALUES ('t1', ?1, 'Active Thread')",
                [rollout_path.to_string_lossy().to_string()],
            )
            .unwrap();
        drop(active);

        unsafe {
            std::env::set_var("CODEX_HOME", &codex_home);
        }
        let result = delete_local_session_blocking(DeleteLocalSessionRequest {
            session_id: "t1".to_string(),
            title: "Active Thread".to_string(),
            db_path: Some(stale_db.to_string_lossy().to_string()),
        });
        unsafe {
            if let Some(value) = previous_codex_home {
                std::env::set_var("CODEX_HOME", value);
            } else {
                std::env::remove_var("CODEX_HOME");
            }
        }

        assert_eq!(result.status, "ok");
        assert_eq!(
            result.payload.status,
            codex_plus_core::models::DeleteStatus::LocalDeleted
        );
        let active = rusqlite::Connection::open(&active_db).unwrap();
        assert_eq!(
            active
                .query_row("SELECT COUNT(*) FROM threads WHERE id = 't1'", [], |row| {
                    row.get::<_, i64>(0)
                })
                .unwrap(),
            0
        );
    }

    #[test]
    fn list_project_sessions_keeps_case_distinct_projects_separate() {
        let _codex_home_guard = lock_codex_home_for_test();
        let temp = tempfile::tempdir().unwrap();
        let previous_codex_home = std::env::var_os("CODEX_HOME");
        let home = temp.path().join("codex-home");
        let sqlite = home.join("sqlite");
        std::fs::create_dir_all(&sqlite).unwrap();
        let db = rusqlite::Connection::open(sqlite.join("state_5.sqlite")).unwrap();
        db.execute_batch(
            "CREATE TABLE threads (id TEXT PRIMARY KEY, rollout_path TEXT, title TEXT, cwd TEXT, updated_at_ms INTEGER);\
             INSERT INTO threads VALUES ('upper', '', 'Upper', '/Projects/Foo', 30);\
             INSERT INTO threads VALUES ('upper-slash', '', 'Upper slash', '/Projects/Foo/', 20);\
             INSERT INTO threads VALUES ('lower', '', 'Lower', '/Projects/foo', 10);",
        ).unwrap();
        drop(db);
        unsafe {
            std::env::set_var("CODEX_HOME", &home);
        }
        let upper = list_project_sessions_blocking("/Projects/Foo/".into());
        let lower = list_project_sessions_blocking("/Projects/foo".into());
        restore_codex_home(previous_codex_home);

        assert_eq!(upper.status, "ok");
        assert_eq!(upper.payload.total_count, 2);
        assert_eq!(
            upper
                .payload
                .sessions
                .iter()
                .map(|session| session.id.as_str())
                .collect::<Vec<_>>(),
            vec!["upper", "upper-slash"]
        );
        assert_eq!(lower.status, "ok");
        assert_eq!(lower.payload.total_count, 1);
        assert_eq!(lower.payload.sessions[0].id, "lower");
    }

    #[test]
    fn list_local_sessions_legacy_request_and_source_protocol() {
        use codex_plus_core::session_sources::{SessionSourceRuleField, rule_group_key};

        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("codex-home");
        create_session_source_db(&home, 1);
        let store = SettingsStore::new(temp.path().join("settings.json"));
        let rules = vec![session_source_test_rule()];
        store.update(json!({"sessionSourceRules": rules})).unwrap();
        let revision = session_source_rules_revision(&rules);
        let key = rule_group_key(SessionSourceRuleField::Originator, "integration");

        let legacy = serde_json::from_value::<ListLocalSessionsRequest>(json!({})).unwrap();
        assert!(legacy.source_group_key.is_none());
        assert_eq!(legacy.limit, DEFAULT_LOCAL_SESSIONS_PAGE_SIZE);
        let unfiltered = list_local_sessions_with_store_and_home(Some(legacy), &store, &home);
        assert_eq!(unfiltered.status, "ok");
        assert_eq!(unfiltered.payload.total_count, 5);
        assert!(unfiltered.payload.source_group_key.is_none());

        let request = serde_json::from_value(json!({"sourceGroupKey": key, "limit": 1})).unwrap();
        let result = list_local_sessions_with_store_and_home(Some(request), &store, &home);
        let value = serde_json::to_value(&result).unwrap();
        assert_eq!(result.status, "ok");
        assert_eq!(value["sourceGroupKey"], key);
        assert_eq!(value["sourceRulesRevision"], revision);
        assert_eq!(value["totalCount"], 4);
        assert_eq!(value["sourceGroups"][0]["key"], key);
        assert_eq!(value["sourceGroups"][0]["label"], "Integration");
        assert_eq!(value["sourceGroups"][0]["count"], 4);
        assert_eq!(value["sourceGroups"][1]["count"], 1);
        assert_eq!(value["sessions"][0]["source"], "cli");
        assert_eq!(value["sessions"][0]["originator"], "integration");
        assert_eq!(value["sessions"][0]["sourceGroupKey"], key);

        let project = list_project_sessions_with_store_and_home("/work/a".into(), &store, &home);
        assert_eq!(project.status, "ok");
        assert_eq!(project.payload.source_rules_revision, revision);
        assert_eq!(project.payload.source_groups[0].key, key);
        assert_eq!(project.payload.sessions[0].source_group_key.as_deref(), Some(key.as_str()));

        for blank in ["", " \t"] {
            let request = serde_json::from_value(json!({"sourceGroupKey": blank})).unwrap();
            let result = list_local_sessions_with_store_and_home(Some(request), &store, &home);
            assert_eq!(result.status, "ok");
            assert_eq!(result.payload.total_count, unfiltered.payload.total_count);
            assert!(result.payload.source_group_key.is_none());
        }
    }

    #[test]
    fn list_local_sessions_rejects_invalid_key_and_unreadable_or_invalid_rules() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("codex-home");
        create_session_source_db(&home, 1);
        let path = temp.path().join("settings.json");
        let store = SettingsStore::new(path.clone());
        let request = serde_json::from_value(json!({"sourceGroupKey": "bad-key"})).unwrap();
        let result = list_local_sessions_with_store_and_home(Some(request), &store, &home);
        assert_eq!(result.status, "failed");
        assert!(result.payload.sessions.is_empty());

        for contents in ["{", r#"{"sessionSourceRules":[{"field":"source","value":" "}]}"#] {
            fs::write(&path, contents).unwrap();
            let result = list_local_sessions_with_store_and_home(None, &store, &home);
            assert_eq!(result.status, "failed");
            assert!(result.message.contains("读取会话来源规则失败"));
            assert!(result.payload.sessions.is_empty());
            let request = serde_json::from_value(json!({
                "sourceGroupKey": codex_plus_core::session_sources::unknown_group_key(),
            })).unwrap();
            let group = list_source_group_sessions_with_store_and_home(request, &store, &home);
            assert_eq!(group.status, "failed");
            assert!(group.message.contains("读取会话来源规则失败"));
            assert!(group.payload.sessions.is_empty());
        }
    }

    #[test]
    fn list_source_group_sessions_returns_entire_filtered_group() {
        use codex_plus_core::session_sources::{SessionSourceRuleField, rule_group_key};

        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("codex-home");
        create_session_source_db(&home, 137);
        let store = SettingsStore::new(temp.path().join("settings.json"));
        let rules = vec![session_source_test_rule()];
        store.update(json!({"sessionSourceRules": rules})).unwrap();
        let key = rule_group_key(SessionSourceRuleField::Originator, "integration");
        let revision = session_source_rules_revision(&rules);
        let request = serde_json::from_value(json!({
            "sourceGroupKey": key,
            "query": "  needle match  ",
            "cwd": "/work/a",
            "archived": true,
            "expectedSourceRulesRevision": revision,
        })).unwrap();
        let result = list_source_group_sessions_with_store_and_home(request, &store, &home);
        assert_eq!(result.status, "ok");
        let payload = result.payload;
        assert_eq!(payload.source_group_key.as_deref(), Some(key.as_str()));
        assert_eq!(payload.source_rules_revision, revision);
        assert_eq!(payload.query, "needle match");
        assert_eq!(payload.archived, Some(true));
        assert_eq!(payload.sessions.len(), 137);
        assert_eq!(payload.total_count, 137);
        assert_eq!(payload.limit, 137);
        assert_eq!(payload.offset, 0);
        assert!(!payload.has_more);
        assert_eq!(payload.projects.len(), 1);
        assert_eq!(payload.projects[0].count, 137);
        assert_eq!(payload.source_groups.iter().map(|group| group.count).sum::<usize>(), 138);
        assert!(payload.sessions.iter().all(|session| session.id.starts_with("match-")));
    }

    #[test]
    fn list_source_group_sessions_rejects_invalid_keys_and_changed_rules() {
        use codex_plus_core::session_sources::{SessionSourceRuleField, rule_group_key};

        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("codex-home");
        create_session_source_db(&home, 1);
        let store = SettingsStore::new(temp.path().join("settings.json"));
        for key in ["", " \t", "bad-key"] {
            let request = serde_json::from_value(json!({"sourceGroupKey": key})).unwrap();
            let result = list_source_group_sessions_with_store_and_home(request, &store, &home);
            assert_eq!(result.status, "failed");
            assert!(result.payload.sessions.is_empty());
        }
        let mut rule = session_source_test_rule();
        let previous = session_source_rules_revision(std::slice::from_ref(&rule));
        rule.label = "Renamed".into();
        store.update(json!({"sessionSourceRules": [rule]})).unwrap();
        let current = session_source_rules_revision(&[rule]);
        let request = serde_json::from_value(json!({
            "sourceGroupKey": rule_group_key(SessionSourceRuleField::Originator, "integration"),
            "expectedSourceRulesRevision": previous,
        })).unwrap();
        let result = list_source_group_sessions_with_store_and_home(request, &store, &home);
        assert_eq!(result.status, "failed");
        assert!(result.message.starts_with("source_rules_revision_conflict"));
        assert_eq!(result.payload.source_rules_revision, current);
        assert!(result.payload.sessions.is_empty());
    }

    #[test]
    fn list_source_group_sessions_distinguishes_partial_failure_from_empty_group() {
        use codex_plus_core::session_sources::{auto_group_key, unknown_group_key};

        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("codex-home");
        create_session_source_db(&home, 1);
        let store = SettingsStore::new(temp.path().join("settings.json"));
        let request = serde_json::from_value(json!({"sourceGroupKey": unknown_group_key()})).unwrap();
        let empty = list_source_group_sessions_with_store_and_home(request, &store, &home);
        assert_eq!(empty.status, "ok");
        assert!(empty.payload.sessions.is_empty());
        assert_eq!(empty.payload.total_count, 0);
        assert_eq!(empty.payload.limit, 1);

        fs::write(home.join("state_5.sqlite"), b"not a database").unwrap();
        let request = serde_json::from_value(json!({
            "sourceGroupKey": auto_group_key(Some("cli"), Some("integration")),
        })).unwrap();
        let partial = list_source_group_sessions_with_store_and_home(request, &store, &home);
        assert_eq!(partial.status, "failed");
        assert!(partial.message.contains("部分错误"));
        assert_eq!(partial.payload.sessions.len(), 4);

        fs::write(home.join("sqlite/broken.db"), b"not a database").unwrap();
        let request = serde_json::from_value(json!({
            "sourceGroupKey": auto_group_key(Some("cli"), Some("integration")),
        })).unwrap();
        let failed = list_source_group_sessions_with_store_and_home(request, &store, &home);
        assert_eq!(failed.status, "failed");
        assert!(failed.message.contains("broken.db"));
        assert!(failed.payload.sessions.is_empty());
    }

    #[test]
    fn save_session_source_rules_only_changes_rules_and_returns_committed_revisions() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("settings.json");
        let store = SettingsStore::new(path.clone());
        store.update(json!({"enhancementsEnabled": false})).unwrap();
        let mut before: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        before["futureField"] = json!({"nested": [1, 2]});
        fs::write(&path, serde_json::to_vec(&before).unwrap()).unwrap();
        let unrelated_paths = ["config.toml", "model-catalog.json", "launch-status.json"];
        for name in unrelated_paths {
            fs::write(temp.path().join(name), name).unwrap();
        }
        let previous = store.revision().unwrap();
        let rules = vec![session_source_test_rule()];
        let request = serde_json::from_value(json!({"rules": rules, "expectedRevision": previous})).unwrap();
        let result = save_session_source_rules_with_store(request, &store);
        assert_eq!(result.status, "ok", "{}", result.message);
        let value = serde_json::to_value(&result).unwrap();
        let mut after: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let saved_rule_value = after.as_object_mut().unwrap().remove("sessionSourceRules").unwrap();
        assert_eq!(saved_rule_value, json!(rules));
        before.as_object_mut().unwrap().remove("sessionSourceRules");
        assert_eq!(before, after);
        assert_eq!(value["rules"], saved_rule_value);
        assert_eq!(value["sourceRulesRevision"], session_source_rules_revision(&rules));
        assert_eq!(value["settingsRevision"], store.revision().unwrap());
        assert_ne!(value["settingsRevision"], previous);
        assert_eq!(normalize_settings_before_save(store.load().unwrap()).session_source_rules, rules);
        for name in unrelated_paths {
            assert_eq!(fs::read_to_string(temp.path().join(name)).unwrap(), name);
        }
    }

    #[test]
    fn save_session_source_rules_rejects_blank_duplicate_and_stale_updates_without_writing() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("settings.json");
        let store = SettingsStore::new(path.clone());
        let rule = session_source_test_rule();
        store.update(json!({"sessionSourceRules": [rule]})).unwrap();
        let committed = fs::read(&path).unwrap();
        let mut blank = rule.clone();
        blank.value = " \t".into();
        for (rules, expected_revision, message) in [
            (vec![blank], None, "must not be blank"),
            (vec![rule.clone(), rule], None, "duplicate"),
            (Vec::new(), Some("missing".into()), "settings_revision_conflict"),
        ] {
            let request = SaveSessionSourceRulesRequest { rules, expected_revision };
            let result = save_session_source_rules_with_store(request, &store);
            assert_eq!(result.status, "failed");
            assert!(result.message.contains(message), "{}", result.message);
            assert_eq!(fs::read(&path).unwrap(), committed);
        }
    }

    #[test]
    fn save_session_source_rules_accepts_missing_or_omitted_revision_but_not_empty_revision() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("settings.json");
        let store = SettingsStore::new(path.clone());
        let rule = session_source_test_rule();
        let request = serde_json::from_value(json!({"rules": [rule], "expectedRevision": ""})).unwrap();
        let result = save_session_source_rules_with_store(request, &store);
        assert_eq!(result.status, "failed");
        assert!(result.message.contains("settings_revision_conflict"));
        assert!(!path.exists());

        let request = serde_json::from_value(json!({"rules": [rule], "expectedRevision": "missing"})).unwrap();
        let result = save_session_source_rules_with_store(request, &store);
        assert_eq!(result.status, "ok");
        let request = serde_json::from_value(json!({"rules": []})).unwrap();
        let result = save_session_source_rules_with_store(request, &store);
        assert_eq!(result.status, "ok");
        assert!(store.load().unwrap().session_source_rules.is_empty());
        assert_eq!(result.payload.source_rules_revision, session_source_rules_revision(&[]));
    }

    #[test]
    fn save_session_source_rules_reports_disabled_policies_only_for_match_changes() {
        let temp = tempfile::tempdir().unwrap();
        let store = SettingsStore::new(temp.path().join("settings.json"));
        let mut rule = session_source_test_rule();
        let save = |rule: SessionSourceRule| {
            save_session_source_rules_with_store(
                SaveSessionSourceRulesRequest {
                    rules: vec![rule],
                    expected_revision: Some(store.revision().unwrap()),
                },
                &store,
            )
        };
        assert_eq!(save(rule.clone()).status, "ok");
        let policy = session_retention_test_policy();
        store.save_session_retention_policy(policy.clone(), Some(&store.revision().unwrap())).unwrap();
        rule.label = "Renamed label".into();
        let saved = save(rule.clone());
        assert_eq!(saved.status, "ok", "{}", saved.message);
        assert_eq!(serde_json::to_value(saved).unwrap()["disabledPolicyGroupKeys"], json!([]));
        assert!(store.load().unwrap().session_retention_policies[0].enabled);

        rule.value = "new-condition".into();
        let saved = save(rule);
        assert_eq!(saved.status, "ok", "{}", saved.message);
        assert_eq!(serde_json::to_value(saved).unwrap()["disabledPolicyGroupKeys"], json!([policy.group_key]));
        assert!(!store.load().unwrap().session_retention_policies[0].enabled);
    }

    fn session_retention_test_policy() -> SessionRetentionPolicy {
        SessionRetentionPolicy {
            group_key: codex_plus_core::session_sources::auto_group_key(Some("cli"), None),
            enabled: true,
            older_than_days: Some(7),
            keep_latest_count: None,
            include_archived: false,
            approved_rules_digest: None,
        }
    }

    #[test]
    fn save_session_retention_policy_is_revisioned_and_only_updates_retention_fields() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("settings.json");
        let store = SettingsStore::new(path.clone());
        let initial = json!({
            "enhancementsEnabled": true,
            "codexAppDreamSkinEnabled": true,
            "futureField": {"preserve": [1,2]}
        });
        fs::write(&path, initial.to_string()).unwrap();
        let unrelated = ["config.toml", "model-catalog.json", "launch-status.json", "dream-skin.json"];
        for name in unrelated {
            fs::write(temp.path().join(name), name).unwrap();
        }
        let initial_revision = store.revision().unwrap();
        let mut policy = session_retention_test_policy();
        let missing = serde_json::from_value(json!({"policy": policy})).unwrap();
        let rejected = save_session_retention_policy_with_store(missing, &store);
        assert!(rejected.message.contains("settings_revision_conflict"));
        assert_eq!(store.revision().unwrap(), initial_revision);
        let request = serde_json::from_value(json!({
            "policy": policy,
            "expectedRevision": initial_revision,
        })).unwrap();
        let saved = save_session_retention_policy_with_store(request, &store);
        assert_eq!(saved.status, "ok", "{}", saved.message);
        assert!(saved.payload.policies[0].enabled);
        assert!(saved.payload.policies[0].approved_rules_digest.is_some());
        assert_eq!(serde_json::to_value(&saved).unwrap()["settingsRevision"], store.revision().unwrap());
        let committed = fs::read(&path).unwrap();
        let mut invalid = policy.clone();
        invalid.older_than_days = Some(0);
        for (policy, revision, reason) in [
            (policy.clone(), initial_revision, "settings_revision_conflict"),
            (invalid, saved.payload.settings_revision.clone(), "olderThanDays is out of range"),
        ] {
            let rejected = save_session_retention_policy_with_store(
                SaveSessionRetentionPolicyRequest { policy, expected_revision: Some(revision) },
                &store,
            );
            assert_eq!(rejected.status, "failed");
            assert!(rejected.message.contains(reason), "{}", rejected.message);
            assert_eq!(fs::read(&path).unwrap(), committed);
        }
        policy.enabled = false;
        let disabled = save_session_retention_policy_with_store(
            SaveSessionRetentionPolicyRequest {
                policy,
                expected_revision: Some(saved.payload.settings_revision),
            },
            &store,
        );
        assert_eq!(disabled.status, "ok", "{}", disabled.message);
        assert!(!disabled.payload.policies[0].enabled);
        assert_eq!(store.load().unwrap().session_retention_policies, disabled.payload.policies);
        let mut after: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        after.as_object_mut().unwrap().remove("sessionRetentionPolicies");
        after.as_object_mut().unwrap().remove("_sessionRetentionApproval");
        assert_eq!(after, initial);
        for name in unrelated {
            assert_eq!(fs::read_to_string(temp.path().join(name)).unwrap(), name);
        }
    }

    fn session_source_test_rule() -> SessionSourceRule {
        SessionSourceRule {
            field: codex_plus_core::session_sources::SessionSourceRuleField::Originator,
            value: "integration".into(),
            label: "Integration".into(),
        }
    }

    fn create_session_source_db(home: &Path, matching: usize) {
        let sqlite = home.join("sqlite");
        fs::create_dir_all(&sqlite).unwrap();
        let mut db = rusqlite::Connection::open(sqlite.join("state_5.sqlite")).unwrap();
        db.execute_batch(
            "CREATE TABLE threads (id TEXT PRIMARY KEY, rollout_path TEXT, title TEXT, cwd TEXT, archived INTEGER, updated_at_ms INTEGER, source TEXT, originator TEXT);
             INSERT INTO threads VALUES ('other-source', '', 'Needle match', '/work/a', 1, -4, 'exec', 'different');
             INSERT INTO threads VALUES ('other-cwd', '', 'Needle match', '/work/b', 1, -3, 'cli', 'integration');
             INSERT INTO threads VALUES ('other-archived', '', 'Needle match', '/work/a', 0, -2, 'cli', 'integration');
             INSERT INTO threads VALUES ('other-query', '', 'Needle only', '/work/a', 1, -1, 'cli', 'integration');",
        ).unwrap();
        let transaction = db.transaction().unwrap();
        for index in 0..matching as i64 {
            transaction.execute(
                "INSERT INTO threads VALUES (?1, '', 'Needle match', '/work/a', 1, ?2, 'cli', 'integration')",
                rusqlite::params![format!("match-{index}"), index],
            ).unwrap();
        }
        transaction.commit().unwrap();
    }

    #[test]
    fn list_local_sessions_deduplicates_threads_across_current_and_legacy_dbs() {
        let _codex_home_guard = lock_codex_home_for_test();
        let temp = tempfile::tempdir().unwrap();
        let previous_codex_home = std::env::var_os("CODEX_HOME");
        let codex_home = temp.path().join("codex-home");
        let sqlite_dir = codex_home.join("sqlite");
        std::fs::create_dir_all(&sqlite_dir).unwrap();
        let current_db = sqlite_dir.join("state_5.sqlite");
        let legacy_db = codex_home.join("state_5.sqlite");
        create_minimal_thread_db(&current_db, "t1", "Current Copy", 100);
        create_minimal_thread_db(&legacy_db, "t1", "Legacy Copy", 200);

        unsafe {
            std::env::set_var("CODEX_HOME", &codex_home);
        }
        let result = tauri::async_runtime::block_on(list_local_sessions(None));

        assert_eq!(result.status, "ok");
        assert_eq!(result.payload.sessions.len(), 1);
        assert_eq!(result.payload.total_count, 1);
        assert_eq!(result.payload.sessions[0].id, "t1");
        assert_eq!(result.payload.sessions[0].title, "Legacy Copy");
        assert_eq!(
            result.payload.sessions[0].db_path,
            legacy_db.to_string_lossy()
        );

        rusqlite::Connection::open(&current_db)
            .unwrap()
            .execute("INSERT INTO threads VALUES ('t2', '', 'Newest', 300)", [])
            .unwrap();
        rusqlite::Connection::open(&legacy_db)
            .unwrap()
            .execute("INSERT INTO threads VALUES ('t3', '', 'Oldest', 50)", [])
            .unwrap();

        let first_page = list_local_sessions_blocking(Some(ListLocalSessionsRequest {
            offset: 0,
            limit: 2,
            query: String::new(),
            cwd: None,
            archived: None,
            source_group_key: None,
        }));
        assert_eq!(first_page.payload.sessions.len(), 2);
        assert_eq!(first_page.payload.sessions[0].id, "t2");
        assert_eq!(first_page.payload.sessions[1].id, "t1");
        assert!(first_page.payload.has_more);
        assert_eq!(first_page.payload.total_count, 3);

        let second_page = list_local_sessions_blocking(Some(ListLocalSessionsRequest {
            offset: 2,
            limit: 2,
            query: String::new(),
            cwd: None,
            archived: None,
            source_group_key: None,
        }));
        restore_codex_home(previous_codex_home);

        assert_eq!(second_page.payload.sessions.len(), 1);
        assert_eq!(second_page.payload.sessions[0].id, "t3");
        assert!(!second_page.payload.has_more);
        assert_eq!(second_page.payload.total_count, 3);
    }

    #[test]
    fn list_local_sessions_returns_partial_payload_and_clamps_extreme_pages() {
        let _codex_home_guard = lock_codex_home_for_test();
        let temp = tempfile::tempdir().unwrap();
        let previous_codex_home = std::env::var_os("CODEX_HOME");
        let home = temp.path().join("codex-home");
        let sqlite = home.join("sqlite");
        std::fs::create_dir_all(&sqlite).unwrap();
        create_minimal_thread_db(&sqlite.join("state_5.sqlite"), "valid", "Valid", 10);
        std::fs::write(home.join("state_5.sqlite"), b"not a database").unwrap();
        unsafe {
            std::env::set_var("CODEX_HOME", &home);
        }
        let first =
            tauri::async_runtime::block_on(list_local_sessions(Some(ListLocalSessionsRequest {
                offset: 0,
                limit: 0,
                query: String::new(),
                cwd: None,
                archived: None,
                source_group_key: None,
            })));
        let beyond = list_local_sessions_blocking(Some(ListLocalSessionsRequest {
            offset: usize::MAX,
            limit: usize::MAX,
            query: String::new(),
            cwd: None,
            archived: None,
            source_group_key: None,
        }));
        restore_codex_home(previous_codex_home);
        assert_eq!(first.status, "failed");
        assert_eq!(first.payload.limit, 1);
        assert_eq!(first.payload.total_count, 1);
        assert_eq!(first.payload.sessions[0].id, "valid");
        assert_eq!(beyond.status, "failed");
        assert_eq!(beyond.payload.limit, MAX_LOCAL_SESSIONS_PAGE_SIZE);
        assert_eq!(beyond.payload.total_count, 1);
        assert!(beyond.payload.sessions.is_empty());
        assert!(!beyond.payload.has_more);
    }

    #[test]
    fn list_local_sessions_ignores_relation_only_thread_reference_dbs() {
        let _codex_home_guard = lock_codex_home_for_test();
        let temp = tempfile::tempdir().unwrap();
        let previous_codex_home = std::env::var_os("CODEX_HOME");
        let codex_home = temp.path().join("codex-home");
        let sqlite_dir = codex_home.join("sqlite");
        std::fs::create_dir_all(&sqlite_dir).unwrap();
        let session_db = sqlite_dir.join("state_5.sqlite");
        let relation_db = sqlite_dir.join("codex-related.db");
        create_minimal_thread_db(&session_db, "t1", "Current Thread", 100);
        let relation = rusqlite::Connection::open(&relation_db).unwrap();
        relation
            .execute(
                "CREATE TABLE local_thread_catalog (thread_id TEXT PRIMARY KEY)",
                [],
            )
            .unwrap();
        relation
            .execute("INSERT INTO local_thread_catalog VALUES ('t1')", [])
            .unwrap();
        drop(relation);

        unsafe {
            std::env::set_var("CODEX_HOME", &codex_home);
        }
        let result = list_local_sessions_blocking(None);
        restore_codex_home(previous_codex_home);

        assert_eq!(result.status, "ok");
        assert_eq!(result.payload.sessions.len(), 1);
        assert_eq!(result.payload.sessions[0].id, "t1");
        assert_eq!(result.payload.sessions[0].title, "Current Thread");
    }

    #[test]
    fn list_local_sessions_prefers_codex_sidebar_thread_names() {
        let _codex_home_guard = lock_codex_home_for_test();
        let temp = tempfile::tempdir().unwrap();
        let previous_codex_home = std::env::var_os("CODEX_HOME");
        let codex_home = temp.path().join("codex-home");
        let sqlite_dir = codex_home.join("sqlite");
        std::fs::create_dir_all(&sqlite_dir).unwrap();
        create_minimal_thread_db(&sqlite_dir.join("state_5.sqlite"), "t1", "你好", 100);
        // Codex 重命名追加写到 CODEX_HOME/session_index.jsonl，侧栏显示最后一条（#1976）。
        std::fs::write(
            codex_home.join("session_index.jsonl"),
            concat!(
                r#"{"id":"t1","thread_name":"旧名","updated_at":"2026-01-01T00:00:00Z"}"#,
                "\n",
                r#"{"id":"t1","thread_name":"新名","updated_at":"2026-01-02T00:00:00Z"}"#,
                "\n",
            ),
        )
        .unwrap();

        unsafe {
            std::env::set_var("CODEX_HOME", &codex_home);
        }
        let result = list_local_sessions_blocking(None);
        // 夹具没有 cwd 列，所有会话都归到空路径项目下。
        let project = list_project_sessions_blocking(String::new());
        restore_codex_home(previous_codex_home);

        assert_eq!(result.status, "ok");
        assert_eq!(result.payload.sessions[0].id, "t1");
        assert_eq!(result.payload.sessions[0].title, "新名");
        assert_eq!(project.payload.sessions.len(), 1);
        assert_eq!(project.payload.sessions[0].title, "新名");
    }

    #[test]
    fn delete_local_session_removes_duplicate_threads_from_all_candidate_dbs() {
        let _codex_home_guard = lock_codex_home_for_test();
        let temp = tempfile::tempdir().unwrap();
        let previous_codex_home = std::env::var_os("CODEX_HOME");
        let codex_home = temp.path().join("codex-home");
        let sqlite_dir = codex_home.join("sqlite");
        std::fs::create_dir_all(&sqlite_dir).unwrap();
        let current_db = sqlite_dir.join("state_5.sqlite");
        let legacy_db = codex_home.join("state_5.sqlite");
        create_minimal_thread_db(&current_db, "t1", "Current Copy", 100);
        create_minimal_thread_db(&legacy_db, "t1", "Legacy Copy", 200);
        let independent = sqlite_dir.join("independent-backup.sqlite");
        create_minimal_thread_db(&independent, "t1", "Independent", 300);
        let standalone = codex_home.join("copy.jsonl");
        std::fs::write(&standalone, "{}\n").unwrap();
        rusqlite::Connection::open(&independent).unwrap()
            .execute("UPDATE threads SET rollout_path = ?1", [standalone.to_str().unwrap()]).unwrap();

        unsafe {
            std::env::set_var("CODEX_HOME", &codex_home);
        }
        let listed = list_local_sessions_blocking(None);
        let refused = [None, Some(independent.to_string_lossy().into_owned())].map(|db_path| {
            delete_local_session_blocking(DeleteLocalSessionRequest {
                session_id: "t1".into(),
                title: "Independent".into(),
                db_path,
            })
        });
        let before_explicit = (thread_count(&current_db, "t1"), thread_count(&legacy_db, "t1"));
        let result = delete_local_session_blocking(DeleteLocalSessionRequest {
            session_id: "t1".to_string(),
            title: "Legacy Copy".to_string(),
            db_path: Some(legacy_db.to_string_lossy().to_string()),
        });
        restore_codex_home(previous_codex_home);

        assert_eq!(listed.payload.sessions.len(), 1);
        let selected = &listed.payload.sessions[0];
        assert_eq!(selected.db_path, independent.to_string_lossy());
        assert!(selected.read_only);
        assert_eq!(serde_json::to_value(selected).unwrap()["readOnly"], true);
        for rejected in refused {
            assert_eq!(rejected.status, "failed");
            assert!(rejected.payload.undo_token.is_none());
        }
        assert_eq!(before_explicit, (1, 1));
        assert_eq!(result.status, "ok");
        assert_eq!(thread_count(&current_db, "t1"), 0);
        assert_eq!(thread_count(&legacy_db, "t1"), 0);
        assert_eq!(thread_count(&independent, "t1"), 1);
        assert!(standalone.is_file());
    }

    #[test]
    fn delete_local_session_partial_keeps_the_same_undo_token_after_a_busy_retry() {
        let _codex_home_guard = lock_codex_home_for_test();
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        std::fs::create_dir(home.join("sqlite")).unwrap();
        let first = home.join("state_5.sqlite");
        let second = home.join("sqlite/state_5.sqlite");
        create_minimal_thread_db(&first, "t1", "First", 100);
        create_minimal_thread_db(&second, "t1", "Second", 200);
        rusqlite::Connection::open(&second)
            .unwrap()
            .execute_batch(
                "CREATE TRIGGER busy BEFORE DELETE ON threads BEGIN SELECT RAISE(IGNORE); END;",
            )
            .unwrap();
        let locks = home.join("thread-writer-locks");
        std::fs::create_dir(&locks).unwrap();
        std::fs::File::create(locks.join(".coordination.lock")).unwrap();
        let writer = std::fs::File::create(locks.join("t1.lock")).unwrap();

        let previous_codex_home = std::env::var_os("CODEX_HOME");
        unsafe { std::env::set_var("CODEX_HOME", home) };
        let deleted = delete_local_session_blocking(DeleteLocalSessionRequest {
            session_id: "t1".into(),
            title: "First".into(),
            db_path: Some(first.to_string_lossy().into_owned()),
        });
        let rows = || (thread_count(&first, "t1"), thread_count(&second, "t1"));
        let after_delete = rows();
        let token = deleted.payload.undo_token.as_deref().unwrap_or_default();
        writer.try_lock().unwrap();
        let busy = undo_delete_local_sessions_blocking(token);
        let after_busy = rows();
        writer.unlock().unwrap();
        let restored = undo_delete_local_sessions_blocking(token);
        restore_codex_home(previous_codex_home);

        let response = serde_json::to_value(&deleted).unwrap();
        assert_eq!(response["status"], "partial", "{}", deleted.message);
        assert!(!token.is_empty());
        assert_eq!(response["undo_token"], token);
        assert_eq!(after_delete, (0, 1));
        assert_eq!(busy.status, "failed");
        assert_eq!(busy.payload.undo_token.as_deref(), Some(token));
        assert_eq!(after_busy, (0, 1));
        assert_eq!(restored.status, "ok", "{}", restored.message);
        assert_eq!(rows(), (1, 1));
    }

    #[test]
    fn session_retention_batch_delete_reports_each_session_and_one_token_undoes_them_all() {
        let _codex_home_guard = lock_codex_home_for_test();
        let temp = tempfile::tempdir().unwrap();
        let previous_codex_home = std::env::var_os("CODEX_HOME");
        let codex_home = temp.path().join("codex-home");
        let sqlite_dir = codex_home.join("sqlite");
        std::fs::create_dir_all(&sqlite_dir).unwrap();
        let db = sqlite_dir.join("state_5.sqlite");
        create_minimal_thread_db(&db, "keep", "Keep", 300);
        let connection = rusqlite::Connection::open(&db).unwrap();
        connection
            .execute_batch(
                "INSERT INTO threads VALUES ('b1', '', 'Batch one', 200);\
                 INSERT INTO threads VALUES ('b2', '', 'Batch two', 100);",
            )
            .unwrap();
        drop(connection);

        unsafe {
            std::env::set_var("CODEX_HOME", &codex_home);
        }
        let request = |id: &str| DeleteLocalSessionRequest {
            session_id: id.to_string(),
            title: String::new(),
            db_path: Some(db.to_string_lossy().to_string()),
        };
        let deleted = delete_local_sessions_blocking(DeleteLocalSessionsRequest {
            sessions: vec![request("b1"), request("b2"), request("b1"), request("missing")],
        });
        let after_delete = (thread_count(&db, "b1"), thread_count(&db, "b2"));
        let undone = deleted
            .payload
            .undo_token
            .as_deref()
            .map(undo_delete_local_sessions_blocking);
        restore_codex_home(previous_codex_home);

        // 重复的 ID 只删一次；删不到的单独记失败，不影响其它会话。
        assert_eq!(deleted.status, "ok");
        assert_eq!(deleted.payload.results.len(), 3);
        assert_eq!(deleted.payload.succeeded, 2);
        assert_eq!(deleted.payload.failed, 1);
        assert!(!deleted.payload.results[2].deleted);
        assert_eq!(after_delete, (0, 0));
        assert_eq!(thread_count(&db, "keep"), 1);
        let undone = undone.expect("批量删除应返回撤销 token");
        assert_eq!(undone.status, "ok", "{}", undone.message);
        assert_eq!(thread_count(&db, "b1"), 1);
        assert_eq!(thread_count(&db, "b2"), 1);
    }

    #[test]
    fn list_local_sessions_filters_archived_and_searches_beyond_the_first_page() {
        let _codex_home_guard = lock_codex_home_for_test();
        let temp = tempfile::tempdir().unwrap();
        let previous_codex_home = std::env::var_os("CODEX_HOME");
        let home = temp.path().join("codex-home");
        let sqlite = home.join("sqlite");
        std::fs::create_dir_all(&sqlite).unwrap();
        let db = rusqlite::Connection::open(sqlite.join("state_5.sqlite")).unwrap();
        db.execute_batch(
            "CREATE TABLE threads (id TEXT PRIMARY KEY, rollout_path TEXT, title TEXT, cwd TEXT, archived INTEGER, updated_at_ms INTEGER);\
             INSERT INTO threads VALUES ('new', '', 'Newest', '/work/a', 0, 30);\
             INSERT INTO threads VALUES ('old', '', 'Archived', '/work/a', 1, 20);\
             INSERT INTO threads VALUES ('far', '', 'Needle', '/work/b', 0, 10);",
        )
        .unwrap();
        drop(db);
        unsafe {
            std::env::set_var("CODEX_HOME", &home);
        }
        let request = |query: &str, archived: Option<bool>| ListLocalSessionsRequest {
            offset: 0,
            limit: 1,
            query: query.to_string(),
            cwd: None,
            archived,
            source_group_key: None,
        };
        let active = list_local_sessions_blocking(Some(request("", Some(false))));
        let archived = list_local_sessions_blocking(Some(request("", Some(true))));
        let search = list_local_sessions_blocking(Some(request("  needle ", None)));
        restore_codex_home(previous_codex_home);

        assert_eq!(active.payload.total_count, 2);
        assert!(active.payload.has_more);
        assert_eq!(active.payload.archived, Some(false));
        assert_eq!(active.payload.projects.len(), 2);
        assert_eq!(archived.payload.total_count, 1);
        assert_eq!(archived.payload.sessions[0].id, "old");
        assert_eq!(search.payload.total_count, 1);
        assert_eq!(search.payload.sessions[0].id, "far");
        assert_eq!(search.payload.query, "needle");
    }

    fn create_minimal_thread_db(path: &Path, id: &str, title: &str, updated_at_ms: i64) {
        let db = rusqlite::Connection::open(path).unwrap();
        db.execute(
            "CREATE TABLE threads (id TEXT PRIMARY KEY, rollout_path TEXT, title TEXT, updated_at_ms INTEGER)",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO threads VALUES (?1, '', ?2, ?3)",
            (id, title, updated_at_ms),
        )
        .unwrap();
    }

    fn thread_count(path: &Path, id: &str) -> i64 {
        let db = rusqlite::Connection::open(path).unwrap();
        db.query_row("SELECT COUNT(*) FROM threads WHERE id = ?1", [id], |row| {
            row.get::<_, i64>(0)
        })
        .unwrap()
    }

    fn restore_codex_home(previous: Option<std::ffi::OsString>) {
        unsafe {
            if let Some(value) = previous {
                std::env::set_var("CODEX_HOME", value);
            } else {
                std::env::remove_var("CODEX_HOME");
            }
        }
    }

    #[test]
    fn apply_relay_profile_to_home_with_switch_rules_preserves_custom_provider_id() {
        let temp = tempfile::tempdir().unwrap();
        let profile = RelayProfile {
            relay_mode: codex_plus_core::settings::RelayMode::PureApi,
            protocol: codex_plus_core::settings::RelayProtocol::Responses,
            config_contents: "model_provider = \"ai\"\nmodel = \"gpt-image-2\"\n\n[model_providers.ai]\nname = \"ai\"\nwire_api = \"responses\"\nrequires_openai_auth = true\nbase_url = \"https://ahg.codes\"\n"
                .to_string(),
            auth_contents: "{}\n".to_string(),
            ..RelayProfile::default()
        };

        codex_plus_core::relay_config::apply_relay_profile_to_home_with_switch_rules(
            temp.path(),
            &profile,
            "",
        )
        .unwrap();

        let applied = std::fs::read_to_string(temp.path().join("config.toml")).unwrap();
        assert!(applied.contains("model_provider = \"ai\""));
        assert!(applied.contains("[model_providers.ai]"));
        assert!(!applied.contains("[model_providers.custom]"));
    }

    #[test]
    fn archiving_updates_all_managed_copies_and_rolls_back_on_ignored_update() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        std::fs::create_dir(home.join("sqlite")).unwrap();
        let active = home.join("state_5.sqlite");
        let other = home.join("sqlite/state_5.sqlite");
        let independent = home.join("sqlite/independent-backup.sqlite");
        for path in [&active, &other, &independent] {
            rusqlite::Connection::open(path).unwrap().execute_batch(
                "CREATE TABLE threads(id TEXT PRIMARY KEY, archived INTEGER, archived_at INTEGER);
                 INSERT INTO threads VALUES('t1',1,123);"
            ).unwrap();
        }
        let paths = managed_archive_paths(home).unwrap();
        let state = |path: &Path| rusqlite::Connection::open(path).unwrap().query_row(
            "SELECT archived FROM threads WHERE id = 't1'", [], |row| row.get::<_, i64>(0)
        ).unwrap();
        let db = rusqlite::Connection::open(&active).unwrap();
        db.execute_batch("CREATE TRIGGER block BEFORE UPDATE ON threads BEGIN SELECT RAISE(IGNORE); END;").unwrap();
        assert!(archive_one_local_session(&paths, "t1", false).is_err());
        assert_eq!((state(&active), state(&other)), (1, 1));
        db.execute_batch("DROP TRIGGER block").unwrap();
        db.execute_batch(
            "CREATE TRIGGER reset_time AFTER UPDATE OF archived ON threads
             BEGIN UPDATE threads SET archived_at = 123 WHERE id = NEW.id; END;"
        ).unwrap();
        assert!(archive_one_local_session(&paths, "t1", false).is_err());
        assert_eq!((state(&active), state(&other)), (1, 1));
        db.execute_batch("DROP TRIGGER reset_time").unwrap();
        archive_one_local_session(&paths, "t1", false).unwrap();
        assert_eq!((state(&active), state(&other), state(&independent)), (0, 0, 1));
        std::fs::write(home.join("sqlite/codex-dev.db"), "unreadable database").unwrap();
        let paths = managed_archive_paths(home).unwrap();
        assert!(archive_one_local_session(&paths, "t1", true).is_err());
        assert_eq!((state(&active), state(&other), state(&independent)), (0, 0, 1));
    }

    #[test]
    fn archiving_keeps_both_copies_on_a_reader_blocking_the_second_database() {
        let temp = tempfile::tempdir().unwrap();
        let paths = [temp.path().join("state_5.sqlite"), temp.path().join("codex-dev.db")];
        for path in &paths {
            rusqlite::Connection::open(path).unwrap().execute_batch(
                "PRAGMA journal_mode = DELETE;
                 CREATE TABLE threads(id TEXT PRIMARY KEY, archived INTEGER);
                 INSERT INTO threads VALUES ('t1', 0);"
            ).unwrap();
        }
        let reader = rusqlite::Connection::open(&paths[1]).unwrap();
        reader.execute_batch("BEGIN; SELECT * FROM threads;").unwrap();
        let state = || paths.each_ref().map(|path| {
            rusqlite::Connection::open(path).unwrap()
                .query_row("SELECT archived FROM threads WHERE id = 't1'", [], |row| row.get::<_, i64>(0))
                .unwrap()
        });
        assert!(archive_one_local_session(&paths, "t1", true).is_err());
        assert_eq!(state(), [0, 0]);
        reader.execute_batch("ROLLBACK").unwrap();
        archive_one_local_session(&paths, "t1", true).unwrap();
        assert_eq!(state(), [1, 1]);
    }

    #[test]
    fn archiving_writes_archived_at_in_seconds_like_codex() {
        let temp = tempfile::tempdir().unwrap();
        let db = temp.path().join("state_5.sqlite");
        let connection = rusqlite::Connection::open(&db).unwrap();
        connection
            .execute_batch("CREATE TABLE threads(id TEXT PRIMARY KEY, archived INTEGER NOT NULL DEFAULT 0, archived_at INTEGER); INSERT INTO threads(id) VALUES('t1');")
            .unwrap();
        drop(connection);
        archive_one_local_session(std::slice::from_ref(&db), "t1", true).unwrap();
        let connection = rusqlite::Connection::open(&db).unwrap();
        let (archived, archived_at): (i64, i64) = connection
            .query_row(
                "SELECT archived, archived_at FROM threads WHERE id='t1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        assert_eq!(archived, 1);
        assert!(
            (archived_at - now).abs() < 60,
            "archived_at 必须是秒：{archived_at}"
        );
        drop(connection);
        archive_one_local_session(std::slice::from_ref(&db), "t1", false).unwrap();
    }

    #[test]
    fn save_relay_file_in_home_only_allows_known_files() {
        let temp = tempfile::tempdir().unwrap();

        save_relay_file_in_home(temp.path(), "config", "model = \"gpt-5\"\n").unwrap();
        save_relay_file_in_home(temp.path(), "auth", "{}\n").unwrap();

        assert_eq!(
            std::fs::read_to_string(temp.path().join("config.toml")).unwrap(),
            "model = \"gpt-5\"\n"
        );
        assert_eq!(
            std::fs::read_to_string(temp.path().join("auth.json")).unwrap(),
            "{}\n"
        );
        assert!(save_relay_file_in_home(temp.path(), "../bad", "").is_err());
    }

    #[test]
    fn config_save_applies_official_deepseek_responses_compatibility() {
        let profile = RelayProfile {
            id: "custom-deepseek".to_string(),
            base_url: "https://api.deepseek.com/".to_string(),
            upstream_base_url: "https://api.deepseek.com/".to_string(),
            protocol: codex_plus_core::settings::RelayProtocol::Responses,
            ..RelayProfile::default()
        };
        let config = r#"[features]
unified_exec = true
code_mode_only = true

[features.code_mode]
enabled = true
"#;

        let prepared = prepare_relay_file_contents("config", config, &profile).unwrap();

        assert!(prepared.contains("unified_exec = true"));
        assert!(prepared.contains("code_mode_only = false"));
        assert!(prepared.contains("enabled = false"));
    }

    #[test]
    fn config_save_preserves_third_party_responses_and_deepseek_chat_completions() {
        let config = r#"[features]
code_mode_only = true

[features.code_mode]
enabled = true
"#;
        let third_party = RelayProfile {
            base_url: "https://relay.example/v1".to_string(),
            upstream_base_url: "https://relay.example/v1".to_string(),
            protocol: codex_plus_core::settings::RelayProtocol::Responses,
            ..RelayProfile::default()
        };
        let chat_completions = RelayProfile {
            base_url: "https://api.deepseek.com/".to_string(),
            upstream_base_url: "https://api.deepseek.com/".to_string(),
            protocol: codex_plus_core::settings::RelayProtocol::ChatCompletions,
            ..RelayProfile::default()
        };

        assert_eq!(
            prepare_relay_file_contents("config", config, &third_party).unwrap(),
            config
        );
        assert_eq!(
            prepare_relay_file_contents("config", config, &chat_completions).unwrap(),
            config
        );
    }

    #[test]
    /// #1972：用户误把 Codex++ 自己的 exe 选成了「Codex 应用路径」——文件选择器
    /// 只按 exe 扩展名过滤，拦不住。以前无效路径会原样存进 settings.json，而
    /// launcher 拿到显式无效 --app-path 又不回退自动探测，于是启动永久失败，
    /// 只能手改配置文件才能恢复。
    fn normalize_settings_before_save_drops_an_invalid_codex_app_path() {
        let codex_plus_own_exe = if cfg!(windows) {
            r"D:\Codex++\codex-plus-plus.exe"
        } else {
            "/Applications/Codex++/codex-plus-plus"
        };
        let settings = BackendSettings {
            codex_app_path: codex_plus_own_exe.to_string(),
            ..BackendSettings::default()
        };

        let normalized = normalize_settings_before_save(settings);

        // 清空而不是留着：留着就会被当成显式 --app-path 传下去，永久失败
        assert!(
            normalized.codex_app_path.is_empty(),
            "指向 Codex++ 自身的路径不该落库，实际是 {}",
            normalized.codex_app_path
        );
    }

    #[test]
    fn normalize_settings_before_save_clamps_helper_body_limit() {
        let settings = BackendSettings {
            helper_max_request_body_mib: 9999,
            ..BackendSettings::default()
        };
        assert_eq!(
            normalize_settings_before_save(settings).helper_max_request_body_mib,
            512
        );

        let settings = BackendSettings {
            helper_max_request_body_mib: 1,
            ..BackendSettings::default()
        };
        assert_eq!(
            normalize_settings_before_save(settings).helper_max_request_body_mib,
            32
        );
    }

    #[test]
    fn normalize_settings_before_save_keeps_an_empty_codex_app_path_empty() {
        let settings = BackendSettings {
            codex_app_path: "   ".to_string(),
            ..BackendSettings::default()
        };

        assert!(
            normalize_settings_before_save(settings)
                .codex_app_path
                .is_empty()
        );
    }

    #[test]
    fn backfill_request_preserves_identity_unless_explicitly_adopted() {
        let settings = serde_json::to_value(BackendSettings::default()).unwrap();
        let request: BackfillRelayProfileRequest = serde_json::from_value(json!({
            "settings": settings, "profileId": "profile-a"
        }))
        .unwrap();
        assert!(!request.adopt_provider_identity);
        let request: BackfillRelayProfileRequest = serde_json::from_value(json!({
            "settings": settings, "profileId": "profile-a", "adoptProviderIdentity": true
        }))
        .unwrap();
        assert!(request.adopt_provider_identity);
    }

    #[test]
    fn normalize_settings_before_save_preserves_profile_context_until_manual_extract() {
        let settings = BackendSettings {
            relay_common_config_contents: "[mcp_servers.context7]\ncommand = \"npx\"\n".to_string(),
            relay_profiles: vec![RelayProfile {
                use_common_config: false,
                config_contents: "model = \"gpt-5\"\n\n[mcp_servers.context7]\ncommand = \"npx\"\n"
                    .to_string(),
                ..RelayProfile::default()
            }],
            ..BackendSettings::default()
        };

        let normalized = normalize_settings_before_save(settings);

        assert!(
            normalized.relay_profiles[0]
                .config_contents
                .contains("model = \"gpt-5\"")
        );
        assert!(
            normalized.relay_profiles[0]
                .config_contents
                .contains("[mcp_servers.context7]")
        );
        assert!(
            normalized
                .relay_context_config_contents
                .contains("[mcp_servers.context7]")
        );
        assert!(
            !normalized
                .relay_common_config_contents
                .contains("[mcp_servers")
        );
    }

    #[test]
    fn normalize_settings_before_save_ignores_legacy_launch_mode_and_preserves_provider_mode() {
        let settings: BackendSettings = serde_json::from_value(json!({
            "activeRelayId": "api", "launchMode": "relay",
            "relayProfiles": [{ "id": "api", "name": "API", "relayMode": "pureApi" }],
        }))
        .unwrap();
        let normalized = normalize_settings_before_save(settings);
        assert_eq!(
            normalized.relay_profiles[0].relay_mode,
            codex_plus_core::settings::RelayMode::PureApi
        );
        assert!(
            serde_json::to_value(&normalized)
                .unwrap()
                .get("launchMode")
                .is_none()
        );
    }

    #[test]
    fn lite_skills_manager_only_targets_codex() {
        let _guard = lock_codex_home_for_test();
        let manager = default_skills_manager().unwrap();
        // 迁移包会跳过未登记的客户端，不能因本机安装了其他工具而重新启用。
        assert!(manager.agent_dirs().is_empty());
        for agent in ["claude", "grok", "opencode", "dsh", "unknown"] {
            let result = tauri::async_runtime::block_on(set_skill_enabled_for(
                agent.into(),
                "test-only".into(),
                true,
                Some(false),
                None,
            ))
            .unwrap();
            assert_eq!(result.status, "failed");
            assert!(result.message.contains("仅支持 Codex"));
        }
    }

    #[test]
    fn list_tools_only_reports_codex_even_when_another_tool_was_active() {
        let _guard = lock_codex_home_for_test();
        let temp = tempfile::tempdir().unwrap();
        let settings_path = temp.path().join("settings.json");
        let previous = codex_plus_core::paths::set_settings_path_for_tests(Some(settings_path.clone()));

        let settings = BackendSettings {
            active_relay_id: "supplier-a".to_string(),
            relay_profiles: vec![RelayProfile {
                id: "supplier-a".to_string(),
                name: "供应商 A".to_string(),
                relay_mode: codex_plus_core::settings::RelayMode::PureApi,
                ..RelayProfile::default()
            }],
            tools: [(
                codex_plus_core::tools::ToolId::Grok,
                codex_plus_core::tools::ToolConfig {
                    relay_profiles: vec![RelayProfile {
                        id: "grok-a".to_string(),
                        name: "Grok 供应商".to_string(),
                        ..RelayProfile::default()
                    }],
                    active_relay_id: "grok-a".to_string(),
                    ..codex_plus_core::tools::ToolConfig::default()
                },
            )]
            .into_iter()
            .collect(),
            ..BackendSettings::default()
        };
        let mut raw = serde_json::to_value(settings).unwrap();
        raw["activeTool"] = serde_json::json!("grok");
        std::fs::write(settings_path, serde_json::to_vec(&raw).unwrap()).unwrap();

        let result = list_tools();
        codex_plus_core::paths::set_settings_path_for_tests(previous);

        assert_eq!(result.status, "ok");
        assert_eq!(result.payload.active_tool, "codex");

        let codex = result
            .payload
            .tools
            .iter()
            .find(|tool| tool.id == "codex")
            .expect("codex 必须在工具列表里");
        assert!(codex.switchable);
        assert!(codex.active);
        assert_eq!(codex.active_relay_name.as_deref(), Some("供应商 A"));
        assert_eq!(codex.relay_count, 1);
        assert_eq!(result.payload.tools.len(), 1);
    }

    #[test]
    fn normalize_settings_before_save_preserves_official_profile_auth() {
        let settings = BackendSettings {
            relay_profiles: vec![RelayProfile {
                relay_mode: codex_plus_core::settings::RelayMode::Official,
                official_mix_api_key: false,
                auth_contents: r#"{"auth_mode":"chatgpt","tokens":{"access_token":"edited"}}"#
                    .to_string(),
                config_contents: "model_provider = \"custom\"\n".to_string(),
                ..RelayProfile::default()
            }],
            ..BackendSettings::default()
        };

        let normalized = normalize_settings_before_save(settings);

        let auth_json: serde_json::Value =
            serde_json::from_str(&normalized.relay_profiles[0].auth_contents).unwrap();
        assert_eq!(
            auth_json,
            serde_json::json!({
                "auth_mode": "chatgpt",
                "tokens": {
                    "access_token": "edited"
                }
            })
        );
        assert!(normalized.relay_profiles[0].config_contents.is_empty());
    }

    #[test]
    fn normalizing_common_config_keeps_literal_examples_in_both_documents() {
        let common = r#"developer_instructions = """
[mcp_servers.sample]
command = "demo"
"""
[mcp_servers.sample]
command = "real"
[features]
goals = true
"#;
        let profile_config = r#"model = "example"
instructions = '''
[features]
goals = false
[mcp_servers.sample]
command = "keep"
'''
[features]
custom = true
"#;
        let normalized = normalize_settings_before_save(BackendSettings {
            relay_common_config_contents: common.into(),
            relay_profiles: vec![RelayProfile {
                use_common_config: true,
                config_contents: profile_config.into(),
                ..RelayProfile::default()
            }],
            ..BackendSettings::default()
        });
        let joined = relay_combined_common_config(&normalized).parse::<toml_edit::DocumentMut>().unwrap();
        assert_eq!(joined["features"]["goals"].as_bool(), Some(true));
        assert_eq!(joined["mcp_servers"]["sample"]["command"].as_str(), Some("real"));
        assert!(joined["developer_instructions"].as_str().unwrap().contains("demo"));
        let profile = normalized.relay_profiles[0].config_contents.parse::<toml_edit::DocumentMut>().unwrap();
        assert!(profile["instructions"].as_str().unwrap().contains("keep"));
        assert_eq!(profile["features"]["custom"].as_bool(), Some(true));
    }

    #[test]
    fn normalize_settings_before_save_strips_common_from_enabled_profile() {
        let settings = BackendSettings {
            relay_common_config_contents: r#"model_reasoning_effort = "high"

[features]
goals = true

[plugins."superpowers@openai-curated"]
enabled = true
"#
            .to_string(),
            relay_profiles: vec![RelayProfile {
                use_common_config: true,
                config_contents: r#"model = "gpt-5"
model_reasoning_effort = "high"

[features]
goals = true
model_reasoning_effort = "high"

[plugins."superpowers@openai-curated"]
enabled = true
"#
                .to_string(),
                ..RelayProfile::default()
            }],
            ..BackendSettings::default()
        };

        let normalized = normalize_settings_before_save(settings);
        let config = &normalized.relay_profiles[0].config_contents;

        assert!(config.contains("model = \"gpt-5\""));
        assert!(!config.contains("model_reasoning_effort"));
        // `goals` is an explicit per-profile override and must survive
        // normalization even when it matches the common configuration.
        assert!(config.contains("[features]"));
        assert!(config.contains("goals = true"));
        assert!(!config.contains("[plugins.\"superpowers@openai-curated\"]"));
    }

    #[test]
    fn normalize_settings_before_save_preserves_explicit_false_goals_override() {
        let settings = BackendSettings {
            relay_common_config_contents: "[features]\ngoals = true\nfast_mode = true\n"
                .to_string(),
            relay_profiles: vec![RelayProfile {
                use_common_config: true,
                config_contents: "model = \"gpt-5\"\n[features]\ngoals = false\n".to_string(),
                ..RelayProfile::default()
            }],
            ..BackendSettings::default()
        };

        let normalized = normalize_settings_before_save(settings);
        let config = &normalized.relay_profiles[0].config_contents;
        assert!(config.contains("goals = false"));
        assert!(!config.contains("fast_mode = true"));
    }

    #[test]
    fn normalize_settings_before_save_repairs_invalid_profile_common_duplication() {
        let settings = BackendSettings {
            relay_common_config_contents: r#"model_reasoning_effort = "high"

[marketplaces.openai-bundled]
last_updated = "2026-05-25T11:52:46Z"
"#
            .to_string(),
            relay_profiles: vec![RelayProfile {
                use_common_config: true,
                config_contents: r#"model = "gpt-5"
model_reasoning_effort = "high"

[marketplaces.openai-bundled]
last_updated = "2026-05-25T11:52:46Z"

[marketplaces.openai-bundled]
last_updated = "2026-05-25T11:52:46Z"
"#
                .to_string(),
                ..RelayProfile::default()
            }],
            ..BackendSettings::default()
        };

        let normalized = normalize_settings_before_save(settings);
        let config = &normalized.relay_profiles[0].config_contents;

        assert!(config.contains("model = \"gpt-5\""));
        assert!(!config.contains("model_reasoning_effort"));
        assert!(!config.contains("[marketplaces.openai-bundled]"));
    }

    #[test]
    fn normalize_settings_before_save_removes_model_catalog_from_common_config() {
        let settings = BackendSettings {
            relay_common_config_contents: r#"model_catalog_json = "C:\\Users\\Administrator\\.codex\\model-catalogs\\relay-a.json"
model_catalog_json = 'C:\Users\Administrator\.codex\model-catalogs\relay-b.json'
model_reasoning_effort = "high"
"#
            .to_string(),
            ..BackendSettings::default()
        };

        let normalized = normalize_settings_before_save(settings);

        assert!(
            !normalized
                .relay_common_config_contents
                .contains("model_catalog_json")
        );
        assert!(
            normalized
                .relay_common_config_contents
                .contains("model_reasoning_effort = \"high\"")
        );
    }

    #[test]
    fn context_entry_commands_update_settings_payload() {
        let settings = BackendSettings::default();
        let upsert = upsert_context_entry_blocking(ContextEntryRequest {
            settings: settings.clone(),
            kind: "mcp".to_string(),
            id: "context7".to_string(),
            toml_body: "command = \"npx\"\n".to_string(),
        });

        assert_eq!(upsert.status, "ok");
        assert!(
            upsert
                .payload
                .settings
                .relay_context_config_contents
                .contains("[mcp_servers.context7]")
        );

        let listed = list_context_entries(ContextSettingsRequest {
            settings: upsert.payload.settings.clone(),
        });
        assert_eq!(listed.payload.entries.mcp_servers[0].id, "context7");

        let deleted = delete_context_entry(ContextDeleteRequest {
            settings: upsert.payload.settings,
            kind: "mcp".to_string(),
            id: "context7".to_string(),
        });
        assert_eq!(deleted.status, "ok");
        assert!(
            !deleted
                .payload
                .settings
                .relay_context_config_contents
                .contains("[mcp_servers.context7]")
        );
    }

    #[test]
    fn open_external_url_rejects_non_http_urls() {
        let result = open_external_url("file:///C:/Windows/win.ini".to_string());

        assert_eq!(result.status, "failed");
        assert!(result.message.contains("只允许打开 http 或 https 链接"));
    }
}
