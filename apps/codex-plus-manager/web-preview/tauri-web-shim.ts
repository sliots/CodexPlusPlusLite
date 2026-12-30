import { matchesManagementQuery } from "../src/management-model.ts";

type CommandResult = {
  status: string;
  message: string;
  [key: string]: unknown;
};

const ok = <T extends Record<string, unknown>>(payload: T = {} as T): CommandResult & T => ({
  status: "ok",
  message: "演示模式",
  ...payload,
});

// 预览语言：`?lang=en` 时演示数据里的中文名换成英文，官网英文页的截图与在线体验不夹中文。
const previewEnglish = (() => {
  try { return window.localStorage.getItem("codex-plus-lang") === "en"; } catch { return false; }
})();
const L = (zh: string, en: string) => (previewEnglish ? en : zh);

const demoSettings = {
  codexLaunchProxy: "",
  revision: "web-preview",
  codexAppPath: "/Applications/Codex.app",
  codexAppAutoTakeover: false,
  codexAppAutoTakeoverWhenActive: "defer",
  codexAppSkipCloudSession: false,
  codexExtraArgs: [],
  dictation: {
    enabled: false,
    provider: "api",
    baseUrl: "https://api.groq.com/openai/v1",
    apiKey: "",
    apiKeyEnv: "",
    model: "whisper-large-v3-turbo",
    language: "",
    timeoutSeconds: 120,
  },
  providerSyncEnabled: false,
  ccsDbPath: "",
  providerSyncSavedProviders: [],
  providerSyncManualProviders: [],
  providerSyncLastSelectedProvider: "",
  relayProfilesEnabled: true,
  localConfigProviderImported: false,
  enhancementsEnabled: true,
  codexAppStandaloneQuotaUnlock: false,
  codexAppPluginMarketplaceUnlock: true,
  codexAppModelWhitelistUnlock: true,
  codexAppSessionDelete: true,
  codexAppSessionDeleteSkipConfirm: false,
  codexAppMarkdownExport: true,
  codexAppUsageStatusLine: true,
  codexAppProxyRequestStatus: true,
  codexAppPasteFix: false,
  codexAppSlashSkillsBar: true,
  codexAppForceChineseLocale: "off",
  codexAppThreadIdBadge: false,
  codexAppConversationView: false,
  codexAppThreadScrollRestore: true,
  codexAppNativeMenuPlacement: true,
  codexAppNativeBrowserRequireIdentification: false,
  codexAppNativeFastUnlock: false,
  codexAppNativePredictions: false,
  protocolProxyAutoRetry: false,
  protocolProxyAutoRetryMaxAttempts: 5,
  protocolProxyAutoRetryIntervalSeconds: 2,
  protocolProxyAutoRetryStatusCodes: [],
  protocolProxyAutoRetryMode: "streaming",
  protocolProxyAutoRetryCommitDelayMs: 1000,
  protocolProxyMapUnlistedModels: false,
  helperMaxRequestBodyMib: 128,
  codexAppCapacityAutoRetry: false,
  codexAppQuotaAutoContinue: false,
  codexAppAnswerOutlineEnabled: false,
  codexGoalsEnabled: false,
  relayBaseUrl: "",
  relayApiKey: "",
  relayProfiles: [{
    id: "default",
    name: L("默认中转", "Default relay"),
    model: "deepseek-v4-pro[1M]",
    baseUrl: "https://api.deepseek.com/v1",
    upstreamBaseUrl: "https://api.deepseek.com/v1",
    apiKey: "",
    protocol: "responses",
    relayMode: "pureApi",
    officialMixApiKey: false,
    hideOfficialUsageAlert: false,
    testModel: "deepseek-v4-pro",
    configContents: "",
    authContents: "",
    useCommonConfig: true,
    contextSelection: { mcpServers: [], skills: [], plugins: [] },
    contextSelectionInitialized: true,
    contextWindow: "1000000",
    autoCompactLimit: "800000",
    modelList: "deepseek-v4-pro[1M]\ndeepseek-v4-flash[128K]",
    modelWindows: "",
    modelAutoCompact: "",
    modelMetadata: "",
    modelVlm: "",
    vlmApiKey: "",
    vlmModel: "",
    vlmBaseUrl: "",
    userAgent: "",
    customHeaders: [],
    sub2apiEnabled: false,
    noAuth: false,
    sub2apiMultiplier: "",
    standardOpenaiProtocol: false,
    webSearchHistoryCompat: false,
    strictResponsesReasoning: false,
    stripImageGenerationTool: false,
    anthropicAuthHeader: "x-api-key",
    anthropicMaxTokens: 0,
    anthropicPromptCache: true,
    anthropicThinkingMode: "",
  }, {
    id: "sub2api-demo",
    name: L("sub2api 中转（演示）", "sub2api relay (demo)"),
    model: "deepseek-v4-pro[1M]",
    baseUrl: "https://sub2api.example.com/v1",
    upstreamBaseUrl: "https://sub2api.example.com/v1",
    apiKey: "sk-demo",
    protocol: "responses",
    relayMode: "mixedApi",
    officialMixApiKey: false,
    hideOfficialUsageAlert: false,
    testModel: "deepseek-v4-pro",
    configContents: "",
    authContents: "",
    useCommonConfig: true,
    contextSelection: { mcpServers: [], skills: [], plugins: [] },
    contextSelectionInitialized: true,
    contextWindow: "1000000",
    autoCompactLimit: "800000",
    modelList: "deepseek-v4-pro[1M]\ndeepseek-v4-flash[128K]",
    modelWindows: "",
    modelAutoCompact: "",
    modelMetadata: "",
    modelVlm: "",
    vlmApiKey: "",
    vlmModel: "",
    vlmBaseUrl: "",
    userAgent: "",
    customHeaders: [],
    sub2apiEnabled: false,
    noAuth: false,
    sub2apiMultiplier: "",
    standardOpenaiProtocol: false,
    webSearchHistoryCompat: false,
    strictResponsesReasoning: false,
    stripImageGenerationTool: false,
    anthropicAuthHeader: "x-api-key",
    anthropicMaxTokens: 0,
    anthropicPromptCache: true,
    anthropicThinkingMode: "",
  }],
  relayCommonConfigContents: "",
  relayPreserveNonproviderSettings: false,
  relayContextConfigContents: "",
  activeRelayId: "default",
  aggregateRelayProfiles: [],
  activeAggregateRelayId: "",
  relayTestModel: "gpt-5.4-mini",
  tools: {},
};

// `?codexMode=aggregate`：Codex 已经经本地服务（聚合），「连接与供应商」落在聚合视图；截 README 配图用。
// 和正式版一样，接入时直连列表里多一个本地服务托管的供应商，activeRelayId 指着它。
if (new URLSearchParams(window.location.search).get("codexMode") === "aggregate") {
  demoSettings.relayProfiles.push({ ...demoSettings.relayProfiles[0], id: "codex-plus-gateway", name: "Codex++", baseUrl: "http://127.0.0.1:63130/v1", upstreamBaseUrl: "http://127.0.0.1:63130/v1" });
  demoSettings.activeRelayId = "codex-plus-gateway";
}

const overview = ok({
  codex_app: { status: "found", path: "/Applications/Codex.app" },
  codex_version: "1.10.0",
  silent_shortcut: { status: "installed", path: null },
  management_shortcut: { status: "installed", path: null },
  latest_launch: null,
  runtime_health: {
    codex_app: { status: "stopped", address: null, message: "等待启动" },
    local_server: { status: "running", address: "127.0.0.1:63122", message: "本地服务已就绪" },
    debugger: { status: "disconnected", address: null, message: "等待 Codex 连接" },
    protocol_conversion_enabled: true,
  },
  current_version: "2.9.22",
  update_status: "up_to_date",
  settings_path: "演示模式",
  logs_path: "演示模式",
});

const tools = ok({
  tools: [
    { id: "codex", name: "Codex", homeDir: "~/.codex", switchable: true, active: true, activeRelayName: L("默认中转", "Default relay"), relayCount: 3 },
  ],
  activeTool: "codex",
});

