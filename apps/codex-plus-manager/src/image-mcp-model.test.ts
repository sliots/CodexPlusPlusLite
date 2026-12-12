import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import { mergeMcpRows } from "./agent-mcp-model.ts";
import { IMAGE_SERVER_ID, IMAGE_SIZE_PRESETS, IMAGE_RATIO_PRESETS, isImageRow } from "./image-mcp-model.ts";

test("旧生图工具不会混入普通 Codex MCP 列表，原生生图保留尺寸和比例", () => {
  const rows = mergeMcpRows([IMAGE_SERVER_ID, "fetch"].map((id) => ({ id, tomlBody: "", enabled: true })));
  assert.deepEqual(rows.filter((row) => !isImageRow(row)).map((row) => row.id), ["fetch"]);
  assert.ok(IMAGE_SIZE_PRESETS.includes("1024x1024"));
  assert.ok(IMAGE_RATIO_PRESETS.includes("16:9"));
});

test("原生生图可配置，桌面程序不提供外部生图 MCP 服务", () => {
  const lib = readFileSync(new URL("../src-tauri/src/lib.rs", import.meta.url), "utf8");
  assert.ok(lib.includes("image_mcp_commands::image_mcp_request"));
  const main = readFileSync(new URL("../src-tauri/src/main.rs", import.meta.url), "utf8");
  assert.ok(!main.includes("codex_plus_core::image_mcp::MCP_FLAG"));
  const page = readFileSync(new URL("./ManagementPages.tsx", import.meta.url), "utf8");
  assert.match(page, /\.filter\(\(row\) => !isImageRow\(row\)\)/, "通用列表里不再出现生图行");
  assert.match(page, /invoke<ImageMcpStatus>\("image_mcp_request"/);
  assert.doesNotMatch(page, /writeEntry\(IMAGE_SERVER_ID|imageMcpAgents/);
  const shim = readFileSync(new URL("../web-preview/tauri-web-shim.ts", import.meta.url), "utf8");
  assert.ok(shim.includes('case "image_mcp_request"'), "浏览器预览要模拟这个命令，否则页面空白");
});

test("生图设置只修改 Codex 参数，保留旧版专用目录配置", () => {
  const backend = readFileSync(new URL("../src-tauri/src/image_mcp_commands.rs", import.meta.url), "utf8");
  assert.match(backend, /models\.keys\(\)\.all\(\|id\| id == codex\)/);
  assert.match(backend, /next\.output_dir = gateway\.image_config\.output_dir\.clone\(\)/);
  assert.doesNotMatch(backend, /claude|grok|install_mcp/);
});
