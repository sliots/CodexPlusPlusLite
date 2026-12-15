import assert from "node:assert/strict";
import test from "node:test";
import { action, entry, find, gatewayData, gatewayUI, nodes } from "./gateway-ui.test-helper.ts";

function overview(connected = false) {
  const ui = gatewayUI();
  const payload = gatewayData(entry("first"), entry("target"));
  if (connected) payload.agents.push({ agent: "codex", name: "Codex", enabled: true, models: [], baseUrl: "", defaultModel: "" });
  ui.publishGatewayPayload(payload);
  const routes: string[] = [];
  const hub = ui.mount(ui.HubOverview, {
    codex: { running: true }, onNavigate: (route: string) => routes.push(route),
    onOpenAgent: (agent: string) => routes.push(`agent:${agent}`),
  });
  return { ui, hub, payload, routes };
}

test("总览的两个添加入口就地开关弹窗，添加供应商直接进入共享目录", () => {
  const { ui, hub, routes } = overview();
  action(hub(), "接入 Codex").onClick();
  find(hub(), p => p.onManage && p.onClose).props.onClose();
  assert.ok(!nodes(hub()).some(n => n.props.onClose));
  action(hub(), "添加供应商").onClick();
  const adder = find(hub(), p => p.startWith === "catalog");
  assert.equal(adder.type, ui.ProviderAdder);
  adder.props.onClose();
  assert.ok(!nodes(hub()).some(n => n.props.onClose));
  assert.deepEqual(routes, []);
});

test("点总览里的供应商跳转到共享池，只展开目标行", () => {
  const { ui, hub, payload, routes } = overview();
  find(hub(), p => p["data-node"] === "provider:target").props.onClick();
  assert.deepEqual(routes, ["gatewayProviders"]);
  const pool = ui.mount(ui.ProvidersView, { payload })();
  assert.deepEqual(nodes(pool).filter(n => n.props.expanded).map(n => n.props.entry.id), ["target"]);
  assert.equal(ui.takeGatewayJump("provider"), null);
});

test("点 Codex 时，直连打开 Codex 页面，接入网关后跳到网关并展开当前行", () => {
  const direct = overview();
  find(direct.hub(), p => p.agent?.id === "codex").props.onOpen();
  assert.deepEqual(direct.routes, ["agent:codex"]);
  const { ui, hub, routes } = overview(true);
  find(hub(), p => p.agent?.id === "codex").props.onOpen();
  assert.deepEqual(routes, ["gateway"]);
  const page = ui.mount(ui.GatewayPage, { tab: "agents" })();
  const agents = ui.mount(find(page, p => p.onManage && p.payload))();
  assert.equal(find(agents, p => p.agent?.agent === "codex").props.expanded, true);
  assert.equal(ui.takeGatewayJump("agent"), null);
});
