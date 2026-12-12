import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import { buildSync } from "esbuild";

const manager = fileURLToPath(new URL("../", import.meta.url));
const read = (file: string) => readFileSync(path.resolve(manager, file), "utf8");

// 只报出命中的标记，不把整份产物（数 MB）打印到 CI。
function excludes(source: string, pattern: RegExp, where: string) {
  const marker = source.match(pattern)?.[0];
  assert.equal(marker, undefined, where + " 重新引入了 " + marker);
}

const ads = /ads\.codexpp\.cc|BigPizzaV3\/Ad-List|codexPlusAds|load_ads\b|sponsorPresets|home-sponsor/i;
const removedCommands = /\b(?:check_update|skip_update_version|perform_update|download_update|startup_options|remote_control_request|agent_collaboration_request|weixin_connect_\w+|\w*codex_multi_instance\w*|\w*dream_skin\w*)\b/;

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
    excludes(file.text, /weixinConnect|agentCollaboration|dream[-_]?skin|multiLaunch|updatePrompt|remoteControlPage|\.update-dialog/i, file.path);
    excludes(file.text, /赞助商|推荐内容|微信连接|远程控制|Codex 多开|Agent 协作|梦幻皮肤|版本与更新/, file.path);
  }
});

test("Lite 注入产物不包含隐藏入口、推荐请求或旧版同步任务", () => {
  const renderer = read("../../assets/inject/renderer-inject.js");
  excludes(renderer, ads, "renderer");
  excludes(renderer, /codexMultiInstance|weixinConnect|weixinDesktopSync|dream[-_]?skin|codexPlusRail(?:Sponsor|Remote|Weixin)Id|\/remote-control|\/weixin-connect/i, "renderer");
  for (const entry of ["codexPlusRailTasksId", "codexPlusRailExtensionsId", "openCodexPlusProviderPage", "installCodexExtensionEventBridge"]) {
    assert.ok(renderer.includes(entry), "丢失了 " + entry);
  }
});

test("Lite 后端不编译下线模块，也不注册相关命令和安装协议", () => {
  const core = read("../../crates/codex-plus-core/src/lib.rs");
  const host = read("src-tauri/src/lib.rs");
  excludes(core + "\n" + host, /^\s*(?:pub(?:\(crate\))?\s+)?mod (?:ads|agent_collaboration\w*|connect|dream_skin\w*|multi_worker|remote_control\w*|update|weixin_connect\w*)\s*;/m, "Rust");
  excludes(host, removedCommands, "Tauri");
  excludes(host, ads, "Tauri");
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