// 网关演示数据：Codex 已接入，池里有订阅账号、官方 API 和中转站。
// 一家有 Key 在冷却，另有两个自建组与两个自动组，看总览连线、供应商池和路由页的完整样子。
const gatewayBinding = (model: string, extra: Partial<Record<string, unknown>> = {}) => ({
  enabled: true,
  model,
  extraModels: [],
  unknownModel: "mapToDefault",
  token: "demo",
  ...extra,
});
const price = (input: number, cachedInput: number, output: number, currency = "CNY") => ({ currency, input, cachedInput, output });
const demoKeys = (...masked: string[]) => masked.map((value, index) => ({ id: `k${index + 1}`, masked: value }));
const minutesLater = (minutes: number) => Date.now() + minutes * 60_000;
// Codex 登录身份：一个已保存的演示 ChatGPT 账号，当前就用它。
const nativeAuthState = {
  managed: true,
  selection: { mode: "account", accountRef: "demo-chatgpt" },
  actualAccountRef: "demo-chatgpt",
  actualLabel: "demo@example.com",
  accounts: [{ id: "demo-chatgpt", name: L("演示账号", "Demo account"), email: "demo@example.com", workspaceId: "", source: "codex" }],
  drift: null,
};
// ChatGPT 订阅过去 4 天的额度采样（每 30 分钟一点），和池里 quota 的 5h 23%、7d 41% 接得上；其他供应商没有历史。
function quotaHistory(id: string) {
  if (id !== "chatgpt-pro") return [];
  const minute = 60_000;
  const now = Date.now();
  const points: { windowMinutes: number; usedPercent: number; resetsAtMs: number; observedAtMs: number }[] = [];
  for (let ago = 4 * 1440; ago >= 30; ago -= 30) {
    const at = now - ago * minute;
    // 5h 窗口：当前周期 130 分钟前开始，之前每 300 分钟重置一次；每个周期用得快慢不一样。
    const cycle = Math.floor((ago - 130 + 299) / 300);
    const into = cycle <= 0 ? 130 - ago : 300 - ((ago - 130) % 300 || 300);
    const pace = [0.177, 0.12, 0.25, 0.08, 0.2, 0.15][((cycle % 6) + 6) % 6];
    points.push({ windowMinutes: 300, usedPercent: Math.min(98, Math.round(into * pace)), resetsAtMs: at + (300 - into) * minute, observedAtMs: at });
    // 7d 窗口：4 天前开始，匀速涨到现在的 41%。
    points.push({ windowMinutes: 10080, usedPercent: Math.round(41 * (1 - ago / (4 * 1440))), resetsAtMs: minutesLater(3 * 1440), observedAtMs: at });
  }
  return points;
}
const gateway = ok({
  gateway: {
    version: 1,
    bindings: {
      codex: gatewayBinding("group/coding"),
    },
    keyPolicy: { mode: "sticky", disableOnAuthError: true },
    restoreOnExit: false,
    autoModels: true,
    favoriteModels: ["gpt-5.5", "deepseek-v4-pro"],
  },
  port: 63130,
  helperRunning: true,
  pool: [
    { id: "chatgpt-pro", name: L("ChatGPT 订阅", "ChatGPT subscription"), baseUrl: "https://chatgpt.com/backend-api/codex", protocol: "responses", official: true, account: "chatgpt", plan: "ChatGPT Pro", models: ["gpt-5.5", "gpt-5.4-mini"], imageModels: ["gpt-image-2"], keyCount: 0, quota: { windows: [{ windowMinutes: 300, usedPercent: 23, resetsAtMs: minutesLater(170) }, { windowMinutes: 10080, usedPercent: 41, resetsAtMs: minutesLater(3 * 1440) }], updatedAtMs: Date.now() - 60_000 } },
    { id: "deepseek", name: "DeepSeek", baseUrl: "https://api.deepseek.com/v1", protocol: "chatCompletions", official: true, models: ["deepseek-v4-pro", "deepseek-v4-flash"], keyCount: 3, keys: demoKeys("sk-7f2a…e91c", "sk-03bd…4a77", "sk-c5e0…1b2f"), balanceApi: true, modelPrices: { "deepseek-v4-pro": price(4, 0.4, 16), "deepseek-v4-flash": price(1, 0.1, 2) }, modelWindows: { "deepseek-v4-pro": 1_000_000 } },
    { id: "kimi", name: "Kimi", baseUrl: "https://api.moonshot.cn/v1", protocol: "chatCompletions", official: true, models: ["kimi-k2-turbo"], keyCount: 2, keys: demoKeys("sk-kM9q…20xe", "sk-kQ1v…77ad"), balanceApi: true, price: price(4, 1, 16) },
    { id: "zhipu", name: L("智谱 GLM", "Zhipu GLM"), baseUrl: "https://open.bigmodel.cn/api/paas/v4", protocol: "chatCompletions", official: true, models: ["glm-5"], keyCount: 1, keys: demoKeys("4e1f…a9d3"), price: price(4, 0.8, 16) },
    { id: "sub2api-pool", name: L("sub2api 站点（演示）", "sub2api relay (demo)"), baseUrl: "https://sub2api.example.com", protocol: "responses", official: false, models: ["gpt-5.5", "deepseek-v4-pro"], keyCount: 1, keys: demoKeys("sk-s2a…8c1d") },
    { id: "newapi-pool", name: L("new-api 站点（演示）", "new-api relay (demo)"), baseUrl: "https://newapi.example.com/v1", protocol: "chatCompletions", official: false, models: ["claude-sonnet-5-5", "kimi-k2-turbo"], keyCount: 1, keys: demoKeys("sk-na…3f0e") },
  ],
  groups: [
    { id: "coding", name: L("主力编程", "Main coding"), mode: "inOrder", sticky: "cache", members: [{ model: "chatgpt-pro/gpt-5.5", weight: 1 }, { model: "sub2api-pool/gpt-5.5", weight: 1 }, { model: "deepseek/deepseek-v4-pro", weight: 1 }] },
    { id: "budget", name: L("便宜轮换", "Budget rotation"), mode: "rotate", sticky: "session", members: [{ model: "deepseek/deepseek-v4-flash", weight: 2 }, { model: "zhipu/glm-5", weight: 1 }, { model: "kimi/kimi-k2-turbo", weight: 1 }] },
  ],
  agentGroups: [
    { agent: "codex", name: "Codex", connected: true, sharedFrom: {}, customized: false, unavailable: {}, groups: [
      { id: "coding", name: L("主力编程", "Main coding"), mode: "inOrder", sticky: "cache", members: [{ model: "chatgpt-pro/gpt-5.5", weight: 1 }, { model: "sub2api-pool/gpt-5.5", weight: 1 }, { model: "deepseek/deepseek-v4-pro", weight: 1 }] },
      { id: "budget", name: L("便宜轮换", "Budget rotation"), mode: "rotate", sticky: "session", members: [{ model: "deepseek/deepseek-v4-flash", weight: 2 }, { model: "zhipu/glm-5", weight: 1 }, { model: "kimi/kimi-k2-turbo", weight: 1 }] },
    ] },
  ],
  autoGroups: [
    { id: "auto:gpt-5.5", name: "gpt-5.5", mode: "usage", sticky: "cache", members: [{ model: "chatgpt-pro/gpt-5.5", weight: 1 }, { model: "sub2api-pool/gpt-5.5", weight: 1 }], hidden: false, customized: true, orderCustomized: false },
    { id: "auto:deepseek-v4-pro", name: "deepseek-v4-pro", mode: "inOrder", sticky: "cache", members: [{ model: "sub2api-pool/deepseek-v4-pro", weight: 1 }, { model: "deepseek/deepseek-v4-pro", weight: 1 }], hidden: false, customized: true, orderCustomized: true },
    { id: "auto:kimi-k2-turbo", name: "kimi-k2-turbo", mode: "inOrder", sticky: "cache", members: [{ model: "kimi/kimi-k2-turbo", weight: 1 }, { model: "newapi-pool/kimi-k2-turbo", weight: 1 }], hidden: false, customized: false, orderCustomized: false },
  ],
  agents: [
    { agent: "codex", name: "Codex", version: "26.1029", enabled: true, baseUrl: "http://127.0.0.1:63130/gw/codex", defaultModel: "group/coding", models: [] },
  ],
  health: {
    keys: [{ relayId: "zhipu", keyId: "k1", state: "cooling", remainingMs: 42000 }] as Array<{
      relayId: string;
      keyId: string;
      state: string;
      remainingMs: number | null;
      lastFailure?: string | null;
      lastFailureAtMs?: number | null;
      manuallyDisabled?: boolean;
    }>,
    providers: [] as Array<{ relayId: string; state: string; remainingMs: number | null }>,
  },
  speeds: [
    { relayId: "chatgpt-pro", model: "gpt-5.5", ms: 820, samples: 40 },
    { relayId: "sub2api-pool", model: "gpt-5.5", ms: 1240, samples: 12 },
    { relayId: "deepseek", model: "deepseek-v4-pro", ms: 1650, samples: 88 },
    { relayId: "kimi", model: "kimi-k2-turbo", ms: 1100, samples: 30 },
  ],
  activity: {
    agents: [{
      agent: "codex",
      requests: 512,
      rerouted: 9,
      errors: 2,
      inFlight: ["gpt-5.5"],
      last: {
        requestedModel: "group/coding",
        model: "gpt-5.5",
        groupId: "coding",
        planned: [{ relayId: "chatgpt-pro", relayName: "ChatGPT Pro", model: "gpt-5.5" }],
        steps: [{ relayId: "chatgpt-pro", relayName: "ChatGPT Pro", keyId: "account", model: "gpt-5.5", outcome: "answered", elapsedMs: 4200 }],
        result: "answered",
        finishedAtMs: Date.now() - 4000,
        elapsedMs: 4200,
      },
    }],
  },
  imageOptions: [{ id: "chatgpt-pro/gpt-image-2", providerId: "chatgpt-pro", providerName: "ChatGPT Pro", model: "gpt-image-2", vendorPicks: true }],
  imageAuto: { id: "chatgpt-pro/gpt-image-2", providerId: "chatgpt-pro", providerName: "ChatGPT Pro", model: "gpt-image-2", vendorPicks: true },
  // 导入弹窗演示数据：带品牌图标的、只显示首字母的都有，看头像是否保持固定尺寸。
  codexProviders: [
    { id: "hj", name: "哈基米 国模", protocol: "responses", baseUrl: "https://api.biuapi.com" },
    { id: "kimi", name: "Kimi 官方", protocol: "responses", baseUrl: "https://api.moonshot.cn" },
    { id: "deepseek", name: "DeepSeek", protocol: "responses", baseUrl: "https://api.deepseek.com" },
    // 和演示设置里的直连供应商同 id：「Codex 连接」页据此显示「加入供应商池」。
    { id: "default", name: "默认中转", protocol: "responses", baseUrl: "https://api.deepseek.com/v1" },
    { id: "sub2api-demo", name: "sub2api 中转（演示）", protocol: "responses", baseUrl: "https://sub2api.example.com/v1" },
  ],
});
const usageCounts = (calls: number, errors = 0) => ({ calls, errors, inputTokens: calls * 9000, outputTokens: calls * 700, cachedTokens: calls * 5600, reasoningTokens: calls * 180 });
const gatewayUsage = ok({
  totals: usageCounts(908, 8),
  // 近 7 天，用来看用量图表的悬停效果
  days: [320, 610, 240, 760, 450, 130, 908].map((calls, index) => ({ date: new Date(Date.now() - (6 - index) * 86_400_000).toISOString().slice(0, 10), ...usageCounts(calls, index === 3 ? 4 : 0) })),
  byAgent: [{ key: "codex", label: "codex", ...usageCounts(908, 8) }],
  byProvider: [
    { key: "chatgpt-pro", label: "ChatGPT Pro", ...usageCounts(402, 1) },
    { key: "deepseek", label: "DeepSeek", ...usageCounts(281, 2), costs: [{ currency: "CNY", amount: 21.6 }] },
    { key: "kimi", label: "Kimi", ...usageCounts(115, 3), costs: [{ currency: "CNY", amount: 8.9 }] },
    { key: "sub2api-pool", label: L("sub2api 站点（演示）", "sub2api relay (demo)"), ...usageCounts(110, 2) },
  ],
  byModel: [
    { key: "gpt-5.5", label: "gpt-5.5", ...usageCounts(512, 3) },
    { key: "deepseek-v4-pro", label: "deepseek-v4-pro", ...usageCounts(238, 2), costs: [{ currency: "CNY", amount: 19.4 }] },
    { key: "kimi-k2-turbo", label: "kimi-k2-turbo", ...usageCounts(115, 3), costs: [{ currency: "CNY", amount: 8.9 }] },
    { key: "deepseek-v4-flash", label: "deepseek-v4-flash", ...usageCounts(43, 0), costs: [{ currency: "CNY", amount: 2.2 }] },
  ],
  costs: [{ currency: "CNY", amount: 30.5 }],
});

