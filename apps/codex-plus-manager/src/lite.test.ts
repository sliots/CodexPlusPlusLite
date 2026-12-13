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
const removedCommands = /\b(?:config_doctor\w*|save_gateway_local_login_discovery|scan_gateway_local_logins|\w*claude_(?:local|localization|page|provider|hooks|extension)\w*|computer_use_\w+|(?:load|save)_agent_mcp|(?:list|resume|delete)_agent_sessions?|switch_tool|check_update|skip_update_version|perform_update|download_update|startup_options|remote_control_request|agent_collaboration_request|weixin_connect_\w+|\w*codex_multi_instance\w*|\w*dream_skin\w*)\b/;
const retiredClients = /Claude Code|Claude Desktop|claudecode-color|配置体检|更多\s*Agent|显示其他 Agent 的供应商|隐藏其他 Agent 的供应商|toggle-others|anthropicImpersonateClaudeCode|claudeDesktopLocal|\.claude-local-|\.cx-cu-page|\.gw-routing-agents|\.ext-host-switch/i;
const referrals = /bigmodel\.cn\/claude-code\?ic=|siliconflow\.cn\/i\//i;
// 下线页面即使未被引用，管理器词典和注入页共用的后端消息仍可能单独进入产物。
const retiredLabels = /普通推荐|正在找合适的供应商？|还没有体检结果|协作任务|请先保存子 Agent 设置|完整功能模式|3p 模式|codex-plus-cu 设置|安装更新失败：/;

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
  for (const entry of ["App", "HomeScreen", "SettingsScreens", "GatewayPage", "TrayPanel"]) {
    assert.ok(inputs.has("src/" + entry + ".tsx"), "缺少管理器入口 " + entry);
  }
  const { exclude } = JSON.parse(read("tsconfig.json"));
  for (const file of exclude) assert.ok(!inputs.has(file), file + " 不应进入管理器");
  for (const file of outputFiles) {
    excludes(file.text, ads, file.path);
    excludes(file.text, removedCommands, file.path);
    excludes(file.text, retiredClients, file.path);
    // 同品牌的供应商图标仍可使用，只拦截下线客户端专用的样式。
    excludes(file.text, /\[data-agent-icon\s*=\s*["']?(?:kimi-code|qoder(?:-cn)?)["']?\s*\]/i, file.path);
    excludes(file.text, referrals, file.path);
    excludes(file.text, retiredLabels, file.path);
    excludes(file.text, /手机跨网访问|Web 外出连接|cloudflared/i, file.path);
    excludes(file.text, /weixinConnect|agentCollaboration|dream[-_]?skin|multiLaunch|updatePrompt|remoteControlPage|\.update-dialog/i, file.path);
    excludes(file.text, /赞助商|推荐内容|微信连接|远程控制|Codex 多开|Agent 协作|梦幻皮肤|版本与更新/, file.path);
  }
});

test("接入页和总览弹窗收到旧版混合列表时也只渲染 Codex", () => {
  const bundle = buildSync({
    absWorkingDir: manager,
    entryPoints: ["src/GatewayAgents.tsx"],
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
  const mod = { exports: {} as { AgentsView: ComponentType<Record<string, unknown>> } };
  runInNewContext(bundle.outputFiles[0].text, { module: mod, exports: mod.exports, require: createRequire(import.meta.url), URL, console });
  for (const ids of [["claude", "grok", "codex", "claude-desktop", "opencode"], ["grok"], ["codex"]]) {
    const agents = ids.map((agent) => ({ agent, name: agent === "codex" ? "Codex" : "legacy-" + agent, enabled: false }));
    const payload = { agents, gateway: { bindings: {} }, groups: [], pool: [], models: [] };
    for (const embedded of [false, true]) {
      const html = renderToStaticMarkup(createElement(mod.exports.AgentsView, { payload, busy: null, embedded }));
      const rows = Array.from(html.matchAll(/data-agent-row="([^"]+)"/g), (m) => m[1]);
      assert.deepEqual(rows, ids.includes("codex") ? ["codex"] : []);
      assert.doesNotMatch(html, /legacy-/);
    }
  }
});

test("Lite 注入产物不包含隐藏入口、推荐请求或旧版同步任务", () => {
  const renderer = read("../../assets/inject/renderer-inject.js");
  excludes(renderer, ads, "renderer");
  excludes(renderer, retiredClients, "renderer");
  excludes(renderer, referrals, "renderer");
  excludes(renderer, retiredLabels, "renderer");
  // 远控分片直接操作桌面会话，不一定经过 /remote-control 路由。
  excludes(renderer, /codexPlusRemoteOperation|codexPlusRemoteSession|codexPlusReleaseRemoteIndex/, "renderer");
  excludes(renderer, /codexMultiInstance|weixinConnect|weixinDesktopSync|dream[-_]?skin|codexPlusRail(?:Sponsor|Remote|Weixin)Id|\/remote-control|\/weixin-connect/i, "renderer");
  for (const entry of ["codexPlusRailTasksId", "codexPlusRailExtensionsId", "openCodexPlusProviderPage", "installCodexExtensionEventBridge"]) {
    assert.ok(renderer.includes(entry), "丢失了 " + entry);
  }
});

test("Lite 后端不编译下线模块，也不注册相关命令和安装协议", () => {
  const core = read("../../crates/codex-plus-core/src/lib.rs");
  const host = read("src-tauri/src/lib.rs");
  excludes(core + "\n" + host, /^\s*(?:pub(?:\(crate\))?\s+)?mod (?:config_doctor\w*|claude_\w+|grok_config|extension_claude|agent_mcp|image_mcp|computer_use\w*|cu_pip\w*|ads|agent_collaboration\w*|connect|dream_skin\w*|multi_worker|remote_control\w*|update|weixin_connect\w*)\s*;/m, "Rust");
  excludes(host, removedCommands, "Tauri");
  excludes(host, ads, "Tauri");
  const gateway = read("../../crates/codex-plus-core/src/gateway/mod.rs");
  excludes(gateway, /^\s*(?:pub )?mod (?:agents|claude_direct|sessions|chat_inbound|gemini_inbound|anthropic_outbound)\s*;/m, "gateway");
  excludes(read("../../crates/codex-plus-core/src/tools/mod.rs"), /^\s*(?:pub )?mod (?:claude|grok)\s*;/m, "tools");
  excludes(read("../../crates/codex-plus-core/src/gateway/route.rs"), /claude_desktop_alias|claude_alias_target/, "model routing");
  excludes(read("../../crates/codex-plus-core/Cargo.toml"), /claude-local|ClaudeMom|^\s*iroh\s*=/m, "Cargo");
  const preview = read("web-preview/tauri-web-shim.ts");
  excludes(preview, retiredClients, "web-preview");
  excludes(preview, removedCommands, "web-preview");
  assert.ok(host.includes("commands::extension_manager_data,"));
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
