import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { runInNewContext } from "node:vm";

import { buildSync } from "esbuild";
import { createElement, type ComponentType } from "react";
import { renderToStaticMarkup } from "react-dom/server";

const manager = fileURLToPath(new URL("../", import.meta.url));
const read = (file: string) => readFileSync(path.resolve(manager, file), "utf8");

// 只报出命中的标记，不把整份产物（数 MB）打印到 CI。
function excludes(source: string, pattern: RegExp, where: string) {
  const marker = source.match(pattern)?.[0];
  assert.equal(marker, undefined, where + " 重新引入了 " + marker);
}

const ads = /ads\.codexpp\.cc|BigPizzaV3\/Ad-List|codexPlusAds|load_ads\b|sponsorPresets|home-sponsor/i;
const removedCommands = /\b(?:config_doctor\w*|test_stepwise_settings|refresh_script_market|install_market_script|extension_(?:creator|community|curation|publish)_request|dsh_plugins_request|save_gateway_multi_agent_routing|save_gateway_local_login_discovery|scan_gateway_local_logins|\w*claude_(?:local|localization|page|provider|hooks|extension)\w*|computer_use_\w+|(?:load|save)_agent_mcp|list_management_agents|save_management_agent_paths|(?:list|resume|delete)_agent_sessions?|switch_tool|check_update|skip_update_version|perform_update|download_update|startup_options|remote_control_request|agent_collaboration_request|weixin_connect_\w+|\w*codex_multi_instance\w*|\w*dream_skin\w*)\b/;
const retiredClients = /skydive|launch_vscode_claude|opentunnel|Claude Code|Claude Desktop|claudecode-color|配置体检|更多\s*Agent|显示其他 Agent 的供应商|隐藏其他 Agent 的供应商|toggle-others|anthropicImpersonateClaudeCode|claudeDesktopLocal|\.claude-local-|\.cx-cu-page|\.gw-routing-agents|\.ext-host-switch/i;
const referrals = /bigmodel\.cn\/claude-code\?ic=|siliconflow\.cn\/i\//i;
// 下线页面即使未被引用，管理器词典和注入页共用的后端消息仍可能单独进入产物。
const retiredLabels = /设置 → 拓展权限|\.dsh-import-card|\.ext-community-bar|安装拓展失败|重置图片覆盖层失败|任务面板|下一步建议|Discord 社区|Telegram 频道|拓展市场|我发布的|对话造拓展|导入 ?dsh ?插件|普通推荐|正在找合适的供应商？|还没有体检结果|协作任务|请先保存子 Agent 设置|完整功能模式|3p 模式|codex-plus-cu 设置|安装更新失败：/;

