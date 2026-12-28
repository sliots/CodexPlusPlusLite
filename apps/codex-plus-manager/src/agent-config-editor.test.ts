import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { setImmediate as settle } from "node:timers/promises";
import vm from "node:vm";
import ts from "typescript";
import * as jsxRuntime from "react/jsx-runtime";
import { rebaseSettingsReceipt } from "./settings-rebase.ts";
import { readAppComponentSource } from "./app-source.test-helper.ts";

const read = (file: string) => readFileSync(new URL(file, import.meta.url), "utf8");
const compile = (code: string) => ts.transpileModule(code, {
  compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS, jsx: ts.JsxEmit.ReactJSX },
}).outputText;
const dialogCode = compile(read("./AgentConfigEditor.tsx"));
const app = ts.createSourceFile("App.tsx", readAppComponentSource(), ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
const relayEditor = ts.createSourceFile("RelayEditor.tsx", read("./RelayEditor.tsx"), ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
const translate = { t: (value: string) => value, tf: (value: string, args: string[]) => value.replace("{0}", args[0]) };

function nodes(tree: any): any[] {
  if (!tree || typeof tree !== "object") return [];
  if (Array.isArray(tree)) return tree.flatMap(nodes);
  return [tree, ...nodes(tree.props.children)];
}

function screenHooks() {
  const state: any[] = [];
  let cursor = 0;
  return {
    useState(initial: unknown) {
      const index = cursor++;
      if (!(index in state)) state[index] = initial;
      return [state[index], (value: unknown) => { state[index] = value; }];
    },
    useEffect(effect: () => void) {
      const index = cursor++;
      if (!state[index]) { state[index] = true; effect(); }
    },
    render(component: () => unknown) {
      cursor = 0;
      return nodes(component());
    },
  };
}

test("接入页只有 Codex 显示通用配置按钮", (t) => {
  const open = t.mock.fn();
  const modules: Record<string, unknown> = {
    "react/jsx-runtime": jsxRuntime,
    react: { createContext: () => null, useContext: () => open },
    "./i18n": translate,
    "@/components/ui/button": { Button: "button" },
  };
  const context = vm.createContext({ exports: {}, require: (name: string) => modules[name] });
  vm.runInContext(dialogCode, context);
  const render = (agent: string) => context.exports.AgentConfigButton({ agent, name: agent });
  for (const agent of ["pi", "claude", "grok", "opencode"]) assert.equal(render(agent), null);
  const button = render("codex");
  assert.equal(button.props.children, "编辑通用配置");
  button.props.onClick();
  assert.equal(open.mock.callCount(), 1);
});

const appBody = app.statements.filter(ts.isFunctionDeclaration).find((node) => node.name?.text === "App")!.body!;
function appInitializer(name: string) {
  return appBody.statements.filter(ts.isVariableStatement)
    .flatMap(statement => [...statement.declarationList.declarations])
    .find(decl => decl.name.getText(app) === name)!.initializer!.getText(app);
}

test("从接入页直接打开 Codex 通用配置", () => {
  function provider(node: ts.Node): ts.JsxOpeningElement | undefined {
    if (ts.isJsxOpeningElement(node) && node.tagName.getText(app) === "OpenAgentConfig.Provider") return node;
    return ts.forEachChild(node, provider);
  }
  const attribute = provider(appBody)!.attributes.properties[0] as ts.JsxAttribute;
  const handler = (attribute.initializer as ts.JsxExpression).expression!.getText(app);
  const calls: unknown[] = [];
  const open = vm.runInNewContext(compile(`(${handler})`), {
    setRelayCommonOpen: (opened: boolean) => calls.push(opened),
  });
  open();
  assert.deepEqual(calls, [true]);
});

test("Codex 模板保存冲突时保留草稿，不重试，成功后才提示生效条件", async () => {
  const opened = "tool_output_token_limit = 2000\n";
  const draft = "[permissions.work]\ndescription = 'work'\n";
  const settings = {
    revision: "r1", activeRelayId: "external-provider", relayCommonConfigContents: opened, theme: "saved",
    relayProfiles: [],
  };
  let form = { ...settings, theme: "unsaved" };
  let persisted = settings;
  const writes: { settings: typeof settings; expectedRevision: string }[] = [];
  const notices: string[] = [];
  const hooks = screenHooks();
  const context = vm.createContext({
    ...translate,
    useState: hooks.useState, useEffect: hooks.useEffect, exports: {}, require: () => jsxRuntime,
    Button: "button", CxLoading: "loading", Save: "svg", SyncedTextarea: "textarea", errorText: String,
    settingsRequestSeqRef: { current: 0 },
    settingsRef: { current: { status: "ok", settings } }, isSuccessStatus: (status: string) => status === "ok",
    run: async (task: () => unknown) => {
      try { return await task(); } catch (error) { notices.push(String(error)); return null; }
    },
    normalizeSettings: (value: unknown) => value, rebaseSettingsReceipt,
    setSettings() {},
    setSettingsForm: (update: (value: typeof settings) => typeof settings) => { form = update(form); },
    showNotice: (_title: string, message: string, status: string) => notices.push(`${status}: ${message}`),
    invoke: async (command: string, args: { draft?: string; settings: typeof settings; expectedRevision: string }) => {
      if (command === "read_relay_common_config") {
        if (args?.draft === "[bad") throw new Error("TOML 格式无效");
        return structuredClone(persisted);
      }
      assert.equal(command, "save_settings");
      writes.push(structuredClone(args));
      if (writes.length === 1) {
        persisted = { ...settings, revision: "r2", activeRelayId: "another-provider" };
        return { status: "failed", message: "settings_revision_conflict" };
      }
      persisted = { ...args.settings, revision: "r3" };
      return { status: "ok", settings: persisted };
    },
  });
  context.call = context.invoke;
  const page = relayEditor.statements.filter(ts.isFunctionDeclaration).find(node => node.name?.text === "RelayCommonConfigScreen")!;
  const expression = ts.factory.createFunctionExpression(undefined, undefined, page.name, page.typeParameters, page.parameters, page.type, page.body!);
  const screen = vm.runInContext(compile(`(${ts.createPrinter().printNode(ts.EmitHint.Expression, expression, relayEditor)})`), context);
  const save = vm.runInContext(compile(`(${appInitializer("saveCommonTemplate")})`), context);
  const render = () => hooks.render(() => screen({ onSave: save }));
  const textarea = () => render().find(node => node.type === "textarea").props;
  const button = () => render().find(node => node.type === "button" && Array.isArray(node.props.children)).props;
  const clickSave = async () => { button().onClick(); await settle(); };

  assert.ok(render().some(node => node.type === "loading"));
  await settle();
  assert.ok(!render().some(node => node.type === "loading"));
  assert.equal(textarea().value, opened);
  textarea().onValueChange("[bad");
  await clickSave();
  assert.equal(writes.length, 0);
  assert.match(notices.at(-1)!, /TOML/);
  textarea().onValueChange(draft);
  await clickSave();
  assert.equal(writes.length, 1);
  assert.equal(textarea().value, draft);
  assert.match(notices.at(-1)!, /^failed: settings_revision_conflict$/);

  await clickSave();
  assert.deepEqual(writes.map(write => write.expectedRevision), ["r1", "r2"]);
  assert.equal(writes[1].settings.activeRelayId, "another-provider");
  assert.equal(writes[1].settings.relayCommonConfigContents, draft);
  assert.equal(form.theme, "unsaved");
  assert.match(notices.at(-1)!, /^ok: .*请重新应用使用通用配置的供应商/);
  assert.equal(button().disabled, true);
});

test("通用配置页有未保存的修改时，返回列表和侧栏切页都先确认，取消就留在原页", async () => {
  const confirms: string[] = [];
  let answer = false;
  const appConfirm = async (message: string) => { confirms.push(message); return answer; };

  // 页面自己的「返回列表」。
  const hooks = screenHooks();
  const backs: number[] = [];
  const dirtyReports: boolean[] = [];
  const context = vm.createContext({
    ...translate, appConfirm,
    useState: hooks.useState, useEffect: hooks.useEffect, exports: {}, require: () => jsxRuntime,
    Button: "button", CxLoading: "loading", Save: "svg", SyncedTextarea: "textarea", errorText: String,
    invoke: async () => ({ relayCommonConfigContents: "a = 1\n" }),
  });
  const page = relayEditor.statements.filter(ts.isFunctionDeclaration).find(node => node.name?.text === "RelayCommonConfigScreen")!;
  const expression = ts.factory.createFunctionExpression(undefined, undefined, page.name, page.typeParameters, page.parameters, page.type, page.body!);
  const screen = vm.runInContext(compile(`(${ts.createPrinter().printNode(ts.EmitHint.Expression, expression, relayEditor)})`), context);
  const render = () => hooks.render(() => screen({
    onSave: async () => null, onBack: () => backs.push(1), onDirtyChange: (dirty: boolean) => dirtyReports.push(dirty),
  }));
  const back = () => render().find(node => node.type === "button" && node.props.children === "返回列表").props;
  render();
  await settle();
  assert.deepEqual(dirtyReports, [false]);
  back().onClick();
  await settle();
  assert.deepEqual(confirms, []);
  assert.equal(backs.length, 1);
  render().find(node => node.type === "textarea").props.onValueChange("a = 2\n");
  back().onClick();
  await settle();
  assert.equal(confirms.length, 1);
  assert.equal(backs.length, 1);
  answer = true;
  back().onClick();
  await settle();
  assert.equal(backs.length, 2);

  // App 的 setRoute：通用配置页有草稿时侧栏切页先确认。
  confirms.length = 0;
  answer = false;
  const routes: string[] = [];
  const closed: boolean[] = [];
  const dirtyPage: { current: string | null } = { current: "relayCommon" };
  const setRoute = vm.runInNewContext(compile(`
    const confirmDiscard = ${appInitializer("confirmDiscard")};
    (${appInitializer("setRoute")});
  `), {
    ...translate, appConfirm, dirtyPage, navigationSequence: { current: 0 },
    setInitialUsageRange: () => {},
    useCallback: (fn: unknown) => fn,
    setRelayCommonOpen: (open: boolean) => closed.push(open), setRouteState: (route: string) => routes.push(route),
  });
  setRoute("home");
  await settle();
  assert.equal(confirms.length, 1);
  assert.deepEqual(routes, []);
  answer = true;
  setRoute("home");
  await settle();
  assert.deepEqual(routes, ["home"]);
  assert.deepEqual(closed, [false]);
  assert.equal(dirtyPage.current, null);
  setRoute("settings");
  assert.equal(confirms.length, 2);
  assert.deepEqual(routes, ["home", "settings"]);
  dirtyPage.current = "prompts";
  answer = false;
  setRoute("prompts");
  setRoute("home");
  await settle();
  assert.equal(confirms.length, 3);
  assert.equal(dirtyPage.current, "prompts");
  assert.deepEqual(routes, ["home", "settings"]);
  dirtyPage.current = "savingPrompt";
  assert.equal(await setRoute("home"), false);
  assert.equal(confirms.length, 3);
});