// 请求日志演示数据：两个 Agent、成功 / 自动重试 / 失败 / 进行中各有，token、缓存与费用都填上。
const demoRequest = (index: number, minutesAgo: number, fields: Record<string, unknown>) => ({
  id: `r${index}`,
  timestampMs: Date.now() - minutesAgo * 60_000,
  startedAtMs: Date.now() - minutesAgo * 60_000,
  method: "POST",
  statusCode: 200,
  success: true,
  stream: true,
  attempts: 1,
  autoRetries: 0,
  state: null,
  ...fields,
});
const codexRequest = { agent: "codex", path: "/v1/responses", wireApi: "responses" };
const demoRequestLogs = () => [
  demoRequest(1, 0, { ...codexRequest, state: "running", model: "gpt-5.5", upstreamModel: "gpt-5.5", relayId: "chatgpt-pro", relayName: "ChatGPT Pro", durationMs: 0, firstTokenMs: 760, estimatedOutputTokens: 412, threadTitle: L("重构网关的路由面板", "Refactor the gateway routing panel") }),
  demoRequest(2, 0.5, { ...codexRequest, model: "gpt-5.5", upstreamModel: "gpt-5.5", relayId: "chatgpt-pro", relayName: "ChatGPT Pro", durationMs: 18_400, firstTokenMs: 820, usage: { inputTokens: 86_420, outputTokens: 2_310, cachedTokens: 84_992, reasoningTokens: 640 }, cacheHitRatio: 0.983, threadTitle: L("重构网关的路由面板", "Refactor the gateway routing panel") }),
  demoRequest(3, 1, { ...codexRequest, model: "claude-sonnet-4-5", upstreamModel: "deepseek-v4-pro", relayId: "deepseek", relayName: "DeepSeek", durationMs: 6_200, firstTokenMs: 1_480, usage: { inputTokens: 52_130, outputTokens: 1_204, cachedTokens: 49_920 }, cacheHitRatio: 0.958, cost: { currency: "CNY", amount: 0.043 } }),
  demoRequest(4, 2, { ...codexRequest, model: "gpt-5.5", upstreamModel: "gpt-5.5", relayId: "sub2api-pool", relayName: L("sub2api 站点（演示）", "sub2api relay (demo)"), durationMs: 21_900, firstTokenMs: 3_900, attempts: 2, autoRetries: 1, retryReasons: ["429 Too Many Requests"], attemptDetails: [{ attempt: 1, code: "429", message: "rate limited" }], usage: { inputTokens: 84_000, outputTokens: 1_880, cachedTokens: 81_408 }, cacheHitRatio: 0.969, threadTitle: L("重构网关的路由面板", "Refactor the gateway routing panel") }),
  demoRequest(5, 4, { ...codexRequest, model: "claude-opus-4-5", upstreamModel: "kimi-k2-turbo", relayId: "kimi", relayName: "Kimi", durationMs: 3_100, firstTokenMs: 940, usage: { inputTokens: 31_800, outputTokens: 690, cachedTokens: 28_672 }, cacheHitRatio: 0.902, cost: { currency: "CNY", amount: 0.031 } }),
  demoRequest(6, 6, { ...codexRequest, model: "claude-haiku-4-5", upstreamModel: "glm-5", relayId: "zhipu", relayName: L("智谱 GLM", "Zhipu GLM"), durationMs: 900, statusCode: 429, success: false, error: L("上游限流（429），Key 冷却 42 秒，已换下一家", "Upstream rate limited (429); key cooling for 42s, moved to the next provider") }),
  demoRequest(7, 9, { ...codexRequest, model: "deepseek-v4-flash", upstreamModel: "deepseek-v4-flash", relayId: "deepseek", relayName: "DeepSeek", durationMs: 2_400, firstTokenMs: 610, usage: { inputTokens: 12_400, outputTokens: 380, cachedTokens: 11_264 }, cacheHitRatio: 0.908, cost: { currency: "CNY", amount: 0.003 }, threadTitle: L("给会话起名", "Name the conversation") }),
  demoRequest(8, 14, { ...codexRequest, model: "claude-sonnet-4-5", upstreamModel: "deepseek-v4-pro", relayId: "deepseek", relayName: "DeepSeek", durationMs: 9_800, firstTokenMs: 1_620, usage: { inputTokens: 48_900, outputTokens: 2_040, cachedTokens: 46_080 }, cacheHitRatio: 0.942, cost: { currency: "CNY", amount: 0.052 } }),
  demoRequest(9, 21, { ...codexRequest, model: "gpt-5.5", upstreamModel: "gpt-5.5", relayId: "chatgpt-pro", relayName: "ChatGPT Pro", durationMs: 14_200, firstTokenMs: 790, usage: { inputTokens: 71_300, outputTokens: 1_560, cachedTokens: 70_144, reasoningTokens: 420 }, cacheHitRatio: 0.984, threadTitle: L("修复托盘余额显示", "Fix tray balance display") }),
  demoRequest(10, 33, { ...codexRequest, model: "claude-sonnet-4-5", upstreamModel: "claude-sonnet-5-5", relayId: "newapi-pool", relayName: L("new-api 站点（演示）", "new-api relay (demo)"), durationMs: 7_300, firstTokenMs: 1_210, usage: { inputTokens: 39_400, outputTokens: 1_120, cachedTokens: 36_864 }, cacheHitRatio: 0.936 }),
];

