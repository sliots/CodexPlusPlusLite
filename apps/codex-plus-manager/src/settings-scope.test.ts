import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import ts from "typescript";
import { action, find, gatewayUI, nodes } from "./gateway-ui.test-helper.ts";
import { appDeclarationSource, readAppSource } from "./app-source.test-helper.ts";

const text = readAppSource();
const app = ts.createSourceFile("App.tsx", text, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
// 侧栏路由表在 routes.ts：全局导航那几张表从 globalNavigationRoutes 排到设置模式的路由表之前。
const routesSource = readFileSync(new URL("./routes.ts", import.meta.url), "utf8");

function functionSource(name: string) {
  const declaration = app.statements.find(
    (statement): statement is ts.FunctionDeclaration => ts.isFunctionDeclaration(statement) && statement.name?.text === name,
  );
  assert.ok(declaration, `${name} should exist`);
  return declaration.getText(app).replace(/^export /, "");
}

test("整体设置只放应用级选项，Agent 设置承担工具级选项", () => {
  const global = functionSource("GlobalSettingsScreen");
  const agent = functionSource("AgentSettingsScreen");

  for (const copy of ["界面主题", "配置备份与迁移", "配置文件路径"]) {
    assert.ok(global.includes(`t("${copy}")`), `整体设置应包含 ${copy}`);
  }
  assert.doesNotMatch(global, /Codex 供应商设置|Codex 启动参数/);
  for (const action of ["actions.setThemePreference", "actions.exportSettings", "actions.importSettings"]) {
    assert.ok(global.includes(action), `整体设置应保留 ${action}`);
    assert.ok(!agent.includes(action), `Agent 设置不应包含 ${action}`);
  }

  for (const copy of ["Codex 启动参数"]) {
    assert.ok(agent.includes(`t("${copy}")`), `Agent 设置应包含 ${copy}`);
  }
  // 测试模型已删除：「测试供应商」直接用供应商自己的默认模型。
  assert.doesNotMatch(agent, /供应商测试模型|relayTestModel/);
});

test("Codex 设置与整体设置都进齿轮的设置模式，不占 Agent 的页签", () => {
  const sections = text.slice(text.indexOf("const navigationSections"), text.indexOf("const globalNavigationRoutes"));
  assert.doesNotMatch(sections, /"agentSettings"/);
  assert.match(text, /const settingsModeRoutes = new Set<Route>\(\["settings", "agentSettings",/);

  const globalNavigation = routesSource.slice(routesSource.indexOf("const globalNavigationRoutes"), routesSource.indexOf("const settingsModeRoutes"));
  assert.match(globalNavigation, /"settings"/);
  assert.doesNotMatch(globalNavigation, /"agentSettings"/);
});

test("设置菜单只属于 Codex，Claude / Grok 不再显示只有跳转按钮的空设置页", () => {
  assert.match(text, /\{ id: "agentSettings",[^\n]*tool: "codex" \}/);
  const agent = functionSource("AgentSettingsScreen");
  assert.doesNotMatch(agent, /没有独立设置项|前往 Grok 配置|前往 Claude 增强/);
});

test("主侧栏和设置模式都不暴露外部客户端专用入口", () => {
  const sections = text.slice(text.indexOf("const navigationSections"), text.indexOf("const globalNavigationRoutes"));
  assert.doesNotMatch(sections, /"computerUse"/);

  const globalNavigation = routesSource.slice(routesSource.indexOf("const globalNavigationRoutes"), routesSource.indexOf("const settingsModeRoutes"));
  assert.doesNotMatch(globalNavigation, /computerUse|claude|grok|configDoctor/i);
  assert.doesNotMatch(text, /toolNavigationRoutes/);
  assert.match(globalNavigation, /const gatewayNavigationRoutes: Route\[\] = \["hub", "gateway", "gatewayRouting"\];/);
  assert.match(globalNavigation, /const managementNavigationRoutes: Route\[\] = \["gatewayUsage", "sessions", "context", "skills", "prompts"\];/);
  assert.doesNotMatch(routesSource.slice(routesSource.indexOf("const settingsModeRoutes")), /^export const settingsModeRoutes[^\n]*"computerUse"/m);
  const entries = appDeclarationSource("settingsNavEntries");
  assert.doesNotMatch(entries, /key: "computerUse"/);
  assert.match(entries, /return entries\.filter\(\(entry\) => entry\.key !== "codex" \|\| codexAvailable\);/);
  const sidebar = appDeclarationSource("AppSidebar");
  assert.doesNotMatch(sidebar, /computerUse|claude|grok|configDoctor/i);
});

test("标题：设置模式用分类名，Agent 自己的页面和其余页面都用页面名", () => {
  const entry = functionSource("App");
  assert.match(entry, /settingsEntryKey\r?\n\s*\? settingsEntries\.find\(\(entry\) => entry\.key === settingsEntryKey\)\?\.label/);
  // Agent 自己的页面：Agent 名字在侧栏，标题直接是页面名（概览、内置拓展…）。
  assert.match(entry, /onAgentPage\r?\n\s*\? routeTitle\(route\)/);
  assert.match(entry, /<h1 title=\{[^\n]*\}>\{pageTitle\}<\/h1>/);
  assert.match(entry, /const activeTool = "codex";/);
});

test("使用模式已经取消：页面不再按模式隐藏，也没有顺带关掉供应商配置切换的逻辑", () => {
  // 侧栏、页签、命令面板都不再过滤路由；停在不属于当前 Agent 的页面上时才回落脚页。
  assert.doesNotMatch(text, /routeVisible|visibleRoutes|providerRoutes|multiAgentRoutes|providersHidden|singleAgent/);
  assert.match(functionSource("AppSidebar"), /\.flatMap\(\(entry\) => entry\.routes\)/);
  assert.match(text, /if \(!item\) return null;\n\s*if \(item\.tools && !pageVisibleForTool\(item, activeTool\)\) return null;/);
  assert.match(text, /if \(currentRoute\?\.tools && !pageVisibleForTool\(currentRoute, activeTool\)\) void navigate\(agentHomeRoute\[activeTool\] \?\? "relay"\);/);
  // 「只用增强功能」会在提交前关闭 relayProfilesEnabled；模式没了，这条写设置的路径也没了。
  assert.doesNotMatch(text, /commitAgentFocusSelection/);
  assert.doesNotMatch(functionSource("App"), /relayProfilesEnabled: false \}\)/);
  const screen = functionSource("RelayScreen");
  assert.equal(screen.match(/relayProfilesEnabled: false \}\)/g)?.length, 1);
  assert.match(screen, /const selfManage = async[\s\S]*?if \(takenOverByGateway[\s\S]*?if \(await appConfirm[\s\S]*?relayProfilesEnabled: false \}\)/);
  assert.doesNotMatch(text, /relayOffRequested/);
});

