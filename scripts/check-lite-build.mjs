import { readFileSync, readdirSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

// 在 Vite 和 cargo build --release 之后执行。只读构建产物，不启动程序或读取本机配置。
const root = fileURLToPath(new URL("../", import.meta.url));
const target = resolve(process.env.CARGO_TARGET_DIR || join(root, "target"));
const release = resolve(process.argv[2] || join(target, "release"));
const exe = process.platform === "win32" ? "codex-plus-plus.exe" : "codex-plus-plus";
const dist = join(root, "apps/codex-plus-manager/dist");
const failures = [];
function check(condition, message) {
  if (!condition) failures.push(message);
}

// Cargo 的依赖清单涵盖静态引用与 include!。按源码路径检查，允许保留未注册的上游文件。
const deps = readFileSync(join(release, "codex-plus-plus.d"), "utf8").replaceAll("\\", "/");
const modules = new Set(Array.from(
  deps.matchAll(/(?:crates\/codex-plus-(?:core|data)|apps\/codex-plus-manager\/src-tauri)\/src\/([\w/-]+\.rs)\b/g),
  (match) => match[1],
));
for (const required of [
  "main.rs", "commands.rs", "gateway/server.rs", "web_search.rs", "extension_config.rs",
  "native_predictions.rs",
  "gateway/capture.rs", "gateway/dynamic_route.rs", "prompt_presets.rs", "resource_import_link.rs",
]) {
  check(modules.has(required), "编译清单缺少 " + required);
}
const retired = [
  /^(?:gateway\/)?(?:skydive|vscode_claude|opentunnel|chatgpt_history_commands)[_.\/]/,
  /^(?:ads|update|agent_collaboration|connect|dream_skin|multi_worker|remote_control|weixin_connect|config_doctor|computer_use|cu_activity|cu_pip)[_.\/]/,
  /^(?:management_agents|agent_launch_commands|agent_mcp(?:_commands)?|claude_\w+|extension_claude|grok_config|image_mcp|tools\/(?:claude|grok))\.rs$/,
  /^(?:agent_pet|task_board|stepwise|script_market|dsh_plugins?|managed_mcp|whale|extension_(?:discovery|install_link|community|curation|publish|creator))[_.\/]/,
  /^gateway\/(?:lan_share\.rs|subscriptions\/antigravity[.\/])/,
  /^gateway\/(?:agents\/|(?:claude_direct|sessions|chat_inbound|gemini_inbound|anthropic_outbound)\.rs$)/,
];
for (const file of modules) {
  check(!retired.some((pattern) => pattern.test(file)), "重新编入了 " + file);
}
// Cargo 会保留 include_str! 和 include_bytes! 的 ../ 路径，按资源目录拦截其他模块的间接引用。
check(!deps.includes("assets/inject/upstream/dream-skin/"), "编译清单含 Dream Skin 资源");
check(!deps.includes("assets/remote-control/"), "编译清单含远程控制资源");

for (const asset of [
  "extensions/agent-pet", "extensions/image-overlay", "extensions/typing-effects",
  "inject/agent-pet", "inject/upstream/whale-widget", "inject/floating-panel/stepwise",
]) {
  check(!deps.includes("assets/" + asset + "/"), "编译清单含已移除的资源 " + asset);
}

// Vite 分块名带内容哈希，可识别合并上游后仍在使用旧前端的二进制。
const files = readdirSync(dist, { recursive: true }).filter((file) => /\.(?:html|css|js|json|svg)$/.test(file));
check(files.includes("index.html") && files.some((file) => file.endsWith(".js")), "缺少管理器前端");
for (const file of files) {
  check(deps.includes("/dist/" + file.replaceAll("\\", "/")), "编译清单缺少前端文件 " + file);
}
const renderer = readFileSync(join(root, "assets/inject/renderer-inject.js"));
const binary = readFileSync(join(release, exe));
check(renderer.length && binary.includes(renderer), "程序没有内嵌当前注入脚本");
for (const file of ["native-predictions.js", "native-predictions-rspack.js", "native-predictions-cache.js", "native-predictions-compact.js"]) {
  const predictions = readFileSync(join(root, "assets/inject", file));
  check(predictions.length && binary.includes(predictions), "程序没有内嵌当前原生输入预测脚本 " + file);
}
for (const command of ["extension_manager_data", "extension_manager_readme", "extension_manager_preview"]) {
  check(binary.includes(command), "缺少本地拓展命令 " + command);
}

// 旧命令行参数仍需用于拒绝旧版启动请求。模型、供应商名也不代表客户端接入。
const markers = [
  "ads.codexpp.cc", "BigPizzaV3/Ad-List", "load_ads", "codexPlusAds", "sponsorPresets",
  "weixin_connect_qr_start", "agent_collaboration_request", "remote_control_request",
  "codexPlusRemoteOperation", "codexPlusRemoteSession", "codexPlusReleaseRemoteIndex",
  "cloudflared", "手机跨网访问", "Web 外出连接",
  "tray_codex_windows", "restore_codex_multi_instance", "start_codex_multi_instance", "dream_skin_library", "data-dream-skin", "check_update", "perform_update",
  "open_chatgpt_skydive", "check_chatgpt_skydive", "launch_vscode_claude",
  "config_doctor_run", "claude_local_status", "claudeDesktopLocal", "claude_provider_list",
  "list_management_agents", "save_management_agent_paths",
  "save_gateway_multi_agent_routing", "gateway-agent-roles.json", "sync_agent_role_configs",
  "codexPlusPublishPayload", "codexPlusExtensionCardsCss", "openCodexPlusExtensionPublish",
  "loadLanShare", "saveLanShare", "addLanDevice", "removeLanDevice",
  "scan_gateway_local_logins", "load_agent_mcp", "claude-gw-", "mythos-gw-",
  "桌宠与活动", "codexAppPetRealMouseLook", "codexAppActivityOverlayRight", "__CODEX_PLUS_ACTIVITY_OVERLAY_SYNC__",
  "codexPlusRailExtensionsId", "codexPlusRailTasksId", "renderCodexPlusExtensions", "openCodexPlusTaskBoardPage",
  "codex-plus.verified-queue", "verifiedQueueOwns", "verifiedQueueRead",
  "codexAppStepwiseEnabled", "/stepwise/", "/task-board", "/script-market/", "/extension-market/",
  "test_stepwise_settings", "refresh_script_market", "install_market_script", "extension_community_request",
  "extension_creator_request", "dsh_plugins_request",
  "extension_publish_request", "extension_curation_request", "__CODEX_PLUS_WHALE_ENGINE__", "__CODEX_PLUS_AGENT_PET_SOUNDS__",
  "下一步建议", "任务面板", "Discord 社区", "Telegram 频道", "discord.gg/y96kX7A76v", "t.me/CodexPlusPlus",
  ".dsh-import-card", ".ext-community-bar", "安装拓展失败", "重置图片覆盖层失败",
  "对话造拓展", "我发布的", "导入 dsh 插件", "拓展市场", "设置 → 拓展权限",
  "配置体检", "更多 Agent", "模拟 Agent", "生效 Agent（可选）", ".dr-agent-chips", "Claude Code", "Claude Desktop", "Grok CLI",
  // 已下线页面的词条也可能由管理器词典或注入脚本单独带入。
  "正在找合适的供应商？", "还没有体检结果", "请先保存子 Agent 设置", "codex-plus-cu 设置", "安装更新失败：",
];
const ui = Buffer.concat(files.map((file) => readFileSync(join(dist, file))));
for (const [name, data] of [["Vite", ui], [exe, binary]]) {
  for (const marker of markers) {
    check(!data.includes(marker) && !data.includes(Buffer.from(marker, "utf16le")), name + " 含已移除的标记 " + marker);
  }
}
if (failures.length) {
  console.error(failures.join("\n"));
  process.exitCode = 1;
} else {
  console.log("Lite 构建检查通过，已核对 %d 个 Rust 模块、%d 个前端文件和注入脚本。", modules.size, files.length);
}
