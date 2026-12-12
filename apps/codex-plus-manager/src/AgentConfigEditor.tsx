import { createContext, useContext } from "react";
import { Button } from "@/components/ui/button";
import { t } from "./i18n";

export type ConfigTarget = { agent: string; name: string };
export const OpenAgentConfig = createContext<(() => void) | null>(null);

export function AgentConfigButton({ agent }: ConfigTarget) {
  const open = useContext(OpenAgentConfig);
  if (agent !== "codex") return null;
  return (
    <Button size="sm" type="button" variant="ghost" onClick={() => open?.()}>
      {t("编辑通用配置")}
    </Button>
  );
}
