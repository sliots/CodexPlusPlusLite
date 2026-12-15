import assert from "node:assert/strict";
import test from "node:test";
import { action, find, gatewayUI, nodes, text } from "./gateway-ui.test-helper.ts";

test("Codex 连接方式是互斥单选，直连列表只为需要本地转发的供应商标注依赖", () => {
  const ui = gatewayUI();
  const relayProfiles = ["responses", "chatCompletions"].map(protocol => ({
    id: protocol, name: protocol, protocol, relayMode: "pureApi", baseUrl: "https://example.test",
    configContents: "", authContents: "", apiKey: "fake", model: "m",
  }));
  const view = ui.mount(ui.RelayScreen, { form: { relayProfiles, relayProfilesEnabled: true, activeRelayId: "responses" }, actions: {} });
  const controls = ui.mount(find(view(), p => p.onAggregate))();
  const mode = ui.mount(find(controls, p => p.onAggregate))();
  assert.equal(find(mode, p => p.role === "radiogroup").props["aria-label"], "Codex 的连接方式");
  assert.equal(nodes(mode).filter(n => n.props.role === "radio").length, 2);
  assert.equal(action(mode, "直连")["aria-checked"], true);
  assert.equal(action(mode, "聚合")["aria-checked"], false);
  const list = ui.mount(find(view(), p => p.onAdd && p.mode))();
  const { items, renderRow } = find(list, p => p.renderRow).props;
  const marked = items.filter((item: any) => text(renderRow(item).props.badges).includes("需 Codex++"));
  assert.deepEqual(marked.map((item: any) => item.profile.protocol), ["chatCompletions"]);
});