test("完全访问开关表示管理器托管，手写策略另行展示并可接管", async () => {
  for (const [managed, locked, defaultPermissions] of [
    [false, false, ":workspace-write"],
    [false, true, ":danger-full-access"],
    [true, true, ":danger-full-access"],
  ] as const) {
    let mounted = false;
    const ui = gatewayUI(async command => {
      assert.equal(command, "get_full_access_lock_status");
      return { status: "ok", managed, locked, defaultPermissions };
    }, {
      useEffect(effect) {
        if (mounted) return;
        mounted = true;
        effect();
      },
    });
    const render = ui.mount(ui.EnhanceScreen, { form: ui.defaultSettings, settings: null, dirty: false, actions: {} });
    const toggle = () => find(render(), p => p.title === "锁定完全访问权限").props;
    assert.equal(toggle().disabled, true);
    await Promise.resolve();
    assert.equal(toggle().disabled, false);
    assert.equal(toggle().checked, managed);
    assert.equal(toggle().detail.includes(defaultPermissions), !managed);
  }
});

test("从设置分类实际打开配置备份和外观，操作不出现在 Agent 启动参数里", () => {
  const ui = gatewayUI();
  const entries = ui.settingsNavEntries(true);
  const calls: string[] = [];
  const actions = {
    exportSettings: () => calls.push("export"), importSettings: () => calls.push("import"),
    setThemePreference: (theme: string) => calls.push(theme),
  };
  const settings = (key: string) => {
    const { route, sections } = entries.find((item: any) => item.key === key);
    assert.equal(ui.activeSettingsEntry(entries, route, sections), key);
    return ui.mount(ui.GlobalSettingsScreen, { sections, form: {}, actions })();
  };
  const config = settings("config");
  assert.ok(find(config, p => p.title === "配置文件路径"));
  action(config, "导出").onClick();
  action(config, "导入").onClick();
  const general = settings("general");
  find(general, p => p.ariaLabel === "界面主题").props.onChange("dark");
  assert.deepEqual(calls, ["export", "import", "dark"]);
  const agent = ui.mount(ui.AgentSettingsScreen, { form: { codexExtraArgs: ["--example"] }, actions })();
  const args = (tree: any) => nodes(tree).find(n => n.props["aria-label"] === "Codex 启动参数");
  assert.equal(args(agent)?.props.value, "--example");
  assert.equal(args(config) ?? args(general), undefined);
  assert.ok(!nodes(agent).some(n => ["界面主题", "配置备份与迁移", "配置文件路径"].includes(n.props.title)));
});