test("Lite 管理器的静态依赖、懒加载页面和样式都不包含下线模块", () => {
  const { metafile, outputFiles } = buildSync({
    absWorkingDir: manager,
    entryPoints: ["src/main.tsx"],
    alias: { "@": path.resolve(manager, "src") },
    packages: "external",
    external: ["*.svg", "*.png", "*.webp", "*.woff2"],
    format: "esm",
    charset: "utf8",
    bundle: true,
    metafile: true,
    outdir: "dist",
    write: false,
  });
  const inputs = new Set(Object.keys(metafile.inputs).map((name) => name.replaceAll("\\", "/")));
  assert.ok(!inputs.has("src/LanSharePanel.tsx"));
  for (const entry of ["App", "HomeScreen", "SettingsScreens", "ExtensionsPage", "GatewayPage", "TrayPanel"]) {
    assert.ok(inputs.has("src/" + entry + ".tsx"), "缺少管理器入口 " + entry);
  }
  for (const entry of [
    "src/web-search-settings.ts", "src/ExtensionReadme.tsx", "src/PromptsPage.tsx",
    "src/RequestBodyInspector.tsx", "src/DynamicRoutingPanel.tsx", "src/SkillInstaller.tsx",
  ]) {
    assert.ok(inputs.has(entry), "未接入管理器 " + entry);
  }
  for (const entry of ["src/extension-publish.js", "src/extension-cards.css"]) {
    assert.ok(!inputs.has(entry), entry + " 不应进入本地拓展页");
  }
  const { exclude } = JSON.parse(read("tsconfig.json"));
  for (const file of exclude) assert.ok(!inputs.has(file), file + " 不应进入管理器");
  for (const file of outputFiles) {
    excludes(file.text, ads, file.path);
    excludes(file.text, removedCommands, file.path);
    excludes(file.text, retiredClients, file.path);
    excludes(file.text, /["']Codex 窗口["']|tray_codex_windows|restore_codex_multi_instance/, file.path);
    // 同品牌的供应商图标仍可使用，只拦截下线客户端专用的样式。
    excludes(file.text, /\[data-agent-icon\s*=\s*["']?(?:kimi-code|qoder(?:-cn)?)["']?\s*\]/i, file.path);
    excludes(file.text, referrals, file.path);
    excludes(file.text, retiredLabels, file.path);
    excludes(file.text, /手机跨网访问|Web 外出连接|cloudflared/i, file.path);
    excludes(file.text, /weixinConnect|agentCollaboration|dream[-_]?skin|multiLaunch|updatePrompt|remoteControlPage|\.update-dialog/i, file.path);
    excludes(file.text, /赞助商|推荐内容|微信连接|远程控制|Codex 多开|Agent 协作|梦幻皮肤|版本与更新/, file.path);
  }
});

function loadComponent(file: string, name: string) {
  const bundle = buildSync({
    absWorkingDir: manager,
    entryPoints: [`src/${file}.tsx`],
    alias: { "@": path.resolve(manager, "src") },
    jsx: "automatic",
    platform: "node",
    format: "cjs",
    bundle: true,
    packages: "external",
    loader: { ".css": "empty", ".svg": "dataurl", ".png": "dataurl", ".webp": "dataurl" },
    define: { "import.meta.env": "{}", "import.meta.url": JSON.stringify(import.meta.url) },
    write: false,
  });
  const mod = { exports: {} as Record<string, ComponentType<Record<string, unknown>>> };
  const require = createRequire(import.meta.url);
  // 桌面管理器只有客户端。静态渲染直接读取网关当前快照，不启动轮询。
  const react = { ...require("react"), useSyncExternalStore: (_subscribe: unknown, read: () => unknown) => read() };
  runInNewContext(bundle.outputFiles[0].text, {
    module: mod, exports: mod.exports, URL, console, navigator: { userAgent: "Lite test" },
    require: (id: string) => id === "react" ? react : require(id),
  });
  return mod.exports[name];
}

test("Lite 万物皆拓展只管理本地项目，保留启用状态、搜索和空列表提示", () => {
  const UserScriptsScreen = loadComponent("ExtensionsPage", "UserScriptsScreen");
  const render = (names: string[], inventory: { error?: string; sync_error?: string } = {}) => {
    const scripts = names.map((name, index) => ({ name, key: "user:" + name, source: "user", enabled: index === 0 }));
    const builtins = [{ id: "dictation", name: "语音听写", enabled: true }];
    const settings = { user_scripts: { enabled: true, scripts, builtins, ...inventory } };
    const html = renderToStaticMarkup(createElement(UserScriptsScreen, { settings, actions: {} }));
    assert.match(html, />本地</);
    assert.match(html, /搜索拓展/);
    assert.doesNotMatch(html, /内置拓展|市场|我发布的|导入 ?dsh|对话造拓展|agent-pet|image-overlay|typing-effects/i);
    return html;
  };
  assert.match(render([]), /还没有本地拓展/);
  const unreadable = render([], { error: "read failed" });
  assert.match(unreadable, /拓展配置读取失败，开关状态未知/);
  assert.match(unreadable, /重试/);
  assert.doesNotMatch(unreadable, /还没有本地拓展|已整体关闭/);
  const stale = render(["cached.js"], { error: "read failed" });
  assert.match(stale, /cached\.js/);
  assert.match(stale, /状态待确认/);
  assert.doesNotMatch(stale, /type="checkbox"|已启用|未启用/);
  const pending = render(["saved.js"], { sync_error: "sync incomplete" });
  assert.match(pending, /拓展资源同步未完成/);
  assert.match(pending, /热重载拓展/);
  assert.match(pending, /type="checkbox"/);
  const html = render(["one.js", "two.js"]);
  assert.match(html, /已启用/);
  assert.match(html, /未启用/);
  assert.match(html, /one\.js/);
  assert.match(html, /two\.js/);
});

test("Lite 首页默认展开 Codex，设置保留独立导航", () => {
  const AppSidebar = loadComponent("AppSidebar", "AppSidebar");
  const tool = { id: "codex", name: "Codex", switchable: true, relayCount: 0 };
  const render = (route: string) => renderToStaticMarkup(createElement(AppSidebar, {
    route, tools: [tool], activeTool: "codex", theme: "light", version: "test", codexRun: {},
  }));
  const home = render("home");
  assert.match(home, /data-mode="main"/);
  assert.match(home, /aria-expanded="true" aria-label="Codex ·/);
  assert.match(home, /万物皆拓展/);
  assert.doesNotMatch(home, /搜索设置/);
  const settings = render("settings");
  assert.match(settings, /data-mode="settings"/);
  assert.match(settings, /搜索设置/);
});

test("接入页和总览弹窗收到旧版混合列表时也只渲染 Codex", () => {
  const AgentsView = loadComponent("GatewayAgents", "AgentsView");
  for (const ids of [["claude", "grok", "codex", "claude-desktop", "opencode"], ["grok"], ["codex"]]) {
    const agents = ids.map((agent) => ({ agent, name: agent === "codex" ? "Codex" : "legacy-" + agent, enabled: false }));
    const payload = { agents, gateway: { bindings: {} }, groups: [], pool: [], models: [] };
    for (const embedded of [false, true]) {
      const html = renderToStaticMarkup(createElement(AgentsView, { payload, busy: null, embedded }));
      const rows = Array.from(html.matchAll(/data-agent-row="([^"]+)"/g), (m) => m[1]);
      assert.deepEqual(rows, ids.includes("codex") ? ["codex"] : []);
      assert.doesNotMatch(html, /legacy-/);
    }
  }
});

test("Lite 动态路由只为 Codex 创建和试跑规则", () => {
  const panel = read("src/DynamicRoutingPanel.tsx");
  assert.doesNotMatch(panel, /AgentChips|模拟 Agent|生效 Agent|全部 Agent|dryAgent/);
  assert.match(panel, /agents: \["codex"\]/);
  assert.match(panel, /agent: "codex"/);
  // 数字输入的步长基准为 min=1。1000 的步长会让 80,000 等所有快捷模板无法提交。
  assert.match(panel, /step=\{1\}\s+type="number"\s+value=\{String\(condition\.minTokens\)\}/);
  const command = read("src-tauri/src/dynamic_route_commands.rs");
  assert.match(command, /evaluate_rules\(&cfg, "codex",/);
  assert.doesNotMatch(command, /\.get\("agent"\)/);
});

test("Lite 注入产物不包含隐藏入口、推荐请求或旧版同步任务", () => {
  const renderer = read("../../assets/inject/renderer-inject.js");
  const manifest = JSON.parse(read("../../assets/inject/renderer-inject/manifest.json"));
  for (const name of ["09-extension-presentation.generated.js", "41-extension-publish.js"]) {
    assert.ok(manifest.excluded.includes(name) && !manifest.fragments.some((fragment: { name: string }) => fragment.name === name), name);
  }
  excludes(renderer, /codexPlusPublishPayload|codexPlusExtensionCardsCss|openCodexPlusExtensionPublish|\.publishedChanged\b/, "renderer");
  excludes(renderer, ads, "renderer");
  excludes(renderer, retiredClients, "renderer");
  excludes(renderer, referrals, "renderer");
  excludes(renderer, retiredLabels, "renderer");
  // 远控分片直接操作桌面会话，不一定经过 /remote-control 路由。
  excludes(renderer, /codexPlusRemoteOperation|codexPlusRemoteSession|codexPlusReleaseRemoteIndex|codexPlusRemoteReadThread|codexPlusRemoteConversation|codexPlusRememberSubmittedFiles|codexPlusWeixinMessageRefresh/, "renderer");
  excludes(renderer, /codexMultiInstance|weixinConnect|weixinDesktopSync|dream[-_]?skin|codexPlusRail(?:Sponsor|Remote|Weixin)Id|\/remote-control|\/weixin-connect/i, "renderer");
  excludes(renderer, /codexPlusRail(?:Tasks|Extensions)Id|codexPlusExtensionsTab|renderCodexPlusExtensions|openCodexPlusTaskBoardPage|verifiedQueueOwns|verifiedQueueRead|codex-plus\.verified-queue|codexAppStepwise|\/stepwise\/|\/task-board|\/script-market\/|\/extension-market\/|discord\.gg|t\.me\//i, "renderer");
  for (const entry of ["codexPlusRailNavId", "openCodexPlusProviderPage", "installCodexExtensionEventBridge", "syncAnswerOutlinePanel"]) {
    assert.ok(renderer.includes(entry), "丢失了 " + entry);
  }
});

test("Lite 后端不编译下线模块，也不注册相关命令和安装协议", () => {
  const core = read("../../crates/codex-plus-core/src/lib.rs");
  const host = read("src-tauri/src/lib.rs");
  for (const file of ["launcher.rs", "watcher.rs"]) {
    excludes(read("../../crates/codex-plus-core/src/" + file), /crate::cu_activity\b/, file);
  }
  excludes(core + "\n" + host, /^\s*(?:pub(?:\(crate\))?\s+)?mod (?:config_doctor\w*|claude_\w+|grok_config|extension_claude|agent_mcp|management_agents|image_mcp|computer_use\w*|cu_activity|cu_pip\w*|ads|agent_collaboration\w*|connect|dream_skin\w*|multi_worker|remote_control\w*|update|weixin_connect\w*)\s*;/m, "Rust");
  const data = read("../../crates/codex-plus-data/src/lib.rs");
  excludes([core, host, data].join("\n"), /^\s*(?:pub(?:\(crate\))?\s+)?mod (?:agent_pet|task_board|stepwise|script_market|dsh_plugins?|managed_mcp|whale(?:_full)?|extension_(?:discovery|install_link|community|curation|publish|creator))(?:_commands)?\s*;/m, "Rust");
  const tray = read("src/TrayPanel.tsx");
  for (const name of ["load_tray_settings", "load_tray_gateway"]) {
    assert.ok(tray.includes('"' + name + '"') && host.includes("::" + name + ","), name);
  }
  excludes(tray, /"(?:load_settings|load_gateway)"/, "托盘只读取脱敏摘要");
  for (const name of ["load_settings", "save_imported_settings", "save_settings", "load_gateway"]) {
    const source = read(name === "load_gateway" ? "src-tauri/src/gateway_commands.rs" : "src-tauri/src/commands.rs");
    const body = source.split("fn " + name + "(")[1]?.split("\n}")[0] ?? "";
    assert.match(body, /window\.label\(\) != crate::MAIN_WINDOW_LABEL\s*\{\s*return failed\(/, name);
    assert.ok(!host.includes("::" + name + "_impl"), "禁止直接注册内部实现 " + name);
  }
  excludes(host, removedCommands, "Tauri");
  for (const name of ["dynamic_route_request", "request_inspect_request", "prompt_presets_request", "resource_import_request"]) {
    assert.ok(host.includes("::" + name + ","), "缺少 Codex 命令 " + name);
  }
  excludes(host, ads, "Tauri");
  const gateway = read("../../crates/codex-plus-core/src/gateway/mod.rs");
  excludes([gateway, read("../../crates/codex-plus-core/src/gateway/subagent_models.rs"), read("../../crates/codex-plus-core/src/gateway/store.rs")].join("\n"),
    /sync_agent_role_configs|gateway-agent-roles\.json|pub multi_agent_routing:/, "角色委派");
  excludes(read("../../crates/codex-plus-core/src/gateway/subscriptions/mod.rs"),
    /^\s*(?:pub )?mod antigravity\s*;/m, "Antigravity ACP");
  excludes(gateway, /^\s*(?:pub )?mod (?:lan_share|agents|claude_direct|sessions|chat_inbound|gemini_inbound|anthropic_outbound)\s*;/m, "gateway");
  excludes(read("../../crates/codex-plus-core/src/tools/mod.rs"), /^\s*(?:pub )?mod (?:claude|grok)\s*;/m, "tools");
  excludes(read("../../crates/codex-plus-core/src/gateway/route.rs"), /claude_desktop_alias|claude_alias_target/, "model routing");
  excludes(read("../../crates/codex-plus-core/Cargo.toml"), /claude-local|ClaudeMom|^\s*iroh\s*=/m, "Cargo");
  const preview = read("web-preview/tauri-web-shim.ts") + read("web-preview/entry.tsx");
  excludes(preview, /CommunityExtensionsPanel|DshPluginsPanel/, "web-preview");
  excludes(preview, retiredClients, "web-preview");
  excludes(preview, removedCommands, "web-preview");
  for (const command of ["extension_manager_data", "extension_manager_readme", "extension_manager_preview"]) {
    assert.ok(host.includes("commands::" + command + ","), "缺少本地拓展命令 " + command);
  }
  for (const file of [
    "src-tauri/Info.plist",
    "../../scripts/installer/macos/package-dmg.sh",
    "../../scripts/installer/linux/build-deb.sh",
    "../../scripts/installer/linux/build-rpm.sh",
    "../../scripts/installer/linux/build-pacman.sh",
    "../../scripts/installer/windows/CodexPlusPlus.nsi",
  ]) {
    const content = read(file);
    assert.ok(content.includes("codexplusplus"), "缺少导入协议 " + file);
    excludes(content, /dreamskin/i, file);
  }
});
