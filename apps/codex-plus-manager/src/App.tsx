import type { McpSaveOptions } from "./agent-mcp-model";
import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import { open, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { Languages, Moon, Rocket, Sun, AppWindow } from "lucide-react";
import { keepUserScriptRuntime, managerExtensionPages, managerPageOverrideConflicts, managerPageOverrides, type ManagerExtensionPage } from "./extension-manager-pages";
import { Suspense, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore, type SetStateAction } from "react";
import { Badge as UiBadge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { rebaseSettingsEdits, rebaseSettingsReceipt } from "./settings-rebase";
import { contextEntriesByKind, dedupeContextEntryList, type CodexContextEntries, type CodexContextEntry, type ContextKind } from "./context-config-text";
import { MAIN_WINDOW_READY_EVENT, parseTrayRequest, TRAY_REQUEST_EVENT, TRAY_RESULT_EVENT, TRAY_LANGUAGE_EVENT, type TrayRequest, type TrayResult } from "./tray-panel-model";
import { AppDialogHost, appConfirm } from "./app-dialog";
import { GatewayNavContext, publishGatewayPayload } from "./gateway-store";
import { CommandPalette, type PaletteCommand } from "./CommandPalette";
import { agentModels, payloadForAgent, draftFromBinding, bindingFromDraft, maskAccountName, validateDraft, type GatewayPayload, type GatewayResult, type UsageRange } from "./gateway-model";
import type { NativeAuthResult } from "./native-auth-model";
import { UsageTabs, onOpenRequestLog, type RequestLogFocus } from "./UsageTabs";
import { LocalServiceTabs } from "./LocalServiceTabs";
import { agentTabGroups, pageVisibleForTool } from "./page-groups";
import { keepIfSame, usePolling } from "./use-polling";
import { isWindowVisible, subscribeWindowVisibility } from "./window-visibility";
import { useStableCallbacks } from "./use-stable-callbacks";
import { isRouteAlias, resolveRouteAlias } from "./route-aliases";
import { CodexLaunchButton, type CodexLaunchState } from "./CodexLaunchButton";
import { OnboardingSetup } from "./OnboardingSetup";
import { hasCodexEnhancements } from "./onboarding-setup-model";
import { markSetupSeen, resolveSetupAutoOpen, saveSetupState, setupAutoOpenPossible, setupCardNeeded } from "./onboarding-setup-store";
import { OpenAgentConfig } from "./AgentConfigEditor";
import { AgentDisconnectDialog } from "./AgentDisconnectDialog";
import { TOUR_STORAGE_KEY, TOUR_VERSION } from "./onboarding-model";
import "./ToolPages.css";
import { BACKEND_SETTINGS_CHANGED_EVENT } from "./settings-events";
import { McpPage } from "./ManagementPages";
import { useSkillInstallers } from "./SkillInstaller";
import { ProjectSessionPage } from "./ProjectSessionPage";
import { sessionDeleteSucceeded, sameLocalSessionFilter, type ListSourceGroupSessionsRequest, type LocalSessionFilter, type SessionSourceRule } from "./management-model";
import { managerNavigationDestination, type ManagerNavigationIntent } from "./enhancement-navigation";
import { shouldBackfillRelayProfileBeforeSwitch } from "./relay-live-files";
import {
  providerSyncStreamPercent,
  resolveProviderSyncCompletion,
  type ProviderSyncStreamProgress,
} from "./provider-sync-flow";
import { preferredProviderSyncTarget } from "./provider-sync-target";
import { resolveLaunchStatus, launchCompletionNotice, classifyCodexExitNotice } from "./launch-status";
import { subscribeLanguage, getLanguage, t, tf, setLanguage } from "@/i18n";
import { relayProfileSwitchValidation, isAggregateRelayProfile, activeRelayProfile, configureRelayProfileEditing, createRelayProfile, syncLegacyRelayFields } from "./relay-profile-editing";
import { webSearchSettingsIssue } from "./web-search-settings";
import {
  applyResolvedTheme,
  loadThemePreference,
  resolveTheme,
  storeThemePreference,
  syncMainWindowTheme,
  systemPrefersDark,
  toggledThemePreference,
  watchSystemTheme,
  type ThemePreference,
} from "./theme-mode";
import { coordinateMainWindowReady } from "./main-window-ready";
import { waitInitialDisplayReady } from "./DisplaySettings";
import type {
  Actions,
  AutoSaveOutcome,
  AutoTakeoverResult,
  BackendSettings,
  CcsProvidersResult,
  CommandResult,
  DiagnosticsResult,
  EnvConflict,
  EnvConflictsResult,
  ExtractRelayCommonConfigResult,
  LiveConflictResolution,
  LiveContextEntriesResult,
  LocalSession,
  LocalSessionsResult,
  LogsResult,
  McpImportPreviewResult,
  NoticeAction,
  NoticeState,
  OverviewResult,
  ProviderDoctorResult,
  ProviderImportRequest,
  ProviderSyncPayload,
  ProviderSyncProgress,
  ProviderSyncTargetsResult,
  RelayEnvironmentResult,
  RelayFilesResult,
  RelayProfile,
  SessionIndexCleanupCandidate,
  SessionIndexRepairReport,
  SettingsPayload,
  SettingsResult,
  SaveSessionSourceRulesResult,
  SaveSessionRetentionPolicyResult,
  SessionRetentionPolicyInput,
  Status,
  Theme,
  ToolEntry,
  UserScriptInventory,
  WatcherResult,
} from "./app-types";
import {
  CODEX_GATEWAY_RELAY_ID,
  contextEntriesFromSettings,
  contextSelectionForAllEntries,
  defaultSettings,
  enhancementPlatform,
  isSuccessStatus,
  normalizeSettings,
  SettingsAutoSave,
  statusClass,
  statusLabel,
  stringifyError,
  webSearchSettingsValidationMessage,
} from "./app-shared";
import {
  agentEntryRoute,
  agentHomeRoute,
  agentRoutes,
  customizeRoutes,
  gatewayNavigationRoutes,
  gatewayRouteByTab,
  gatewayTabByRoute,
  globalNavigationRoutes,
  isKnownRoute,
  lastAgentRoute,
  managementNavigationRoutes,
  navAliasRoute,
  navigationSections,
  type Route,
  routes,
  routeSubtitle,
  type RouteTarget,
  routeTitle,
  routeTool,
  settingsModeRoutes,
  isLocalServiceRoute,
  type ToolId,
} from "./routes";
import { HomeScreen } from "./HomeScreen";
import {
  ResourceImportDialog,
  type PendingResourceImportPayload,
  type ResourceImportConfirmOptions,
} from "./ResourceImportDialog";
import {
  LiveConflictDialog,
  NoticeDialog,
  PendingProviderImportDialog,
  SessionIndexCleanupDialog,
} from "./AppDialogs";
import { LegacyRelayGatewayHint, ProxySettingsScreen, RelayScreen } from "./RelayScreen";
import { activeSettingsEntry, AppSidebar, CustomizeTabs, settingsNavEntries } from "./AppSidebar";
import { lazyNamed, PageFallback, preloadLazyPages } from "./lazy-page";
import { PageErrorBoundary } from "./page-error-boundary";

// 不常用的页面按需加载（首页、侧栏、Codex 连接 / 会话 / MCP 等常用页仍随主界面一起加载）。
const GatewayPage = lazyNamed(() => import("./GatewayPage"), "GatewayPage");
const HubOverview = lazyNamed(() => import("./HubOverview"), "HubOverview");
const SkillsPage = lazyNamed(() => import("./SkillsPage"), "SkillsPage");
const PromptsPage = lazyNamed(() => import("./PromptsPage"), "PromptsPage");
const PluginMarketScreen = lazyNamed(() => import("./PluginMarketScreen"), "PluginMarketScreen");
const UserScriptsScreen = lazyNamed(() => import("./ExtensionsPage"), "UserScriptsScreen");
const EnhanceScreen = lazyNamed(() => import("./ExtensionsPage"), "EnhanceScreen");
const ExtensionManagerPanel = lazyNamed(() => import("./ExtensionManagerPanel"), "ExtensionManagerPanel");
const GlobalSettingsScreen = lazyNamed(() => import("./SettingsScreens"), "GlobalSettingsScreen");
const AboutScreen = lazyNamed(() => import("./SettingsScreens"), "AboutScreen");
const AppSettingsFocus = lazyNamed(() => import("./SettingsScreens"), "AppSettingsFocus");
const MaintenanceScreen = lazyNamed(() => import("./SettingsScreens"), "MaintenanceScreen");
const AgentSettingsScreen = lazyNamed(() => import("./SettingsScreens"), "AgentSettingsScreen");
const SharedServiceSettings = lazyNamed(() => import("./SettingsScreens"), "SharedServiceSettings");
const WebSearchSettingsPanel = lazyNamed(() => import("./SettingsScreens"), "WebSearchSettingsPanel");
const RequestRetrySettings = lazyNamed(() => import("./SettingsScreens"), "RequestRetrySettings");
const AgentCachePanel = lazyNamed(() => import("./agent-cache"), "AgentCachePanel");
const OnboardingTour = lazyNamed(() => import("./OnboardingTour"), "OnboardingTour");
const RequestLogScreen = lazyNamed(() => import("./RequestLogScreen"), "RequestLogScreen");
const RelayCommonConfigScreen = lazyNamed(() => import("./RelayEditor"), "RelayCommonConfigScreen");
const SessionRepairPanel = lazyNamed(() => import("./SessionRepairPanel"), "SessionRepairPanel");
type LaunchCommandResult = CommandResult<{
  launchStartedAtMs?: number;
  nativeBrowserRestoreFailed?: boolean;
}>;

type ToolsResult = {
  status: string;
  message: string;
  tools: ToolEntry[];
  activeTool: string;
};

/** apply_context_entry：saved 是保存后的设置，liveEntries 是同步后 live config.toml 里的条目（失败的那一步之后为 null）。 */
type AppliedContextEntryResult = CommandResult<{
  saved: SettingsPayload | null;
  liveEntries: CodexContextEntries | null;
}>;

type RelayResult = CommandResult<{
  authenticated: boolean;
  authSource: string;
  accountLabel: string | null;
  configPath: string;
  configured: boolean;
  requiresOpenaiAuth: boolean;
  hasBearerToken: boolean;
  backupPath: string | null;
}>;

type RelayPayload = Omit<RelayResult, "status" | "message">;

type DeleteLocalSessionsResult = CommandResult<{
  results: Array<{ sessionId: string; title: string; deleted: boolean; message: string }>;
  succeeded: number;
  failed: number;
  undoToken: string | null;
}>;

type DeleteLocalSessionResult = CommandResult<{
  status: string;
  session_id: string;
  message: string;
  undo_token: string | null;
  backup_path: string | null;
}>;

type ContextEntriesResult = CommandResult<{
  settings: BackendSettings;
  entries: CodexContextEntries;
}>;

type RelaySwitchResult = CommandResult<{
  settings: BackendSettings;
  settingsPath: string;
  user_scripts: unknown;
  relay: RelayPayload;
  /** 实时配置 endpoint 被外部改过而停下时才有（#2666）。 */
  liveConflict?: { profileId: string; profileName: string };
}>;

type SettingsBackfillResult = CommandResult<{
  settings: BackendSettings;
  liveConflict?: boolean;
}>;

type RelayProfileTestResult = CommandResult<{
  httpStatus: number;
  endpoint: string;
  responsePreview: string;
  protocolValid: boolean;
  completionStatus: "completed" | "incomplete" | "failed";
}>;

type RelayProfileModelsResult = CommandResult<{
  models: string[];
  endpoint: string;
}>;

type PendingProviderImportResult = CommandResult<{
  pending: ProviderImportRequest | null;
  /** pending 文件内容的指纹，确认 / 取消时带回。 */
  fingerprint?: string | null;
}>;

type PendingProviderImport = { request: ProviderImportRequest; fingerprint: string };

function pendingProviderImportFromResult(result: { pending: ProviderImportRequest | null; fingerprint?: string | null }): PendingProviderImport | null {
  return result.pending ? { request: result.pending, fingerprint: result.fingerprint ?? "" } : null;
}

type RemoveEnvConflictsResult = CommandResult<{
  removed: Array<{
    name: string;
    removedProcess: boolean;
    removedUser: boolean;
  }>;
  backupPath: string | null;
  remaining: EnvConflict[];
}>;

type SessionIndexCleanupPreviewPayload = {
  snapshotSha256: string;
  candidates: SessionIndexCleanupCandidate[];
};

type SessionIndexCleanupApplyPayload = {
  prunedEntries?: number;
  backupDir?: string | null;
};

type InstallResult = CommandResult<{
  silent_shortcut: { installed: boolean; path: string | null };
  management_shortcut: { installed: boolean; path: string | null };
}>;

function providerSyncProgressMessage(result: CommandResult<ProviderSyncPayload>): string {
  const changed = result.changedSessionFiles ?? 0;
  const rows = result.sqliteRowsUpdated ?? 0;
  const insertedCatalogRows = result.sqliteCatalogRowsInserted ?? 0;
  const removedCatalogRows = result.sqliteCatalogRowsRemoved ?? 0;
  const pruned = result.prunedSessionIndexEntries ?? 0;
  const target = result.targetProvider || t("当前 provider");
  const skipped = result.skippedLockedRolloutFiles?.length ?? 0;
  const prunedText = pruned ? tf("，清理 {0} 条失效任务索引", [pruned]) : "";
  const skippedText = skipped ? tf("，跳过 {0} 个占用文件", [skipped]) : "";
  const catalogText = insertedCatalogRows ? tf("，补齐 {0} 条侧边栏索引", [insertedCatalogRows]) : "";
  const catalogCleanupText = removedCatalogRows
    ? tf("，清理 {0} 条误列的子任务侧边栏索引", [removedCatalogRows])
    : "";
  return tf("已同步到 {0}：修复 {1} 个会话文件，更新 {2} 行数据库索引{3}{4}{5}{6}。", [
    target,
    changed,
    rows,
    catalogText,
    catalogCleanupText,
    prunedText,
    skippedText,
  ]);
}

const MANAGER_NAVIGATION_EVENT = "manager-navigation-requested";
/** 后端存下网页导入待确认项后发出（`src-tauri/src/lib.rs`）。 */
const PENDING_IMPORT_CHANGED_EVENT = "manager-pending-import-changed";
/** 窗口聚焦触发的概览刷新最短间隔。 */
const FOCUS_REFRESH_MIN_INTERVAL_MS = 5_000;
/** 轻量检查 Codex 进程是否还在的间隔（只在管理器窗口可见时查）。 */
const codexRunningPollMs = 5_000;

export function App() {
  const language = useSyncExternalStore(subscribeLanguage, getLanguage, getLanguage);
  const [themePreference, setThemePreference] = useState<ThemePreference>(() => loadThemePreference());
  const [systemDark, setSystemDark] = useState(() => systemPrefersDark());
  const theme: Theme = resolveTheme(themePreference, systemDark);
  const [route, setRouteState] = useState<Route>(() => loadInitialRoute());
  // 首页「今日」带来的时间段只对这次打开有效，侧栏仍使用上次手选的时间段。
  const [initialUsageRange, setInitialUsageRange] = useState<UsageRange>();
  // 启动后空闲时把按需加载的页面代码预先读进来：第一次切到这些页面也不用等（见 lazy-page.tsx）。
  useEffect(() => preloadLazyPages(), []);
  // 轮询、事件回调里读当前页用（闭包里的 route 可能是旧的）。
  const routeRef = useRef(route);
  routeRef.current = route;
  /** 合并后的「设置」页里要滚到的分组（原来跳「关于」的地方滚到关于、日志）。 */
  const [settingsFocus, setSettingsFocus] = useState<string | { label: string } | null>(() => initialSettingsFocus());
  /** 设置模式里整体设置页当前显示的卡片（一个分类一页）；深链到某张卡片时换到它所在的分类。 */
  const [settingsSections, setSettingsSections] = useState<string[]>(() => settingsSectionsFor(initialSettingsFocus() ?? "app-settings-general"));
  /** 从旧的「旧版代理设置」入口进来：「连接与供应商」页直接展开「高级」。 */
  const [relayAdvancedOpen, setRelayAdvancedOpen] = useState(() => initialPreviewRoute() === "relayEnvironment");
  const [relayCommonOpen, setRelayCommonOpen] = useState(false);
  /** 侧栏、命令面板或深链切页前，先确认是否丢弃当前页的草稿。 */
  const dirtyPage = useRef<"relayCommon" | "prompts" | "savingPrompt" | null>(null);
  const onPromptDirtyChange = useCallback((dirty: boolean, saving: boolean) => {
    dirtyPage.current = saving ? "savingPrompt" : dirty ? "prompts" : null;
  }, []);
  const confirmDiscard = useCallback(() => {
    if (dirtyPage.current === "savingPrompt") return false;
    return appConfirm(t("有未保存的修改，确定放弃吗？"), { title: t("放弃修改"), confirmText: t("放弃"), danger: true });
  }, []);
  const navigationSequence = useRef(0);
  const latestToolSwitch = useRef(0);
  const setRoute = useCallback(async (next: Route, navigation = ++navigationSequence.current) => {
    if (next === dirtyPage.current) return false;
    if (dirtyPage.current && !(await confirmDiscard())) return false;
    if (navigation !== navigationSequence.current) return false;
    dirtyPage.current = null;
    setRelayCommonOpen(false);
    if (next !== "gatewayUsage") setInitialUsageRange(undefined);
    setRouteState(next);
    return true;
  }, [confirmDiscard]);
  /** 进设置模式前停的页面：侧栏「返回」回到这里。 */
  const lastMainRoute = useRef<Route>("home");
  const [notice, setNotice] = useState<NoticeState | null>(null);
  const [liveConflictDialog, setLiveConflictDialog] = useState<{
    profileName: string;
    resolve: (choice: LiveConflictResolution | null) => void;
  } | null>(null);
  const [sessionIndexCleanupDialog, setSessionIndexCleanupDialog] = useState<{
    candidates: SessionIndexCleanupCandidate[];
    resolve: (selectedIds: string[] | null) => void;
  } | null>(null);
  const [overview, setOverview] = useState<OverviewResult | null>(null);
  const inventorySequence = useRef(0);
  const [settings, setSettingsWithRuntime] = useState<SettingsResult | null>(null);
  // 只有 refresh_user_script_inventory / reload_user_scripts 的返回值问过 Codex 页面、带各拓展的运行状态，
  // 它们用 setSettingsWithRuntime 整份替换。其余命令（保存设置、切「下次启动跳过拓展」、保存拓展配置、
  // 外部改设置后重新读取……）返回的 user_scripts 只扫了磁盘，启用的拓展一律是兜底的 not_loaded：
  // 直接替换会把本地列表里的「已加载」全冲成「未加载」，所以默认的 setSettings 沿用上一份清单的运行状态。
  const setSettings = useCallback((next: SetStateAction<SettingsResult | null>) => {
    setSettingsWithRuntime((current) => {
      const value = typeof next === "function" ? next(current) : next;
      if (!value || !current || value.user_scripts === current.user_scripts) return value;
      const userScripts = keepUserScriptRuntime(current.user_scripts, value.user_scripts);
      return userScripts === value.user_scripts ? value : { ...value, user_scripts: userScripts };
    });
  }, []);
  const [legacyDisconnectOpen, setLegacyDisconnectOpen] = useState(false);
  const [disconnectBusy, setDisconnectBusy] = useState(false);
  /** 断开本地服务成功后要切到的直连供应商：经本地服务时在列表里点了某个直连供应商的「使用」。 */
  const legacyDisconnectThen = useRef<string | null>(null);
  const [imageSettingsRequested, setImageSettingsRequested] = useState(false);
  const [addDirectProviderRequested, setAddDirectProviderRequested] = useState(false);
  // 外部改设置时要拿「上次读到的设置」与当前编辑比对，监听回调里读这个 ref 拿最新值。
  const settingsRequestSeqRef = useRef(0);
  const settingsRef = useRef<SettingsResult | null>(null);
  settingsRef.current = settings;
  const [relayFiles, setRelayFiles] = useState<RelayFilesResult | null>(null);
  const [envConflicts, setEnvConflicts] = useState<EnvConflictsResult | null>(null);
  const [relayEnvironment, setRelayEnvironment] = useState<RelayEnvironmentResult | null>(null);
  const [ccsProviders, setCcsProviders] = useState<CcsProvidersResult | null>(null);
  const [pendingProviderImport, setPendingProviderImport] = useState<PendingProviderImport | null>(null);
  const [pendingResourceImport, setPendingResourceImport] = useState<PendingResourceImportPayload | null>(null);
  const [resourceImportBusy, setResourceImportBusy] = useState(false);
  const resourceAction = useRef(false);
  const resourceLoad = useRef(0);
  const ccsLoad = useRef(0);
  const [localSessions, setLocalSessions] = useState<LocalSessionsResult | null>(null);
  const sessionsVisible = route === "sessions";
  const [sessionReadError, setSessionReadError] = useState("");
  const sessionsVisibleRef = useRef(sessionsVisible);
  sessionsVisibleRef.current = sessionsVisible;
  const localSessionsRef = useRef(localSessions);
  localSessionsRef.current = localSessions;
  const [liveContextEntries, setLiveContextEntries] = useState<CodexContextEntries | null>(null);
  const [logs, setLogs] = useState<LogsResult | null>(null);
  const [diagnostics, setDiagnostics] = useState<DiagnosticsResult | null>(null);
  const [watcher, setWatcher] = useState<WatcherResult | null>(null);
  const [paletteOpen, setPaletteOpen] = useState(false);
  /** 正在看的拓展页面（route === "extension" 时）。 */
  const [extensionPageKey, setExtensionPageKey] = useState<string | null>(null);
  /** 被拓展顶替、但用户点了「查看内置页面」的路由。 */
  const [builtinPagesShown, setBuiltinPagesShown] = useState<Set<string>>(() => new Set());
  const [tourOpen, setTourOpen] = useState(false);
  // 启动引导：setupOpen 表示还没做完也没关掉（侧栏有进度卡），wizardOpen 表示两步向导正开着。
  const [setupOpen, setSetupOpen] = useState(setupCardNeeded);
  const [wizardOpen, setWizardOpen] = useState(false);
  // 从设置里「重新打开引导」时换一个 key，让向导从第一步重新开始。
  const [setupRun, setSetupRun] = useState(0);
  // 侧栏底部给进度卡留的位置（设置模式的侧栏没有）。
  const [setupSlot, setSetupSlot] = useState<HTMLDivElement | null>(null);
  // 向导只在它从没出现过时自动打开，而且等设置文件读回来再决定（#2902 / #2936）：页面本地存储会丢，
  // 设置文件里可能记着它出现过。判定期间进度卡也先不出，免得它先闪一下再被向导盖住。
  // 由启动流程在设置读回来后判定一次（见下方启动 effect）。
  const [setupChecking, setSetupChecking] = useState(setupAutoOpenPossible);
  const closeSetup = (completed: boolean) => {
    saveSetupState(completed ? "completed" : "dismissed");
    setSetupOpen(false);
    setWizardOpen(false);
  };
  const closeTour = useCallback(() => {
    // 看完或跳过都记下来，下次不再自动弹出；设置页里可以重新打开。
    try { window.localStorage.setItem(TOUR_STORAGE_KEY, String(TOUR_VERSION)); } catch { /* 存不了就只影响本次 */ }
    setTourOpen(false);
  }, []);
  const [recoveryRefreshRequest, setRecoveryRefreshRequest] = useState(0);
  const [requestLogFocus, setRequestLogFocus] = useState<RequestLogFocus>({});
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.isComposing || event.keyCode === 229) return;
      if ((event.metaKey || event.ctrlKey) && !event.shiftKey && !event.altKey && event.key.toLowerCase() === "k") {
        event.preventDefault();
        if (wizardOpen || tourOpen) return;
        setPaletteOpen((open) => !open);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [wizardOpen, tourOpen]);
  useEffect(() => {
    if (wizardOpen || tourOpen) setPaletteOpen(false);
  }, [wizardOpen, tourOpen]);
  const [launchForm, setLaunchForm] = useState({
    appPath: "",
    debugPort: "9229",
    helperPort: "57321",
  });
  const prevLaunchStatusRef = useRef<string | null>(null);
  const handledTerminalLaunchRef = useRef<string | null>(null);
  const overviewRequestSequence = useRef(0);
  const launchPendingRef = useRef(false);
  const [launchPending, setLaunchPending] = useState(false);
  const [settingsForm, setSettingsForm] = useState<BackendSettings>({ ...defaultSettings });
  // 本地配置决定显示的供应商，Lite 的客户端始终为 Codex。
  const [toolEntries, setToolEntries] = useState<ToolEntry[]>([]);
  const activeTool = "codex";
  useEffect(() => {
    if (!globalNavigationRoutes.includes(route)) lastAgentRoute.set(activeTool, route);
  }, [route, activeTool]);
  const [providerSyncProgress, setProviderSyncProgress] = useState<ProviderSyncProgress>({
    active: false,
    percent: 0,
    message: t("尚未运行历史会话修复。"),
    result: null,
  });
  const [providerSyncTargets, setProviderSyncTargets] = useState<ProviderSyncTargetsResult | null>(null);
  const [sessionIndexRepairActive, setSessionIndexRepairActive] = useState(false);
  const sessionIndexRepairRunning = useRef(false);
  const sessionIndexReportLoading = useRef(false);
  const [sessionIndexRepairReport, setSessionIndexRepairReport] = useState<SessionIndexRepairReport | null>(null);
  const [sessionIndexRepairReportError, setSessionIndexRepairReportError] = useState<string | null>(null);
  const [selectedProviderSyncTarget, setSelectedProviderSyncTarget] = useState("");
  const [autoTakeover, setAutoTakeoverState] = useState<AutoTakeoverResult | null>(null);
  const [relaySwitching, setRelaySwitching] = useState(false);
  const settingsDirty = useMemo(
    () => Boolean(settings && !backendSettingsEqual(settingsForm, settings.settings)),
    [settings, settingsForm],
  );

  /// 保存撞上 settings_revision_conflict（后台 token 刷新等抢先写盘）时自动恢复：
  /// 拉最新设置，把本次提交的编辑 rebase 上去、合并外部轮换的登录 token 后重试一次；
  /// 再次冲突或读取失败返回 null，由调用方按原逻辑抛错、保留草稿。
  const retrySaveSettingsAfterConflict = async <T,>(
    args: Record<string, unknown> | undefined,
    snapshot: BackendSettings | undefined,
  ): Promise<T | null> => {
    // 使用发起请求的那次渲染对应的基线。等待期间更新的 ref 不能拿来判定旧快照改过哪些字段。
    const previous = settings?.settings;
    if (!snapshot || !previous || previous.revision !== snapshot.revision) return null;
    let latest: SettingsResult;
    try {
      latest = await invoke<SettingsResult>("load_settings");
    } catch {
      return null;
    }
    if (!latest || !isSuccessStatus(latest.status)) return null;
    const base = normalizeSettings(previous);
    const fresh = normalizeSettings(latest.settings);
    let profileConflict = false;
    const merged = rebaseSettingsEdits(normalizeSettings(snapshot), base, fresh, () => { profileConflict = true; });
    if (profileConflict) return null;
    try {
      const retried = await invoke<T>("save_settings", {
        ...args,
        settings: merged,
        expectedRevision: merged.revision || "",
      });
      const response = retried as { message?: string };
      if (response?.message?.includes("settings_revision_conflict")) return null;
      return retried;
    } catch {
      return null;
    }
  };

  const call = async <T,>(command: string, args?: Record<string, unknown>): Promise<T> => {
    const snapshot = args?.settings as BackendSettings | undefined;
    const writesSettings = [
      "save_settings", "save_imported_settings", "set_user_scripts_enabled",
    ].includes(command);
    const writeSeq = writesSettings ? ++settingsRequestSeqRef.current : null;
    let result: T = await invoke<T>(command, command === "save_settings"
      ? { ...args, expectedRevision: args?.expectedRevision ?? snapshot?.revision ?? "" }
      : args);
    const response = result as { message?: string };
    if (command === "save_settings" && response?.message?.includes("settings_revision_conflict")) {
      // 显式指定版本的模板保存需要调用方重新核对原文。
      if (args?.expectedRevision !== undefined) return result;
      const recovered = await retrySaveSettingsAfterConflict<T>(args, snapshot);
      if (recovered === null) throw new Error(response.message);
      result = recovered;
    }
    if (writeSeq === null || writeSeq === settingsRequestSeqRef.current) return result;
    const written = result as SettingsResult;
    if (!written?.settings || !isSuccessStatus(written.status)) return result;
    // 保存期间另有读写，IPC 回执先后不代表落盘先后。让重叠的旧读取失效，
    // 重新取完整快照，防止迟到的回执把已轮换的登录和版本回退。
    settingsRequestSeqRef.current += 1;
    let observed: number;
    let latest: SettingsResult;
    do {
      observed = settingsRequestSeqRef.current;
      latest = await invoke<SettingsResult>("load_settings");
      if (!isSuccessStatus(latest.status)) throw new Error(latest.message);
    } while (observed !== settingsRequestSeqRef.current);
    return { ...latest, message: written.message, status: written.status } as T;
  };

  const logDiagnostic = (event: string, detail: Record<string, unknown> = {}) => {
    void invoke("write_diagnostic_event", { event, detail }).catch(() => {});
  };

  // 把管理器的语言选择（zh / zh-TW / en）静默同步进 settings.json，供 Codex 注入页实时跟随。
  const syncedUiLanguageRef = useRef<string | null>(null);
  useEffect(() => {
    if (!settings?.settings) return;
    const saved = settings.settings.uiLanguage || "";
    if (saved === language || syncedUiLanguageRef.current === `${settings.settings.revision || ""}:${language}`) return;
    syncedUiLanguageRef.current = `${settings.settings.revision || ""}:${language}`;
    void call<SettingsResult>("save_settings", {
      settings: { ...settings.settings, uiLanguage: language },
    }).then((result) => {
      if (!result?.settings || !isSuccessStatus(result.status)) return;
      const fresh = normalizeSettings(result.settings);
      const previous = normalizeSettings(settings.settings);
      const observed = settingsRef.current?.settings;
      setSettings(result);
      setSettingsForm((prev) => ({
        ...rebaseSettingsReceipt(normalizeSettings(prev), previous, fresh, observed && normalizeSettings(observed)),
        uiLanguage: fresh.uiLanguage,
      }));
    }).catch(() => {});
  }, [language, settings?.settings?.uiLanguage, settings?.settings?.revision]);

  const run = async <T,>(task: () => Promise<T>): Promise<T | null> => {
    try {
      return await task();
    } catch (error) {
      showNotice(t("调用失败"), stringifyError(error), "failed");
      return null;
    }
  };

  const refreshTools = async (silent = true) => {
    const result = await run(() => call<ToolsResult>("list_tools"));
    if (result) {
      setToolEntries((result.tools ?? []).filter((tool) => tool.id === "codex"));
      if (!silent) showResultNotice(t("工具列表"), result, { silentSuccess: true });
    }
    return result;
  };

  const switchTool = async (toolId: ToolId, destination?: Route) => {
    if (toolId !== "codex") return;
    if (destination) await navigate(destination);
    else if (globalNavigationRoutes.includes(route)) await navigate(agentEntryRoute(toolId));
  };

  const refreshOverview = async (silent = false) => {
    const requestSequence = ++overviewRequestSequence.current;
    const result = await run(() => call<OverviewResult>("load_overview"));
    if (result && requestSequence === overviewRequestSequence.current) {
      if (!silent) showResultNotice(t("概览已检查"), result, { silentSuccess: true });
      // 后台读取失败也会带一份空概览，不能让它清掉上次已确认的运行状态。
      if (result.status !== "ok") return null;
      // 崩溃检测：进程从运行状态变为停止/失败时区分自动更新交接、用户停止与真正崩溃（#3823）。
      const prev = prevLaunchStatusRef.current;
      const current = result.latest_launch?.status;
      // 用户在侧栏点了「停止」不算意外停止。
      const stoppedByUser = result.latest_launch?.phase === "user_stopped";
      const exitNotice = classifyCodexExitNotice(
        prev,
        result.latest_launch,
        result.runtime_health,
        handledTerminalLaunchRef.current,
      );
      handledTerminalLaunchRef.current = exitNotice.nextHandledTerminalKey;
      if (!stoppedByUser && exitNotice.kind === "unexpected_stop" && current) {
        showNotice(t("Codex 意外停止"), tf("进程状态：{0}。是否要重新启动？", [current]), "failed");
      } else if (!stoppedByUser && exitNotice.kind === "updated_handover") {
        showNotice(
          t("Codex 已更新"),
          t("检测到 Codex 已更新并切换到新进程，请重启 Codex 以恢复 Codex++ 增强接入。"),
          "accepted",
        );
      }
      prevLaunchStatusRef.current = current ?? null;
      setOverview(result);
      return result;
    }
    return null;
  };

  // 后端独立写入的开关以新值为准；其他字段按上次加载的完整基线保留本地改动。
  // 云同步拉取等全量覆盖场景通过 detail.replace = true 通知主界面整份重置表单，避免 500ms 后自动保存把云端配置回滚。
  useEffect(() => {
    const sync = async (replace = false) => {
      const requestSeq = ++settingsRequestSeqRef.current;
      const result = await run(() => call<SettingsResult>("load_settings"));
      if (!result || !isSuccessStatus(result.status) || requestSeq !== settingsRequestSeqRef.current) return;
      const previous = settingsRef.current?.settings;
      const fresh = normalizeSettings(result.settings) as BackendSettings & Record<string, unknown>;
      setSettings(result);
      // 云同步拉取后整份替换，避免自动保存把旧草稿写回。
      if (replace) {
        setSettingsForm(fresh);
        return;
      }
      setSettingsForm((current) => {
        const merged: Record<string, unknown> = previous
          ? { ...rebaseSettingsEdits(normalizeSettings(current), normalizeSettings(previous), fresh) }
          : { ...fresh };
        for (const key of [
          // 「启动引导出现过」的记号也要带上：表单留着旧值，下一次整份保存会把刚记下的写回去。
          "managerAgentFocus",
          "nativeAuthSelection",
        ]) merged[key] = fresh[key];
        return merged as BackendSettings;
      });
    };
    const handler = (event: Event) => {
      void sync((event as CustomEvent<{ replace?: boolean }>).detail?.replace === true);
    };
    window.addEventListener(BACKEND_SETTINGS_CHANGED_EVENT, handler);
    return () => window.removeEventListener(BACKEND_SETTINGS_CHANGED_EVENT, handler);
    // 只在挂载时注册；run / call 只依赖稳定的 setter。
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const refreshSettings = async (silent = false) => {
    const requestSeq = ++settingsRequestSeqRef.current;
    const previous = normalizeSettings(settingsRef.current?.settings ?? settingsForm);
    const result = await run(() => call<SettingsResult>("load_settings"));
    if (result && requestSeq === settingsRequestSeqRef.current) {
      if (!isSuccessStatus(result.status) && settingsRef.current) {
        showResultNotice(t("设置读取失败"), result);
        return null;
      }
      setSettings(result);
      const normalized = normalizeSettings(result.settings);
      // 切页后输入框已经可以编辑，读取期间的本地改动还没到防抖保存时间。
      setSettingsForm(current => rebaseSettingsEdits(normalizeSettings(current), previous, normalized));
      setLaunchForm((current) => ({
        ...current,
        appPath: current.appPath || result.settings.codexAppPath || "",
      }));
      if (!silent) showResultNotice(t("设置已加载"), result, { silentSuccess: true });
      return normalized;
    }
    return null;
  };

  const reportInventoryError = (result: SettingsResult) => {
    const failed = { ...result, status: "failed", message: result.user_scripts.error || result.message };
    setSettings((current) => ({
      ...(current ?? failed),
      user_scripts: {
        ...current?.user_scripts,
        enabled: undefined,
        skip_next_start: undefined,
        error: failed.message,
      },
    }));
    showResultNotice(t("本地拓展"), failed);
    return failed;
  };

  const refreshUserScriptInventory = async (external = false) => {
    const sequence = ++inventorySequence.current;
    const result = await run(() => call<SettingsResult>("refresh_user_script_inventory"));
    if (result && sequence === inventorySequence.current) {
      if (result.user_scripts.error) return reportInventoryError(result);
      // 这份清单带页面运行状态（Codex 没开时就是实打实的「未加载」）：整份替换，不沿用旧状态。
      if (external) {
        setSettingsWithRuntime((current) => current ? { ...current, user_scripts: result.user_scripts } : result);
      } else {
        setSettingsWithRuntime(result);
      }
    }
    return result;
  };

  // 进程已停止且调试端点断开时只改本地配置。状态未知或端点仍可用时照常尝试热重载。
  const codexStopped = overview?.runtime_health?.codex_app?.status === "stopped"
    && overview.runtime_health.debugger?.status === "disconnected";
  const reloadUserScripts = async (silent = false) => {
    const sequence = ++inventorySequence.current;
    const result = await run(() => call<SettingsResult>("reload_user_scripts"));
    if (result) {
      // 热重载的结果就是最新的运行状态（失败时是「未加载」/「状态待确认」）：整份替换。
      if (sequence === inventorySequence.current) {
        if (result.user_scripts.error) return reportInventoryError(result).status;
        setSettingsWithRuntime(result);
      }
      showResultNotice(t("本地拓展"), result, { silentSuccess: silent });
    }
    return result?.status;
  };

  const extensionChangeSaved = (result: SettingsResult) => isSuccessStatus(result.status)
    || (result.status === "warning" && Boolean(result.user_scripts?.sync_error));

  const setUserScriptsEnabled = async (enabled: boolean) => {
    const result = await run(() => call<SettingsResult>("set_user_scripts_enabled", { enabled }));
    if (!result) return;
    ++inventorySequence.current;
    setSettings(result);
    showResultNotice(t("本地拓展"), result);
    if (extensionChangeSaved(result) && !codexStopped) await reloadUserScripts(Boolean(result.user_scripts?.sync_error));
  };

  const setUserScriptsSkipNextStart = async (skip: boolean) => {
    const result = await run(() => call<SettingsResult>("set_user_scripts_skip_next_start", { skip }));
    if (!result) return;
    ++inventorySequence.current;
    setSettings(result);
    showResultNotice(t("本地拓展"), result);
  };

  /// 保存拓展配置后热重载，页面侧的 ctx.config 才会读到新值。
  /// merge：通用表单与拓展自己的面板都只覆盖实际改动项。
  const setExtensionConfig = async (key: string, values: Record<string, unknown>, options: { silent?: boolean; merge?: boolean } = {}) => {
    const result = await run(() => call<SettingsResult>("set_extension_config", { key, values, merge: options.merge === true }));
    if (!result) return false;
    ++inventorySequence.current;
    setSettings(result);
    // 拓展配置自动保存成功时不弹提示，失败照常提示。
    showResultNotice(t("本地拓展"), result, { silentSuccess: options.silent === true });
    if (!extensionChangeSaved(result)) return false;
    if (codexStopped) return true;
    // 拓展用 ctx.onConfigUpdate 接住新配置时原地生效，不必整体热重载。
    const live = await call<string>("update_extension_config_live", { key }).catch(() => "reload");
    if (live !== "applied") await reloadUserScripts(options.silent === true || Boolean(result.user_scripts?.sync_error));
    return true;
  };

  /// 拓展管理器面板里的 codexPlusManager.toast()：用拓展名作标题的普通提示。
  const showExtensionNotice = (title: string, message: string) => showNotice(title, message, "ok");

  /// 启停单个拓展后热重载，Codex 页面才会真的装上 / 卸下它（与整体开关、保存配置一致）。
  const setUserScriptEnabled = async (key: string, enabled: boolean) => {
    const result = await run(() => call<SettingsResult>("set_user_script_enabled", { key, enabled }));
    if (result) {
      ++inventorySequence.current;
      setSettings(result);
      if (!extensionChangeSaved(result) || codexStopped) {
        showResultNotice(t("本地拓展"), result);
        if (!codexStopped) await refreshUserScriptInventory();
        return;
      }
      if (result.user_scripts?.sync_error) showResultNotice(t("本地拓展"), result);
      const reloadStatus = await reloadUserScripts(Boolean(result.user_scripts?.sync_error));
      if (reloadStatus !== "warning") await refreshUserScriptInventory();
    }
  };

  const deleteUserScript = async (key: string) => {
    const script = settings?.user_scripts?.scripts?.find((item) => item.key === key);
    const name = script?.name || key;
    const isPackage = script?.kind === "package";
    const question = isPackage
      ? tf("卸载拓展“{0}”？整个拓展文件夹会移进废纸篓，需要时可以从废纸篓找回。", [name])
      : tf("删除脚本“{0}”？此操作会移除本地脚本文件。", [name]);
    if (!(await appConfirm(question, { title: isPackage ? t("卸载拓展") : t("删除脚本"), confirmText: isPackage ? t("卸载") : t("删除"), danger: true }))) return;
    const result = await run(() => call<SettingsResult>("delete_user_script", { key }));
    if (result) {
      ++inventorySequence.current;
      setSettings(result);
      showResultNotice(t("本地拓展"), result);
      if (isSuccessStatus(result.status) && !codexStopped) await reloadUserScripts(true);
      else await refreshUserScriptInventory();
    }
  };

  const refreshRelayFiles = async (silent = false) => {
    const result = await run(() => call<RelayFilesResult>("read_relay_files"));
    if (result) {
      setRelayFiles(result);
      if (!silent) showResultNotice(t("配置文件"), result, { silentSuccess: true });
    }
    return result;
  };

  const refreshEnvConflicts = async (silent = false) => {
    const result = await run(() => call<EnvConflictsResult>("check_env_conflicts"));
    if (result) {
      setEnvConflicts(result);
      if (!silent || !isSuccessStatus(result.status)) showResultNotice(t("环境变量检测"), result, { silentSuccess: true });
    }
    return result;
  };

  const refreshRelayEnvironment = async (silent = false) => {
    const result = await run(() => call<RelayEnvironmentResult>("check_relay_environment"));
    if (result) {
      setRelayEnvironment(result);
      if (!silent) showResultNotice(t("中转站环境配置检测"), result, { silentSuccess: true });
    }
    return result;
  };

  const removeEnvConflicts = async (names: string[]) => {
    const uniqueNames = Array.from(new Set(names.map((name) => name.trim()).filter(Boolean)));
    if (!uniqueNames.length) return;
    if (!(await appConfirm(tf("删除这些环境变量？\n\n{0}\n\n删除前会写入备份。", [uniqueNames.join("\n")]), { title: t("删除环境变量"), confirmText: t("删除"), danger: true }))) return;
    const result = await run(() => call<RemoveEnvConflictsResult>("remove_env_conflicts", { request: { names: uniqueNames } }));
    if (result) {
      setEnvConflicts((current) => ({
        status: result.status,
        message: result.message,
        conflicts: result.remaining,
        sshRemoteLoopback: current?.sshRemoteLoopback ?? null,
      }));
      showNotice(t("环境变量清理"), result.message, result.status);
    }
  };

  const refreshCcsProviders = async (silent = false) => {
    const sequence = ++ccsLoad.current;
    const result = await run(() => call<CcsProvidersResult>("load_ccs_providers"));
    if (sequence !== ccsLoad.current) return null;
    setCcsProviders(result ?? null);
    if (result && (!silent || !isSuccessStatus(result.status))) {
      showResultNotice(t("cc-switch 导入"), result, { silentSuccess: true });
    }
    return result;
  };

  const importCcsProviders = async (bindings: Record<string, string>, only: string[], previewRevision: string) => {
    const result = await run(() => call<SettingsResult>("import_ccs_providers", { bindings, only, previewRevision }));
    if (result) showResultNotice(t("cc-switch 导入"), result);
    const imported = !!result && isSuccessStatus(result.status);
    if (imported) await refreshSettings(true);
    await refreshCcsProviders(true);
    return imported;
  };

  /** 把 Magpie 里勾选的供应商导入成直连供应商（「从第三方导入」对话框）。 */
  const importMagpieProviders = async (ids: string[]) => {
    const result = await run(() => call<SettingsResult>("import_magpie_providers", { ids }));
    if (result) showResultNotice(t("Magpie 导入"), result);
    if (!result || !isSuccessStatus(result.status)) return false;
    await refreshSettings(true);
    return true;
  };

  const refreshPendingProviderImport = async (silent = true) => {
    const result = await run(() => call<PendingProviderImportResult>("load_pending_provider_import"));
    if (result) {
      setPendingProviderImport(pendingProviderImportFromResult(result));
      if (!silent && !isSuccessStatus(result.status)) showResultNotice(t("Codex++ 导入"), result, { silentSuccess: true });
    }
    return result;
  };

  // 确认 / 取消都带上弹窗展示时的指纹：期间被新链接覆盖时后端拒绝写入，弹窗换成新的那条重新确认。
  const confirmPendingProviderImport = async () => {
    const fingerprint = pendingProviderImport?.fingerprint ?? "";
    const result = await run(() => call<SettingsResult>("confirm_pending_provider_import", { fingerprint }));
    if (result) {
      setSettings(result);
      setSettingsForm(normalizeSettings(result.settings));
      showResultNotice(t("Codex++ 导入"), result);
      if (isSuccessStatus(result.status)) setPendingProviderImport(null);
      else await refreshPendingProviderImport(true);
      await refreshCcsProviders(true);
    }
  };

  const dismissPendingProviderImport = async () => {
    const fingerprint = pendingProviderImport?.fingerprint ?? null;
    const result = await run(() => call<PendingProviderImportResult>("dismiss_pending_provider_import", { fingerprint }));
    if (result) {
      setPendingProviderImport(isSuccessStatus(result.status) ? pendingProviderImportFromResult(result) : null);
      showResultNotice(t("Codex++ 导入"), result, { silentSuccess: true });
    }
  };

  const refreshPendingResourceImport = async () => {
    const sequence = ++resourceLoad.current;
    try {
      const result = await invoke<{ status?: string; pending?: PendingResourceImportPayload["request"] | null; fingerprint?: string }>(
        "resource_import_request",
        { action: "loadPending" },
      );
      if (sequence !== resourceLoad.current || result?.status !== "ok") return;
      const pending = result.pending && result.fingerprint
        ? { request: result.pending, fingerprint: result.fingerprint }
        : null;
      setPendingResourceImport(pending);
      return pending;
    } catch {
      // 忽略后台启动读取失败
    }
  };

  const confirmPendingResourceImport = async (options: ResourceImportConfirmOptions) => {
    if (!pendingResourceImport || resourceAction.current) return;
    resourceAction.current = true;
    const sequence = ++resourceLoad.current;
    setResourceImportBusy(true);
    const refreshImportedMcp = () => {
      // Lite 的 MCP 直接读取 Codex 配置和实时启停状态。
      void refreshSettings(true);
      void refreshLiveContextEntries(true);
    };
    const reloadProgress = async () => {
      const pending = await refreshPendingResourceImport();
      if (pending?.request.kind === "mcp" && pending.request.completedAgents?.length) {
        refreshImportedMcp();
      }
    };
    try {
      const result = await invoke<{ status?: string; message?: string; changed?: boolean; kind?: string }>(
        "resource_import_request",
        {
          action: "confirmPending",
          payload: {
            fingerprint: pendingResourceImport.fingerprint,
            targetRevisions: pendingResourceImport.request.kind === "mcp"
              ? pendingResourceImport.request.targetRevisions : undefined,
            agents: options.agents,
            applyPrompt: options.applyPrompt,
          },
        },
      );
      if (result?.status === "ok") {
        setPendingResourceImport(current => current?.fingerprint === pendingResourceImport.fingerprint ? null : current);
        if (sequence !== resourceLoad.current) await refreshPendingResourceImport();
        showNotice(t("一键导入"), result.message || t("导入成功。"), "ok");
        if (result.kind === "mcp") refreshImportedMcp();
      } else {
        showNotice(t("一键导入"), result?.message || t("导入失败。"), "failed");
        if (result?.changed || pendingResourceImport.request.kind === "mcp") await reloadProgress();
      }
    } catch (error) {
      showNotice(t("一键导入"), stringifyError(error), "failed");
      await reloadProgress();
    } finally {
      resourceAction.current = false;
      setResourceImportBusy(false);
    }
  };

  const dismissPendingResourceImport = async () => {
    if (!pendingResourceImport || resourceAction.current) return;
    const fingerprint = pendingResourceImport.fingerprint;
    resourceAction.current = true;
    const sequence = ++resourceLoad.current;
    setResourceImportBusy(true);
    try {
      const result = await invoke<{ status?: string; pending?: PendingResourceImportPayload["request"] | null; fingerprint?: string }>(
        "resource_import_request",
        { action: "dismissPending", payload: { fingerprint } },
      );
      if (sequence !== resourceLoad.current) {
        await refreshPendingResourceImport();
      } else if (result?.status === "ok") {
        setPendingResourceImport(result.pending && result.fingerprint
          ? { request: result.pending, fingerprint: result.fingerprint }
          : null);
      }
    } catch (error) {
      showNotice(t("一键导入"), stringifyError(error), "failed");
    } finally {
      resourceAction.current = false;
      setResourceImportBusy(false);
    }
  };

  const localSessionFilter = useRef<LocalSessionFilter>({ query: "", archived: false });
  const localSessionRequest = useRef(0);
  const pendingSessionSearch = useRef(false);
  const updateLocalSessionFilter = (filter: LocalSessionFilter) => {
    if (!sameLocalSessionFilter(localSessionFilter.current, filter)) {
      localSessionRequest.current += 1;
      pendingSessionSearch.current = true;
      setSessionReadError("");
    }
    localSessionFilter.current = filter;
  };
  const refreshLocalSessions = async (silent = false, offset = 0, filter?: LocalSessionFilter): Promise<LocalSessionsResult | null> => {
    if (filter) updateLocalSessionFilter(filter);
    // 离开会话页时若新条件尚未发送，重新进入时不能沿用旧条件的页码。
    if (!filter && pendingSessionSearch.current) offset = 0;
    pendingSessionSearch.current = false;
    setSessionReadError("");
    const requestedFilter = localSessionFilter.current;
    const { query, archived, sourceGroupKey = null } = requestedFilter;
    const sequence = ++localSessionRequest.current;
    let result: LocalSessionsResult;
    try {
      result = await call<LocalSessionsResult>("list_local_sessions", {
        request: { offset, limit: 50, query, archived, sourceGroupKey },
      });
    } catch (error) {
      if (sequence !== localSessionRequest.current) return null;
      const message = stringifyError(error) || t("读取会话失败");
      setSessionReadError(message);
      if (!sessionsVisibleRef.current) showNotice(t("调用失败"), message, "failed");
      return null;
    }
    if (sequence !== localSessionRequest.current || !sameLocalSessionFilter(requestedFilter, localSessionFilter.current)) return null;
    if (isSuccessStatus(result.status) && !result.sessions.length && result.offset > 0) {
      return refreshLocalSessions(silent, Math.max(0, result.offset - result.limit));
    }
    setLocalSessions(result);
    if (!sessionsVisibleRef.current && (!silent || !isSuccessStatus(result.status))) showResultNotice(t("会话管理"), result, { silentSuccess: true });
    return result;
  };

  // 输入后立即切换页签会取消页面里的防抖计时器。只补发仍未发出的检索。
  useEffect(() => {
    if (sessionsVisible && pendingSessionSearch.current) void refreshLocalSessions(true);
  }, [sessionsVisible]);

  const listSourceGroupSessions = (request: ListSourceGroupSessionsRequest) =>
    run(() => call<LocalSessionsResult>("list_source_group_sessions", { request }));
  // 组内与管理抽屉的读取不会更新主列表或记住的筛选。
  const listSessionSourcePage = (offset: number, limit: number, filter: LocalSessionFilter) =>
    call<LocalSessionsResult>("list_local_sessions", { request: { offset, limit, ...filter } });

  const refreshChangedSessions = () => {
    const offset = localSessionsRef.current?.offset ?? 0;
    setLocalSessions(null);
    return refreshLocalSessions(true, offset);
  };

  const saveSessionSourceRules = async (rules: SessionSourceRule[], expectedRevision: string) => {
    const result = await run(() => call<SaveSessionSourceRulesResult>("save_session_source_rules", { request: { rules, expectedRevision } }));
    if (result && isSuccessStatus(result.status)) {
      localSessionRequest.current += 1;
      setLocalSessions(null);
      const disabled = new Set(result.disabledPolicyGroupKeys ?? []);
      const applySavedRules = (current: BackendSettings): BackendSettings => {
        const saved = { ...current, sessionSourceRules: result.rules, revision: result.settingsRevision };
        if (disabled.size) {
          saved.sessionRetentionPolicies = (current.sessionRetentionPolicies ?? []).flatMap((policy) => {
            if (!disabled.has(policy.groupKey)) return [policy];
            // 后端会移除不再有匹配规则的策略，而不只是关闭它。
            const [kind, field, value] = JSON.parse(policy.groupKey);
            if (kind === "rule" && !result.rules.some((rule) => rule.field === field && rule.value === value)) return [];
            const { approvedRulesDigest: _approval, ...retained } = policy;
            return [{ ...retained, enabled: false }];
          });
        }
        return saved;
      };
      setSettings((current) => current && { ...current, settings: applySavedRules(current.settings) });
      setSettingsForm(applySavedRules);
      showResultNotice(t("会话来源分组规则"), disabled.size ? {
        ...result,
        message: t("规则匹配条件已更改，受影响的自动清理策略已自动停用。请确认新的匹配范围后再手动启用。"),
      } : result);
    }
    return result;
  };

  const saveSessionRetentionPolicy = async (policy: SessionRetentionPolicyInput, expectedRevision: string) => {
    const result = await call<SaveSessionRetentionPolicyResult>("save_session_retention_policy", { request: { policy, expectedRevision } });
    if (result.status === "ok" && result.settingsRevision && result.policies?.some((saved) => saved.groupKey === policy.groupKey)) {
      const savedFields = { sessionRetentionPolicies: result.policies, revision: result.settingsRevision };
      setSettings((current) => current && { ...current, settings: { ...current.settings, ...savedFields } });
      setSettingsForm((current) => ({ ...current, ...savedFields }));
    }
    return result;
  };

  const listProjectSessions = async (cwd: string): Promise<LocalSession[]> => {
    const result = await run(() => call<LocalSessionsResult>("list_project_sessions", { request: { cwd } }));
    if (!result || !isSuccessStatus(result.status)) {
      if (result) showResultNotice(t("会话管理"), result);
      return [];
    }
    showNotice(t("会话管理"), result.message, "ok");
    return result.sessions;
  };

  const requestDeleteLocalSession = (session: LocalSession) =>
    call<DeleteLocalSessionResult>("delete_local_session", {
      request: { sessionId: session.id, title: session.title, dbPath: session.dbPath },
    });

  /** 删除后提示里的「撤销」：按删除结果里的 token 从备份恢复。 */
  const undoDeleteLocalSessions = async (token: string) => {
    let restored = false;
    let message: string;
    try {
      const result = await call<DeleteLocalSessionResult>("undo_delete_local_sessions", { token });
      restored = result.status === "undone" || result.status === "ok";
      message = result.message;
    } catch (error) {
      message = stringifyError(error);
    }
    const refreshed = await refreshChangedSessions();
    const error = refreshed && !isSuccessStatus(refreshed.status) ? refreshed.message : "";
    showNotice(t("撤销删除"), error ? `${message}\n${error}` : message, restored && !error ? "ok" : "failed", restored ? undefined : undoDeleteAction(token));
  };
  const undoDeleteAction = (token: string | null | undefined): NoticeAction | undefined => {
    const normalized = token?.trim();
    return normalized ? { label: t("撤销"), run: () => void undoDeleteLocalSessions(normalized) } : undefined;
  };

  const selectSessionIndexCleanupCandidates = (candidates: SessionIndexCleanupCandidate[]) =>
    new Promise<string[] | null>((resolve) => {
      setSessionIndexCleanupDialog({
        candidates,
        resolve,
      });
    });

  const deleteLocalSession = async (session: LocalSession) => {
    const title = session.title || session.id;
    const confirmed = await appConfirm(tf("删除会话“{0}”？此操作会删除本地数据库记录和 rollout 文件，并创建备份。", [title]), {
      title: t("删除会话"),
      confirmText: t("删除"),
      danger: true,
    });
    if (!confirmed) return false;
    const result = await run(() => requestDeleteLocalSession(session));
    const deleted = !!result && sessionDeleteSucceeded(result.status);
    const refreshed = await refreshChangedSessions();
    if (result) {
      const error = refreshed && !isSuccessStatus(refreshed.status) ? refreshed.message : "";
      showNotice(t("会话删除"), error ? `${result.message}\n${error}` : result.message, deleted && !error ? "ok" : "failed", undoDeleteAction(result.undo_token));
    }
    return deleted;
  };

  const deleteLocalSessions = async (sessions: LocalSession[]) => {
    const uniqueSessions = Array.from(new Map(sessions.map((session) => [session.id, session])).values());
    if (!uniqueSessions.length) {
      showNotice(t("批量删除会话"), t("请先选择要删除的会话。"), "failed");
      return false;
    }
    const preview = uniqueSessions
      .slice(0, 6)
      .map((session) => `- ${truncateSessionDeletePreview(session.title || session.id)}`)
      .join("\n");
    const extraCount = uniqueSessions.length > 6 ? tf("\n...以及另外 {0} 个会话", [uniqueSessions.length - 6]) : "";
    const confirmed = await appConfirm(
      tf("删除选中的 {0} 个会话？此操作会删除本地数据库记录和 rollout 文件，并为每个会话创建备份。\n\n{1}{2}", [uniqueSessions.length, preview, extraCount]),
      { title: t("批量删除会话"), confirmText: t("删除"), danger: true },
    );
    if (!confirmed) return false;
    // 一次调用在后台逐个删除，不会每删一个就往返一次、卡住窗口；所有备份合成一个撤销 token。
    const result = await run(() => call<DeleteLocalSessionsResult>("delete_local_sessions", {
      request: { sessions: uniqueSessions.map((session) => ({ sessionId: session.id, title: session.title, dbPath: session.dbPath })) },
    }));
    const refreshed = await refreshChangedSessions();
    if (result) {
      const error = refreshed && !isSuccessStatus(refreshed.status) ? refreshed.message : "";
      showNotice(t("批量删除会话"), error ? `${result.message}\n${error}` : result.message, error ? "failed" : result.status, undoDeleteAction(result.undoToken));
    }
    if (!result?.succeeded) return false;
    if (result.succeeded === uniqueSessions.length) return true;
    return result.results?.filter((item) => item.deleted).map((item) => item.sessionId) ?? false;
  };

  const archiveLocalSessions = async (sessions: LocalSession[], archived = true) => {
    const uniqueSessions = Array.from(new Map(sessions.map((session) => [session.id, session])).values());
    if (!uniqueSessions.length) return false;
    const confirmed = await appConfirm(
      archived
        ? tf("归档选中的 {0} 个会话？只改本地归档状态，不删除对话文件，之后可以取消归档。", [uniqueSessions.length])
        : tf("取消归档选中的 {0} 个会话？它们会回到未归档列表。", [uniqueSessions.length]),
      { title: archived ? t("归档会话") : t("取消归档会话"), confirmText: archived ? t("归档") : t("取消归档") },
    );
    if (!confirmed) return false;
    const result = await run(() => call<CommandResult<{ succeeded: number; failed: number; succeededIds: string[] }>>("archive_local_sessions", {
      request: { sessions: uniqueSessions, archived },
    }));
    if (result) showNotice(archived ? t("归档会话") : t("取消归档会话"), result.message, result.status);
    await refreshChangedSessions();
    if (!result?.succeeded) return false;
    return result.succeeded === uniqueSessions.length ? true : result.succeededIds ?? false;
  };

  const commonConfig = settingsForm.relayContextConfigContents;
  const [parsed, setParsed] = useState<{ source: string; entries: CodexContextEntries } | null>(null);
  const liveRequest = useRef(0);

  // 使用与保存时相同的 TOML 解析器，覆盖内联表、点号键和普通子表。
  useEffect(() => {
    if (!commonConfig) return;
    let active = true;
    const request = { settings: { relayContextConfigContents: commonConfig } };
    void run(() => call<ContextEntriesResult>("list_context_entries", { request })).then(result => {
      if (!active || !result) return;
      if (isSuccessStatus(result.status)) setParsed({ source: commonConfig, entries: result.entries });
      else showResultNotice(t("MCP&插件"), result);
    });
    return () => { active = false; };
  }, [commonConfig]);

  const refreshLiveContextEntries = async (silent = false) => {
    const sequence = ++liveRequest.current;
    const result = await run(() => call<LiveContextEntriesResult>("read_live_context_entries"));
    if (result && sequence === liveRequest.current) {
      if (isSuccessStatus(result.status)) setLiveContextEntries(result.entries);
      if (!silent || !isSuccessStatus(result.status)) showResultNotice(t("MCP&插件"), result, { silentSuccess: true });
    }
    return result;
  };

  const syncLiveContextEntries = async (next: BackendSettings, silent = false) => {
    const sequence = ++liveRequest.current;
    const result = await run(() => call<LiveContextEntriesResult>("sync_live_context_entries", { request: { settings: next } }));
    if (result) {
      if (isSuccessStatus(result.status)) {
        if (sequence === liveRequest.current) setLiveContextEntries(result.entries);
        else await refreshLiveContextEntries(true);
      }
      if (!silent || !isSuccessStatus(result.status)) showResultNotice(t("MCP&插件"), result, { silentSuccess: true });
    }
    return result;
  };

  /**
   * MCP 页的开关 / 编辑 / 删除：一次后端调用完成改公共配置、保存设置、同步 live config.toml
   * （原来是三次串行往返）。tomlBody 为 null 表示删除。返回是否全部成功。
   */
  const refreshLogs = async (silent = false) => {
    const result = await run(() => call<LogsResult>("read_latest_logs", { request: { lines: 240 } }));
    if (result) {
      setLogs(result);
      if (!silent) showResultNotice(t("日志已刷新"), result, { silentSuccess: true });
    }
  };

  const clearLogs = async () => {
    const result = await run(() => call<LogsResult>("clear_logs"));
    if (result) {
      setLogs(result);
      showResultNotice(t("日志清理"), result, { silentSuccess: false });
    }
  };

  const revealDiagnosticLog = async () => {
    const result = await run(() => call<CommandResult<unknown>>("reveal_log_file", { kind: "diagnostic" }));
    if (result) {
      showResultNotice(t("显示诊断日志文件"), result, { silentSuccess: true });
    }
  };

  const diagnosticsRequest = useRef(0);
  const refreshDiagnostics = async (mode: "silent" | "normal" | "windowsCrashes" | "layout" = "normal") => {
    const request = ++diagnosticsRequest.current;
    const result = await run(() => call<DiagnosticsResult>("copy_diagnostics", {
      includeWindowsCrashes: mode === "windowsCrashes",
      includeLayout: mode === "layout",
    }));
    if (result && request === diagnosticsRequest.current) {
      setDiagnostics(result);
      if (mode !== "silent") showResultNotice(t("诊断已生成"), result, { silentSuccess: true });
    }
  };

  const refreshWatcher = async (silent = false) => {
    const result = await run(() => call<WatcherResult>("load_watcher_state"));
    if (result) {
      setWatcher(result);
      if (!silent) showResultNotice(t("Watcher 状态"), result, { silentSuccess: true });
    }
  };

  /**
   * 读取自动接管状态。总开关关闭时不探测：守护线程本来就不工作，
   * 读到的只会是「未运行」，徒增一次 IPC。
   * `enabled` 由刚保存开关的调用方传入：那时闭包里的 settings 还是旧值（关），
   * 照旧值判断会把刚打开的状态清空，状态行一直显示「未运行」。
   */
  const refreshAutoTakeover = async (silent = false, enabled = settings?.settings.codexAppAutoTakeover) => {
    if (enabled === false) {
      setAutoTakeoverState(null);
      return;
    }
    const result = await run(() => call<AutoTakeoverResult>("load_auto_takeover_state"));
    if (result) {
      setAutoTakeoverState(result);
      if (!silent) showResultNotice(t("自动接管状态"), result, { silentSuccess: true });
    }
  };

  /** 开关必须走既有设置保存链路，才能在设置文件里持久化并被守护线程读到。 */
  const setAutoTakeover = async (enabled: boolean) => {
    if (!settings) return;
    const saved = await saveSettingsValue({ ...settingsForm, codexAppAutoTakeover: enabled }, false);
    if (!saved) return;
    if (enabled) {
      await refreshAutoTakeover(true, true);
    } else {
      setAutoTakeoverState(null);
    }
  };

  const runAutoTakeoverCommand = async (command: string) => {
    const result = await run(() => call<AutoTakeoverResult>(command));
    if (result) {
      setAutoTakeoverState(result);
      showResultNotice(t("自动接管"), result, { silentSuccess: false });
    }
  };

  // 首页和设置页都显示接管状态：开着时轮询，接管、跳过、出错都能马上看到（原先只在进页面时读一次）。
  // 首页的「Codex++ 没开机自启」提示要用到 watcher，进首页时顺带读一次。
  const autoTakeoverOn = Boolean(settings?.settings.codexAppAutoTakeover);
  const autoTakeoverVisible = route === "home" || route === "agentSettings";
  const autoTakeoverPolling = autoTakeoverVisible && autoTakeoverOn;
  // 关掉开关或离开页面后，还在路上的那一轮结果不再写回（关开关时状态已清空）。
  const autoTakeoverPollingRef = useRef(autoTakeoverPolling);
  autoTakeoverPollingRef.current = autoTakeoverPolling;
  // 状态没变时沿用旧对象，免得每 3 秒整个 App 重渲染；窗口不可见时暂停。
  usePolling(async () => {
    const result = await invoke<AutoTakeoverResult>("load_auto_takeover_state");
    if (autoTakeoverPollingRef.current) setAutoTakeoverState((previous) => keepIfSame(previous, result));
  }, 3000, { enabled: autoTakeoverPolling });
  useEffect(() => {
    if (route !== "home" || !autoTakeoverOn) return;
    let cancelled = false;
    void invoke<WatcherResult>("load_watcher_state").then((result) => { if (!cancelled) setWatcher(result); }).catch(() => {});
    return () => { cancelled = true; };
  }, [autoTakeoverOn, route]);

  const navigate = async (target: RouteTarget) => {
    if (target === "about") setSettingsFocus("app-settings-about");
    setRelayAdvancedOpen(target === "relayEnvironment");
    // 旧的「概览」（托盘、拓展深链还可能传进来）去掉了：回到当前 Agent 上次停的页面或落脚页。
    // 旧的「共享供应商」入口归入 Codex 的供应商页。
    if (target === "gatewayProviders") {
      await switchTool("codex", "relay");
      return;
    }
    const next = target === "overview" ? agentEntryRoute(activeTool) : resolveRouteAlias<Route>(target);
    setRoute(next);
    await loadRouteData(next);
  };

  /** 进页面时读它要的数据：互不依赖的一起发出，页面用不到的不读。 */
  const loadRouteData = async (next: Route) => {
    const loads: Promise<unknown>[] = [];
    const needsSettings: Route[] = ["relay", "sessions", "context", "settings", "agentSettings", "enhance", "userScripts", "pluginMarket", "gateway", "gatewaySettings"];
    if (needsSettings.includes(next)) loads.push(refreshSettings(true));
    // 回到会话页时停在原来那一页。
    const sessionsOffset = localSessionsRef.current?.offset ?? 0;
    switch (next) {
      case "gateway":
      case "gatewaySettings":
      case "settings":
        loads.push(refreshOverview(true));
        break;
      case "relay":
        // 「连接与供应商」页底部的「高级」里有环境检测。
        loads.push(refreshRelayFiles(true), refreshEnvConflicts(true), refreshCcsProviders(true), refreshRelayEnvironment(true));
        break;
      case "sessions":
        loads.push(refreshLocalSessions(true, sessionsOffset), refreshProviderSyncTargets(true), refreshSessionIndexRepairReport());
        break;
      case "context":
        loads.push(refreshRelayFiles(true), refreshLiveContextEntries(true));
        break;
      case "pluginMarket":
        // 「本机配置」页签列 config.toml 里的插件条目。
        loads.push(refreshLiveContextEntries(true));
        break;
      case "userScripts":
        loads.push(refreshUserScriptInventory());
        break;
      case "agentSettings":
        loads.push(refreshOverview(true), refreshWatcher(true), refreshAutoTakeover(true));
        break;
      default:
        break;
    }
    await Promise.all(loads);
  };
  // 用量统计里点一行：切到「请求」页签并按它（Agent / 供应商 / 模型）筛选。
  const navigateRef = useRef(navigate);
  navigateRef.current = navigate;
  // 切页签会重建整个 screen。键盘切页时把焦点交给新页签，下一次方向键才会继续生效。
  const screenRef = useRef<HTMLElement>(null);
  const focusTab = useRef<Route | null>(null);
  const navigateFromTab = (next: Route) => {
    focusTab.current = next !== route && document.activeElement?.matches('[role="tab"]') ? next : null;
    void navigate(next);
  };
  useLayoutEffect(() => {
    if (focusTab.current === route) {
      screenRef.current?.querySelector<HTMLElement>(':scope > [role="tablist"] [aria-selected="true"]')?.focus({ preventScroll: true });
    }
    focusTab.current = null;
  }, [route]);
  useEffect(() => onOpenRequestLog((focus) => {
    setRequestLogFocus(focus);
    void navigateRef.current("requestLog");
  }), []);

  const [focusSearch, setFocusSearch] = useState(false);
  const consumePendingManagerNavigation = async (): Promise<boolean> => {
    try {
      const navigation = await invoke<ManagerNavigationIntent | null>("consume_pending_manager_navigation");
      if (!navigation) return false;
      const destination = managerNavigationDestination(navigation);
      if (destination.route === "sessions") {
        setRecoveryRefreshRequest(current => current + 1);
      }
      // 和侧栏点进去走同一条路：会话页的列表等数据也会读。
      await navigate(destination.route);
      return true;
    } catch (error) {
      logDiagnostic("manager.navigation_failed", { error: stringifyError(error) });
    }
    return false;
  };

  const consumeNavigationRef = useRef(consumePendingManagerNavigation);
  consumeNavigationRef.current = consumePendingManagerNavigation;

  /** 启动 Codex；返回是否确认启动成功（托盘面板据此决定要不要把主窗口叫出来看提示）。 */
  const launch = async (): Promise<boolean> => {
    if (launchPendingRef.current) return false;
    launchPendingRef.current = true;
    setLaunchPending(true);
    try {
      const result = await launchCommand("launch_codex_plus");
      if (!result) return false;
      if (!isSuccessStatus(result.status)) {
        showNotice(t("启动任务"), result.message, result.status);
        return false;
      }
      showNotice(t("启动任务"), t("正在等待 Codex 启动结果…"), "accepted");
      const completion = await waitForLaunchCompletion(result.launchStartedAtMs);
      showLaunchCompletionNotice(t("启动任务"), completion, result.launchStartedAtMs);
      return Boolean(
        completion
        && resolveLaunchStatus(completion.latest_launch, result.launchStartedAtMs ?? 0) === "success",
      );
    } finally {
      launchPendingRef.current = false;
      setLaunchPending(false);
    }
  };

  const restart = async (syncActiveRelay = false) => {
    if (launchPendingRef.current) return false;
    launchPendingRef.current = true;
    setLaunchPending(true);
    try {
      const result = await launchCommand("restart_codex_plus", syncActiveRelay);
      if (!result) return false;
      if (!isSuccessStatus(result.status)) {
        showNotice(t("重启 Codex"), result.message, result.status);
        return false;
      }
      showNotice(
        t("重启 Codex"),
        result.nativeBrowserRestoreFailed
          ? t("原生浏览器文件恢复失败，仍会继续启动。")
          : t("正在等待 Codex 重新启动…"),
        result.nativeBrowserRestoreFailed ? "failed" : "accepted",
      );
      const completion = await waitForLaunchCompletion(result.launchStartedAtMs);
      showLaunchCompletionNotice(t("重启 Codex"), completion, result.launchStartedAtMs);
      const succeeded = Boolean(
        completion
        && resolveLaunchStatus(completion.latest_launch, result.launchStartedAtMs ?? 0) === "success",
      );
      return succeeded;
    } finally {
      launchPendingRef.current = false;
      setLaunchPending(false);
    }
  };

  /** 侧栏 Codex 行的「停止」：结束主 Codex，和重启共用停止流程。 */
  const stopCodex = async (): Promise<boolean> => {
    if (launchPendingRef.current) return false;
    launchPendingRef.current = true;
    setLaunchPending(true);
    try {
      const result = await launchCommand("stop_codex_plus");
      if (result) showNotice(t("停止 Codex"), result.message, result.status);
      await refreshOverview(true);
      return Boolean(result && isSuccessStatus(result.status));
    } finally {
      launchPendingRef.current = false;
      setLaunchPending(false);
    }
  };

  const launchCommand = async (command: "launch_codex_plus" | "restart_codex_plus" | "stop_codex_plus", syncActiveRelay = false) => {
    const result = await run(() =>
      call<LaunchCommandResult>(command, {
        request: {
          appPath: launchForm.appPath,
          debugPort: numberOrDefault(launchForm.debugPort, 9229),
          helperPort: numberOrDefault(launchForm.helperPort, 57321),
          syncActiveRelay,
        },
      }),
    );
    return result;
  };

  const waitForLaunchCompletion = async (requestStartedAtMs?: number) => {
    if (!requestStartedAtMs) {
      await refreshOverview(true);
      return null;
    }
    const deadline = Date.now() + 30_000;
    while (Date.now() < deadline) {
      const result = await run(() => call<OverviewResult>("load_overview"));
      if (result) {
        setOverview(result);
        const resolution = resolveLaunchStatus(result.latest_launch, requestStartedAtMs);
        if (resolution === "success" || resolution === "failed") return result;
      }
      await new Promise((resolve) => window.setTimeout(resolve, 400));
    }
    await refreshOverview(true);
    return null;
  };

  const showLaunchCompletionNotice = (title: string, result: OverviewResult | null, requestedAt?: number) => {
    const notice = launchCompletionNotice(result?.latest_launch ?? null, requestedAt ?? 0);
    showNotice(title, t(notice.message), notice.status);
  };

  const repairShortcuts = async () => {
    const result = await run(() => call<InstallResult>("repair_shortcuts"));
    if (result) {
      showNotice(t("快捷方式修复"), result.message, result.status);
      await refreshOverview(true);
    }
  };

  const setWatcherEnabled = async (enabled: boolean) => {
    const result = await run(() => call<WatcherResult>("set_watcher_enabled", { enabled }));
    if (result) {
      setWatcher(result);
      showNotice(t("开机打开 Codex++"), result.message, result.status);
    }
  };

  const setWatcherStartMinimized = async (minimized: boolean) => {
    const result = await run(() => call<WatcherResult>("set_watcher_start_minimized", { minimized }));
    if (result) {
      setWatcher(result);
      showNotice(t("开机启动自动最小化"), result.message, result.status);
    }
  };

  const setWatcherStartCodex = async (startCodex: boolean) => {
    const result = await run(() => call<WatcherResult>("set_watcher_start_codex", { startCodex }));
    if (result) {
      setWatcher(result);
      showNotice(t("登录时自动启动 Codex"), result.message, result.status);
    }
  };

  const setWatcherStartCodexOnOpen = async (enabled: boolean) => {
    const result = await run(() => call<WatcherResult>("set_watcher_start_codex_on_open", { enabled }));
    if (result) {
      setWatcher(result);
      showNotice(t("打开 Codex++ 时自动启动 Codex"), result.message, result.status);
    }
  };

  // 只叠加请求发出后产生的编辑，避免把服务端已更新的凭据和其他字段换回旧值。
  const acceptSavedSettings = (result: SettingsResult, before: BackendSettings) => {
    const saved = normalizeSettings(result.settings);
    const observed = settingsRef.current?.settings;
    const submitted = normalizeSettings(before);
    const intermediate = observed && normalizeSettings(observed);
    setSettings(result);
    setSettingsForm((current) => rebaseSettingsReceipt(normalizeSettings(current), submitted, saved, intermediate));
    return saved;
  };

  const saveSettings = async () => {
    const next = normalizeSettings(settingsForm);
    const webSearchIssue = webSearchSettingsValidationMessage(webSearchSettingsIssue(next.webSearch));
    if (webSearchIssue) {
      showNotice(t("Web 搜索"), webSearchIssue, "failed");
      return;
    }
    const result = await run(() => call<SettingsResult>("save_settings", { settings: next }));
    if (result) {
      if (isSuccessStatus(result.status)) {
        acceptSavedSettings(result, settingsForm);
      }
      showNotice(t("设置保存"), result.message, result.status);
    }
  };

  const saveSettingsValue = async (next: BackendSettings, silent = true, expectedRevision?: string) => {
    const normalized = normalizeSettings(next);
    const webSearchIssue = webSearchSettingsValidationMessage(webSearchSettingsIssue(normalized.webSearch));
    if (webSearchIssue) {
      showNotice(t("Web 搜索"), webSearchIssue, "failed");
      return null;
    }
    const result = await run(() => call<SettingsResult>("save_settings", { settings: normalized, expectedRevision }));
    if (result && isSuccessStatus(result.status)) {
      const saved = acceptSavedSettings(result, settingsForm);
      if (!silent) showNotice(t("设置保存"), result.message, result.status);
      return saved;
    }
    if (result) showNotice(t("设置保存"), result.message, result.status);
    // 保留草稿供用户重载后合并，不能拿最新版本号自动重试旧快照。
    return null;
  };

  const saveCommonTemplate = async (original: string, contents: string) => {
    const before = settingsRef.current?.settings;
    const current = await run(() => invoke<BackendSettings>("read_relay_common_config", { draft: contents }));
    if (!current) return null;
    if ((current.relayCommonConfigContents ?? "") !== original) {
      showNotice(t("通用配置文件"), t("供应商配置已变更。请保留需要的草稿，再返回列表重新打开。"), "failed");
      return null;
    }
    // 模板草稿不能用全局保存的自动重试覆盖刚被外部修改的模板。
    const result = await run(() => call<SettingsResult>("save_settings", {
      settings: { ...current, relayCommonConfigContents: contents },
      expectedRevision: current.revision,
    }));
    if (!result || !isSuccessStatus(result.status)) {
      if (result) showNotice(t("设置保存"), result.message, result.status);
      return null;
    }
    const saved = normalizeSettings(result.settings);
    const previous = normalizeSettings(before ?? current);
    const observed = settingsRef.current?.settings;
    setSettings(result);
    setSettingsForm(form => {
      const merged = rebaseSettingsReceipt(normalizeSettings(form), previous, saved, observed && normalizeSettings(observed));
      return { ...merged, relayCommonConfigContents: saved.relayCommonConfigContents };
    });
    showNotice(t("通用配置文件"), t("已保存。请重新应用使用通用配置的供应商。"), "ok");
    return result;
  };

  /// 自动保存：不弹成功提示；校验不过就不保存，把原因交给页面显示，避免输入到一半就弹窗。
  ///
  /// 保存期间产生的编辑保留在草稿里，由页面下一轮提交。
  const autoSaveSettings = async (snapshot: BackendSettings): Promise<AutoSaveOutcome> => {
    const normalized = normalizeSettings(snapshot);
    const webSearchIssue = webSearchSettingsValidationMessage(webSearchSettingsIssue(normalized.webSearch));
    if (webSearchIssue) return { status: "invalid", message: webSearchIssue };
    try {
      const result = await call<SettingsResult>("save_settings", { settings: normalized });
      if (!isSuccessStatus(result.status)) return { status: "failed", message: result.message };
      const observed = settingsRef.current?.settings;
      const saved = acceptSavedSettings(result, snapshot);
      return { status: "saved", settings: saved, observed };
    } catch (error) {
      return { status: "failed", message: stringifyError(error) };
    }
  };

  const resetSettings = async () => {
    const result = await run(() => call<SettingsResult>("reset_settings"));
    if (result) {
      if (isSuccessStatus(result.status)) {
        setSettings(result);
        setSettingsForm(normalizeSettings(result.settings));
      }
      showNotice(t("设置重置"), result.message, result.status);
    }
  };

  const exportSettings = async () => {
    try {
      const selected = await saveDialog({
        title: t("导出 Codex++ 配置"),
        defaultPath: "codex-plus-plus-settings.json",
        filters: [{ name: "JSON", extensions: ["json"] }],
      });
      if (!selected) return;
      const result = await run(() => call<CommandResult<{ path: string }>>("export_settings", {
        path: selected,
        settings: normalizeSettings(settingsForm),
      }));
      if (result) showNotice(t("导出 Codex++ 配置"), result.message, result.status);
    } catch (error) {
      showNotice(t("导出 Codex++ 配置"), stringifyError(error), "failed");
    }
  };

  const importSettings = async () => {
    try {
      const selected = await open({
        title: t("导入 Codex++ 配置"),
        multiple: false,
        directory: false,
        filters: [{ name: "JSON", extensions: ["json"] }],
      });
      if (typeof selected !== "string" || !selected.trim()) return;
      const result = await run(() => call<SettingsResult>("preview_import_settings", { path: selected }));
      if (!result || !isSuccessStatus(result.status)) {
        if (result) showNotice(t("导入 Codex++ 配置"), result.message, result.status);
        return;
      }
      const preview = normalizeSettings(result.settings);
      const confirmed = await appConfirm(
        tf("将用备份中的 {0} 个供应商替换当前的 {1} 个供应商，并覆盖连接凭据、公共配置、分组规则、应用偏好和未保存的设置。本机自动清理策略将保留。", [
          preview.relayProfiles.length, settings?.settings.relayProfiles.length ?? 0,
        ]),
        { title: t("导入 Codex++ 配置"), confirmText: t("确认导入"), danger: true },
      );
      if (!confirmed) return;
      const saved = await run(() => call<SettingsResult>("save_imported_settings", {
        settings: preview,
        expectedRevision: result.revision,
      }));
      if (!saved) return;
      if (isSuccessStatus(saved.status)) {
        acceptSavedSettings(saved, settingsForm);
      }
      showNotice(t("导入 Codex++ 配置"), saved.message, saved.status);
    } catch (error) {
      showNotice(t("导入 Codex++ 配置"), stringifyError(error), "failed");
    }
  };

  const chooseSettingsPath = async () => {
    try {
      const selected = await saveDialog({
        title: t("选择配置文件路径"),
        defaultPath: "settings.json",
        filters: [{ name: "JSON", extensions: ["json"] }],
      });
      if (!selected) return;
      const result = await run(() => call<SettingsResult>("set_settings_path", { path: selected }));
      if (result) {
        if (isSuccessStatus(result.status)) {
          setSettings(result);
          setSettingsForm(normalizeSettings(result.settings));
        }
        showNotice(t("配置文件路径"), result.message, result.status);
      }
    } catch (error) {
      showNotice(t("配置文件路径"), stringifyError(error), "failed");
    }
  };

  const resetSettingsPath = async () => {
    const result = await run(() => call<SettingsResult>("reset_settings_path"));
    if (result) {
      if (isSuccessStatus(result.status)) {
        setSettings(result);
        setSettingsForm(normalizeSettings(result.settings));
      }
      showNotice(t("配置文件路径"), result.message, result.status);
    }
  };

  const refreshProviderSyncTargets = async (silent = false, saved = settingsForm.providerSyncLastSelectedProvider) => {
    const result = await run(() => call<ProviderSyncTargetsResult>("load_provider_sync_targets"));
    if (result) {
      setProviderSyncTargets(result);
      const targets = result.targets ?? [];
      const preferred = preferredProviderSyncTarget(targets, result.currentProvider, saved);
      setSelectedProviderSyncTarget(preferred);
      if (!silent && !isSuccessStatus(result.status)) showNotice(t("Provider 同步目标"), result.message, result.status);
    }
    return result;
  };

  const refreshSessionIndexRepairReport = async (isCurrent = () => true) => {
    if (sessionIndexReportLoading.current || sessionIndexRepairRunning.current) return;
    sessionIndexReportLoading.current = true;
    try {
      // 持久报告读取失败时保留现有结果，后台刷新不触发全局通知或忙碌状态。
      const result = await call<CommandResult<{ report: SessionIndexRepairReport | null }>>(
        "load_session_index_repair_report",
      );
      if (isCurrent() && !sessionIndexRepairRunning.current && isSuccessStatus(result.status)) {
        setSessionIndexRepairReportError(null);
        setSessionIndexRepairReport((previous) => {
          if ((previous?.checkedAtMs ?? 0) > (result.report?.checkedAtMs ?? 0)) return previous;
          return keepIfSame(previous, result.report);
        });
      } else if (isCurrent() && !isSuccessStatus(result.status)) {
        setSessionIndexRepairReportError(result.message || t("读取会话索引修复报告失败"));
      }
    } catch (error) {
      if (isCurrent()) {
        setSessionIndexRepairReportError(
          tf("读取会话索引修复报告失败：{0}", [stringifyError(error)]),
        );
      }
    } finally {
      sessionIndexReportLoading.current = false;
    }
  };

  const repairSessionIndex = async () => {
    if (sessionIndexRepairRunning.current || providerSyncProgress.active) return;
    sessionIndexRepairRunning.current = true;
    setSessionIndexRepairActive(true);
    try {
      const result = await run(() => call<CommandResult<SessionIndexRepairReport>>("repair_session_index"));
      if (result) {
        if (isSuccessStatus(result.status)) {
          setSessionIndexRepairReport(result);
          await refreshLocalSessions(true);
        }
        showNotice(t("修复会话索引"), result.message, result.status);
      }
    } finally {
      sessionIndexRepairRunning.current = false;
      setSessionIndexRepairActive(false);
    }
  };

  const recoverProviderSync = async () => {
    const backupDir = providerSyncProgress.result?.backupDir;
    if (providerSyncProgress.active || !backupDir) return;
    if (!(await appConfirm(t("恢复这次未完成的修复？期间被其他操作修改的数据会保留，并报告冲突。"), { title: t("恢复修复"), confirmText: t("恢复") }))) return;
    setProviderSyncProgress((current) => ({ ...current, active: true, message: t("正在恢复…") }));
    try {
      const result = await run(() => call<CommandResult<ProviderSyncPayload>>("recover_provider_sync", { backupDir }));
      if (result) {
        setProviderSyncProgress({ active: false, percent: 100, message: result.message, result });
        showNotice(t("恢复历史会话修复"), result.message, result.status);
        await refreshLocalSessions(true);
      }
    } finally {
      setProviderSyncProgress((current) => ({ ...current, active: false }));
    }
  };

  const syncProvidersNow = async () => {
    if (sessionIndexRepairRunning.current) return;
    if (providerSyncProgress.active) return;
    setProviderSyncProgress({
      active: true,
      percent: 0,
      message: t("正在扫描历史会话与索引…"),
      result: null,
    });
    let unlisten: (() => void) | undefined;
    try {
      unlisten = await listen<ProviderSyncStreamProgress>("provider-sync-progress", (event) => {
        const progress = event.payload;
        const message = (() => {
          switch (progress.phase) {
            case "scanning":
              return t("正在扫描历史会话与索引…");
            case "planning":
              return t("正在检查会话 provider 标记…");
            case "backing_up":
              return t("正在创建修复备份…");
            case "rewriting":
              return t("正在写入会话修复…");
            case "updating_indexes":
              return t("正在更新会话索引…");
            case "rolling_back":
              return t("正在回滚已写入的会话…");
            case "complete":
              return t("正在完成历史会话修复…");
          }
        })();
        setProviderSyncProgress((current) => {
          if (!current.active) return current;
          return {
            ...current,
            percent: Math.max(current.percent, providerSyncStreamPercent(progress)),
            message,
          };
        });
      });
      const targetProvider = selectedProviderSyncTarget || undefined;
      const result = await run(() =>
        call<CommandResult<ProviderSyncPayload>>("sync_providers_now", { targetProvider }),
      );
      if (result) {
        const syncSucceeded = isSuccessStatus(result.status) && result.syncStatus === "synced";
        let finalResult =
          isSuccessStatus(result.status) && !syncSucceeded
            ? {
                ...result,
                status: "failed",
                message: result.syncMessage || t("历史会话修复失败，请查看错误提示后重试。"),
              }
            : result;
        let cleanupFailure: { status: Status; message: string } | null = null;
        if (syncSucceeded) {
          await syncExternalSettings();
          const preview = await run(() =>
            call<CommandResult<SessionIndexCleanupPreviewPayload>>("preview_session_index_cleanup"),
          );
          if (!preview) {
            cleanupFailure = {
              status: "failed",
              message: t("幽灵任务索引处理失败，请查看错误提示后重试。"),
            };
          } else if (isSuccessStatus(preview.status) && preview.candidates.length > 0) {
            const selectedIds = await selectSessionIndexCleanupCandidates(preview.candidates);
            if (selectedIds?.length) {
              const cleanup = await run(() =>
                call<CommandResult<SessionIndexCleanupApplyPayload>>("apply_session_index_cleanup", {
                  snapshotSha256: preview.snapshotSha256,
                  threadIds: selectedIds,
                }),
              );
              if (cleanup && isSuccessStatus(cleanup.status)) {
                finalResult = {
                  ...result,
                  prunedSessionIndexEntries: cleanup.prunedEntries ?? 0,
                };
              } else {
                cleanupFailure = cleanup ?? {
                  status: "failed",
                  message: t("幽灵任务索引处理失败，请查看错误提示后重试。"),
                };
              }
            }
          } else if (!isSuccessStatus(preview.status)) {
            cleanupFailure = preview;
          }
        }
        const completion = resolveProviderSyncCompletion(finalResult, cleanupFailure);
        setProviderSyncProgress({
          active: false,
          percent: 100,
          message:
            completion.progressMessage ??
            (isSuccessStatus(completion.result.status)
              ? providerSyncProgressMessage(completion.result)
              : completion.result.message),
          result: completion.result,
        });
        await refreshProviderSyncTargets(true, syncSucceeded ? result.targetProvider || targetProvider : undefined);
        const noticeTitle =
          completion.noticeKind === "cleanup" ? t("清理幽灵任务索引") : t("历史会话修复");
        showNotice(
          noticeTitle,
          completion.result.message,
          completion.result.status,
        );
      } else {
        setProviderSyncProgress({
          active: false,
          percent: 100,
          message: t("历史会话修复失败，请查看错误提示后重试。"),
          result: null,
        });
      }
    } catch (error) {
      const message = stringifyError(error);
      setProviderSyncProgress({
        active: false,
        percent: 100,
        message,
        result: null,
      });
      showNotice(t("历史会话修复"), message, "failed");
    } finally {
      unlisten?.();
    }
  };

  const saveBeforeInjection = async () => {
    const settingsResult = await run(() => call<SettingsResult>("save_settings", { settings: settingsForm }));
    if (!settingsResult) return false;
    if (!isSuccessStatus(settingsResult.status)) {
      showNotice(t("设置保存"), settingsResult.message, settingsResult.status);
      return false;
    }
    acceptSavedSettings(settingsResult, settingsForm);
    return true;
  };

  const applyRelayInjection = async (silent = false) => {
    if (!await saveBeforeInjection()) return false;
    const result = await run(() => call<RelayResult>("apply_relay_injection"));
    if (result) {
      await refreshRelayFiles(true);
      if (!silent || !isSuccessStatus(result.status)) showNotice(t("官方混入 API Key"), result.message, result.status);
    }
    return !!result && isSuccessStatus(result.status) && result.configured;
  };

  const applyPureApiInjection = async (silent = false) => {
    if (!await saveBeforeInjection()) return false;
    const result = await run(() => call<RelayResult>("apply_pure_api_injection"));
    if (result) {
      await refreshRelayFiles(true);
      if (!silent || !isSuccessStatus(result.status)) showNotice(t("纯 API 模式"), result.message, result.status);
    }
    return !!result && isSuccessStatus(result.status) && result.configured;
  };

  const clearRelayInjection = async (silent = false) => {
    const result = await run(() => call<RelayResult>("clear_relay_injection"));
    if (result) {
      await refreshRelayFiles(true);
      if (!silent || !isSuccessStatus(result.status)) showNotice(t("官方登录模式"), result.message, result.status);
    }
    return !!result && isSuccessStatus(result.status) && !result.configured;
  };

  const saveRelayFile = async (kind: "config" | "auth", contents: string, silent = false) => {
    const result = await run(() => call<RelayFilesResult>("save_relay_file", { request: { kind, contents } }));
    if (result) {
      setRelayFiles(result);
      if (!silent || !isSuccessStatus(result.status)) {
        showNotice(kind === "config" ? "config.toml" : "auth.json", result.message, result.status);
      }
    }
  };

  /**
   * MCP 页的开关 / 编辑 / 删除：一次后端调用完成改公共配置、保存设置、同步 live config.toml
   * （原来是三次串行往返）。tomlBody 为 null 表示删除。返回是否全部成功。
   */
  const applyContextEntry = async (next: BackendSettings, kind: ContextKind, id: string, tomlBody: string | null, options?: McpSaveOptions) => {
    if (options?.retrySyncContents !== undefined) {
      const current = await run(() => call<SettingsResult>("load_settings"));
      if (!current) return false;
      if (!isSuccessStatus(current.status)) {
        showResultNotice(t("MCP&插件"), current);
        return false;
      }
      if (current.settings.relayContextConfigContents !== options.retrySyncContents) {
        showResultNotice(t("MCP&插件"), { status: "failed", message: t("公共配置已变化，请刷新后重新检查 MCP 和插件配置。") });
        return false;
      }
      const synced = await syncLiveContextEntries(current.settings, true);
      return isSuccessStatus(synced?.status);
    }
    const seq = ++settingsRequestSeqRef.current;
    const result = await run(() => call<AppliedContextEntryResult>("apply_context_entry", {
      request: {
        settings: next, kind, id, tomlBody, enabled: options?.enabled,
        toggleOnly: options?.toggleOnly, createOnly: options?.createOnly,
      },
    }));
    if (!result) return false;
    if (result.saved) {
      // 同步实时配置可能耗时较长。此间发生别的读写时，重读当前设置，但重试仍绑定原来保存的内容。
      if (seq === settingsRequestSeqRef.current) {
        // 新建只提交公共配置；其他尚未提交的表单字段要保留在草稿中。
        const before = options?.createOnly
          ? { ...result.saved.settings, revision: next.revision, relayContextConfigContents: next.relayContextConfigContents }
          : next;
        acceptSavedSettings({ status: "ok", message: result.message, ...result.saved }, before);
      } else {
        await syncExternalSettings();
      }
      if (!isSuccessStatus(result.status)) options?.onSyncFailed?.(result.saved.settings.relayContextConfigContents);
    }
    if (result.liveEntries) {
      ++liveRequest.current;
      if (seq === settingsRequestSeqRef.current) setLiveContextEntries(result.liveEntries);
      else await refreshLiveContextEntries(true);
    }
    if (!isSuccessStatus(result.status)) showResultNotice(t("MCP&插件"), result);
    return isSuccessStatus(result.status);
  };

  const previewMcpServersJson = async (json: string) => {
    const result = await run(() => call<McpImportPreviewResult>("preview_mcp_servers_json", { json }));
    if (result && !isSuccessStatus(result.status)) showResultNotice(t("MCP 导入"), result);
    return result;
  };

  const importMcpServersJson = async (next: BackendSettings, json: string) => {
    const result = await run(() =>
      call<ContextEntriesResult>("import_mcp_servers_json", { request: { settings: next, json } }),
    );
    if (!result) return null;
    if (!isSuccessStatus(result.status)) {
      showResultNotice(t("MCP 导入"), result);
      return null;
    }
    // 解析只生成候选设置。保存失败时保留原草稿，只有已落盘的配置才能同步到 live。
    const candidate = normalizeSettings(result.settings);
    const saved = await run(() => call<SettingsResult>("save_settings", { settings: candidate }));
    if (!saved) return null;
    if (!isSuccessStatus(saved.status)) {
      showResultNotice(t("MCP 导入"), saved);
      return null;
    }
    const persisted = acceptSavedSettings(saved, next);
    const synced = await syncLiveContextEntries(saved.settings, true);
    if (!synced || !isSuccessStatus(synced.status)) return null;
    showResultNotice(t("MCP 导入"), result);
    return persisted;
  };

  const extractRelayCommonConfig = async (configContents: string) => {
    const result = await run(() =>
      call<ExtractRelayCommonConfigResult>("extract_relay_common_config", {
        request: { configContents },
      }),
    );
    if (result) showResultNotice(t("通用配置文件"), result);
    return result && isSuccessStatus(result.status) ? result : null;
  };

  const testRelayProfile = async (profile: RelayProfile) => {
    const result = await run(() => call<RelayProfileTestResult>("test_relay_profile", { profile }));
    if (result) showNotice(t("供应商测试"), result.message, result.status);
  };

  const diagnoseRelayProfile = async (profile: RelayProfile) => {
    const result = await run(() => call<ProviderDoctorResult>("diagnose_relay_profile", { profile }));
    // 结果在诊断弹窗里逐项展示，不再另弹一条提示。
    return result ?? null;
  };

  const fetchRelayProfileModels = async (profile: RelayProfile) => {
    const result = await run(() => call<RelayProfileModelsResult>("fetch_relay_profile_models", { profile }));
    if (result) showNotice(t("模型列表"), result.message, result.status);
    return result && isSuccessStatus(result.status) ? result.models : null;
  };

  const switchOfficialMode = async () => {
    const switched = await clearRelayInjection(true);
    if (!switched) return;
    showNotice(t("官方登录模式"), t("已切回官方登录。"), "ok");
  };

  const switchPureApiMode = async () => {
    const switched = await applyPureApiInjection(true);
    if (!switched) return;
    showNotice(t("纯 API 模式"), t("已切换到纯 API。"), "ok");
  };

  // 同步占住切换：切换前的校验和快照回填是异步的，state 要到下一次渲染才更新，连点两下会发起两次切换。
  const relaySwitchingRef = useRef(false);
  const switchRelayProfile = async (
    next: BackendSettings,
    previousActiveRelayId = settingsForm.activeRelayId,
    liveConflictResolution?: LiveConflictResolution,
  ): Promise<boolean> => {
    if (relaySwitchingRef.current) {
      showNotice(t("供应商切换中"), t("上一次切换还没有完成，请稍后再试。"), "failed");
      return false;
    }
    relaySwitchingRef.current = true;
    try {
      return await performRelaySwitch(next, previousActiveRelayId, liveConflictResolution);
    } finally {
      relaySwitchingRef.current = false;
    }
  };

  const performRelaySwitch = async (
    next: BackendSettings,
    previousActiveRelayId: string,
    liveConflictResolution?: LiveConflictResolution,
  ): Promise<boolean> => {
    let switchSettings = normalizeSettings(next);
    if (!switchSettings.relayProfilesEnabled) {
      showNotice(t("供应商配置已关闭"), t("当前不会写入 Codex config.toml / auth.json。打开供应商配置总开关后再切换。"), "failed");
      return false;
    }
    const targetBeforeSnapshot = activeRelayProfile(switchSettings);
    logDiagnostic("switchRelayProfile.start", {
      currentRelayId: settingsForm.activeRelayId,
      targetRelayId: switchSettings.activeRelayId,
      targetRelayName: targetBeforeSnapshot.name,
      targetRelayMode: targetBeforeSnapshot.relayMode,
    });
    const selectedBeforeSave = activeRelayProfile(switchSettings);
    const validationError = relayProfileSwitchValidation(selectedBeforeSave, switchSettings);
    if (validationError) {
      logDiagnostic("switchRelayProfile.validation_failed", {
        targetRelayId: selectedBeforeSave.id,
        targetRelayName: selectedBeforeSave.name,
        error: validationError,
      });
      showNotice(t("供应商配置可能不正确"), validationError, "failed");
      return false;
    }
    // 用户已在冲突弹窗里做了选择时，回填交给后端按选择处理，不再先跑一遍注定失败的回填。
    if (!liveConflictResolution) {
      switchSettings = await snapshotActiveRelayFilesBeforeSwitch(switchSettings, previousActiveRelayId);
    }
    const selectedAfterSave = activeRelayProfile(switchSettings);
    const command = relayProfileSwitchCommand(selectedAfterSave);

    logDiagnostic("switchRelayProfile.apply_start", {
      targetRelayId: selectedAfterSave.id,
      targetRelayName: selectedAfterSave.name,
      previousActiveRelayId,
      command,
      liveConflictResolution: liveConflictResolution ?? null,
    });
    let liveConflict: { profileId: string; profileName: string } | null = null;
    let switched = false;
    setRelaySwitching(true);
    try {
      const result = await run(() =>
        call<RelaySwitchResult>("switch_relay_profile", {
          request: { settings: switchSettings, previousActiveRelayId, liveConflictResolution },
        }),
      );
      if (!result) {
        logDiagnostic("switchRelayProfile.apply_no_result", {
          targetRelayId: selectedAfterSave.id,
        });
        return false;
      }
      const selectedSettings = normalizeSettings(result.settings);
      setSettings({
        revision: selectedSettings.revision || "",
        status: result.status,
        message: result.message,
        settings: selectedSettings,
        settings_path: result.settingsPath,
        user_scripts: result.user_scripts as UserScriptInventory,
      });
      setSettingsForm(selectedSettings);
      await refreshRelayFiles(true);
      if (!isSuccessStatus(result.status)) {
        logDiagnostic("switchRelayProfile.apply_failed", {
          targetRelayId: selectedAfterSave.id,
          status: result.status,
          message: result.message,
          activeRelayId: selectedSettings.activeRelayId,
          liveConflict: !!result.liveConflict,
        });
        // 实时 endpoint 被外部改过（#2666）：不只报错，弹窗让用户选怎么继续。
        // 这里不能 return：弹窗在 finally 之后，return 会让它永远走不到。
        if (result.liveConflict && !liveConflictResolution) {
          liveConflict = result.liveConflict;
        } else {
          showNotice(t("供应商切换"), result.message, result.status);
        }
      } else {
        const currentSelected = activeRelayProfile(selectedSettings);
        logDiagnostic("switchRelayProfile.ok", {
          targetRelayId: currentSelected.id,
          status: result.status,
        });
        if (liveConflictResolution) showNotice(t("供应商切换"), result.message, result.status);
        switched = true;
      }
    } finally {
      setRelaySwitching(false);
    }
    const conflict = liveConflict;
    if (!conflict) return switched;
    // 从托盘面板发起时主窗口可能是隐藏的：弹窗前先把主窗口叫出来，否则弹窗没人看得见。
    void invoke("tray_panel_action", { action: "open" }).catch(() => {});
    const choice = await new Promise<LiveConflictResolution | null>((resolve) => {
      setLiveConflictDialog({ profileName: conflict.profileName, resolve });
    });
    logDiagnostic("switchRelayProfile.live_conflict_choice", {
      profileId: conflict.profileId,
      choice: choice ?? "cancel",
    });
    if (!choice) return false;
    return performRelaySwitch(next, previousActiveRelayId, choice);
  };

  const snapshotActiveRelayFilesBeforeSwitch = async (
    next: BackendSettings,
    previousActiveRelayId: string,
  ): Promise<BackendSettings> => {
    if (!shouldBackfillRelayProfileBeforeSwitch(previousActiveRelayId, next.activeRelayId)) return next;
    const profileId = previousActiveRelayId.trim();
    const result = await run(() =>
      call<SettingsBackfillResult>("backfill_relay_profile_from_live", {
        request: { settings: next, profileId },
      }),
    );
    if (!result) return next;
    // endpoint 被外部改过（#2666）：紧接着的切换会弹窗让用户选择，这里不重复提示。
    if (result.liveConflict) return next;
    const normalized = normalizeSettings(result.settings);
    // degraded = 后端跳过了回填（例如 live config.toml 有语法错误，issue #618）。
    // 切换本身照常继续，只是用原配置走；提示一下原因即可，不能按 failed 处理，
    // 否则会把用户卡在中转态回不去。
    if (isDegradedStatus(result.status)) {
      showNotice(t("供应商切换"), result.message, result.status);
      return normalized;
    }
    if (!isSuccessStatus(result.status)) {
      showNotice(t("供应商切换"), result.message, result.status);
      return next;
    }
    return normalized;
  };

  const copyText = async (text: string, message: string) => {
    try {
      await navigator.clipboard.writeText(text);
    } catch (error) {
      showNotice(t("复制失败"), stringifyError(error), "failed");
    }
  };

  const openExternalUrl = async (url: string) => {
    const result = await run(() => call<CommandResult<Record<string, unknown>>>("open_external_url", { url }));
    if (result) {
      showResultNotice(t("打开链接"), result, { silentSuccess: true });
    }
  };

  const showNotice = (title: string, message: string, status?: Status, action?: NoticeAction) => {
    setNotice({ title, message: t(message), status, action });
  };

  const exitManagerApp = async () => {
    await call<void>("manager_exit_app");
  };

  const hideManagerToTray = async () => {
    await call<void>("manager_hide_to_tray");
  };

  const showResultNotice = (
    title: string,
    result: Pick<CommandResult<unknown>, "message" | "status">,
    options: { silentSuccess?: boolean } = {},
  ) => {
    if (options.silentSuccess && isSuccessStatus(result.status)) return;
    showNotice(title, result.message, result.status);
  };

  // 正在处理的快捷面板请求数。轻量模式下主窗口可能是为请求在后台重建的，
  // 请求没做完时不能释放窗口，否则结果回不去（#2677）。
  const trayRequestsInFlight = useRef(0);
  // 主窗口仍隐藏时按轻量模式释放（窗口可见、开关关掉时后端不做任何事）。
  const releaseMainWindowWhenHidden = () => {
    if (trayRequestsInFlight.current === 0) void invoke("main_window_release_when_hidden").catch(() => {});
  };

  useEffect(() => {
    // 工具栏只依赖本地配置，不能排在网络请求之后。
    void refreshTools(true);
    // 本地加载互不依赖，一起发出；设置最先发，要不要自动打开启动引导等它读回来再决定。
    const settingsLoad = refreshSettings(true);
    if (setupChecking) {
      // 本地存储说向导没出现过，不等于真没出现过：设置文件里可能留着记号（#2936）。
      void resolveSetupAutoOpen(async () => (await settingsLoad)?.managerAgentFocus).then((autoOpen) => {
        if (autoOpen) {
          // 第一次启动：打开向导，同时记下它出现过，之后只留侧栏的进度卡。
          markSetupSeen();
          setSetupOpen(true);
          setWizardOpen(true);
        }
        setSetupChecking(false);
      });
    }
    const localLoads = Promise.all([
      settingsLoad,
      refreshOverview(true),
      refreshEnvConflicts(true),
      refreshProviderSyncTargets(true),
      refreshPendingProviderImport(true),
      refreshPendingResourceImport(),
    ]);
    void (async () => {
      await consumePendingManagerNavigation();
      await localLoads;
      // 登录启动或为快捷面板请求在后台重建时窗口是隐藏的：启动流程走完后按轻量模式释放（#2677）。
      releaseMainWindowWhenHidden();
    })();
    // 只在挂载时跑一次。
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // 主题卡片的「更多操作」是原生 details 弹层：原生不会因为点了别处就收起，
  // 会出现多个菜单同时展开。这里统一做外点收起（details 的开关是 DOM 瞬态，不经 React 状态）。
  useEffect(() => {
    const handlePointerDown = (event: PointerEvent) => {
      const target = event.target;
      if (!(target instanceof Element) || target.closest("[data-popover-menu]")) return;
      document.querySelectorAll<HTMLDetailsElement>("details[data-popover-menu][open]").forEach((node) => {
        node.open = false;
      });
    };
    document.addEventListener("pointerdown", handlePointerDown);
    return () => document.removeEventListener("pointerdown", handlePointerDown);
  }, []);

  useEffect(() => {
    let disposed = false;
    let stopListening: (() => void) | undefined;
    void listen(MANAGER_NAVIGATION_EVENT, () => {
      if (disposed) return;
      void consumeNavigationRef.current();
      // 窗口被唤起或获得焦点：顺带读一次待确认的网页导入。
      void refreshPendingProviderImport(true);
      void refreshPendingResourceImport();
    }).then((unlisten) => {
      if (disposed) {
        unlisten();
      } else {
        stopListening = unlisten;
      }
    });
    return () => {
      disposed = true;
      stopListening?.();
    };
  }, []);

  // 托盘快捷面板发来的请求：打开某页、启动 / 重启 / 停止 Codex。
  // 复用主窗口现有流程（校验、冲突弹窗、等待启动结果），做完给面板回一个结果；
  // 没成功时把主窗口叫出来，失败提示是在主窗口里弹的。
  // 监听只注册一次，处理函数每次渲染更新到 ref 里，读到的总是最新状态。
  const trayRequestHandlerRef = useRef<(request: TrayRequest) => Promise<TrayResult>>(async (request) => ({ id: request.id, ok: false }));
  trayRequestHandlerRef.current = async (request: TrayRequest): Promise<TrayResult> => {
    const revealMainWindow = () => void invoke("tray_panel_action", { action: "open" }).catch(() => {});
    if (request.kind === "navigate") {
      if (request.route === "addDirectProvider") {
        setAddDirectProviderRequested(true);
        await switchTool("codex", "relay");
        return { id: request.id, ok: true };
      }
      await navigate(request.route);
      return { id: request.id, ok: true };
    }
    const done = request.kind === "launch" ? await launch() : request.kind === "restart" ? await restart() : await stopCodex();
    if (!done) revealMainWindow();
    return { id: request.id, ok: done };
  };

  const themeSyncStateRef = useRef<{ key: string; promise: Promise<Theme> } | null>(null);
  const syncWindowTheme = useCallback((preference: ThemePreference, resolved: Theme): Promise<Theme> => {
    const key = `${preference}:${resolved}`;
    if (themeSyncStateRef.current?.key === key) {
      return themeSyncStateRef.current.promise;
    }
    const promise = syncMainWindowTheme(preference, resolved).then((effective) => {
      if (preference === "system") {
        setSystemDark(effective === "dark");
      }
      return effective;
    });
    themeSyncStateRef.current = { key, promise };
    return promise;
  }, []);

  useEffect(() => {
    let disposed = false;
    let stopListening: (() => void) | undefined;
    const listenReady = listen<unknown>(TRAY_REQUEST_EVENT, (event) => {
      const request = parseTrayRequest(event.payload);
      if (disposed || !request) return;
      trayRequestsInFlight.current += 1;
      void trayRequestHandlerRef.current(request)
        .catch((error): TrayResult => ({ id: request.id, ok: false, message: stringifyError(error) }))
        .then((result) => emit(TRAY_RESULT_EVENT, result))
        .catch(() => {})
        .finally(() => {
          trayRequestsInFlight.current -= 1;
          // 做完仍隐藏就再释放；要显示主窗口的情况（失败、打开某页）后端会取消这次释放。
          releaseMainWindowWhenHidden();
        });
    }).then((unlisten) => {
      if (disposed) {
        unlisten();
      } else {
        stopListening = unlisten;
      }
    });

    // 等托盘监听注册、原生窗口底色同步、初始缩放与双 rAF 首帧绘制提交后再发出就绪信号（#2677、#3909）。
    // 隐藏窗口若 rAF 被系统节流，coordinateMainWindowReady 的短超时兜底会按时放行，不会卡死显示。
    const cancelReady = coordinateMainWindowReady({
      waitForPrerequisites: () =>
        Promise.allSettled([
          listenReady,
          syncWindowTheme(themePreference, theme),
          waitInitialDisplayReady(),
        ]),
      onReady: () => emit(MAIN_WINDOW_READY_EVENT).catch(() => {}),
    });

    return () => {
      disposed = true;
      cancelReady();
      stopListening?.();
    };
    // 仅在主窗口首次挂载时注册监听并协调首帧就绪；运行期主题切换由下方 effect 同步。
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    if (route !== "sessions") return;
    let disposed = false;
    void call<CommandResult<ProviderSyncPayload>>("load_provider_sync_recovery").then((result) => {
      if (disposed || !result.recoveryJournalPath) return;
      setProviderSyncProgress((current) => current.active ? current : ({ active: false, percent: 0, message: result.message, result }));
    }).catch(() => {});
    return () => { disposed = true; };
  }, [route, recoveryRefreshRequest]);

  // 会话页的索引修复报告：只在对应页面、窗口可见时轮询，数据没变不重渲染。
  usePolling(() => refreshSessionIndexRepairReport(() => routeRef.current === "sessions"), 15_000, { enabled: route === "sessions" });

  useEffect(() => {
    void emit(TRAY_LANGUAGE_EVENT, language).catch(() => {});
    void invoke("update_tray_labels", {
      showLabel: t("显示主窗口"),
      quitLabel: t("退出程序"),
      windowTitle: "Codex++",
    }).catch(() => {});
  }, [language]);

  // 网页导入链接存下后后端发事件（macOS「打开 URL」）；Windows 由新进程存好后唤起本窗口，
  // 窗口获得焦点时后端发导航事件（见上面的监听），两种情况都在这里读一次，不再定时轮询磁盘。
  useEffect(() => {
    let disposed = false;
    let stopListening: (() => void) | undefined;
    void listen(PENDING_IMPORT_CHANGED_EVENT, () => {
      if (disposed) return;
      void refreshPendingProviderImport(true);
      void refreshPendingResourceImport();
    }).then((unlisten) => {
      if (disposed) unlisten();
      else stopListening = unlisten;
    });
    return () => {
      disposed = true;
      stopListening?.();
    };
  }, []);

  useEffect(() => watchSystemTheme(setSystemDark), []);

  useLayoutEffect(() => {
    applyResolvedTheme(theme);
  }, [theme]);

  useEffect(() => {
    void syncWindowTheme(themePreference, theme);
  }, [themePreference, theme, syncWindowTheme]);

  useEffect(() => {
    storeThemePreference(themePreference);
  }, [themePreference]);

  useEffect(() => {
    // 来回切窗口时每次聚焦都会触发：5 秒内只刷新一次概览。
    let lastRefreshAt = 0;
    const refresh = () => {
      const now = Date.now();
      if (now - lastRefreshAt < FOCUS_REFRESH_MIN_INTERVAL_MS) return;
      lastRefreshAt = now;
      void refreshOverview(true);
    };
    window.addEventListener("focus", refresh);
    return () => window.removeEventListener("focus", refresh);
  }, []);

  // 拓展保存配置和热重载可能连续触发通知，只读取最后一次清单。
  useEffect(() => {
    let timer: number | undefined;
    const listener = listen("codex-plus-user-scripts-changed", () => {
      window.clearTimeout(timer);
      timer = window.setTimeout(() => void refreshUserScriptInventory(true), 80);
    });
    return () => {
      window.clearTimeout(timer);
      void listener.then((unlisten) => unlisten());
    };
  }, []);

  // 网关、注入页和历史会话修复都可能在后台更新设置。按最新版本合并当前草稿。
  const syncExternalSettings = async (reportFailure = false) => {
    const requestSeq = ++settingsRequestSeqRef.current;
    let result: SettingsResult;
    try {
      result = await call<SettingsResult>("load_settings");
    } catch (error) {
      if (reportFailure) throw error;
      return;
    }
    if (requestSeq !== settingsRequestSeqRef.current) return;
    if (!isSuccessStatus(result.status)) {
      if (reportFailure) throw new Error(result.message);
      return;
    }
    const previous = settingsRef.current?.settings;
    const latest = normalizeSettings(result.settings);
    setSettings(result);
    setSettingsForm((current) => (previous
      ? rebaseSettingsEdits(normalizeSettings(current), normalizeSettings(previous), latest)
      : latest));
  };
  useEffect(() => {
    let disposed = false;
    let stopListening: (() => void) | undefined;
    void listen("codex-plus-settings-changed", () => {
      if (!disposed) void syncExternalSettings();
    }).then((unlisten) => {
      if (disposed) unlisten();
      else stopListening = unlisten;
    });
    return () => {
      disposed = true;
      stopListening?.();
    };
  }, []);

  useEffect(() => {
    let disposed = false;
    let stopListening: (() => void) | undefined;
    void listen("runtime-health-changed", () => {
      if (!disposed) void refreshOverview(true);
    }).then((unlisten) => {
      if (disposed) unlisten();
      else {
        stopListening = unlisten;
        // 先订阅再读取，覆盖后台恢复早于监听安装完成的情况。
        void refreshOverview(true);
      }
    });
    return () => {
      disposed = true;
      stopListening?.();
    };
  }, []);

  const saveCodexAppPath = async (appPath: string) => {
    const next = { ...settingsForm, codexAppPath: appPath };
    const result = await run(() => call<SettingsResult>("save_settings", { settings: next, validateAppPath: true }));
    if (!result) return null;
    if (!isSuccessStatus(result.status) || Boolean(result.settings.codexAppPath?.trim()) !== Boolean(appPath.trim())) {
      showNotice(t("Codex 应用路径"), isSuccessStatus(result.status)
        ? t("应用路径无效，请选择已安装的 Codex 应用。")
        : result.message, "failed");
      return null;
    }
    const normalized = acceptSavedSettings(result, settingsForm);
    setLaunchForm((current) => ({ ...current, appPath: normalized.codexAppPath }));
    await refreshOverview(true);
    return result;
  };

  // 页面拿到的操作：方法引用整个生命周期不变、调用时总读最新 state（以前是依赖列表很长的 useMemo，
  // 漏了 relaySwitching 等值，切换供应商期间按钮仍可点）；会变的数据单独列出，变了才换新对象。
  const actionCallbacks = useStableCallbacks({
      refreshCurrent: () => navigate(route),
      launch,
      restart,
      stopCodex,
      repairShortcuts,
      saveSettings,
      saveSettingsValue,
      autoSaveSettings,
      previewSettingsForm: (next: BackendSettings) => setSettingsForm(normalizeSettings(next)),
      refreshSettings,
      resetSettings,
      exportSettings,
      importSettings,
      chooseSettingsPath,
      resetSettingsPath,
      chooseCodexAppPath: async (mode: "folder" | "file") => {
        let selected: unknown;
        try {
          const fileDialogOptions = enhancementPlatform === "windows"
            ? {
                directory: false,
                multiple: false,
                title: t("选择 Codex.exe"),
                filters: [{ name: t("Codex 应用"), extensions: ["exe"] }],
              }
            : enhancementPlatform === "macos"
              ? {
                  directory: false,
                  multiple: false,
                  title: t("选择 Codex.app"),
                  filters: [{ name: t("Codex 应用"), extensions: ["app"] }],
                }
              : {
                  // Linux 下可执行文件通常无后缀（如 /usr/lib/chatgpt/ChatGPT、~/.nix-profile/bin/chatgpt），不设扩展名过滤（#3557）。
                  directory: false,
                  multiple: false,
                  title: t("选择可执行文件"),
                };
          selected = await open(
            mode === "folder"
              ? { directory: true, multiple: false, title: t("选择 Codex 应用目录") }
              : fileDialogOptions,
          );
        } catch (error) {
          // Surface plugin failures (e.g. missing capability permission) so the
          // buttons no longer appear unresponsive — see #345.
          const message = error instanceof Error ? error.message : String(error);
          showNotice(t("Codex 应用路径"), tf("打开选择器失败：{0}", [message]), "failed");
          return;
        }
        if (typeof selected === "string" && selected.trim()) {
          const result = await saveCodexAppPath(selected.trim());
          if (result) {
            showNotice(t("Codex 应用路径"), t("应用路径已保存，之后启动会自动复用。"), result.status);
          }
        }
      },
      clearCodexAppPath: async () => {
        const result = await saveCodexAppPath("");
        if (result) {
          showNotice(t("Codex 应用路径"), t("已清除保存路径，后续启动会回到自动探测。"), result.status);
        }
      },
      saveManualCodexAppPath: async () => {
        const appPath = launchForm.appPath.trim();
        if (!appPath) {
          showNotice(t("Codex 应用路径"), t("请先填写或选择应用路径。"), "failed");
          return;
        }
        const result = await saveCodexAppPath(appPath);
        if (result) {
          showNotice(t("Codex 应用路径"), t("应用路径已保存，之后启动会自动复用。"), result.status);
        }
      },
      syncProvidersNow,
      recoverProviderSync,
      repairSessionIndex,
      refreshProviderSyncTargets,
      setProviderSyncTarget: (provider: string) => {
        setSelectedProviderSyncTarget(provider);
      },
      refreshRelayFiles,
      refreshEnvConflicts,
      refreshRelayEnvironment,
      removeEnvConflicts,
      refreshCcsProviders,
      importCcsProviders,
      importMagpieProviders,
      refreshLiveContextEntries,
      syncLiveContextEntries,
      refreshUserScriptInventory,
      reloadUserScripts: async () => { await reloadUserScripts(); },
      setUserScriptsEnabled,
      setUserScriptsSkipNextStart,
      setUserScriptEnabled,
      setExtensionConfig,
      // 定义在下面（依赖拓展页面列表）：包一层，调用时才取。
      navigateFromExtension: (target: string) => navigateFromExtension(target),
      showExtensionNotice,
      deleteUserScript,
      refreshLocalSessions,
      listProjectSessions,
      deleteLocalSession,
      deleteLocalSessions,
      archiveLocalSessions,
      openExternalUrl,
      applyRelayInjection,
      applyPureApiInjection,
      clearRelayInjection,
      saveRelayFile,
      applyContextEntry,
      previewMcpServersJson,
      importMcpServersJson,
      extractRelayCommonConfig,
      testRelayProfile,
      diagnoseRelayProfile,
      fetchRelayProfileModels,
      switchRelayProfile,
      switchOfficialMode,
      switchPureApiMode,
      refreshLogs,
      clearLogs,
      revealDiagnosticLog,
      refreshDiagnostics,
      showMessage: async (title: string, message: string, status?: Status) => showNotice(title, message, status),
      copyLogs: () => copyText(logs?.text ?? "", t("日志已复制。")),
      copyDiagnostics: () => copyText(diagnostics?.report ?? "", t("诊断报告已复制。")),
      goLogs: () => { setSettingsFocus("app-settings-logs"); return navigate("settings"); },
      checkHealth: async () => {
        await Promise.all([refreshOverview(true), refreshWatcher(true)]);
        showNotice(t("检查完成"), t("已刷新 Codex 应用、入口和 Watcher 状态。"), "ok");
      },
      setWatcherEnabled,
      setWatcherStartMinimized,
      setWatcherStartCodex,
      setWatcherStartCodexOnOpen,
      setAutoTakeover,
      refreshAutoTakeover: () => refreshAutoTakeover(false),
      takeOverNow: () => runAutoTakeoverCommand("take_over_codex_now"),
      pauseAutoTakeover: () => runAutoTakeoverCommand("pause_auto_takeover_for_instance"),
      toggleTheme: () => setThemePreference(toggledThemePreference(theme)),
      setThemePreference,
  });
  const actions: Actions = useMemo(
    () => ({
      ...actionCallbacks,
      relaySwitching,
    }),
    [actionCallbacks, relaySwitching],
  );
  // 拓展贡献的管理器页面：侧栏入口与对内置页面的顶替（见 extension-manager-pages.ts）。
  const extensionPages = useMemo(() => managerExtensionPages(settings?.user_scripts), [settings?.user_scripts]);
  const pageOverrides = useMemo(() => managerPageOverrides(extensionPages), [extensionPages]);
  // 两个拓展顶替同一页时先声明的生效：后者在本地拓展行上提示「顶替未生效」。
  const pageOverrideConflicts = useMemo(() => managerPageOverrideConflicts(extensionPages), [extensionPages]);
  const openExtensionPage = (key: string) => {
    setExtensionPageKey(key);
    void navigate("extension");
  };
  /** 拓展页面里 codexPlusManager.navigate(target)：内置页面的路由 id，或 ext:<拓展 key>。 */
  const navigateFromExtension = (target: string): boolean => {
    if (target.startsWith("ext:")) {
      const key = target.slice(4);
      if (!extensionPages.some((page) => page.key === key)) return false;
      openExtensionPage(key);
      return true;
    }
    // 旧 id（about、maintenance…）照样接受，由 navigate 换成现在的页面。
    const next = isRouteAlias(target) ? target : isKnownRoute(target) ? target : null;
    if (!next || next === "extension") return false;
    void navigate(next);
    return true;
  };
  useEffect(() => {
    if (typeof settingsFocus === "string") setSettingsSections(settingsSectionsFor(settingsFocus));
  }, [settingsFocus]);
  // 「日志与诊断」分类显示时才读日志和诊断报告（诊断在后端还要再读一遍概览）。
  const settingsLogsShown = route === "settings" && settingsSections.includes("app-settings-logs");
  useEffect(() => {
    if (!settingsLogsShown) return;
    void refreshLogs(true);
    void refreshDiagnostics("silent");
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [settingsLogsShown]);
  useEffect(() => {
    if (!settingsModeRoutes.has(route)) lastMainRoute.current = route;
  }, [route]);
  const activeExtensionPage = route === "extension" ? extensionPages.find((page) => page.key === extensionPageKey) ?? null : null;
  const overridingPage = route !== "extension" && !builtinPagesShown.has(route) ? pageOverrides[route] ?? null : null;
  const shownExtensionPage = activeExtensionPage ?? overridingPage;
  const renderExtensionPage = (page: ManagerExtensionPage) => {
    const script = settings?.user_scripts?.scripts?.find((item) => item.key === page.key);
    return (
      <ExtensionManagerPanel
        key={page.key}
        scriptKey={page.key}
        config={script?.package?.config ?? {}}
        onSaveConfig={(values) => actions.setExtensionConfig(page.key, values, { merge: true })}
        onToast={(message) => actions.showExtensionNotice(page.title, message)}
        dataSources={page.data}
        onNavigate={navigateFromExtension}
        fullPage
      />
    );
  };
  // 被顶替的页面：上方说明由哪个拓展提供，可以切回内置页面；切回后也能再换回拓展页面。
  const extensionPageView = shownExtensionPage ? (
    <div className="extension-page-host">
      {overridingPage ? (
        <div className="extension-page-banner">
          <span>{tf("此页由拓展「{0}」提供", [overridingPage.title])}</span>
          <Button size="sm" variant="ghost" onClick={() => setBuiltinPagesShown((current) => new Set(current).add(route))}>{t("查看内置页面")}</Button>
        </div>
      ) : null}
      {renderExtensionPage(shownExtensionPage)}
    </div>
  ) : route === "extension" ? (
    <div className="empty">{t("这个拓展页面已经停用或不存在。")}</div>
  ) : null;
  const restorableOverride = route !== "extension" && builtinPagesShown.has(route) ? pageOverrides[route] ?? null : null;
  const isGlobalPage = globalNavigationRoutes.includes(route);
  const isManagementScreen = route === "relay" || route === "sessions" || route === "context" || route === "skills" || route === "prompts";
  const codexAppRunning = overview?.runtime_health?.codex_app?.status === "running";
  // Codex 可能在它自己的窗口里被退出，既不经过 Codex++ 也不触发窗口聚焦（#2778）。
  // 窗口可见时每 5 秒只查一次进程是否还在，和当前显示不一致再完整刷新概览；隐藏到托盘时彻底停掉定时器（#3623）。
  useEffect(() => {
    let disposed = false;
    let timer: number | undefined;
    const clearTimer = () => {
      if (timer !== undefined) {
        window.clearTimeout(timer);
        timer = undefined;
      }
    };
    const probe = () => {
      if (disposed || !isWindowVisible()) return;
      void invoke<boolean | null>("codex_app_running")
        .then((running) => {
          if (!disposed && typeof running === "boolean" && running !== codexAppRunning) void refreshOverview(true);
        })
        .catch(() => undefined)
        .finally(() => {
          if (!disposed) schedule();
        });
    };
    const schedule = () => {
      clearTimer();
      if (disposed || !isWindowVisible()) return;
      timer = window.setTimeout(() => {
        timer = undefined;
        probe();
      }, codexRunningPollMs);
    };
    const unsubscribe = subscribeWindowVisibility((visible) => {
      if (visible) {
        clearTimer();
        probe();
      } else {
        clearTimer();
      }
    });
    schedule();
    return () => {
      disposed = true;
      clearTimer();
      unsubscribe();
    };
  }, [codexAppRunning]);
  /**
   * 「连接与供应商」页的「经网关」：和「Agent 接入」页打开 Codex 开关同一条命令（save_gateway_binding），
   * 沿用上次的接入设置（默认模型等）；共享供应商是空的或模型不在池里时说明原因并带去对应页面。
   * 切回直连走「断开并还原」（先预览再确认），见 legacyDisconnectOpen。
   */
  const [codexConnecting, setCodexConnecting] = useState(false);
  const connectCodexGateway = async (model?: string) => {
    if (codexConnecting) return;
    setCodexConnecting(true);
    try {
      const loaded = await invoke<GatewayResult>("load_gateway");
      const rawPayload = loaded.gateway && Array.isArray(loaded.pool) ? (loaded as GatewayPayload) : null;
      const payload = payloadForAgent(rawPayload, "codex");
      const previous = payload?.gateway.bindings?.codex;
      // 在列表里点了某个共享供应商的「使用」：默认模型换成它的；其余接入设置沿用上次的。
      let draft = { ...draftFromBinding(previous), ...(model ? { model } : {}) };
      let issue = validateDraft(draft, payload);
      // 未显式指定模型（点「聚合」切回本地服务）且上次默认模型已不在当前共享供应商里时，
      // 自动改用共享池第一个可用模型，避免切直连后因旧默认模型失效被卡住（#3884）。
      if (!model && issue === "共享供应商里没有这个模型") {
        const fallback = agentModels(payload, draft.poolExclude)[0] ?? "";
        if (fallback) {
          draft = { ...draft, model: fallback };
          issue = validateDraft(draft, payload);
        }
      }
      if (issue) {
        const emptyPool = issue.includes("共享供应商是空的");
        await showNotice(
          t("切换到本地服务"),
          emptyPool ? t("还没有可用于聚合的供应商，先在这里点「添加供应商」添加一家。") : t(issue),
          emptyPool ? "warning" : "failed",
        );
        void navigate(emptyPool ? "relay" : "gateway");
        return;
      }
      const result = await invoke<GatewayResult>("save_gateway_binding", { agent: "codex", binding: { ...bindingFromDraft(draft, previous), enabled: true }, reconnect: true });
      publishGatewayPayload(result);
      await refreshSettings(true);
      await showNotice(t("切换到本地服务"), result.message, isSuccessStatus(result.status as Status) ? "ok" : "failed");
    } catch (error) {
      await showNotice(t("切换到本地服务"), stringifyError(error), "failed");
    } finally {
      setCodexConnecting(false);
    }
  };
  /** 断开本地服务后切到列表里点的那个直连供应商（断开时已切回接入前的那个，是它就不再切）。 */
  const switchAfterDisconnect = async () => {
    const target = legacyDisconnectThen.current;
    legacyDisconnectThen.current = null;
    if (!target) return;
    try {
      const fresh = await invoke<SettingsResult>("load_settings");
      if (!isSuccessStatus(fresh.status)) return;
      const current = normalizeSettings(fresh.settings);
      if (current.activeRelayId === target || !current.relayProfiles.some((profile) => profile.id === target)) return;
      await switchRelayProfile(syncLegacyRelayFields({ ...current, activeRelayId: target }), current.activeRelayId);
    } catch (error) {
      await showNotice(t("切换供应商"), stringifyError(error), "failed");
    }
  };
  /** 聚合模式下点了直连列表里某家的「使用」：自动完成安全断开并切换到所选直连供应商，不弹断开确认框。 */
  const switchDirectFromGateway = async (target: string) => {
    if (codexConnecting || relaySwitching) return;
    setCodexConnecting(true);
    try {
      const previewRes = await invoke<{ status: string; message: string; preview?: { previewToken?: string; canDisconnect?: boolean; fullSwitch?: { relayId: string } | null } }>(
        "preview_gateway_disconnect",
        { agent: "codex" },
      );
      const preview = previewRes.preview;
      const token = preview?.previewToken?.trim() ?? "";
      if (!isSuccessStatus(previewRes.status as Status) || !preview || !token || (!preview.canDisconnect && !preview.fullSwitch)) {
        // 极端情况无法自动断开时，退回预览对话框展示原因。
        legacyDisconnectThen.current = target;
        setLegacyDisconnectOpen(true);
        return;
      }
      const command = preview.canDisconnect ? "disable_gateway_binding" : "disable_gateway_binding_full_switch";
      const disconnectRes = await invoke<GatewayResult>(command, { agent: "codex", previewToken: token });
      publishGatewayPayload(disconnectRes);
      if (!isSuccessStatus(disconnectRes.status as Status)) {
        await showNotice(t("切换供应商"), disconnectRes.message, "failed");
        return;
      }
      await refreshSettings(true);
      const fresh = await invoke<SettingsResult>("load_settings");
      if (!isSuccessStatus(fresh.status)) {
        await showNotice(t("切换供应商"), disconnectRes.message, "ok");
        return;
      }
      const current = normalizeSettings(fresh.settings);
      if (current.activeRelayId === target) {
        const chosen = current.relayProfiles.find((profile) => profile.id === target);
        await showNotice(t("切换供应商"), chosen?.name ? tf("已切换到「{0}」", [chosen.name]) : disconnectRes.message, "ok");
        return;
      }
      if (current.relayProfiles.some((profile) => profile.id === target)) {
        await switchRelayProfile(syncLegacyRelayFields({ ...current, activeRelayId: target }), current.activeRelayId);
      }
    } catch (error) {
      await showNotice(t("切换供应商"), stringifyError(error), "failed");
    } finally {
      setCodexConnecting(false);
    }
  };
  /** 直连模式下点击某个 ChatGPT 账号的「使用」：必要时先自动断开本地服务，再切到官方直连并写入该账号登录态。 */
  const switchChatgptDirect = async (accountRef: string, accountName: string, accountRevision?: string) => {
    if (codexConnecting || relaySwitching) return;
    setCodexConnecting(true);
    try {
      const normalizedBefore = normalizeSettings(settingsForm);
      if (normalizedBefore.activeRelayId === CODEX_GATEWAY_RELAY_ID) {
        type DisconnectPreviewResponse = {
          status: string;
          message: string;
          preview?: {
            previewToken?: string;
            canDisconnect?: boolean;
            needsDirectProvider?: boolean;
            fullSwitch?: { relayId: string } | null;
          };
        };
        let previewRes = await invoke<DisconnectPreviewResponse>(
          "preview_gateway_disconnect",
          { agent: "codex" },
        );
        // 聚合模式下如果没有别的直连供应商，先补建一个 OpenAI Official 直连配置，再重新预演断开（#3475）。
        if (
          isSuccessStatus(previewRes.status as Status)
          && previewRes.preview
          && !previewRes.preview.canDisconnect
          && !previewRes.preview.fullSwitch
          && previewRes.preview.needsDirectProvider
        ) {
          const freshBefore = await invoke<SettingsResult>("load_settings");
          if (isSuccessStatus(freshBefore.status)) {
            const currentBefore = normalizeSettings(freshBefore.settings);
            const hasOfficial = currentBefore.relayProfiles.some(
              (profile) => profile.relayMode === "official" && !profile.officialMixApiKey,
            );
            if (!hasOfficial) {
              const officialDraft = {
                ...createRelayProfile(currentBefore),
                name: "OpenAI Official",
                relayMode: "official" as const,
                officialMixApiKey: false,
                protocol: "responses" as const,
                baseUrl: "",
                upstreamBaseUrl: "",
                apiKey: "",
                configContents: "",
                authContents: "",
              };
              const savedOfficial = await invoke<SettingsResult>("save_settings", {
                settings: syncLegacyRelayFields({
                  ...currentBefore,
                  relayProfiles: [...currentBefore.relayProfiles, officialDraft],
                }),
                expectedRevision: currentBefore.revision,
              });
              if (isSuccessStatus(savedOfficial.status)) {
                previewRes = await invoke<DisconnectPreviewResponse>(
                  "preview_gateway_disconnect",
                  { agent: "codex" },
                );
              }
            }
          }
        }
        const preview = previewRes.preview;
        const token = preview?.previewToken?.trim() ?? "";
        if (!isSuccessStatus(previewRes.status as Status) || !preview || !token || (!preview.canDisconnect && !preview.fullSwitch)) {
          setLegacyDisconnectOpen(true);
          return;
        }
        const command = preview.canDisconnect ? "disable_gateway_binding" : "disable_gateway_binding_full_switch";
        const disconnectRes = await invoke<GatewayResult>(command, { agent: "codex", previewToken: token });
        publishGatewayPayload(disconnectRes);
        if (!isSuccessStatus(disconnectRes.status as Status)) {
          await showNotice(t("切换供应商"), disconnectRes.message, "failed");
          return;
        }
      }
      const fresh = await invoke<SettingsResult>("load_settings");
      if (!isSuccessStatus(fresh.status)) {
        await showNotice(t("切换供应商"), fresh.message, "failed");
        return;
      }
      const current = normalizeSettings(fresh.settings);
      let official = current.relayProfiles.find((profile) => profile.relayMode === "official" && !profile.officialMixApiKey) ?? null;
      let nextProfiles = current.relayProfiles;
      let createdOfficial = false;
      if (!official) {
        official = {
          ...createRelayProfile(current),
          name: "OpenAI Official",
          relayMode: "official",
          officialMixApiKey: false,
          protocol: "responses",
          baseUrl: "",
          upstreamBaseUrl: "",
          apiKey: "",
          configContents: "",
          authContents: "",
        };
        nextProfiles = [...current.relayProfiles, official];
        createdOfficial = true;
      }
      if (createdOfficial || current.activeRelayId !== official.id) {
        const switched = await switchRelayProfile(
          syncLegacyRelayFields({ ...current, relayProfiles: nextProfiles, activeRelayId: official.id }),
          current.activeRelayId,
        );
        if (!switched) return;
      }
      const identityRes = await invoke<NativeAuthResult>("set_codex_login_identity", { kind: "account", accountRef, accountRevision });
      if (identityRes.status !== "ok") {
        await showNotice(t("切换供应商"), identityRes.message, "failed");
        return;
      }
      await refreshSettings(true);
      await showNotice(t("切换供应商"), tf("已切换到「{0}」（官方直连），重启 Codex 后生效。", [maskAccountName(accountName)]), "ok");
    } catch (error) {
      await showNotice(t("切换供应商"), stringifyError(error), "failed");
    } finally {
      setCodexConnecting(false);
    }
  };
  // 「启动 / 重启 Codex」：Codex 页面的顶栏按钮和侧栏播放键共用一份状态，都走 actions.launch / actions.restart。
  const codexToolEntry = toolEntries.find((entry) => entry.id === "codex");
  const codexLaunch: CodexLaunchState = {
    running: codexAppRunning,
    busy: launchPending,
    unavailableReason: overview?.codex_app?.status === "missing"
      ? t("没有找到 Codex 应用，请先安装 Codex")
      : codexToolEntry && !codexToolEntry.switchable
        ? t("Codex 暂未接入，无法从这里启动")
        : null,
    onLaunch: () => void actions.launch(),
    onRestart: () => void actions.restart(),
  };
  // 侧栏 Codex 行和「Agent 接入」里的 Codex 行共用这一份运行时对象：两边都是启动 / 停止同一个进程。
  const codexRun = {
    running: codexAppRunning,
    unattached: Boolean(overview?.runtime_health?.codex_unattached),
    busy: launchPending,
    unavailableReason: codexLaunch.unavailableReason,
    onStart: codexLaunch.onLaunch,
    onStop: () => void actions.stopCodex(),
    onRestart: () => void actions.restart(),
  };
  // Codex 专属页面提供启动入口。
  const onCodexPage = routeTool(route) === "codex";
  // MCP 页的条目：设置里的条目叠上 live config.toml 的启停状态。只在两者变化时重算，免得每次渲染都给 McpPage 一个新数组。
  const commonContextEntries = parsed && parsed.source === commonConfig ? parsed.entries : undefined;
  const mcpPageEntries = useMemo(() => {
    const entries = contextEntriesWithLiveEntries(settingsForm, liveContextEntries, commonContextEntries);
    return contextEntriesByKind(entries, "mcp");
  }, [settingsForm, liveContextEntries, commonContextEntries]);
  const showInstallers = route === "context" || route === "skills";
  const { installers, drawer: installerDrawer } = useSkillInstallers(actions.showMessage, () => {
    void actions.refreshLiveContextEntries();
    void actions.refreshRelayFiles();
  });
  useEffect(() => {
    if (showInstallers) installers.discover();
    else installers.close();
  }, [showInstallers, mcpPageEntries]);
  // 「Codex 插件」页「本机配置」：config.toml 里的 [plugins.*] 条目（原来在 MCP 页的「管理插件配置」里）。
  const pluginConfigEntries = useMemo(
    () => contextEntriesByKind(contextEntriesWithLiveEntries(settingsForm, liveContextEntries, commonContextEntries), "plugin"),
    [settingsForm, liveContextEntries, commonContextEntries],
  );
  // 停在不属于当前 Agent 的页面上：回到当前 Agent 的落脚页。
  useEffect(() => {
    const currentRoute = routes.find((candidate) => candidate.id === route);
    if (currentRoute?.tools && !pageVisibleForTool(currentRoute, activeTool)) void navigate(agentHomeRoute[activeTool] ?? "relay");
    // navigate 每次渲染都是新函数，只在页面或 Agent 变化时检查。
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [route, activeTool]);

  // ⌘K：页面、各 Agent 的页面和常用操作。非当前 Agent 的页面会先切到那个 Agent。
  const paletteCommands: PaletteCommand[] = [];
  const routeCommand = (routeId: Route, group: string, run: () => void, keywords = ""): PaletteCommand | null => {
    const item = routes.find((candidate) => candidate.id === routeId);
    if (!item) return null;
    if (item.tools && !pageVisibleForTool(item, activeTool)) return null;
    const Icon = item.icon;
    return { id: `${group}:${routeId}`, group, label: item.label, keywords: `${routeId} ${keywords}`, icon: <Icon className="h-4 w-4" />, run };
  };
  const pushCommand = (command: PaletteCommand | null) => { if (command) paletteCommands.push(command); };
  // 分组按顺序出标题：「全局管理」几项连在一起（首页、总览打头），「本地服务」排在它后面，和侧栏顺序一致。
  pushCommand(routeCommand("home", t("全局管理"), () => void navigate("home"), "home"));
  managementNavigationRoutes.forEach((routeId) => pushCommand(routeCommand(routeId, t("全局管理"), () => void navigate(routeId))));
  pushCommand(routeCommand("requestLog", t("全局管理"), () => void navigate("requestLog"), "usage requests"));
  const serviceKeywords: Partial<Record<Route, string>> = {
    hub: "overview topology 总览 拓扑",
    gateway: "service agents 服务 接入",
    gatewayRouting: "routing groups 路由 模型组 自动组",
  };
  gatewayNavigationRoutes.forEach((routeId) => pushCommand(routeCommand(routeId, t("本地服务"), () => void navigate(routeId), `gateway 网关 本地服务 ${serviceKeywords[routeId] ?? ""}`)));
  for (const tool of toolEntries.filter((entry) => entry.switchable)) {
    agentRoutes(tool.id).forEach((routeId) => pushCommand(routeCommand(routeId, tool.name, () => void switchTool(tool.id, routeId), tool.id)));
  }
  // 设置的各个分类（含缓存清理、Computer Use 等设置模式里的页面）都能搜到：「日志」「关于」……
  // 网关设置已在「网关」一组里，不重复列。
  const paletteRoutes = new Set(paletteCommands.map((command) => command.id.slice(command.id.indexOf(":") + 1)));
  for (const entry of settingsNavEntries(toolEntries.some((tool) => tool.id === "codex" && tool.switchable))) {
    if (entry.route !== "settings" && paletteRoutes.has(entry.route)) continue;
    const Icon = entry.icon;
    paletteCommands.push({
      id: `settings:${entry.key}`,
      group: t("设置"),
      label: entry.label,
      keywords: `settings ${entry.route} ${entry.key} ${entry.keywords ?? ""}`,
      searchLabels: entry.searchLabels,
      icon: <Icon className="h-4 w-4" />,
      run: (matchedLabel) => {
        setSettingsFocus(matchedLabel ? { label: matchedLabel } : null);
        if (entry.sections) setSettingsSections(entry.sections);
        void navigate(entry.route);
      },
    });
  }
  extensionPages.filter((page) => page.nav).forEach((page) => paletteCommands.push({
    id: `extension:${page.key}`,
    group: t("拓展"),
    label: page.title,
    keywords: `extension ${page.key}`,
    icon: <AppWindow className="h-4 w-4" />,
    run: () => openExtensionPage(page.key),
  }));
  paletteCommands.push(
    {
      id: "action:codex",
      group: t("操作"),
      label: codexAppRunning ? t("重启 Codex") : t("启动 Codex"),
      keywords: "codex restart launch",
      icon: <Rocket className="h-4 w-4" />,
      run: () => void (codexAppRunning ? actions.restart() : actions.launch()),
    },
    { id: "action:theme", group: t("操作"), label: theme === "dark" ? t("切换到浅色") : t("切换到深色"), keywords: "theme", icon: theme === "dark" ? <Sun className="h-4 w-4" /> : <Moon className="h-4 w-4" />, run: actions.toggleTheme },
    // 界面语言切到明确目标，不再二元互切：三个语言各一条动作。
    { id: "action:language:zh", group: t("操作"), label: t("切换到简体中文"), keywords: "language 中文 chinese", icon: <Languages className="h-4 w-4" />, run: () => void setLanguage("zh") },
    { id: "action:language:zh-tw", group: t("操作"), label: t("切换到繁体中文"), keywords: "language 中文 chinese traditional", icon: <Languages className="h-4 w-4" />, run: () => void setLanguage("zh-TW") },
    { id: "action:language:en", group: t("操作"), label: t("切换到英文"), keywords: "language english", icon: <Languages className="h-4 w-4" />, run: () => void setLanguage("en") },
  );

  // 标题：Agent 自己的页面用 Agent 名字（页面在下面的胶囊里），设置模式用分类名，其余用页面名。
  const settingsEntries = settingsNavEntries(true);
  const settingsEntryKey = settingsModeRoutes.has(route) ? activeSettingsEntry(settingsEntries, route, settingsSections) : null;
  const agentPageGroups = agentTabGroups(navigationSections, routeTool, activeTool).flatMap((entry) => entry.routes);
  const onAgentPage = !isGlobalPage && !settingsModeRoutes.has(route) && agentPageGroups.length > 1;
  const pageTitle = route === "extension"
    ? activeExtensionPage?.title ?? t("拓展页面")
    : settingsEntryKey
      ? settingsEntries.find((entry) => entry.key === settingsEntryKey)?.label ?? routeTitle(route)
      : customizeRoutes.includes(route)
        ? t("工具与提示词")
        : onAgentPage
          ? routeTitle(route)
          : isLocalServiceRoute(route)
            ? t("本地服务")
            : routeTitle(navAliasRoute[route] ?? route);

  // 启动引导：两步向导挂在这里（切到设置模式也不卸载），进度卡投到侧栏底部（参照 Cursor 的 Getting Started 卡片）。
  const onboardingSetup = setupOpen && !setupChecking ? (
          <OnboardingSetup
            key={setupRun}
            open={wizardOpen}
            onOpenChange={setWizardOpen}
            cardSlot={setupSlot}
            relaySettings={settings ? normalizeSettings(settings.settings) : null}
            codexInstalled={overview ? overview.codex_app.status === "found" : null}
            codexRunning={codexAppRunning}
            launchPending={launchPending}
            codexEnhancementsEnabled={hasCodexEnhancements(settings)}
            onDismiss={closeSetup}
            onTour={() => { setWizardOpen(false); setTourOpen(true); }}
            onNavigate={(target, agent) => { if (agent) void switchTool(agent, target); else void navigate(target); }}
            onAddProvider={() => { setAddDirectProviderRequested(true); void switchTool("codex", "relay"); }}
            onLaunch={() => codexAppRunning ? restart() : launch()}
          />
        ) : null;

  return (
    <GatewayNavContext.Provider value={{ openModelGroups: () => void navigate("gatewayRouting") }}>
    <OpenAgentConfig.Provider value={() => setRelayCommonOpen(true)}>
    <div className={`shell ${theme}`}>
      <AppSidebar
        setupSlotRef={setSetupSlot}
        tools={toolEntries}
        activeTool={activeTool}
        route={route}
        theme={theme}
        version={overview?.current_version ?? ""}
        onOpenAgent={(toolId, destination) => void switchTool(toolId, destination ?? agentEntryRoute(toolId))}
        onNavigate={(next) => void navigate(next)}
        extensionPages={extensionPages}
        activeExtensionKey={route === "extension" ? extensionPageKey : null}
        onOpenExtensionPage={openExtensionPage}
        onToggleTheme={actions.toggleTheme}
        onOpenPalette={() => setPaletteOpen(true)}
        settingsSections={settingsSections}
        onOpenSettings={(next, sections, matchedLabel) => {
          setSettingsFocus(matchedLabel ? { label: matchedLabel } : null);
          if (sections) setSettingsSections(sections);
          // 设置页里切分类只换显示的卡片，不再整页重读；各分类的数据在显示时读（见下方 effect）。
          if (next !== route) void navigate(next);
        }}
        onExitSettings={() => void navigate(lastMainRoute.current)}
        codexRun={codexRun}
      />
      <CommandPalette commands={paletteCommands} onClose={() => setPaletteOpen(false)} open={paletteOpen} />
      {onboardingSetup}
      {legacyDisconnectOpen ? (
        <AgentDisconnectDialog
          agent={{ agent: "codex", name: "Codex" }}
          busy={disconnectBusy}
          onApply={async (previewToken) => {
            setDisconnectBusy(true);
            try {
              const result = await invoke<GatewayResult>("disable_gateway_binding", { agent: "codex", previewToken });
              await showNotice(result.status === "ok" ? t("已断开本地服务") : t("断开失败"), result.message, result.status === "ok" ? "ok" : "failed");
              await refreshSettings(true);
              if (result.status === "ok") await switchAfterDisconnect();
              return result.status === "ok";
            } catch (error) {
              await showNotice(t("断开失败"), String(error), "failed");
              return false;
            } finally {
              setDisconnectBusy(false);
            }
          }}
          // 没法逐项预览时（接入前没留下实时存档）：确认后完整切换到预览里写明的直连供应商。
          onFullSwitch={async (previewToken) => {
            setDisconnectBusy(true);
            try {
              const result = await invoke<GatewayResult>("disable_gateway_binding_full_switch", { agent: "codex", previewToken });
              publishGatewayPayload(result);
              await showNotice(result.status === "ok" ? t("已断开本地服务") : t("断开失败"), result.message, result.status === "ok" ? "ok" : "failed");
              await refreshSettings(true);
              if (result.status === "ok") await switchAfterDisconnect();
              return result.status === "ok";
            } catch (error) {
              await showNotice(t("断开失败"), String(error), "failed");
              return false;
            } finally {
              setDisconnectBusy(false);
            }
          }}
          onClose={() => {
            legacyDisconnectThen.current = null;
            setLegacyDisconnectOpen(false);
          }}
          onAddDirectProvider={() => setAddDirectProviderRequested(true)}
        />
      ) : null}
      {tourOpen && !wizardOpen ? <Suspense fallback={null}><OnboardingTour onClose={closeTour} /></Suspense> : null}
      <main className="workspace">
        {relayCommonOpen ? (
          <RelayCommonConfigScreen
            onSave={saveCommonTemplate}
            onDirtyChange={dirty => { dirtyPage.current = dirty ? "relayCommon" : null; }}
            onBack={() => { dirtyPage.current = null; setRelayCommonOpen(false); }}
          />
        ) : null}
        {/* 「请求」页的铺满布局（页签下面的日志卡占满剩余高度、整页不滚动）只给内置页面：拓展页面照普通页面排。
            切回内置页面时页签下面多一条「使用拓展页面」横幅，has-override-banner 给它单独留一行。 */}
        <section
          className={`screen ${isManagementScreen ? "management-screen" : ""} ${route === "requestLog" && !shownExtensionPage ? "request-log-screen" : ""} ${restorableOverride ? "has-override-banner" : ""}`.trim()}
          style={relayCommonOpen ? { display: "none" } : undefined}
          data-settings-mode={settingsModeRoutes.has(route) ? "true" : undefined}
          key={route}
          ref={screenRef}
          // 滚动后给吸顶的标题行加一条分隔线（macOS 无标题栏时标题行吸顶）；直接改 DOM 属性，不触发重渲染。
          onScroll={(event) => event.currentTarget.toggleAttribute("data-scrolled", event.currentTarget.scrollTop > 4)}
        >
          {/* macOS 没有系统标题栏时，这一行就是标题栏：空白处可拖动窗口、双击缩放（按钮不受影响）。 */}
          <header className="cx-page-head" data-tauri-drag-region="deep">
            <div className="cx-page-title">
              <h1 title={route === "extension" ? undefined : routeSubtitle(navAliasRoute[route] ?? route)}>{pageTitle}</h1>
            </div>
            <div className="topbar-actions">
              {/* 页面级操作的挂载点。 */}
              <div className="topbar-page-actions" data-topbar-actions />
              {/* 「启动 / 重启 Codex」：只在 Codex 的页面里放在标题右侧（#2744 / #2745）；
                  其它页面靠侧栏 Codex 行常驻的播放键启动，停止也在那里。 */}
              {onCodexPage ? <CodexLaunchButton className="topbar-codex-launch" size="sm" state={codexLaunch} /> : null}
            </div>
          </header>
          {/* Agent 的页面在侧栏里它那一行下面。 */}
          <CustomizeTabs activeTool={activeTool} onNavigate={navigateFromTab} route={route} />
          {/* 「用量」「本地服务」的页签条和上面的胶囊一样放在页面内容之外：其中一页被拓展顶替时页签条照常显示，
              同组的其它页还能直接切过去；「此页由拓展提供 / 查看内置页面」的横幅跟着页面，在页签条下面。 */}
          {route === "gatewayUsage" || route === "requestLog" ? <UsageTabs onChange={navigateFromTab} value={route} /> : null}
          {isLocalServiceRoute(route) ? <LocalServiceTabs onChange={navigateFromTab} value={route} /> : null}
          {restorableOverride ? (
            <div className="extension-page-banner">
              <span>{tf("拓展「{0}」提供了这一页的替代页面", [restorableOverride.title])}</span>
              <Button size="sm" variant="ghost" onClick={() => setBuiltinPagesShown((current) => { const next = new Set(current); next.delete(route); return next; })}>{t("使用拓展页面")}</Button>
            </div>
          ) : null}
          {/* 按需加载的页面在这里等代码到位；不常用的页面才走这里，常用页不受影响。 */}
          {/* 某一页渲染出错时只兜住这一页：侧栏和其它页照常能用，换页自动恢复。 */}
          <PageErrorBoundary resetKey={route}>
          <Suspense fallback={<PageFallback />}>
          {extensionPageView ?? (<>
          {/* 「Codex 连接」一页：连接方式（经网关 / 直连）+ 直连供应商（可加入共享供应商）+ 高级（原「旧版代理设置」）。
              旧入口 relayEnvironment 在 navigate 里换成这一页并展开「高级」。 */}
          {route === "relay" ? (
            <RelayScreen
              addDirectProviderRequested={addDirectProviderRequested}
              onRequestedProviderOpened={() => setAddDirectProviderRequested(false)}
              settings={settings}
              relayFiles={relayFiles}
              envConflicts={envConflicts}
              ccsProviders={ccsProviders}
              form={settingsForm}
              actions={actions}
              onOpenGateway={() => void navigate("gateway")}
              onManageGroups={() => void navigate("gatewayRouting")}
              onConnectGateway={() => void connectCodexGateway()}
              sharedConnecting={codexConnecting}
              onDisconnectGateway={(then) => {
                legacyDisconnectThen.current = then ?? null;
                setLegacyDisconnectOpen(true);
              }}
              onSwitchDirectFromGateway={(profileId) => void switchDirectFromGateway(profileId)}
              onSwitchChatgptDirect={switchChatgptDirect}
              advancedOpen={relayAdvancedOpen}
              connection={(
                <LegacyRelayGatewayHint
                  form={settingsForm}
                  connecting={codexConnecting}
                  onConnect={() => void connectCodexGateway()}
                  onDisconnect={() => setLegacyDisconnectOpen(true)}
                  onManageAgents={() => void navigate("gateway")}
                  onOpenGateway={() => void navigate("gateway")}
                />
              )}
              advanced={(
                <ProxySettingsScreen
                  dirty={settingsDirty}
                  form={settingsForm}
                  relayEnvironment={relayEnvironment}
                  onFormChange={setSettingsForm}
                  actions={actions}
                />
              )}
            />
          ) : null}
          {route === "requestLog" ? (
            <RequestLogScreen
              initialFocus={requestLogFocus}
              onConsumeInitialFocus={() => setRequestLogFocus({})}
            />
          ) : null}
          {route === "sessions" ? (
            <ProjectSessionPage
              sessions={localSessions}
              readError={sessionReadError}
              initialFilter={localSessionFilter.current}
              onRefresh={(offset, filter) => {
                // 手动刷新和撤销自动清理也会改变「全部」里的数据。翻页和筛选则只读本页。
                if (offset === undefined && !filter) return refreshChangedSessions();
                return actions.refreshLocalSessions(false, offset ?? 0, filter);
              }}
              onFilterChange={updateLocalSessionFilter}
              onDelete={actions.deleteLocalSession}
              onDeleteMany={actions.deleteLocalSessions}
              onArchiveMany={actions.archiveLocalSessions}
              onListProjectSessions={actions.listProjectSessions}
              onListSourceGroupSessions={listSourceGroupSessions}
              onListSourcePage={listSessionSourcePage}
              sourceRules={settingsForm.sessionSourceRules ?? []}
              retentionPolicies={settingsForm.sessionRetentionPolicies ?? []}
              settingsRevision={settingsForm.revision}
              onSaveSourceRules={saveSessionSourceRules}
              onSaveRetentionPolicy={saveSessionRetentionPolicy}
              onPickFolder={async (title) => {
                try {
                  const selected = await open({ directory: true, multiple: false, title });
                  return typeof selected === "string" && selected.trim() ? selected : null;
                } catch (error) {
                  showNotice(t("移动会话"), stringifyError(error), "failed");
                  return null;
                }
              }}
              onRelocated={async (message, ok) => {
                showNotice(t("移动会话"), message, ok ? "ok" : "failed");
                await refreshChangedSessions();
              }}
              repairPanel={<SessionRepairPanel dirty={settingsDirty} form={settingsForm} providerSyncProgress={providerSyncProgress}
                sessionIndexRepairActive={sessionIndexRepairActive} sessionIndexRepairReport={sessionIndexRepairReport}
                sessionIndexRepairReportError={sessionIndexRepairReportError} providerSyncTargets={providerSyncTargets}
                selectedProviderSyncTarget={selectedProviderSyncTarget} onFormChange={setSettingsForm} actions={actions} />}
            />
          ) : null}
          {route === "context" ? (
            <McpPage
              imageSettingsRequested={imageSettingsRequested}
              onImageRequestHandled={() => setImageSettingsRequested(false)}
              entries={mcpPageEntries}
              installers={installers}
              onSave={(kind, id, body, options) => actions.applyContextEntry(settingsForm, kind, id, body, options)}
              onDelete={(entry) => actions.applyContextEntry(settingsForm, entry.kind, entry.id, null)}
              onRefresh={async () => { await Promise.all([actions.refreshLiveContextEntries(), actions.refreshRelayFiles()]); }}
              onImport={async (json) => Boolean(await actions.importMcpServersJson(settingsForm, json))}
              notify={actions.showMessage}
            />
          ) : null}
          {route === "skills" ? <SkillsPage notify={actions.showMessage} installers={installers} /> : null}
          {route === "prompts" ? <PromptsPage notify={(message) => void actions.showMessage(t("提示词"), message, "ok")} /> : null}
          {route === "enhance" ? (
            <EnhanceScreen
              dirty={settingsDirty}
              form={settingsForm}
              onFormChange={setSettingsForm}
              settings={settings}
              launchPending={launchPending}
              actions={actions}
            />
          ) : null}
          {route === "userScripts" ? <UserScriptsScreen settings={settings} codexStopped={codexStopped} onOpenRescue={() => void navigate("enhance")} actions={actions} managerPages={extensionPages} managerPageConflicts={pageOverrideConflicts} /> : null}
          {route === "pluginMarket" ? (
            <PluginMarketScreen
              configEntries={pluginConfigEntries}
              onInstalledChanged={async () => {
                const [common, live] = await Promise.allSettled([
                  syncExternalSettings(true), actions.refreshLiveContextEntries(),
                ]);
                if (common.status === "rejected" || live.status === "rejected" || !isSuccessStatus(live.value?.status)) {
                  throw new Error(t("插件配置刷新失败，请重试。"));
                }
              }}
              onOpenExtensions={() => void navigate("userScripts")}
              onSaveConfig={(id, body, options) => actions.applyContextEntry(settingsForm, "plugin", id, body, options)}
            />
          ) : null}
          {route === "home" ? (
            <HomeScreen
              actions={actions}
              tools={toolEntries}
              codexRunning={codexAppRunning}
              launchPending={launchPending}
              onLaunchCodex={() => void (codexAppRunning ? restart() : launch())}
              onNavigate={(next, range) => {
                setInitialUsageRange(range);
                void navigate(next);
              }}
              onOpenAgent={(agent, destination) => void switchTool(agent, destination ?? agentEntryRoute(agent))}
              autoTakeover={autoTakeover}
              autoTakeoverOn={settings ? autoTakeoverOn : null}
              watcherEnabled={watcher ? Boolean(watcher.enabled) : null}
            />
          ) : null}
          {route === "agentCache" ? <AgentCachePanel /> : null}
          {route === "hub" ? (
            <HubOverview
              codex={{ running: codexAppRunning, providerName: toolEntries.find((entry) => entry.id === "codex")?.activeRelayName ?? null }}
              notify={actions.showMessage}
              onNavigate={(next) => void navigate(next)}
              onOpenAgent={(agent) => void switchTool(agent, agentHomeRoute[agent] ?? "relay")}
            />
          ) : null}
          {gatewayTabByRoute[route] ? (
            <GatewayPage
              initialUsageRange={initialUsageRange}
              onOpenImageSettings={() => { setImageSettingsRequested(true); void navigate("context"); }}
              extraSettings={
                // 这块和设置页同一个按需加载的模块：网关页已经显示出来了，等它时不再把整页换成占位。
                <Suspense fallback={null}>
                  <SharedServiceSettings
                    autoSave={<SettingsAutoSave dirty={settingsDirty} form={settingsForm} actions={actions} />}
                    embedded
                    form={settingsForm}
                    onFormChange={setSettingsForm}
                    overview={overview}
                  />
                </Suspense>
              }
              extraSections={
                <Suspense fallback={null}>
                  <WebSearchSettingsPanel form={settingsForm} onFormChange={setSettingsForm} focusRequested={focusSearch} onFocused={() => setFocusSearch(false)} />
                  <RequestRetrySettings form={settingsForm} onFormChange={setSettingsForm} />
                </Suspense>
              }
              codexRun={codexRun}
              notify={actions.showMessage}
              onOpenCodexProviderSettings={(addDirectProvider) => {
                if (addDirectProvider) setAddDirectProviderRequested(true);
                void switchTool("codex", "relay");
              }}
              onManageProviders={() => void switchTool("codex", "relay")}
              onTabChange={(tab) => void navigate(gatewayRouteByTab[tab])}
              tab={gatewayTabByRoute[route]}
            />
          ) : null}
          {route === "settings" || route === "agentSettings" ? (
            <AppSettingsFocus focus={settingsFocus} onDone={() => setSettingsFocus(null)} watcherReady={watcher !== null} />
          ) : null}
          {route === "agentSettings" ? (
            // 设置与安装维护合在一页：左侧分类目录，右侧限宽列表。
            <div className="settings-page codex-settings-page">
              <div className="sectioned-body">
                {/* 常用的在上：应用与入口、开机启动、自动接管；额外启动参数和手动启动收进最后的「高级」。 */}
                <MaintenanceScreen
                  overview={overview}
                  launchPending={launchPending}
                  watcher={watcher}
                  autoTakeover={autoTakeover}
                  settings={settings}
                  launchForm={launchForm}
                  onLaunchFormChange={setLaunchForm}
                  actions={actions}
                  advanced={(
                    <AgentSettingsScreen
                      dirty={settingsDirty}
                      form={settingsForm}
                      onFormChange={setSettingsForm}
                      actions={actions}
                    />
                  )}
                />
              </div>
            </div>
          ) : null}
          {route === "settings" ? (
            // 设置与关于合在一页：左侧分类目录，右侧限宽。
            <div className="settings-page app-settings-page">
              {/* 一个分类一页：只渲染侧栏选中分类的卡片，日志、诊断也只在显示时才读。 */}
              <div className="sectioned-body">
                <GlobalSettingsScreen
                  sections={settingsSections}
                  onOpenSetup={() => {
                    // 重新走一遍启动引导：换 key 让向导从第一步开始；进度卡在主侧栏里，先回到进设置前的页面。
                    setSetupRun((run) => run + 1);
                    setSetupOpen(true);
                    setWizardOpen(true);
                    void navigate(lastMainRoute.current);
                  }}
                  onOpenTour={() => {
                    // 导览高亮的是主侧栏里的入口，设置模式的侧栏里没有：先回到进设置前的页面再开始，点了马上能看到。
                    void navigate(lastMainRoute.current);
                    setTourOpen(true);
                  }}
                  dirty={settingsDirty}
                  form={settingsForm}
                  onFormChange={setSettingsForm}
                  settings={settings}
                  theme={theme}
                  themePreference={themePreference}
                  actions={actions}
                  onOpenAgentSettings={() => void (async () => {
                    if (activeTool !== "codex") await switchTool("codex");
                    await navigate("agentSettings");
                  })()}
                />
                <AboutScreen
                  sections={settingsSections}
                  overview={overview}
                  logs={logs}
                  diagnostics={diagnostics}
                  actions={actions}
                />
              </div>
            </div>
          ) : null}
          </>)}
          </Suspense>
          </PageErrorBoundary>
        </section>
      </main>
      {showInstallers && installerDrawer}
      {notice ? (
        <NoticeDialog
          key={`${notice.title}-${notice.message}-${notice.status ?? ""}`}
          notice={notice}
          onClose={() => setNotice(null)}
        />
      ) : null}
      <AppDialogHost />
      {liveConflictDialog ? (
        <LiveConflictDialog
          profileName={liveConflictDialog.profileName}
          onChoose={(choice) => {
            liveConflictDialog.resolve(choice);
            setLiveConflictDialog(null);
          }}
        />
      ) : null}
      {sessionIndexCleanupDialog ? (
        <SessionIndexCleanupDialog
          request={sessionIndexCleanupDialog}
          onCancel={() => {
            sessionIndexCleanupDialog.resolve(null);
            setSessionIndexCleanupDialog(null);
          }}
          onConfirm={(selectedIds) => {
            sessionIndexCleanupDialog.resolve(selectedIds);
            setSessionIndexCleanupDialog(null);
          }}
        />
      ) : null}
      {pendingProviderImport ? (
        <PendingProviderImportDialog
          request={pendingProviderImport.request}
          onConfirm={() => void confirmPendingProviderImport()}
          onDismiss={() => void dismissPendingProviderImport()}
        />
      ) : null}
      {pendingResourceImport ? (
        <ResourceImportDialog
          key={pendingResourceImport.fingerprint}
          busy={resourceImportBusy}
          pending={pendingResourceImport}
          onConfirm={(options) => void confirmPendingResourceImport(options)}
          onDismiss={() => void dismissPendingResourceImport()}
        />
      ) : null}
    </div>
    </OpenAgentConfig.Provider>
    </GatewayNavContext.Provider>
  );
}

/** 某张设置卡片所在的分类（深链「滚到关于」之类）。 */
function settingsSectionsFor(sectionId: string): string[] {
  const entry = settingsNavEntries(true).find((candidate) => candidate.sections?.includes(sectionId));
  return entry?.sections ?? ["app-settings-general"];
}

function Badge({ status }: { status: string }) {
  return <UiBadge className={statusClass(status)} variant="secondary">{statusLabel(status)}</UiBadge>;
}

function contextEntriesWithLiveEntries(
  settings: BackendSettings,
  liveEntries: CodexContextEntries | null,
  commonEntries = contextEntriesFromSettings(settings),
): CodexContextEntries {
  if (!liveEntries) return commonEntries;
  const liveByKind: Record<ContextKind, Map<string, CodexContextEntry>> = {
    mcp: new Map(liveEntries.mcpServers.map((entry) => [entry.id, entry])),
    skill: new Map(liveEntries.skills.map((entry) => [entry.id, entry])),
    plugin: new Map(liveEntries.plugins.map((entry) => [entry.id, entry])),
  };
  return {
    mcpServers: mergeLiveContextEntries(commonEntries.mcpServers, liveByKind.mcp),
    skills: mergeLiveContextEntries(commonEntries.skills, liveByKind.skill),
    plugins: mergeLiveContextEntries(commonEntries.plugins, liveByKind.plugin),
  };
}

function mergeLiveContextEntries(entries: CodexContextEntry[], liveEntries: Map<string, CodexContextEntry>): CodexContextEntry[] {
  const uniqueEntries = dedupeContextEntryList(entries);
  const merged = uniqueEntries.map((entry) => {
    const live = liveEntries.get(entry.id);
    return withLiveEntryState(entry, live);
  });
  const knownIds = new Set(uniqueEntries.map((entry) => entry.id));
  for (const liveEntry of liveEntries.values()) {
    if (!knownIds.has(liveEntry.id)) merged.push(liveEntry);
  }
  return merged;
}

function withLiveEntryState(entry: CodexContextEntry, live?: CodexContextEntry): CodexContextEntry {
  return live ? { ...entry, enabled: live.enabled } : entry;
}

/// 后端「降级但流程可继续」的状态。目前用于回填跳过（live config.toml 语法
/// 错误，issue #618）：要在提示用户的同时继续执行，不能当成失败中断。
function isDegradedStatus(status?: Status) {
  return status === "degraded";
}

function truncateSessionDeletePreview(value: string) {
  const normalized = value.trim();
  return normalized.length > 20 ? `${normalized.slice(0, 20)}...` : normalized;
}

function backendSettingsEqual(left: BackendSettings, right: BackendSettings): boolean {
  const { revision: _leftRevision, ...leftValues } = normalizeSettings(left);
  const { revision: _rightRevision, ...rightValues } = normalizeSettings(right);
  return JSON.stringify(leftValues) === JSON.stringify(rightValues);
}

function parsePort(value: string, fallback: number): number {
  const parsed = Number.parseInt(value, 10);
  return Number.isInteger(parsed) && parsed >= 1 && parsed <= 65535 ? parsed : fallback;
}

function relayProfileSwitchCommand(profile: RelayProfile): "clear_relay_injection" | "apply_relay_injection" | "apply_pure_api_injection" {
  if (isAggregateRelayProfile(profile)) return "apply_relay_injection";
  if (profile.relayMode === "pureApi") return "apply_pure_api_injection";
  if (profile.relayMode === "official" && !profile.officialMixApiKey) return "clear_relay_injection";
  if (profile.configContents.trim()) return "apply_relay_injection";
  return profile.officialMixApiKey ? "apply_relay_injection" : "clear_relay_injection";
}

function numberOrDefault(value: string, fallback: number) {
  const parsed = Number.parseInt(value, 10);
  return Number.isFinite(parsed) ? parsed : fallback;
}

/** 截图 / 预览用的 `?previewRoute=`（可以是旧 id）。 */
function initialPreviewRoute(): string | null {
  if (typeof window === "undefined") return null;
  return new URLSearchParams(window.location.search).get("previewRoute");
}

/** 启动落在首页；`?previewRoute=` 指定页面（旧 id 换成现在的页面）。 */
function loadInitialRoute(): Route {
  if (typeof window === "undefined") return "home";
  const previewRoute = initialPreviewRoute();
  const previewTarget = previewRoute ? resolveRouteAlias<string>(previewRoute) : null;
  if (previewTarget && isKnownRoute(previewTarget)) {
    return previewTarget;
  }
  if (window.location.hash === "#about") {
    return "settings";
  }
  return "home";
}

function initialSettingsFocus(): string | null {
  if (typeof window === "undefined") return null;
  return window.location.hash === "#about" || initialPreviewRoute() === "about" ? "app-settings-about" : null;
}

// 供应商编辑纯函数依赖的默认设置与上下文全选（见 relay-profile-editing.ts）。
configureRelayProfileEditing({
  defaultRelayBaseUrl: () => defaultSettings.relayBaseUrl,
  defaultRelayProfiles: () => defaultSettings.relayProfiles,
  contextSelectionForAllEntries,
});
