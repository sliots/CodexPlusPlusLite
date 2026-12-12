import type { GatewayPoolEntry } from "./gateway-model.ts";

/** 区分从直连供应商引用和复制的条目。 */
export function ownerBadgeKind(entry: Pick<GatewayPoolEntry, "owner" | "linkedCodexRelay">) {
  if (entry.owner === "codex") return entry.linkedCodexRelay ? "direct" : "direct-copy";
  return null;
}
