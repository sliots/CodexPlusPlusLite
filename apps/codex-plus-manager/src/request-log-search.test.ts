import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { readAppSource } from "./app-source.test-helper.ts";

const app = readAppSource().replaceAll("\r\n", "\n");
const start = "  const filtered = useMemo(() => {\n";
const end = "\n  }, [entries, filter, query, sessionFilter, displayNames]);";
const begin = app.indexOf(start);
const finish = app.indexOf(end, begin);
assert.ok(begin >= 0 && finish > begin, "找不到请求列表筛选逻辑");

// 执行页面实际的 useMemo 回调，覆盖搜索与其他本地筛选的组合。
import { requestDispatch, requestPurpose, requestWasCancelled } from "./request-purpose.ts";
const select = new Function(
  "t", "requestPurpose", "requestDispatch", "requestWasCancelled",
  "entries", "query", "filter", "sessionFilter", "requestLogAgent", "displayNames",
  app.slice(begin + start.length, finish),
).bind(null, (value: string) => value, requestPurpose, requestDispatch, requestWasCancelled);

const base = {
  state: "success",
  success: true,
  autoRetries: 0,
  attempts: 1,
  agent: "codex",
  threadId: "thread-a",
  model: "example-model",
  upstreamModel: "upstream-model",
  relayName: "provider-a",
  path: "/v1/responses",
  error: "",
  wireApi: "responses",
};
const rows = [
  { ...base, id: "429", statusCode: 429, success: false, error: "rate limited" },
  { ...base, id: "503", purpose: "memoryExtract", statusCode: 503, success: false, error: "unavailable", threadId: "thread-b" },
  { ...base, id: "retried", statusCode: 200, attempts: 2, autoRetries: 1, attemptDetails: [{ code: "429" }] },
  { ...base, id: "other", statusCode: 403, agent: "claude" },
];

function ids(query: string, filter = "all", session = "all"): string[] {
  return select(rows, query, filter, session, (entry: typeof base) => entry.agent || "codex", new Map())
    .map((entry: { id: string }) => entry.id);
}

test("可按最终 HTTP 状态码搜索，不把重试明细当作最终状态", () => {
  assert.deepEqual(ids("429"), ["429"]);
  assert.deepEqual(ids("503"), ["503"]);
  assert.deepEqual(ids("200"), ["retried"]);
  assert.deepEqual(ids(" 429 "), ["429"]);
});

test("现有文本搜索与状态、会话和 Codex 范围仍然组合生效", () => {
  assert.deepEqual(ids("  "), ["429", "503", "retried"]);
  assert.deepEqual(ids("记忆提取"), ["503"]);
  assert.deepEqual(ids("EXAMPLE"), ["429", "503", "retried"]);
  assert.deepEqual(ids("provider-a"), ["429", "503", "retried"]);
  assert.deepEqual(ids("/v1/responses"), ["429", "503", "retried"]);
  assert.deepEqual(ids("unavailable"), ["503"]);
  assert.deepEqual(ids("503", "failed", "thread-b"), ["503"]);
  assert.deepEqual(ids("503", "success", "thread-b"), []);
  assert.deepEqual(ids("503", "failed", "thread-a"), []);
  assert.deepEqual(ids("403"), []);
});

test("原有错误文本仍可匹配状态数字", () => {
  const loaded = [{ ...base, id: "error-text", statusCode: 200, error: "upstream 429" }];
  const selected = select(loaded, "429", "all", "all", (entry: typeof base) => entry.agent || "codex", new Map());
  assert.deepEqual(selected.map((entry: { id: string }) => entry.id), ["error-text"]);
});

test("按请求 ID 精确定位，按 Codex 限定范围，支持状态、模型和错误的多词检索", () => {
  assert.deepEqual(ids("  Claude   失败  unavailable "), []);
  assert.deepEqual(ids("CODEX example-model 失败"), ["429", "503"]);
  assert.deepEqual(ids("含重试 成功"), ["retried"]);
  assert.deepEqual(ids("RETRIED"), ["retried"]);
  assert.deepEqual(ids("retrie"), []);
  assert.deepEqual(ids("含重试 429"), []);
});

test("手动中断、尚在取消与上游流失败的状态和检索相符", () => {
  const requests = [
    { ...base, id: "manual", success: false, stream: true, streamOutcome: "请求已在请求日志中手动取消" },
    { ...base, id: "failed", success: false, stream: true, error: "上游响应流空闲超时" },
    { ...base, id: "pending", state: "running", success: false, phase: "cancelling" },
  ];
  const find = (query: string) => select(requests, query, "all", "all", () => "codex", new Map())
    .map((entry: { id: string }) => entry.id);
  assert.deepEqual(find("已取消"), ["manual"]);
  assert.deepEqual(find("流失败"), ["failed"]);
  assert.deepEqual(find("正在取消"), ["pending"]);
});

test("搜索提示在中英文中均包含状态码", () => {
  const placeholder = "搜索模型 / 供应商 / 路径 / 错误 / 状态码";
  const translations = readFileSync(new URL("./i18n-en.ts", import.meta.url), "utf8");
  assert.ok(app.includes(`placeholder={t("${placeholder}")}`));
  assert.ok(translations.includes(`"${placeholder}": "Search model / provider / path / error / status code"`));
});
