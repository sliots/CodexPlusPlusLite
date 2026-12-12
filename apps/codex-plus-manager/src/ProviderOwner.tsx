import { CxBadge } from "./cx-layout";
import { t } from "./i18n";
import type { GatewayPoolEntry } from "./gateway-model";
import { ownerBadgeKind } from "./provider-owner";

export function OwnerBadge({ entry }: { entry: Pick<GatewayPoolEntry, "owner" | "linkedCodexRelay"> }) {
  switch (ownerBadgeKind(entry)) {
    case "direct":
      return <CxBadge title={t("引用直连分页里的同一个供应商：地址、Key、模型在那边改，这里跟着变")}>{t("来自直连")}</CxBadge>;
    case "direct-copy":
      return <CxBadge title={t("从直连供应商复制过来的，两边各改各的")}>{t("来自直连")}</CxBadge>;
    default:
      return null;
  }
}
