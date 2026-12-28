import assert from "node:assert/strict";
import test from "node:test";
import vm from "node:vm";
import ts from "typescript";
import { readAppSource } from "./app-source.test-helper.ts";

const text = readAppSource();
const app = ts.createSourceFile("App.tsx", text, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);

function declaration(name: string): ts.VariableDeclaration {
  let result: ts.VariableDeclaration | undefined;
  const visit = (node: ts.Node) => {
    if (ts.isVariableDeclaration(node) && node.name.getText(app) === name) result = node;
    ts.forEachChild(node, visit);
  };
  visit(app);
  assert.ok(result, name);
  return result;
}

const transpile = (source: string) =>
  ts.transpileModule(source, {
    compilerOptions: { target: ts.ScriptTarget.ES2022 },
  }).outputText;

test("Lite 只导航到 Codex 页面，切页不写入设置或切换客户端", async () => {
  const targets: string[] = [];
  const context = vm.createContext({
    route: "home",
    globalNavigationRoutes: ["home"],
    agentEntryRoute: () => "relay",
    navigate: async (target: string) => targets.push(target),
  });
  vm.runInContext(transpile(`const ${declaration("switchTool").getText(app)}; globalThis.open = switchTool;`), context);
  await context.open("other", "relay");
  assert.deepEqual(targets, []);
  await context.open("codex");
  await context.open("codex", "userScripts");
  assert.deepEqual(targets, ["relay", "userScripts"]);
});

test("保存设置失败时保留草稿并中止两种 Codex 接入操作", async () => {
  for (const name of ["applyRelayInjection", "applyPureApiInjection"]) {
    const calls: string[] = [];
    const notices: string[] = [];
    const context = vm.createContext({
      settingsForm: { revision: "draft" },
      run: (action: () => unknown) => action(),
      call: async (command: string) => {
        calls.push(command);
        return { status: "failed", message: "保存失败" };
      },
      isSuccessStatus: (status: string) => status === "ok",
      t: (message: string) => message,
      showNotice: (_title: string, message: string) => notices.push(message),
    });
    vm.runInContext(transpile(`const ${declaration("saveBeforeInjection").getText(app)}; const ${declaration(name).getText(app)}; globalThis.apply = ${name};`), context);
    assert.equal(await context.apply(), false);
    assert.deepEqual(calls, ["save_settings"]);
    assert.deepEqual(notices, ["保存失败"]);
  }
});

test("uiLanguage 静默同步失败时不把 failed 响应回写进 settings (#3930)", () => {
  const start = text.indexOf("const syncedUiLanguageRef");
  assert.ok(start >= 0);
  const block = text.slice(start, start + 900);
  assert.match(
    block,
    /if\s*\(!result\?\.settings\s*\|\|\s*!isSuccessStatus\(result\.status\)\)\s*return;/,
    "uiLanguage 同步遇到 failed 响应时必须直接返回，不能覆盖状态引发循环重试",
  );
});

test("Lite 导入预览不能触发自动保存，确认时沿用预览版本", async () => {
  const draft = { relayProfiles: [], codexAppNativePredictions: true };
  const preview = { relayProfiles: [], codexAppNativePredictions: false };
  for (const outcome of ["cancel", "conflict", "ok"]) {
    const calls: string[] = [];
    let applied = 0;
    const context = vm.createContext({
      settings: { settings: draft }, settingsForm: draft,
      t: (value: string) => value, tf: (value: string) => value,
      open: async () => "fixture.json",
      normalizeSettings: (value: unknown) => value,
      appConfirm: async () => outcome !== "cancel",
      run: (work: () => unknown) => work(),
      call: async (command: string, args: any) => {
        calls.push(command);
        if (command === "preview_import_settings") return { status: "ok", revision: "snapshot", settings: preview };
        assert.equal(command, "save_imported_settings");
        assert.equal(args.expectedRevision, "snapshot");
        assert.equal(args.settings, preview);
        return { status: outcome === "ok" ? "ok" : "failed", settings: preview };
      },
      acceptSavedSettings: (value: any, previous: unknown) => {
        assert.equal(previous, draft);
        assert.equal(value.settings, preview);
        applied++;
      },
      showNotice: () => {},
      stringifyError: (error: unknown) => { throw error; },
      isSuccessStatus: (status: string) => status === "ok",
    });
    vm.runInContext(transpile("const " + declaration("importSettings").getText(app) + "; globalThis.apply = importSettings;"), context);
    await context.apply();
    assert.deepEqual(calls, outcome === "cancel" ? ["preview_import_settings"] : ["preview_import_settings", "save_imported_settings"]);
    assert.equal(applied, outcome === "ok" ? 1 : 0);
    assert.equal(draft.codexAppNativePredictions, true);
  }
});
