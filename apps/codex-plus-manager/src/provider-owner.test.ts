import assert from "node:assert/strict";
import test from "node:test";
import { ownerBadgeKind } from "./provider-owner.ts";

test("Codex 供应商标记区分直连引用、直连副本和独立条目", () => {
  assert.equal(ownerBadgeKind({ owner: "codex", linkedCodexRelay: "relay" }), "direct");
  assert.equal(ownerBadgeKind({ owner: "codex" }), "direct-copy");
  assert.equal(ownerBadgeKind({}), null);
});