test("Codex 设置的原生输入预测仅切换共享开关，暂停内置增强时保留偏好", () => {
  const ui = gatewayUI();
  const codex = ui.settingsNavEntries(true).find((entry: { route: string }) => entry.route === "agentSettings");
  for (const query of ["输入预测", "輸入預測", "composer predictions"]) assert.ok(codex.keywords.includes(query));
  const original = { ...ui.defaultSettings, codexExtraArgs: ["--example"] };
  let form = original;
  const render = () => {
    const screen = ui.mount(ui.AgentSettingsScreen, {
      form, onFormChange: (next: typeof form) => { form = next; },
    })();
    const row = find(screen, p => p.title === "原生输入预测（实验）");
    return { detail: row.props.detail, toggle: find(row, p => p.label === row.props.title).props };
  };
  const initial = render();
  assert.equal(initial.toggle.on, false);
  assert.equal(initial.toggle.disabled, false);
  assert.match(initial.detail, /Tab.*不会自动发送.*额度.*重新启动 Codex/);
  initial.toggle.onToggle();
  assert.deepEqual(form, { ...original, codexAppNativePredictions: true });
  form = { ...form, enhancementsEnabled: false };
  const paused = render();
  assert.equal(paused.toggle.on, true);
  assert.equal(paused.toggle.disabled, true);
  assert.match(paused.detail, /启动急救/);
  form = { ...form, enhancementsEnabled: true };
  render().toggle.onToggle();
  assert.deepEqual(form, original);
});

test("Codex 启动代理失焦时保存，拒绝凭据并支持清空", () => {
  const ui = gatewayUI();
  const writes: string[] = [];
  const props = {
    actions: {}, form: { ...ui.defaultSettings, codexExtraArgs: ["--lang=zh-CN"] },
    onFormChange(next: any) {
      assert.deepEqual(next.codexExtraArgs, ["--lang=zh-CN"]);
      writes.push(next.codexLaunchProxy);
      props.form = next;
    },
  };
  const render = ui.mount(ui.AgentSettingsScreen, props);
  const input = () => find(render(), p => p["aria-label"] === "Codex 启动代理").props;
  const edit = (value: string) => {
    const event = { currentTarget: { value } };
    input().onChange(event);
    input().onBlur(event);
  };
  assert.equal(input().value, "");
  edit(" https://proxy.example:443/ ");
  for (const value of ["http://user:pass@host:80", "http://host:0", "http://host:99999", "http://host:80/path"]) {
    edit(value);
    assert.equal(input()["aria-invalid"], true);
  }
  edit("http://[::1]:8080");
  assert.equal(input()["aria-invalid"], false);
  edit("");
  assert.deepEqual(writes, ["https://proxy.example:443", "http://[::1]:8080", ""]);
});

test("Windows 浏览器工具代理默认关闭，切换不改整个 Codex 的代理", () => {
  const ui = gatewayUI(undefined, { userAgent: "Windows NT 10.0" });
  const props = {
    actions: {}, form: { ...ui.defaultSettings, codexLaunchProxy: "", codexExtraArgs: [] },
    onFormChange(next: any) { props.form = next; },
  };
  const render = ui.mount(ui.AgentSettingsScreen, props);
  const toggle = () => find(render(), p => p.label === "浏览器工具代理增强").props;
  assert.equal(toggle().on, false);
  toggle().onToggle();
  assert.equal(toggle().on, true);
  assert.equal(props.form.codexLaunchProxy, "");
  toggle().onToggle();
  assert.equal(toggle().on, false);
});

test("齿轮中的 Codex 分类随可用性切换，Agent 标签和全局管理互不侵入", () => {
  const ui = gatewayUI();
  const keys = (available: boolean): string[] => ui.settingsNavEntries(available).map((e: any) => e.key);
  assert.ok(keys(true).includes("codex"));
  assert.deepEqual(keys(false), keys(true).filter(key => key !== "codex"));
  assert.ok(!keys(true).includes("computerUse"));
  assert.equal(ui.routeTool("agentSettings"), "codex");
  assert.equal(ui.activeSettingsEntry(ui.settingsNavEntries(true), "agentSettings", []), "codex");
  assert.equal(ui.activeSettingsEntry(ui.settingsNavEntries(true), "settings", ["unknown"]), "general");
  assert.ok(ui.settingsModeRoutes.has("settings") && ui.settingsModeRoutes.has("agentSettings"));
  assert.ok(!ui.settingsModeRoutes.has("computerUse"));
  assert.ok(ui.globalNavigationRoutes.includes("settings") && !ui.globalNavigationRoutes.includes("agentSettings"));
  assert.ok(!ui.managementNavigationRoutes.includes("computerUse"));
  assert.deepEqual(ui.gatewayNavigationRoutes, ["hub", "gateway", "gatewayRouting"]);
  for (const tool of ["codex"]) {
    assert.ok(ui.agentRoutes(tool).every((id: string) => !ui.settingsModeRoutes.has(id) && !ui.globalNavigationRoutes.includes(id)), tool);
  }
});