// 实时请求流演示（托盘「流量」页签、总览拓扑图）：在演示日志之上每隔一两秒「发出」一条请求，
// 几秒后答完（偶尔失败），光点据此来回走。
const demoFlowTemplates = [
  { ...codexRequest, model: "gpt-5.5", upstreamModel: "gpt-5.5", relayId: "chatgpt-pro", relayName: "ChatGPT Pro" },
  { ...codexRequest, model: "claude-sonnet-4-5", upstreamModel: "deepseek-v4-pro", relayId: "deepseek", relayName: "DeepSeek" },
  { ...codexRequest, model: "claude-opus-4-5", upstreamModel: "kimi-k2-turbo", relayId: "kimi", relayName: "Kimi" },
  { ...codexRequest, model: "gpt-5.5", upstreamModel: "gpt-5.5", relayId: "sub2api-pool", relayName: L("sub2api 站点（演示）", "sub2api relay (demo)") },
];
const demoFlow = { live: [] as Array<Record<string, unknown> & { finishAt: number }>, nextAt: 0, seq: 0 };
const flowPreviewStartedAt = Date.now();
const demoRequestFlow = (limit: number) => {
  const now = Date.now();
  // 确定性预览：空列表 → 未选路由 → 等待 → 响应 → 结束，覆盖真实日志的分阶段更新。
  const scenario = new URLSearchParams(window.location.search).get("flowPreview");
  if (scenario) {
    const params = new URLSearchParams(window.location.search);
    const startedAtMs = Number(params.get("flowStart")) || flowPreviewStartedAt;
    const finished = scenario === "done" || scenario === "error";
    const generating = scenario === "generating" || scenario === "mixed";
    const history = [
      { ...demoRequest(9997, 5, demoFlowTemplates[0]), id: "flow-history-ok", durationMs: 3600, usage: { inputTokens: 25000, outputTokens: 244 }, state: "success", success: true },
      { ...demoRequest(9998, 6, { ...demoFlowTemplates[0], relayId: "jojo", relayName: "jojocodemax" }),
        id: "flow-history-error", durationMs: 1200, state: "failed", success: false, statusCode: 429, error: "模拟历史请求：上游限流（429）" },
    ];
    if (scenario === "idle") return history;
    const active = { ...demoRequest(9999, 0, demoFlowTemplates[0]), id: "flow-preview", startedAtMs,
      state: finished ? (scenario === "error" ? "failed" : "success") : "running",
      phase: generating ? "generating" : "waiting", firstTokenMs: generating || finished ? 1200 : null,
      estimatedOutputTokens: generating ? Math.floor((now - startedAtMs) / 90) : null,
      usage: finished && scenario !== "error" ? { inputTokens: 25000, outputTokens: 244 } : null,
      durationMs: finished ? 8000 : 0, timestampMs: finished ? startedAtMs + 8000 : now,
      relayId: scenario === "unrouted" ? "" : "chatgpt-pro", relayName: scenario === "unrouted" ? "" : "ChatGPT Pro",
      error: scenario === "error" ? "模拟请求：上游返回 HTTP 500" : null,
      success: scenario === "done", statusCode: scenario === "error" ? 500 : 200 };
    const concurrent = scenario === "mixed" ? [{ ...active, id: "flow-preview-parallel", phase: "waiting",
      firstTokenMs: null, estimatedOutputTokens: null, relayId: "jojo", relayName: "jojocodemax" }] : [];
    return [active, ...concurrent, ...history].slice(0, limit);
  }
  if (now >= demoFlow.nextAt) {
    const template = demoFlowTemplates[demoFlow.seq % demoFlowTemplates.length];
    demoFlow.seq += 1;
    demoFlow.live.unshift({ ...demoRequest(1000 + demoFlow.seq, 0, template), id: `flow-${demoFlow.seq}`, state: "running", success: false, durationMs: 0, finishAt: now + 1500 + Math.random() * 3500 });
    demoFlow.nextAt = now + 1200 + Math.random() * 2400;
  }
  for (const entry of demoFlow.live) {
    if (entry.state !== "running" || now < entry.finishAt) continue;
    const failed = demoFlow.seq % 7 === 0;
    const durationMs = now - (entry.startedAtMs as number);
    const outputTokens = Math.round(durationMs * (0.2 + Math.random() * 0.4));
    Object.assign(entry, {
      state: failed ? "failed" : "success",
      success: !failed,
      statusCode: failed ? 429 : 200,
      error: failed ? L("上游限流（429）", "Upstream rate limited (429)") : null,
      timestampMs: now,
      durationMs,
      firstTokenMs: 600,
      usage: failed ? null : { inputTokens: 40_000 + Math.round(Math.random() * 160_000), outputTokens },
    });
  }
  demoFlow.live = demoFlow.live.slice(0, 40);
  const base = demoRequestLogs().filter((entry) => entry.state !== "running");
  return [...demoFlow.live, ...base].slice(0, limit);
};

// Codex 本地会话。
function demoSessionPage<Row>(rows: Row[], request: { limit?: unknown; offset?: unknown }) {
  const limit = Math.max(1, Number(request.limit) || 50);
  const offset = Math.max(0, Number(request.offset) || 0);
  return { sessions: rows.slice(offset, offset + limit), offset, limit, totalCount: rows.length, hasMore: offset + limit < rows.length };
}

