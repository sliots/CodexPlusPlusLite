import { contextEntryEnabledState as bodyEnabledState } from "./context-config-text.ts";
export { bodyEnabledState };

/** Lite 的 MCP 服务仅使用 Codex 公共配置。 */
export type McpAgentId = "codex";
export const MCP_AGENTS: McpAgentId[] = ["codex"];

export type McpSaveOptions = {
  enabled: boolean;
  toggleOnly?: boolean;
  createOnly?: boolean;
  /** Codex 已保存到公共配置，但同步 live 失败时，重试只做同步。 */
  retrySyncContents?: string;
  onSyncFailed?: (contents: string) => void;
};

export type AgentMcpEntry = { id: string; tomlBody: string; enabled: boolean };

export type McpRow = {
  id: string;
  body: string;
  byAgent: Partial<Record<McpAgentId, AgentMcpEntry>>;
};

/** 服务器已配置且未停用。 */
export function mcpOn(row: McpRow, agent: McpAgentId): boolean {
  const entry = row.byAgent[agent];
  return Boolean(entry && entry.enabled);
}

export function mergeMcpRows(codex: AgentMcpEntry[]): McpRow[] {
  const rows = new Map<string, McpRow>();
  for (const entry of codex) {
    rows.set(entry.id, { id: entry.id, body: entry.tomlBody, byAgent: { codex: entry } });
  }
  return [...rows.values()];
}

/** 某一列「已启用」的数量，用于列头。 */
export function mcpCount(rows: McpRow[], agent: McpAgentId): number {
  return rows.filter((row) => mcpOn(row, agent)).length;
}

/** 编辑器里用户亲手改了启停（例如插件把 `enabled = true` 改成 `false`）时返回新状态，否则 undefined。
 *  没改启停行时保存仍沿用原来的启停状态（#3115）。 */
export function editedEnabledState(original: string | undefined, edited: string): boolean | undefined {
  const next = bodyEnabledState(edited);
  if (next === undefined) return undefined;
  return next === (bodyEnabledState(original) ?? true) ? undefined : next;
}
