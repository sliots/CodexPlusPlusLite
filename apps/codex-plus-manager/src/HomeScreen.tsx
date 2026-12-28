import {
  ChevronRight,
  Play,
  RotateCcw,
} from "lucide-react";
import { AgentGlyph, useGatewayPayload, useTodayUsage } from "./hub-shared";
import { TodayStats } from "./TodayStats";
import { providerEnabled, type UsageRange } from "./gateway-model";
import { intlLocale, t, tf } from "@/i18n";
import { CxBanner, CxSection, CxStatusIcon } from "./cx-layout";
import type { Actions, AutoTakeoverResult, ToolEntry } from "./app-types";
import { autoTakeoverView, enhancementPlatform, StatusBadge, ToggleVisual } from "./app-shared";
import { type Route, type ToolId } from "./routes";

/// 首页：整个程序的落脚页。
/// - 顶层：Codex 启动、连接状态与自动接管
/// - 今日用量与本地服务入口
export function HomeScreen({
  actions,
  tools,
  codexRunning,
  launchPending,
  onLaunchCodex,
  onNavigate,
  onOpenAgent,
  autoTakeover,
  autoTakeoverOn,
  watcherEnabled,
}: {
  actions: Actions;
  tools: ToolEntry[];
  codexRunning: boolean;
  launchPending: boolean;
  onLaunchCodex: () => void;
  onNavigate: (route: Route, usageRange?: UsageRange) => void;
  onOpenAgent: (agent: ToolId, destination?: Route) => void;
  autoTakeover: AutoTakeoverResult | null;
  /** 设置还没读到时为 null，开关先禁用。 */
  autoTakeoverOn: boolean | null;
  watcherEnabled: boolean | null;
}) {
  const gateway = useGatewayPayload(10_000);
  const usage = useTodayUsage();
  const connected = new Set((gateway?.agents ?? []).filter((agent) => agent.enabled).map((agent) => agent.agent as string));
  const gatewayInUse = connected.size > 0;
  const pool = gateway?.pool ?? [];

  // Codex 自动接管状态与提示：收进 Codex 卡底栏，异常或未开登录自启时再展开提醒。
  const takeover = autoTakeoverView(autoTakeover);
  const takeoverNeedsLogin = autoTakeoverOn === true && watcherEnabled === false;
  const codexOffTip = enhancementPlatform === "windows"
    ? t("打开后，直接打开 Codex（开始菜单、任务栏）也会自动接管并注入增强，不用再从 Codex++ 启动。")
    : t("打开后，直接打开 Codex（Dock、启动台）也会自动接管并注入增强，不用再从 Codex++ 启动。");
  const codexWarnTip = t("官方 App 已在运行且没有调试端口时，会先退出再带参数重开（可能中断正在进行的操作）。");
  const codexTakeoverNote = autoTakeoverOn === true && (takeover.status !== "ok" || takeoverNeedsLogin)
    ? [takeover.detail, takeoverNeedsLogin ? t("Codex++ 没有设为登录时打开，退出 Codex++ 后不会接管。") : ""].filter(Boolean).join(" ")
    : "";

  const codexExclude = new Set(gateway?.gateway.bindings?.codex?.poolExclude ?? []);
  const codexPoolCount = pool.filter((entry) => providerEnabled(entry) && !codexExclude.has(entry.id)).length;

  const renderAgentCard = (tool: ToolEntry) => {
    const viaGateway = connected.has(tool.id);

    const modeText = viaGateway
      ? (codexPoolCount ? tf("经共享供应商 · {0} 家", [codexPoolCount]) : t("经共享供应商"))
      : tool.activeRelayName
        ? tf("直连 · {0}", [tool.activeRelayName])
        : t("直连");

    return (
      <div className="home-agent-card" key={tool.id}>
        <div className="home-agent-top">
          <div className="home-agent-identity" onClick={() => onOpenAgent(tool.id)} role="button" tabIndex={0} onKeyDown={(event) => { if (event.key === "Enter" || event.key === " ") { event.preventDefault(); onOpenAgent(tool.id); } }}>
            <CxStatusIcon tone={codexRunning ? "ok" : "off"}>
              <AgentGlyph agent="codex" className="home-agent-glyph" />
            </CxStatusIcon>
            <div className="home-agent-title-wrap">
              <div className="home-agent-title-row">
                <strong>{tool.name}</strong>
                <span className={`home-status-pill${codexRunning ? " is-ok" : ""}`}>
                  <i aria-hidden="true" className="home-status-dot" />
                  {codexRunning ? t("运行中") : t("未运行")}
                </span>
              </div>
              <span className="home-agent-sub">{t("桌面端增强 · 万物皆拓展")}</span>
            </div>
          </div>
          <button
            className={codexRunning ? "cx-secondary" : "cx-primary"}
            disabled={launchPending}
            onClick={onLaunchCodex}
            type="button"
          >
            {codexRunning ? <RotateCcw /> : <Play />}
            {codexRunning ? t("重启") : t("启动")}
          </button>
        </div>

        <div className="home-agent-links">
          <button className="home-agent-link" onClick={() => onOpenAgent("codex", "relay")} type="button">
            <span className="home-agent-link-k">{t("连接与供应商")}</span>
            <span className="home-agent-link-v">
              <span>{modeText}</span>
              <ChevronRight aria-hidden="true" />
            </span>
          </button>
          {/* enhance 页现在是「启动急救」：只放让 Codex 恢复启动的开关，内置拓展开关在 Codex 里的 Codex++ 设置页。 */}
          <button className="home-agent-link" onClick={() => onOpenAgent("codex", "enhance")} type="button">
            <span className="home-agent-link-k">{t("启动急救")}</span>
            <span className="home-agent-link-v">
              <span>{t("打不开或显示异常时")}</span>
              <ChevronRight aria-hidden="true" />
            </span>
          </button>
        </div>

        <div className="home-takeover-foot">
          <div className="home-takeover-main">
            <div className="home-takeover-title">
              <span>{t("自动接管 Codex")}</span>
              {autoTakeoverOn ? <StatusBadge status={takeover.status} label={takeover.label} /> : null}
              <button
                aria-label={`${codexOffTip} ${codexWarnTip}`}
                className="home-help-tip"
                title={`${codexOffTip}\n${codexWarnTip}`}
                type="button"
              >
                ?
              </button>
            </div>
            <div className="home-takeover-controls">
              <label className="switch-row compact relay-master-switch relay-master-switch-compact home-takeover-switch">
                <input
                  aria-label={t("开启自动接管")}
                  checked={autoTakeoverOn === true}
                  disabled={autoTakeoverOn === null}
                  onChange={(event) => void actions.setAutoTakeover(event.currentTarget.checked)}
                  type="checkbox"
                />
                <ToggleVisual />
              </label>
            </div>
          </div>
          {codexTakeoverNote || takeoverNeedsLogin ? (
            <div className="home-takeover-extra">
              {codexTakeoverNote ? <p className="home-takeover-note">{codexTakeoverNote}</p> : null}
              {takeoverNeedsLogin ? (
                <div className="home-takeover-actions">
                  <button className="cx-secondary" onClick={() => void actions.setWatcherEnabled(true)} type="button">
                    {t("登录时打开 Codex++")}
                  </button>
                </div>
              ) : null}
            </div>
          ) : null}
        </div>
      </div>
    );
  };

  // 概览条：复用首页已在拉的用量和本地服务状态，不引入额外请求或大模块。
  // 本地服务一行小字放在「状态」标题右侧：没接入时说明在直连，点进去就是它的总览。
  const serviceRunning = Boolean(gateway?.helperRunning && gatewayInUse);
  const serviceLabel = serviceRunning
    ? `${t("本地服务")} · ${tf("端口 {0}", [gateway?.port ?? 0])}`
    : gatewayInUse ? `${t("本地服务")} · ${t("未运行")}` : `${t("本地服务")} · ${t("直连模式")}`;

  return (
    <div className="tp-page home-page">
      <CxSection
        aside={gateway ? (
          <button className="home-service-link" onClick={() => onNavigate("hub")} type="button">
            <i aria-hidden="true" className={`home-status-dot${serviceRunning ? " is-ok" : ""}`} />
            {serviceLabel}
            <ChevronRight aria-hidden="true" />
          </button>
        ) : null}
        title={t("状态")}
      >
        <div className="home-agent-grid">
          {tools.map(renderAgentCard)}
        </div>
      </CxSection>

      <CxSection
        aside={(
          <span className="home-section-aside">
            {usage.updatedAt !== null ? <span>{t("更新时间")} {new Date(usage.updatedAt).toLocaleTimeString(intlLocale())}</span> : null}
            <button className="home-service-link" onClick={() => onNavigate("gatewayUsage", "today")} type="button">
              {t("用量明细")}
              <ChevronRight aria-hidden="true" />
            </button>
          </span>
        )}
        title={t("今日")}
      >
        {usage.error ? (
          <CxBanner tone="warn" title={usage.summary ? t("刷新失败，当前显示上次读取的用量。") : t("读取失败")}
            detail={usage.error === t("读取失败") ? undefined : t(usage.error)}>
            <button className="home-refresh-btn" disabled={usage.loading} onClick={() => void usage.retry()} type="button">
              {usage.loading ? t("刷新中…") : t("重试")}
            </button>
          </CxBanner>
        ) : null}
        {usage.summary || !usage.error ? <TodayStats usage={usage.summary} /> : null}
      </CxSection>
    </div>
  );
}
