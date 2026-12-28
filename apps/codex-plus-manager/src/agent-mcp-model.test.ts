import { setContextEntryEnabled } from "./context-config-text.ts";
import assert from "node:assert/strict";
import test from "node:test";
import { bodyEnabledState, editedEnabledState, mcpCount, mcpOn, MCP_AGENTS, mergeMcpRows } from "./agent-mcp-model.ts";
import { readAppSource } from "./app-source.test-helper.ts";

const entry = (id: string, enabled = true, tomlBody = `command = "${id}"\n`) => ({ id, enabled, tomlBody });

test("MCP 只管理 Codex 条目，保持原有顺序和表体", () => {
  assert.deepEqual(MCP_AGENTS, ["codex"]);
  const entries = [entry("z"), entry("b", false), entry("a")];
  const rows = mergeMcpRows(entries);
  assert.deepEqual(rows.map((row) => row.id), ["z", "b", "a"]);
  assert.deepEqual(rows.map((row) => row.body), entries.map((item) => item.tomlBody));
  assert.deepEqual(rows[1].byAgent, { codex: entries[1] });
  assert.equal(mcpOn(rows[1], "codex"), false);
  assert.equal(mcpOn(rows[0], "codex"), true);
  assert.equal(mcpCount(rows, "codex"), 2);
  assert.deepEqual(mergeMcpRows([]), []);
});

test("表体的启停只认根字段，子表里的 enabled 不算", () => {
  assert.equal(bodyEnabledState("enabled = false\n"), false);
  assert.equal(bodyEnabledState("command = \"x\"\ndisabled = true\n"), false);
  assert.equal(bodyEnabledState("enabled = true # 注释\n"), true);
  assert.equal(bodyEnabledState("command = \"x\"\n"), undefined);
  assert.equal(bodyEnabledState("command = \"x\"\n[env]\nenabled = false\n"), undefined);
});

test("启停只修改根开关，保留多行字符串、数组、子表和行内注释", () => {
  const prefix = [
    'command = "local"',
    'description = """',
    "enabled = false",
    "disabled = true",
    "[metadata]",
    '"""',
    'args = [',
    '  "enabled = false",',
    ']',
    "# enabled = false",
  ].join("\n");
  const nested = "[tools.search]\nenabled = false # 工具\ndisabled = true\n";
  const original = prefix + '\n"enabled" = true # 服务\n' + nested;
  assert.equal(bodyEnabledState(original), true);
  assert.equal(bodyEnabledState(prefix + "\n" + nested), undefined);
  const disabled = setContextEntryEnabled(original, false);
  assert.equal(disabled, prefix + '\n"enabled" = false # 服务\n' + nested);
  assert.equal(setContextEntryEnabled(disabled, true), original);
  assert.equal(bodyEnabledState("enabled = true\ndisabled = true\n"), false);
  const legacy = setContextEntryEnabled("disabled = true # 历史\n" + nested, true);
  assert.equal(bodyEnabledState(legacy), true);
  assert.ok(legacy.endsWith("disabled = false # 历史\n" + nested));
});

test("#3115：编辑器里把插件改成 enabled = false 要生效，没动启停行时沿用原状态", () => {
  assert.equal(editedEnabledState("enabled = true\n", "enabled = false\n"), false);
  assert.equal(editedEnabledState("enabled = false\n", "enabled = true\n"), true);
  assert.equal(editedEnabledState("enabled = true\n", "enabled = true\nfoo = 1\n"), undefined);
  assert.equal(editedEnabledState("command = \"x\"\n", "command = \"y\"\n"), undefined);
  // 原表体没写 enabled 即默认启用：补一行 enabled = false 是停用，补 true 不算改动。
  assert.equal(editedEnabledState("command = \"x\"\n", "enabled = false\ncommand = \"x\"\n"), false);
  assert.equal(editedEnabledState(undefined, "enabled = true\n"), undefined);
});

test("#3115：保存时 Codex 以编辑器里改过的启停为准，不再一律改回原状态", async () => {
  const { readFileSync } = await import("node:fs");
  const page = readFileSync(new URL("./ManagementPages.tsx", import.meta.url), "utf8");
  assert.match(page, /editedEnabledState\(editor\.row\?\.body, body\) \?\? editor\.row\?\.byAgent\.codex\?\.enabled \?\? true/);
  assert.match(page, /writeEntry\(id, body, \{ enabled, createOnly: !editor\.row \}\)/);
});

test("#3115：「切换时保留」在连接页对直连和网关都可见，不再藏在直连供应商编辑里", async () => {
  const { readFileSync } = await import("node:fs");
  const app = readAppSource();
  assert.equal(app.match(/relayPreserveNonproviderSettings:\s*(?:event\.currentTarget\.checked|!\(normalized\.relayPreserveNonproviderSettings === true\))/g)?.length, 1);
  const row = app.indexOf('className="cx-preserve-row"');
  assert.ok(row > 0);
  // 只受配置切换总开关控制，不受「被网关接管」影响。
  const guard = app.lastIndexOf("{normalized.relayProfilesEnabled ? (", row);
  assert.ok(guard > 0 && row - guard < 200, "保留开关应只由 relayProfilesEnabled 控制");
});