const demoCodexSessions = () => [
  { id: "c1", title: L("重构网关的路由面板", "Refactor the gateway routing panel"), cwd: "/Users/demo/Projects/codex-plus", modelProvider: "codex_plus_gateway", archived: false, updatedAtMs: Date.now() - 30_000, rolloutPath: "", dbPath: "" },
  { id: "c2", title: L("修复托盘余额显示", "Fix tray balance display"), cwd: "/Users/demo/Projects/codex-plus", modelProvider: "codex_plus_gateway", archived: false, updatedAtMs: Date.now() - 21 * 60_000, rolloutPath: "", dbPath: "" },
  { id: "c3", title: L("写一份发布说明", "Draft the release notes"), cwd: "/Users/demo/Projects/website", modelProvider: "codex_plus_gateway", archived: false, updatedAtMs: Date.now() - 3 * 3_600_000, rolloutPath: "", dbPath: "" },
  { id: "c4", title: L("把 CSV 导入脚本改成流式读取", "Stream the CSV import script"), cwd: "/Users/demo/Projects/data-tools", modelProvider: "deepseek", archived: false, updatedAtMs: Date.now() - 26 * 3_600_000, rolloutPath: "", dbPath: "" },
];

// 缓存清理演示数据：三个应用、各类目录，数字取自一台常用机器的量级。
const cacheGroup = (id: string, app: string, kind: string, totalMiB: number, eligibleMiB: number, files: number) => ({
  id, app, kind, path: `~/Library/Caches/${app}/${kind}`, totalBytes: totalMiB * 1048576, eligibleBytes: eligibleMiB * 1048576,
  eligibleFiles: files, skippedFiles: 3, cleanable: kind !== "temporary",
});
const agentCacheReport = {
  scanId: "demo",
  warnings: [],
  groups: [
    cacheGroup("codex-cache", "Codex", "cache", 83, 80, 412),
    cacheGroup("codex-logs", "Codex", "logs", 221, 153, 96),
    cacheGroup("codex-tmp", "Codex", "temporary", 894, 0, 0),
    cacheGroup("plus-update", "Codex++", "update", 459, 459, 2),
    cacheGroup("plus-cache", "Codex++", "cache", 0.07, 0.07, 6),
  ],
};

// Skills 演示数据覆盖内置、启用、停用和待安装。
const demoSkill = (id: string, repoKey: string, description: string, extra: Record<string, unknown> = {}) =>
  ({ id, name: id, description, repoKey, installed: false, enabled: false, bundled: false, updateAvailable: false, agents: [], managed: true,
    locations: extra.installed && !extra.bundled && extra.enabled ? [{ rootKind: "codex", selectable: true,
      originalPath: `~/.codex/skills/${id}`,
      manifestPath: `~/.codex/skills/${id}/SKILL.md` }] : [],
    ...extra });
const demoSkills = {
  status: "ok", message: "",
  skills: [
    demoSkill("imagegen", "", "Generate or edit raster images when the task benefits from AI-created bitmap visuals.", { installed: true, enabled: true, bundled: true, agents: ["codex"], managed: false }),
    demoSkill("skill-creator", "", "Create or update a Codex skill with appropriately scoped instructions.", { installed: true, enabled: true, bundled: true, agents: ["codex"], managed: false }),
    demoSkill("pdf", "anthropics/skills@main", "Read, merge, split and fill PDF files.", { installed: true, enabled: true, agents: ["codex"] }),
    demoSkill("frontend-design", "anthropics/skills@main", "Build distinctive, production-grade frontend interfaces.", { installed: true, enabled: false, agents: [], updateAvailable: true }),
    demoSkill("algorithmic-art", "anthropics/skills@main", "Creating algorithmic art using p5.js with seeded randomness."),
    demoSkill("academy-guide", "anthropics/skills@main", "Check this skill before answering questions about courses."),
  ],
  repos: [{ owner: "anthropics", name: "skills", branch: "main", subdir: "", enabled: true }],
  repositorySkills: [], repoCounts: { "anthropics/skills@main": 20 }, repoErrors: [],
  skillsDir: "~/.codex-plus/skills", codexSkillsDir: "~/.codex/skills",
  agentSkillsDirs: {},
};

// 预览与桌面命令共用列表形状，版本、文件及详情中的安装位置必须对应。
const demoModifiedAt = Date.now();
function demoSkillVersions(id: unknown) {
  const skill = demoSkills.skills.find(item => item.id === id);
  if (!skill) return [];
  return skill.locations.map(({ rootKind, originalPath }, index) => ({
    root: rootKind, path: originalPath, modifiedAtMs: demoModifiedAt - (index + 1) * 86_400_000,
    revision: `demo-${skill.id}-${rootKind}`, comparisonError: null, linked: false, managed: false,
    version: index === 0 ? "1.2.0" : "1.1.0", managementMode: "independent", contentId: `demo-${skill.id}-${index}`,
    baseline: index === 0, canSeparate: false, defaultUnified: false, repoKey: skill.repoKey, repoPath: `skills/${skill.id}`,
  }));
}

// 插件市场演示数据：几条长短不一的说明，看卡片排版。
const demoMarketPlugin = (id: string, description: string, extra: Record<string, unknown> = {}) =>
  ({ id, name: id, displayName: id, description, version: "1.0.0", author: "demo", tags: [], license: "MIT", path: "", tree: "", bytes: 64_000, skills: 1, requiresAuth: false, installed: false, updateAvailable: false, ...extra });
const demoPluginMarket = {
  status: "ok", message: "", source: "full", repository: "demo/plugins", total: 6, cached: true, updatedAt: "2026-10-08",
  plugins: [
    demoMarketPlugin("01 Superdesign", "Superdesign adds a design skill to ChatGPT for web UI, presentations, and graphics.", { version: "0.6.0", bytes: 230_900, category: "Creativity", shortDescription: "Design web UI and slides" }),
    demoMarketPlugin("12ui Design", "Create distinctive interfaces with 12ui design skills and hosted design APIs.", { version: "0.2.65", bytes: 108_400, category: "Creativity" }),
    demoMarketPlugin("1Password", "Use the local 1Password MCP server to manage 1Password Developer Environments and local .env mounts from Codex.", { version: "0.2.0", bytes: 42_500, installed: true, requiresAuth: true, hasMcp: true, category: "Developer Tools", shortDescription: "Manage developer environments" }),
    demoMarketPlugin("6X6", "Essential answers first, with focused detail on request.", { version: "1.0.2", bytes: 64_700, category: "Productivity" }),
    demoMarketPlugin("Accurate Translation", "Translate text and files locally without metered translation API tokens.", { requiresAuth: true, hasApps: true, category: "Productivity" }),
    demoMarketPlugin("Actively", "Win more deals with Actively by directly accessing your always-on personal sales assistant.", { category: "Sales" }),
  ],
  sections: [
    { slug: "featured", title: { en: "Featured", zh: "热门" }, curated: true, plugins: ["01 Superdesign", "1Password"] },
    { slug: "productivity", title: { en: "Productivity", zh: "效率" }, curated: false, plugins: ["6X6", "Accurate Translation"] },
    { slug: "creativity", title: { en: "Creativity", zh: "创意" }, curated: false, plugins: ["01 Superdesign", "12ui Design"] },
    { slug: "developer-tools", title: { en: "Developer Tools", zh: "开发者工具" }, curated: false, plugins: ["1Password"] },
    { slug: "other", title: { en: "Other", zh: "其他" }, curated: false, plugins: [] },
  ],
};

// 本地拓展演示数据：一个单文件脚本、一个已加载的拓展包、一个清单有误的拓展包。
const demoBuiltins = [
  ["dictation", "语音听写", false, null],
  ["turn-rewind", "轮次回退", true, "user:pomodoro_timer"],
  ["side-chat-save", "侧聊保存", true, null], ["history-turn-recovery", "历史轮次补全", true, null],
  ["capacity-auto-retry", "容量不足自动重试", true, null],
  ["quota-auto-continue", "额度恢复后自动继续", false, null],
  ["model-picker-groups", "模型分组", true, null],
  ["plugin-market-unlock", "插件市场解锁", true, null],
  ["session-title-hook", "会话标题中间件", true, null],
].map(([id, name, enabled, replacedBy]) => ({ id, key: `builtin:${id}`, name, description: "", enabled, replacedBy }));
const demoUserScripts = { enabled: true, skip_next_start: false, builtins: demoBuiltins, scripts: [
  { key: "user:copy-title.js", name: "copy-title.js", source: "user", kind: "script", package: null, enabled: true, status: "loaded", error: "" },
  { key: "user:pomodoro_timer", name: "番茄钟", source: "user", kind: "package", enabled: true, status: "loaded", error: "",
    package: { id: "pomodoro_timer", version: "0.1.0", description: "在左侧图标栏提供可持久化的 25 分钟番茄钟", engine: 1, routes: [],
      hookEvents: ["Stop"], tools: ["remaining"], readme: true,
      preview: "codexpp-preview:user:pomodoro_timer:1",
      configSchema: [
        { key: "minutes", type: "number", title: "专注时长（分钟）", description: "每个番茄钟的长度", default: 25, options: [], secret: false },
        { key: "sound", type: "boolean", title: "结束时提示音", description: "", default: true, options: [], secret: false },
        { key: "theme", type: "select", title: "配色", description: "", default: "red", options: [{ value: "red", label: "番茄红" }, { value: "green", label: "薄荷绿" }], secret: false },
        { key: "note", type: "text", title: { zh: "结束提示语", en: "Finish message" }, description: "", default: "休息一下\n喝口水", options: [], secret: false },
        { key: "tags", type: "array", title: "标签", description: "", default: ["工作"], options: [], secret: false,
          items: { key: "", type: "string", title: "", description: "", default: "", options: [], secret: false } },
        { key: "webhook", type: "object", title: { zh: "结束时通知", en: "Webhook" }, description: "番茄钟结束时发一个请求", default: { url: "", retry: 1 }, options: [], secret: false,
          properties: [
            { key: "url", type: "string", title: "地址", description: "", default: "", options: [], secret: false },
            { key: "retry", type: "number", title: "重试次数", description: "", default: 1, options: [], secret: false, min: 0, max: 5 },
          ] },
      ],
      config: { minutes: 25, sound: true, theme: "red", note: "休息一下\n喝口水", tags: ["工作"], webhook: { url: "", retry: 1 } } } },
  { key: "user:future-ext", name: "未来拓展", source: "user", kind: "package", enabled: true, status: "failed",
    error: "需要拓展 API v2，当前 Codex++ 提供 v1，请升级 Codex++", package: { id: "future-ext", version: "1.0.0", description: "", engine: 2, routes: [] } },
] };
const settingsResult = () => ok({ revision: "web-preview", settings: demoSettings, settings_path: "演示模式", user_scripts: demoUserScripts });

export async function invoke<T = unknown>(command: string, args: Record<string, unknown> = {}): Promise<T> {
  switch (command) {
    case "list_tools": return tools as T;
    case "test_gateway_provider": return ok({ ok: true, model: args.model, wireApi: "chat", httpStatus: 200, firstTokenMs: 180, totalMs: 260, reply: "OK", cooldownSeconds: args.id === "zhipu" ? 42 : undefined }) as T;
    case "load_tray_settings":
      return ok({
        relayProfilesEnabled: demoSettings.relayProfilesEnabled,
        activeRelayId: demoSettings.activeRelayId,
        relayProfiles: demoSettings.relayProfiles.map(({ id, name, model, baseUrl, protocol, relayMode }) =>
          ({ id, name, model, baseUrl, protocol, relayMode })),
      }) as T;
    case "load_tray_gateway":
      return { ...gateway, gateway: { ...gateway.gateway, bindings: {
        codex: { ...gateway.gateway.bindings.codex, token: "" },
      } } } as T;
    case "load_gateway": return gateway as T;
    case "save_gateway_binding":
      if (args.agent === "codex" && args.binding && typeof args.binding === "object") {
        gateway.gateway.bindings.codex = { ...gateway.gateway.bindings.codex, ...args.binding };
      }
      return { ...gateway, gateway: { ...gateway.gateway, bindings: { ...gateway.gateway.bindings } } } as T;
    case "save_gateway_options": {
      if (typeof args.keyRotation === "string") gateway.gateway.keyPolicy.mode = args.keyRotation;
      if (typeof args.restoreOnExit === "boolean") gateway.gateway.restoreOnExit = args.restoreOnExit;
      if (typeof args.disableOnAuthError === "boolean") gateway.gateway.keyPolicy.disableOnAuthError = args.disableOnAuthError;
      return { ...gateway, gateway: { ...gateway.gateway, keyPolicy: { ...gateway.gateway.keyPolicy } } } as T;
    }
    case "reset_gateway_key_health": {
      const relayId = String(args.relayId ?? "");
      gateway.health.keys = gateway.health.keys.filter((k) => k.relayId !== relayId);
      gateway.health.providers = gateway.health.providers.filter((p: { relayId?: string }) => p.relayId !== relayId);
      return { ...gateway, health: { keys: [...gateway.health.keys], providers: [...gateway.health.providers] } } as T;
    }
    case "reset_all_gateway_key_health": {
      gateway.health.keys = [];
      gateway.health.providers = [];
      return { ...gateway, health: { keys: [], providers: [] } } as T;
    }
    case "set_gateway_key_temporarily_disabled": {
      const relayId = String(args.relayId ?? "");
      const keyId = String(args.keyId ?? "");
      const disabled = Boolean(args.disabled);
      const entry = gateway.pool.find((item) => item.id === relayId);
      const runtimeKeyId = (entry?.keys?.length ?? 0) === 1 ? "primary" : keyId;
      gateway.health.keys = gateway.health.keys.filter(
        (k) => !(k.relayId === relayId && (k.keyId === keyId || k.keyId === runtimeKeyId)),
      );
      if (disabled) {
        gateway.health.keys.push({
          relayId,
          keyId: runtimeKeyId,
          state: "disabled",
          remainingMs: null,
          lastFailure: "manually_disabled",
          lastFailureAtMs: null,
          manuallyDisabled: true,
        });
      }
      return { ...gateway, health: { keys: [...gateway.health.keys], providers: [...gateway.health.providers] } } as T;
    }
    case "reorder_gateway_providers": {
      // 拖动排序：演示数据跟着换顺序；未自定义顺序的自动组同步按池顺序重排。
      const ids = (args.ids as string[] | undefined) ?? [];
      const rank = (id: string) => (ids.includes(id) ? ids.indexOf(id) : ids.length);
      gateway.pool.sort((a, b) => rank(a.id) - rank(b.id));
      const poolIndex = (memberModel: string) => {
        const providerId = memberModel.split("/")[0] ?? "";
        const idx = gateway.pool.findIndex((p) => p.id === providerId);
        return idx < 0 ? gateway.pool.length : idx;
      };
      for (const group of gateway.autoGroups) {
        if (!group.orderCustomized) {
          group.members.sort((a, b) => poolIndex(a.model) - poolIndex(b.model));
        }
      }
      return { ...gateway, pool: [...gateway.pool], autoGroups: gateway.autoGroups.map((g) => ({ ...g, members: [...g.members] })) } as T;
    }
    case "reorder_gateway_auto_group_members": {
      const model = String(args.model ?? "").toLowerCase();
      const models = (args.models as string[] | undefined) ?? [];
      const group = gateway.autoGroups.find((item) => item.name.toLowerCase() === model);
      if (group) {
        const rank = (name: string) => (models.includes(name) ? models.indexOf(name) : models.length);
        group.members.sort((a, b) => rank(a.model) - rank(b.model));
        group.customized = true;
        group.orderCustomized = true;
      }
      return { ...gateway, autoGroups: gateway.autoGroups.map((g) => ({ ...g, members: [...g.members] })) } as T;
    }
    case "sync_gateway_auto_groups_to_provider_order": {
      const poolIndex = (memberModel: string) => {
        const providerId = memberModel.split("/")[0] ?? "";
        const idx = gateway.pool.findIndex((p) => p.id === providerId);
        return idx < 0 ? gateway.pool.length : idx;
      };
      for (const group of gateway.autoGroups) {
        group.members.sort((a, b) => poolIndex(a.model) - poolIndex(b.model));
        group.orderCustomized = false;
        const hasOtherCustom = group.mode !== "inOrder" || group.sticky !== "cache" || group.hidden || group.members.some((m) => m.weight > 1);
        group.customized = hasOtherCustom;
      }
      return { ...gateway, message: "自动组顺序已按共享供应商同步。", autoGroups: gateway.autoGroups.map((g) => ({ ...g, members: [...g.members] })) } as T;
    }
    case "load_gateway_quota_history": return quotaHistory(String(args.id ?? "")) as T;
    case "load_gateway_quota_value": return {
      providerId: String(args.id ?? ""),
      windows: [
        { windowMinutes: 300, usedPercent: 28, deltaPercent: 20, observedCostUsd: 4.8, equivalentFullUsd: 24, remainingUsd: 17.28, requestCount: 8, unpricedRequests: 0, confidence: "high", basis: "interval", fromMs: Date.now() - 7_200_000, toMs: Date.now(), note: "基于本机同区间实测百分比增量与 API 基准价推算" },
        { windowMinutes: 10080, usedPercent: 42, deltaPercent: 18, observedCostUsd: 21.6, equivalentFullUsd: 120, remainingUsd: 69.6, requestCount: 34, unpricedRequests: 0, confidence: "high", basis: "interval", fromMs: Date.now() - 172_800_000, toMs: Date.now(), note: "基于本机同区间实测百分比增量与 API 基准价推算" },
      ],
    } as T;
    case "ssh_provider_session": return { targets: [], active: null, message: "" } as T;
    case "get_native_auth_state": return ok({ ...nativeAuthState }) as T;
    case "set_codex_login_identity": {
      // 照参数切换登录身份：打开「解锁更多入口」后保持打开（宣传片里会演示这一步）。
      const kind = String(args.kind ?? "none");
      Object.assign(nativeAuthState, {
        localLogin: kind === "local",
        selection: kind === "account" ? { mode: "account", accountRef: String(args.accountRef ?? "") } : { mode: kind },
        actualAccountRef: kind === "account" ? String(args.accountRef ?? "") : null,
        actualLabel: kind === "local" ? L("纯 API（已解锁更多入口）", "Pure API (extra entries unlocked)") : kind === "account" ? "demo@example.com" : "",
      });
      return ok({ ...nativeAuthState }) as T;
    }
    case "start_gateway_subscription_login": return ok({ start: { message: "", state: {} } }) as T;
    case "scan_agent_cache": return ok({ report: agentCacheReport }) as T;
    case "fetch_provider_models": return ok({ models: ["claude-opus-4-5", "claude-sonnet-4-5", "claude-haiku-4-5"], endpoint: "https://api.anthropic.com/v1/models" }) as T;
    case "lookup_model_prices": return ok({ source: "models.dev", fetchedAtMs: Date.now(), prices: ((args.models as string[]) ?? []).map((model) => ({ model, price: { providerId: "anthropic", providerName: "Anthropic", modelId: model, currency: "USD", input: 3, cachedInput: 0.3, output: 15, context: 200000 } })) }) as T;
    case "list_skill_versions": return demoSkillVersions(args.id) as T;
    case "list_skill_file_times": {
      const copy = demoSkillVersions(args.id).find(item => item.root === args.rootKind);
      return (copy && !args.backupId ? [{ path: "SKILL.md", modifiedAtMs: copy.modifiedAtMs, isLink: false }] : []) as T;
    }
    case "list_installed_skills": return demoSkills as T;
    case "refresh_skill_catalog": return { ...demoSkills, catalog: demoSkills.skills.filter(skill => !skill.installed) } as T;
    case "list_native_installed_plugins": return [] as T;
    case "refresh_plugin_market": return demoPluginMarket as T;
    case "load_gateway_usage": return gatewayUsage as T;
    case "load_request_logs": return ok({ entries: demoRequestLogs() }) as T;
    // 「日志与诊断」演示：几条诊断日志（含出错和重试）和一份诊断报告。
    case "read_latest_logs": {
      const now = Date.now();
      const line = (offset: number, event: string, detail: unknown) => JSON.stringify({ timestamp_ms: now - offset, pid: 17040, event, detail });
      const text = [
        'ount":0,"models":[]}',
        line(3_600_000, "manager.start", { version: "2.9.22", platform: "macos" }),
        line(1_800_000, "gateway.helper_started", { port: 63130, agents: 2 }),
        line(900_000, "manager.save_settings", { activeRelayId: "codex-plus-gateway", relayProfiles: [{ id: "default", modelCount: 2 }, { id: "sub2api-demo", modelCount: 3 }] }),
        line(600_000, "gateway.retry", { provider: "zhipu", status: 429, attempt: 2 }),
        line(300_000, "manager.navigation_failed", { error: "route not found: legacy", route: "legacy" }),
        line(60_000, "codex.launch", { status: "ok", pid: 31877, cdp: 9229 }),
      ].join("\n");
      return ok({ path: "~/Library/Application Support/Codex++/codex-plus.log", text, lines: 7, truncated: true, fileSize: 2_400_000 }) as T;
    }
    case "copy_diagnostics": return ok({ report: JSON.stringify({ generatedAtMs: Date.now(), version: "2.9.22", overview: { codex_app: { status: "found", path: "/Applications/ChatGPT.app" }, codex_version: "26.1027.61615", silent_shortcut: { status: "missing", path: "/Applications/Codex++.app" }, management_shortcut: { status: "missing", path: "/Applications/Codex++.app" }, latest_launch: { status: "stopped", phase: "user_stopped" } } }, null, 2) }) as T;
    case "load_request_flow": return ok({ entries: demoRequestFlow(Number(args.limit) || 30) }) as T;
    case "consume_pending_manager_navigation": return null as T;
    case "load_overview": return overview as T;
    case "fetch_relay_profile_models":
      // 「从上游获取」先列出来勾选：演示上游比列表多几个模型。
      return ok({ models: ["deepseek-v4-pro", "deepseek-v4-flash", "deepseek-v4.1-flash", "deepseek-reasoner", "deepseek-chat"] }) as T;
    case "list_skill_installers": return [] as T;
    case "inspect_skill_installer": return null as T;
    case "cloud_sync_request": {
      if (args.action === "listSkillResources") return { resources: [] } as T;
      if (args.action !== "load") throw new Error(L("演示模式不连接云端。", "Cloud sync is unavailable in the preview."));
      return {
        config: {
          enabled: false, backend: "webDav", deviceId: "web-preview", deviceName: "Web preview",
          webdav: { url: "", username: "", password: "", remotePath: "codex-plus/sync-v1.enc.json" },
          s3: { endpoint: "", region: "auto", bucket: "", prefix: "codex-plus", accessKeyId: "", secretAccessKey: "", forcePathStyle: true },
          scope: { includeSettings: true, includeGateway: true, includeRelaySidecars: true, includePromptPresets: true, preserveLocalPaths: true },
          lastPushAtMs: null, lastPullAtMs: null, lastRemoteSha256: null, lastRemoteDevice: null,
        },
        hasWebdavPassword: false, hasS3Secret: false,
      } as T;
    }
    case "prompt_presets_request": {
      if (args.action !== "load") throw new Error(L("演示模式不写入提示词。", "Prompts are read-only in the preview."));
      return ok({
        presets: [],
        agents: [{
          agent: "codex", label: "Codex", fileName: "AGENTS.md", filePath: "~/.codex/AGENTS.md",
          fileExists: false, hasManagedBlock: false, activePresetId: null, managedContent: null,
          userContentPreview: "", fullContent: "",
        }],
      }) as T;
    }
    case "load_settings":
    case "save_settings":
    case "set_active_tool":
    case "reset_settings":
    case "set_settings_path":
    case "reset_settings_path":
    case "refresh_user_script_inventory":
      if (command === "save_settings" && args.settings) {
        Object.assign(demoSettings, args.settings);
      }
      return settingsResult() as T;
    case "set_user_scripts_enabled":
      demoUserScripts.enabled = Boolean(args.enabled);
      return settingsResult() as T;
    case "set_user_script_enabled": {
      const script = demoUserScripts.scripts.find((item) => item.key === args.key);
      if (script) script.enabled = Boolean(args.enabled);
      return settingsResult() as T;
    }
    case "relay_status": return ok({ authenticated: true, authSource: "演示", accountLabel: "Web preview", configPath: "演示模式", configured: true, requiresOpenaiAuth: false, hasBearerToken: true, backupPath: null }) as T;
    case "read_relay_files": return ok({ configPath: "演示模式", authPath: "演示模式", configContents: "[model_providers.custom]", authContents: "{}" }) as T;
    case "check_env_conflicts": return ok({ conflicts: [] }) as T;
    case "load_provider_sync_targets": return ok({ currentProvider: "deepseek", targets: [] }) as T;
    case "load_pending_provider_import": return ok({ pending: null }) as T;
    case "load_watcher_state": return ok({ enabled: false, running: false, status: "disabled", message: "演示模式" }) as T;
    case "load_auto_takeover_state": return ok({ running: false, enabled: false, message: "演示模式" }) as T;
    case "load_ccs_providers": return ok({ providers: [] }) as T;
    case "load_local_sessions":
    case "list_local_sessions": {
      const request = (args.request ?? {}) as { sourceGroupKey?: string; query?: string; archived?: boolean; offset?: number; limit?: number };
      const sessions = demoCodexSessions().map((row, i) => {
        const source = i < 3 ? "vscode" : "cli";
        return { ...row, source, sourceGroupKey: JSON.stringify(["auto", source, null]) };
      }).filter(row => request.archived !== true && matchesManagementQuery([row.id, row.title, row.cwd, row.modelProvider], request.query ?? ""));
      const sourceGroups = ["vscode", "cli"].map(source => ({ key: JSON.stringify(["auto", source, null]), kind: "auto", source, label: source, count: sessions.filter(row => row.source === source).length }));
      const filtered = sessions.filter(row => !request.sourceGroupKey || row.sourceGroupKey === request.sourceGroupKey);
      return ok({ dbPath: "演示模式", dbPaths: [], ...demoSessionPage(filtered, request), sourceGroups, sourceGroupKey: request.sourceGroupKey ?? null, sourceRulesRevision: "demo", query: request.query ?? "", archived: request.archived }) as T;
    }
    case "load_relay_environment":
    case "check_relay_environment": return ok({ clashVergeTun: { enabled: false, configPath: null }, proxyEnvironment: { variables: [] }, codexEnvFile: { exists: false, path: "" } }) as T;
    // 中转站识别：演示供应商按地址返回 sub2api（倍率 + 钱包余额）或 new-api（分组倍率 + Key 额度），其余识别不出。
    case "probe_relay_billing": {
      const profile = (args as { profile?: { baseUrl?: string } } | undefined)?.profile;
      if (!profile?.baseUrl?.includes("sub2api")) return ok({ platform: null, rate: null, usage: null, detail: "演示模式" }) as T;
      return ok({
        platform: "sub2api",
        rate: { endpoint: "https://sub2api.example.com/v1/sub2api/billing", multiplier: 0.9, appliedPeakMultiplier: 1.5, group: null },
        usage: { endpoint: "https://sub2api.example.com/v1/usage", kind: "wallet", isValid: true, planName: "钱包余额", remaining: 12.345, quotaLimit: null, quotaUsed: null, unit: "USD", rateLimits: [] },
        detail: "",
      }) as T;
    }
    case "probe_gateway_provider_billing": {
      const id = (args as { id?: string }).id;
      if (id === "sub2api-pool") return ok({
        platform: "sub2api",
        rate: { endpoint: "https://sub2api.example.com/v1/sub2api/billing", multiplier: 0.28, appliedPeakMultiplier: null, group: null },
        usage: { endpoint: "https://sub2api.example.com/v1/usage", kind: "wallet", isValid: true, planName: "钱包余额", remaining: 97505834.07, quotaLimit: null, quotaUsed: null, unit: "USD", rateLimits: [] },
        detail: "",
      }) as T;
      if (id === "newapi-pool") return ok({
        platform: "newapi",
        rate: { endpoint: "https://newapi.example.com/api/log/token", multiplier: 1.5, appliedPeakMultiplier: null, group: "vip" },
        usage: { endpoint: "https://newapi.example.com/api/usage/token/", kind: "keyQuota", isValid: true, planName: "codex", remaining: 36.5, quotaLimit: 50, quotaUsed: 13.5, unit: "CNY", rateLimits: [] },
        detail: "",
      }) as T;
      return ok({ platform: null, rate: null, usage: null, detail: "演示模式" }) as T;
    }
    case "extension_manager_preview":
      if (args.src !== "codexpp-preview:user:pomodoro_timer:1") throw new Error("Unknown preview");
      return ("data:image/svg+xml," + encodeURIComponent(
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 360 180"><rect width="360" height="180" fill="#ecede6"/><circle cx="180" cy="90" r="72" fill="#c74733"/><text x="180" y="102" text-anchor="middle" fill="white" font-size="36" font-family="monospace">25:00</text></svg>'
      )) as T;
    case "extension_manager_readme":
      if (args.key !== "user:pomodoro_timer") throw new Error("Unknown extension");
      return { markdown: L("## 番茄钟\n\n在设置中调整专注时长和结束提示音。", "## Pomodoro timer\n\nAdjust focus time and the notification sound in settings."), assets: {}, truncated: false } as T;
    case "set_extension_config": {
      const pkg = demoUserScripts.scripts.find((item) => item.key === args.key)?.package;
      if (pkg?.config && args.values && typeof args.values === "object") Object.assign(pkg.config, args.values);
      return settingsResult() as T;
    }
    case "reload_user_scripts": return settingsResult() as T;
    // DeepSeek 工具（MCP 与 Skills 页的「Codex++ 提供」一节）
    case "deepseek_tools_request": return {
      config: { configured: args.action === "save" ? Boolean(args.apiKey) : false, keyHint: args.apiKey ? "••••demo" : "", search: args.search ?? true, fetch: args.fetch ?? true },
      serverId: "deepseek_tools",
      tomlBody: 'command = "/Applications/Codex++.app/Contents/MacOS/CodexPlusPlus"\nargs = ["--codex-plus-deepseek-mcp", "--state-dir", "/Users/demo/.codex-session-delete"]\n',
      staleAgents: [],
      verified: args.action === "verify" ? { results: 1 } : null,
    } as T;
    case "image_mcp_request": {
      const cfg = (args.config as { defaultSize?: string; defaultAspectRatio?: string; extraParams?: unknown[] } | undefined) ?? { defaultSize: "", defaultAspectRatio: "", extraParams: [], outputDir: "" };
      return {
        imageModels: ["gpt-image-2", "qwen-image"],
        config: { defaultSize: cfg.defaultSize ?? "", defaultAspectRatio: cfg.defaultAspectRatio ?? "", extraParams: cfg.extraParams ?? [] },
        imageOptions: [
          { id: "chatgpt/gpt-image-2", providerId: "chatgpt", providerName: "ChatGPT", model: "gpt-image-2", vendorPicks: true },
          { id: "qwen/qwen-image", providerId: "qwen", providerName: "Qwen", model: "qwen-image", vendorPicks: false },
        ],
        agentModels: { codex: (args.agentModels as { codex?: string } | undefined)?.codex ?? "" },
        autoChoice: "ChatGPT / gpt-image-2",
      } as T;
    }
    default: return ok() as T;
  }
}

export function isTauri(): boolean {
  return false;
}

export function convertFileSrc(path: string): string {
  return path;
}
