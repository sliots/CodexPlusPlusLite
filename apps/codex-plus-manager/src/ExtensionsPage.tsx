// 本地拓展与启动急救页。
import { invoke } from "@tauri-apps/api/core";
import { AppWindow, ExternalLink, Info, Loader2, PowerOff, RefreshCw, RotateCcw, Settings, Trash2 } from "lucide-react";
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { webSearchSettingsIssue, type WebSearchSettings } from "./web-search-settings";
import { extensionImages } from "./extension-ecosystem-model";
import { appConfirm } from "./app-dialog";
import { ExtensionCover, ExtensionDetailDialog, type ExtensionDetailInfo } from "./ExtensionCard";
import { AppSelect } from "./AppSelect";
import { ExtensionConfigForm } from "./extension-config-form";
import { ExtensionManagerPanel } from "./ExtensionManagerPanel";
import { TopbarActions } from "./TopbarActions";
import { localScriptState, type LocalScriptState } from "./script-market-model";
import { Menu, MenuItem } from "./ManagementPages";
import {
  builtinSettingValue,
  enhancementItem,
  isEnhancementItemMasterGated,
  managerBuiltinCards,
  managerStandaloneGroup,
  type EnhancementSettingItem,
} from "./enhancement-catalog";
import { getLanguage, t, tf } from "@/i18n";
import { CxBadge, CxBanner, CxSection, CxToolbar } from "./cx-layout";
import { Puzzle } from "lucide-react";
import * as AgentCx from "./cx-layout"; // cx-pages:agents：Agent 页面在函数内解构，避免和别的分组的具名导入重名
import type { Actions, BackendSettings, SettingsResult, UserScriptInventory } from "./app-types";
import type { ManagerExtensionPage, ManagerPageConflict } from "./extension-manager-pages";
import { isKnownRoute, localServiceRoutes, routeTitle } from "./routes";
import { AutoSaveStatus, enhancementPlatform, ToggleVisual, useEnhanceAutoSave, webSearchSettingsValidationMessage } from "./app-shared";

/// 「启动急救」页：把所有能让 Codex 恢复启动 / 恢复正常显示的开关放在一处——
/// 增强总开关（关掉后 Codex 不再注入，没法在 Codex 里再打开）、总开关关掉后仍生效的独立模式补丁、
/// 本地拓展总开关与「下次启动跳过拓展」。服务端 Web 搜索也在这里管理。
export function EnhanceScreen({
  dirty,
  form,
  onFormChange: applyForm,
  settings,
  launchPending,
  actions,
}: {
  dirty: boolean;
  form: BackendSettings;
  onFormChange: (value: BackendSettings) => void;
  settings: SettingsResult | null;
  launchPending: boolean;
  actions: Actions;
}) {
  const { CxBadge, CxBanner, CxCard, CxRow, CxSection, CxStatusIcon } = AgentCx;
  const standaloneGroup = managerStandaloneGroup();
  const standaloneCards = useMemo(() => managerBuiltinCards(managerStandaloneGroup().id, enhancementPlatform), []);
  // 说明里写了要重启 Codex 的开关：改动时记下改之前的值，页面顶部汇总成一条「重启 Codex 生效」。
  const restartItems = useMemo(() => standaloneCards
    .flatMap((card) => (card.item ? [{ key: card.item.key, title: card.item.title, description: card.item.description }] : []))
    .filter((item) => RESTART_HINT.test(t(item.description))), [standaloneCards]);
  const restartOriginal = useRef(new Map<string, unknown>());
  const [restartBusy, setRestartBusy] = useState(false);
  const [fullAccessLock, setFullAccessLock] = useState<{ locked: boolean; managed: boolean; path: string; hasBackup: boolean; template: string } | null>(null);
  const [fullAccessBusy, setFullAccessBusy] = useState(false);
  useEffect(() => {
    void invoke<{ status: string; locked?: boolean; managed?: boolean; path?: string; hasBackup?: boolean; template?: string }>("get_full_access_lock_status")
      .then((res) => {
        if (typeof res?.locked === "boolean") {
          setFullAccessLock({
            locked: res.locked,
            managed: Boolean(res.managed),
            path: res.path || "",
            hasBackup: Boolean(res.hasBackup),
            template: res.template || "",
          });
        }
      })
      .catch(() => {});
  }, []);
  const onFormChange = (next: BackendSettings) => {
    for (const item of restartItems) {
      const before = builtinSettingValue(form, item.key);
      if (before !== builtinSettingValue(next, item.key) && !restartOriginal.current.has(item.key)) restartOriginal.current.set(item.key, before);
    }
    applyForm(next);
  };
  const restartPending = restartItems.filter((item) => restartOriginal.current.has(item.key)
    && restartOriginal.current.get(item.key) !== builtinSettingValue(form, item.key));
  const restartLabels = restartPending.map((item) => t(item.title).replace(EXPERIMENTAL_TITLE, ""));
  const [, setRestartDismissed] = useState(0);
  const clearRestartPending = () => { restartOriginal.current.clear(); setRestartDismissed((value) => value + 1); };
  const autoSave = useEnhanceAutoSave(dirty, form, actions.autoSaveSettings);
  const masterEnabled = form.enhancementsEnabled;
  const masterItem = enhancementItem("enhancementsEnabled");
  const inventory = settings?.user_scripts;
  const localEnabled = inventory?.enabled !== false;
  const skipNextStart = Boolean(inventory?.skip_next_start);
  return (
    <div className="settings-page enhance-page sectioned-page cx-enhance-page">
      <div
        className="cx-enhance-bar"
        hidden={autoSave.state === "idle"}
        id="enhance-page-controls"
        style={autoSave.state === "idle" ? { display: "none" } : undefined}
      >
        <span className="cx-toolbar-spacer" />
        <span className="enhance-save-actions cx-enhance-save">
          <AutoSaveStatus state={autoSave} />
        </span>
      </div>
      <div className="sectioned-body cx-enhance-body">
      {restartLabels.length ? (
        <CxBanner
          detail={restartLabels.join(t("、"))}
          icon={<RotateCcw />}
          title={tf("{0} 项改动重启 Codex 后生效", [restartLabels.length])}
          tone="warn"
        >
          <button className="cx-secondary" onClick={clearRestartPending} type="button">{t("稍后")}</button>
          <button
            className="cx-primary"
            disabled={restartBusy || launchPending}
            onClick={() => void (async () => {
              setRestartBusy(true);
              try {
                if (await actions.restart()) clearRestartPending();
              } finally {
                setRestartBusy(false);
              }
            })()}
            type="button"
          >
            {restartBusy ? <Loader2 className="cx-dash-spin" /> : <RotateCcw />}
            {t("重启 Codex")}
          </button>
        </CxBanner>
      ) : null}
      {masterEnabled ? null : (
        <CxBanner icon={<PowerOff />} title={t("内置拓展已全部暂停")} detail={t("独立模式里的补丁仍然生效；服务配置会保留。")} tone="warn">
          <button className="cx-primary" onClick={() => onFormChange({ ...form, enhancementsEnabled: true })} type="button">{t("全部启用")}</button>
        </CxBanner>
      )}
      <CxCard>
        <div className="feature-toggle cx-enhance-moved" data-enhance-moved="codex">
          <span>
            <strong>{t("Codex 打不开或显示异常时在这里处理")}</strong>
            <small>{t("在这里管理启动选项和 Web 搜索。要单独开关某项内置拓展，请打开 Codex 侧栏的「Codex++」。")}</small>
          </span>
        </div>
      </CxCard>
      {/* 总开关和下面几组一样放进卡片：一行标题 + 说明，右侧开关。 */}
      <CxSection className="cx-feature-group" id="enhance-group-master" title={t("内置拓展")}>
        <CxCard className="cx-feature-card">
          <FeatureToggle
            checked={form.enhancementsEnabled}
            detail={t(masterItem.description)}
            onChange={(value) => onFormChange({ ...form, enhancementsEnabled: value })}
            title={t(masterItem.title)}
          />
        </CxCard>
      </CxSection>
      <FeatureGroup id="enhance-group-standalone" title={t(standaloneGroup.title)} detail={t(standaloneGroup.description ?? "")}>
        {standaloneCards.map((card) => (card.item ? (
          <EnhancementSettingControl key={card.id} item={card.item} form={form} onFormChange={onFormChange} masterEnabled={masterEnabled} />
        ) : null))}
      </FeatureGroup>
      <WebSearchSettingsPanel form={form} onFormChange={onFormChange} />
      {/* 本地拓展的整体开关立即生效（不走设置表单的自动保存），和「万物皆拓展」页的三点菜单是同一份状态。 */}
      <CxSection className="cx-feature-group" id="enhance-group-extensions" title={t("本地拓展")}>
        <CxCard className="cx-feature-card">
          <FeatureToggle
            checked={localEnabled}
            detail={t("关掉后 Codex 不再注入任何本地拓展；各拓展的启停设置不会改变")}
            disabled={!inventory}
            onChange={(value) => void actions.setUserScriptsEnabled(value)}
            title={t("启用本地拓展")}
          />
          <FeatureToggle
            checked={skipNextStart}
            detail={t("拓展导致黑屏或卡死时，下一次启动先跳过拓展；各拓展的启停设置不会改变")}
            disabled={!inventory}
            onChange={(value) => void actions.setUserScriptsSkipNextStart(value)}
            title={t("下次启动跳过拓展")}
          />
        </CxCard>
      </CxSection>
      <CxSection className="cx-feature-group" id="enhance-group-permissions" title={t("主窗口权限策略")}>
        <CxCard className="cx-feature-card">
          <FeatureToggle
            checked={Boolean(fullAccessLock?.locked)}
            detail={tf("通过写入机器级策略文件 {0} 强制锁定「完全访问权限」，防止 Codex 重启或恢复会话时回退为「帮我批准」。会影响本机所有 Codex 实例，关闭时自动还原备份。", [fullAccessLock?.path || "requirements.toml"])}
            disabled={fullAccessBusy || !fullAccessLock}
            onChange={(value) => {
              if (fullAccessBusy) return;
              void (async () => {
                if (value) {
                  const ok = await appConfirm(
                    t("开启后将写入机器级 requirements.toml，对本机所有 Codex 会话强制锁定「完全访问权限」。关闭时会自动恢复备份。确认开启吗？"),
                    { title: t("锁定完全访问权限"), confirmText: t("确认锁定"), danger: true },
                  );
                  if (!ok) return;
                }
                setFullAccessBusy(true);
                try {
                  const res = await invoke<{ status: string; message: string; locked?: boolean; managed?: boolean; path?: string; hasBackup?: boolean; template?: string }>("set_full_access_lock", { enabled: value });
                  if (typeof res?.locked === "boolean") {
                    setFullAccessLock({
                      locked: res.locked,
                      managed: Boolean(res.managed),
                      path: res.path || "",
                      hasBackup: Boolean(res.hasBackup),
                      template: res.template || "",
                    });
                  }
                  if (res?.status !== "ok") {
                    await actions.showMessage(t("锁定完全访问权限"), t(res?.message || "操作失败"), "failed");
                  }
                } catch (error) {
                  await actions.showMessage(t("锁定完全访问权限"), String(error), "failed");
                } finally {
                  setFullAccessBusy(false);
                }
              })();
            }}
            title={t("锁定完全访问权限")}
          />
        </CxCard>
      </CxSection>
      </div>
    </div>
  );
}

type BooleanSettingKey = { [K in keyof BackendSettings]-?: BackendSettings[K] extends boolean ? K : never }[keyof BackendSettings];

/// 按设置项清单渲染一个增强设置：bool 是开关卡，select 是带下拉的卡片。
/// 受总开关控制的项在增强关闭时禁用；独立模式补丁（masterGated: false）始终可改，
/// 并按总开关状态切换说明（descriptionWhenEnhancementsOn）。
function EnhancementSettingControl({
  item,
  form,
  onFormChange,
  masterEnabled,
  onToggle,
}: {
  item: EnhancementSettingItem;
  form: BackendSettings;
  onFormChange: (value: BackendSettings) => void;
  masterEnabled: boolean;
  /** 需要在写入前插入确认等步骤时覆盖默认写入。 */
  onToggle?: (value: boolean) => void;
}) {
  const disabled = isEnhancementItemMasterGated(item) && !masterEnabled;
  const detail = t(masterEnabled && item.descriptionWhenEnhancementsOn ? item.descriptionWhenEnhancementsOn : item.description);
  if (item.control === "select") {
    const key = item.key as keyof BackendSettings;
    return (
      <div className={`feature-toggle ${disabled ? "disabled" : ""}`}>
        <span>
          <strong>{t(item.title)}</strong>
          <small title={detail}>{detail}</small>
        </span>
        <AppSelect<string>
          ariaLabel={t(item.title)}
          value={String(form[key] ?? "")}
          disabled={disabled}
          onChange={(value) => onFormChange({ ...form, [key]: value })}
          options={(item.options ?? []).map((option) => ({ value: option.value, label: t(option.label) }))}
        />
      </div>
    );
  }
  const key = item.key as BooleanSettingKey;
  return (
    <FeatureToggle
      title={t(item.title)}
      detail={detail}
      checked={form[key]}
      disabled={disabled}
      onChange={onToggle ?? ((value) => onFormChange({ ...form, [key]: value }))}
    />
  );
}

export function UserScriptsScreen({ settings, codexStopped, onOpenRescue, actions, managerPages = [], managerPageConflicts = {} }: {
  settings: SettingsResult | null; onOpenRescue: () => void; actions: Actions;
  codexStopped: boolean;
  /** 当前可用的拓展管理器页面与顶替冲突：App 算好的那一份（侧栏入口、⌘K、顶替都用它），行菜单「打开面板」和冲突提示与之一致。 */
  managerPages?: ManagerExtensionPage[];
  managerPageConflicts?: Record<string, ManagerPageConflict[]>;
}) {
  const [reloading, setReloading] = useState(false);
  const reload = async () => {
    if (reloading) return;
    setReloading(true);
    try {
      await actions.reloadUserScripts();
    } finally {
      setReloading(false);
    }
  };
  const inventory = settings?.user_scripts;
  const scripts = inventory?.scripts ?? [];
  const [search, setSearch] = useState("");
  const query = search.trim().toLocaleLowerCase();
  const localEnabled = inventory?.enabled !== false;
  const skipNextStart = Boolean(inventory?.skip_next_start);
  const localScripts = query
    ? scripts.filter((script) => [
        script.name, script.key, script.package?.id, script.package?.description,
        localizedPackageText(script.package?.locales, "title", script.name),
        localizedPackageText(script.package?.locales, "description", ""),
      ].filter(Boolean).join(" ").toLocaleLowerCase().includes(query))
    : scripts;
  const enabledScripts = localScripts.filter((script) => script.enabled);
  const idleScripts = localScripts.filter((script) => !script.enabled);
  // 抢先顶替的拓展按本地列表里显示的名字说，找不到（不该发生）时退回它的页面标题。
  const overrideConflictsFor = (key: string) => (managerPageConflicts[key] ?? []).map((conflict) => {
    const winner = (inventory?.scripts ?? []).find((item) => item.key === conflict.by.key);
    return { by: winner ? localizedPackageText(winner.package?.locales, "title", winner.name) : conflict.by.title, routes: conflict.routes };
  });
  const scriptRow = (script: (typeof scripts)[number]) => (
    <ScriptRow
      key={script.key}
      iconUrl={script.package?.icon ?? ""}
      script={script}
      globalEnabled={localEnabled}
      actions={actions}
      managerPageAvailable={managerPages.some((page) => page.key === script.key)}
      overrideConflicts={overrideConflictsFor(script.key)}
    />
  );
  const switchLabel = t("启用本地拓展");
  return (
    <div className="tp-page cx-page user-scripts-page">
      <TopbarActions>
        <button
          className="cx-secondary"
          disabled={reloading || codexStopped}
          onClick={() => void reload()}
          title={codexStopped ? t("请先启动 Codex 再热重载拓展") : t("应用本地拓展及开关；旧版脚本可能需要刷新 Codex 页面")}
          type="button"
        >
          <RefreshCw className={reloading ? "animate-spin" : ""} />
          {t("热重载拓展")}
        </button>
        {/* 不常用的整体开关收进三点菜单；关着时页面顶部会有一条提示带「启用」。 */}
        <Menu label={t("更多操作")}>
          <MenuItem checked={localEnabled} disabled={!inventory} onClick={() => void actions.setUserScriptsEnabled(!localEnabled)}>{switchLabel}</MenuItem>
          <MenuItem checked={skipNextStart} disabled={!inventory} onClick={() => void actions.setUserScriptsSkipNextStart(!skipNextStart)}>{t("下次启动跳过拓展")}</MenuItem>
          {/* 这两个整体开关在「启动急救」页里也有一份（Codex 打不开时从那里一起处理）。 */}
          <MenuItem onClick={onOpenRescue}>{t("打开启动急救")}</MenuItem>
        </Menu>
      </TopbarActions>
      <CxSection
        className="ext-local-list"
        count={localScripts.length}
        title={t("本地")}
        aside={(
          <CxToolbar onQuery={setSearch} placeholder={t("搜索拓展")} query={search}>
            <button
              aria-label={t("刷新列表")}
              className="cx-icon-button"
              onClick={() => void actions.refreshUserScriptInventory()}
              title={t("刷新列表")}
              type="button"
            >
              <RefreshCw aria-hidden="true" />
            </button>
          </CxToolbar>
        )}
      >
        {/* 顶部最多一条状态提示：整体关闭优先，其次是「下次启动跳过」。 */}
        {inventory && !localEnabled ? (
          <CxBanner
            detail={t("拓展开着，但「启用本地拓展」整体开关关着，暂不注入")}
            icon={<PowerOff />}
            title={t("本地拓展已整体关闭")}
            tone="warn"
          >
            <button className="cx-secondary" onClick={() => void actions.setUserScriptsEnabled(true)} type="button">{t("启用")}</button>
          </CxBanner>
        ) : skipNextStart ? (
          <CxBanner detail={t("拓展导致黑屏或卡死时，下一次启动先跳过拓展；各拓展的启停设置不会改变")} icon={<PowerOff />} title={t("下次启动会跳过拓展")} tone="warn">
            <button className="cx-secondary" onClick={() => void actions.setUserScriptsSkipNextStart(false)} type="button">{t("取消跳过")}</button>
          </CxBanner>
        ) : null}
        <div className="ext-market-shelves">
          {enabledScripts.length ? (
            <CxSection className="ext-market-shelf" count={enabledScripts.length} title={t("已启用")}>
              <div className="ext-market-grid">{enabledScripts.map(scriptRow)}</div>
            </CxSection>
          ) : null}
          {idleScripts.length ? (
            <CxSection className="ext-market-shelf" count={idleScripts.length} title={t("未启用")}>
              <div className="ext-market-grid">{idleScripts.map(scriptRow)}</div>
            </CxSection>
          ) : null}
          {!localScripts.length ? (
            <div className="ext-market-empty" role="status">
              <span>{query ? t("没有匹配的拓展。") : t("还没有本地拓展。")}</span>{" "}
              {query ? <button className="cx-link" onClick={() => setSearch("")} type="button">{t("清除搜索")}</button>
                : null}
            </div>
          ) : null}
        </div>
      </CxSection>
    </div>
  );
}

function WebSearchSettingsPanel({ form, onFormChange }: {
  form: BackendSettings;
  onFormChange: (value: BackendSettings) => void;
}) {
  const { CxCard, CxSection } = AgentCx;
  const updateWebSearch = (patch: Partial<WebSearchSettings>) => onFormChange({
    ...form,
    webSearch: { ...form.webSearch, ...patch },
  });
  const issue = webSearchSettingsValidationMessage(webSearchSettingsIssue(form.webSearch));
  const providerKey = form.webSearch.provider === "exa" ? form.webSearch.exaApiKey : form.webSearch.tavilyApiKey;
  const providerKeyEnv = form.webSearch.provider === "exa" ? form.webSearch.exaApiKeyEnv : form.webSearch.tavilyApiKeyEnv;
  const number = (value: unknown, fallback: number, min: number, max: number) => {
    const parsed = Number(value);
    return Number.isFinite(parsed) ? Math.min(max, Math.max(min, Math.round(parsed))) : fallback;
  };
  return (
    <CxSection className="cx-feature-group" id="enhance-web-search" title={t("Web 搜索")}>
      <CxCard className="cx-feature-card">
        <FeatureToggle
          checked={form.webSearch.enabled}
          detail={t("模型请求 web_search 时，由 Codex++ 调用搜索服务并把结果回填给模型。")}
          disabled={!form.enhancementsEnabled}
          onChange={(enabled) => updateWebSearch({ enabled })}
          title={t("启用服务端 Web 搜索")}
        />
        <div className="form-row">
          <Label className="field">
            <span>{t("搜索提供商")}</span>
            <AppSelect
              ariaLabel={t("搜索提供商")}
              onChange={(provider) => updateWebSearch({ provider })}
              options={[
                { value: "exa", label: "Exa" },
                { value: "tavily", label: "Tavily" },
              ]}
              value={form.webSearch.provider}
            />
          </Label>
          <Label className="field">
            <span>{t("结果数量")}</span>
            <Input
              max={20}
              min={1}
              onChange={(event) => updateWebSearch({ resultLimit: number(event.currentTarget.value, 5, 1, 20) })}
              type="number"
              value={form.webSearch.resultLimit}
            />
          </Label>
        </div>
        <Label className="field">
          <span>API Key</span>
          <Input
            autoComplete="off"
            onChange={(event) => updateWebSearch(
              form.webSearch.provider === "exa"
                ? { exaApiKey: event.currentTarget.value }
                : { tavilyApiKey: event.currentTarget.value },
            )}
            spellCheck={false}
            type="password"
            value={providerKey}
          />
        </Label>
        <details className="enhance-service-advanced">
          <summary>{t("高级参数")}</summary>
          <div className="form-row">
            <Label className="field">
              <span>{t("API Key 环境变量")}</span>
              <Input
                onChange={(event) => updateWebSearch(
                  form.webSearch.provider === "exa"
                    ? { exaApiKeyEnv: event.currentTarget.value }
                    : { tavilyApiKeyEnv: event.currentTarget.value },
                )}
                placeholder={form.webSearch.provider === "exa" ? "EXA_API_KEY" : "TAVILY_API_KEY"}
                spellCheck={false}
                value={providerKeyEnv}
              />
            </Label>
            <Label className="field">
              <span>{t("搜索超时（秒）")}</span>
              <Input
                max={60}
                min={1}
                onChange={(event) => updateWebSearch({ timeoutSeconds: number(event.currentTarget.value, 20, 1, 60) })}
                type="number"
                value={form.webSearch.timeoutSeconds}
              />
            </Label>
            <Label className="field">
              <span>{t("最大搜索轮数")}</span>
              <Input
                max={10}
                min={1}
                onChange={(event) => updateWebSearch({ maxRounds: number(event.currentTarget.value, 3, 1, 10) })}
                type="number"
                value={form.webSearch.maxRounds}
              />
            </Label>
          </div>
        </details>
        {issue ? <p className="field-hint" role="alert">{issue}</p> : null}
        <div className="hint-line enhance-service-note">
          <Info size={14} aria-hidden="true" />
          <span>{t("仅 Chat Completions 供应商会使用此能力；Responses 原生搜索仍由上游执行。查询词会发送到所选搜索服务。")}</span>
        </div>
      </CxCard>
    </CxSection>
  );
}

// 增强页的一组开关：卡片外的小标题（分组说明收进悬停）+ 一张卡，卡里一行一项。
function FeatureGroup({ title, detail, children, id, hidden = false }: { title: string; detail: string; children: ReactNode; id?: string; hidden?: boolean }) {
  const { CxCard, CxSection } = AgentCx;
  if (hidden) return null;
  return (
    <CxSection className="cx-feature-group" id={id} title={<span title={detail || undefined}>{title}</span>}>
      <CxCard className="cx-feature-card">{children}</CxCard>
    </CxSection>
  );
}

function FeatureToggle({
  title,
  detail,
  checked,
  disabled = false,
  onChange,
}: {
  title: string;
  detail: string;
  checked: boolean;
  disabled?: boolean;
  onChange: (value: boolean) => void;
}) {
  const { CxBadge } = AgentCx;
  // 「（实验）」从标题里拿出来做成小标签；说明里写了要重启 Codex 的，标题旁加「需重启」。
  const experimental = EXPERIMENTAL_TITLE.test(title);
  const needsRestart = RESTART_HINT.test(detail);
  return (
    <label className={`feature-toggle ${disabled ? "disabled" : ""}`}>
      <input
        checked={checked}
        disabled={disabled}
        onChange={(event) => onChange(event.currentTarget.checked)}
        type="checkbox"
      />
      <span>
        <strong>
          {experimental ? title.replace(EXPERIMENTAL_TITLE, "") : title}
          {experimental ? <CxBadge tone="warn">{t("实验")}</CxBadge> : null}
          {needsRestart ? <CxBadge>{t("需重启")}</CxBadge> : null}
        </strong>
        <small title={detail}>{detail}</small>
      </span>
      <ToggleVisual />
    </label>
  );
}

const EXPERIMENTAL_TITLE = /\s*(?:（实验性?）|\(experimental\))$/i;
const RESTART_HINT = /重启 ?Codex|重新启动 ?Codex|下次启动 ?Codex|restart(?:ing)? Codex|relaunch/i;

function localScriptStateLabel(state: LocalScriptState): { label: string; hint: string } {
  switch (state) {
    case "off":
      return { label: t("已关闭"), hint: t("该拓展已关闭，不会注入 Codex") };
    case "globalOff":
      return { label: t("整体已关闭"), hint: t("拓展开着，但「启用本地拓展」整体开关关着，暂不注入") };
    case "loaded":
      return { label: t("已加载"), hint: t("已在 Codex 里运行") };
    case "loading":
      return { label: t("加载中"), hint: t("正在 Codex 里加载") };
    case "failed":
      return { label: t("加载失败"), hint: t("拓展在 Codex 里运行出错") };
    case "unknown":
      return { label: t("状态待确认"), hint: t("请检查实际效果") };
    case "notLoaded":
      return { label: t("未加载"), hint: t("Codex 未运行或尚未热重载拓展") };
  }
}

/// 拓展包 locale/<语言>.json 里的本地化名称与描述：先找当前界面语言，再找 en，最后用清单原值。
function localizedPackageText(
  locales: Record<string, { title?: string | null; description?: string | null }> | undefined,
  field: "title" | "description",
  fallback: string,
): string {
  if (!locales) return fallback;
  for (const lang of [getLanguage(), "en"]) {
    const hit = Object.keys(locales).find((key) => key.toLowerCase() === lang || key.toLowerCase().startsWith(`${lang}-`));
    const value = hit ? locales[hit]?.[field] : null;
    if (typeof value === "string" && value.trim()) return value;
  }
  return fallback;
}

/// 清单 manager.replaces 里的路由 id 换成界面上的页面名（不认得的照原样）；
/// 本地服务的几个页签带上「本地服务」，免得「设置」「路由」看不出是哪一页。
function managerRouteLabel(id: string): string {
  if (!isKnownRoute(id)) return id;
  return localServiceRoutes.includes(id) ? `${t("本地服务")} · ${routeTitle(id)}` : routeTitle(id);
}

/// 本地脚本一行：名称 / 来源 / 开关 + 状态 / 操作。
/// 以前「启用 / 关闭」和 loaded / disabled 各占一列、还另有启用按钮，三处说同一件事（#2781）；
/// 现在开关直接放进状态列，状态只补充开关之外的信息（是否真正加载、失败原因）。
function ScriptRow({ iconUrl = "", script, globalEnabled, actions, managerPageAvailable = false, overrideConflicts = [] }: {
  iconUrl?: string; script: NonNullable<UserScriptInventory["scripts"]>[number]; globalEnabled: boolean; actions: Actions;
  /** 这个拓展的管理器页面当前可用（启用中、清单无误、总开关开着；和侧栏入口同一个判断）。 */
  managerPageAvailable?: boolean;
  /** 声明了顶替、但被先声明的拓展抢先的管理器页面：`by` 是抢先那个拓展的名字。 */
  overrideConflicts?: Array<{ by: string; routes: string[] }>;
}) {
  const enabled = script.enabled;
  const isPackage = script.kind === "package";
  const version = script.package?.version || script.version || "";
  const sourceKind = isPackage ? t("拓展包") : script.source === "builtin" ? t("内置") : t("用户");
  const source = isPackage ? tf("拓展包 · {0}", [version || t("未知版本")]) : sourceKind;
  // 拓展包是文件夹：后端整个移进废纸篓（可找回，#2919），单文件脚本直接删除。
  const canDelete = script.source === "user";
  const state = localScriptState(script, globalEnabled);
  const { label, hint } = localScriptStateLabel(state);
  const failure = script.error;
  const stateHint = state === "failed" && failure ? `${hint}\n${failure}` : hint;
  const configSchema = script.package?.configSchema ?? [];
  // 拓展自己的设置页（settings.page）优先，没有时用按清单 config 生成的通用表单。
  const settingsPage = !!script.package?.settingsPage;
  const hasSettings = settingsPage || configSchema.length > 0;
  const [configOpen, setConfigOpen] = useState(false);
  // 拓展自己的管理器面板（manager.page）：和侧栏入口、顶替同一个条件才能打开（启用中、清单无误）。
  // 拓展在 Codex 页面里运行出错（script.error）不影响它的面板，两处不会一个有一个没有。
  const managerPage = enabled && managerPageAvailable ? script.package?.managerPage ?? null : null;
  const [panelOpen, setPanelOpen] = useState(false);
  const [iconFailed, setIconFailed] = useState(false);
  const [detailOpen, setDetailOpen] = useState(false);
  useEffect(() => { setIconFailed(false); }, [iconUrl]);
  const displayName = localizedPackageText(script.package?.locales, "title", script.name);
  const displayDescription = localizedPackageText(script.package?.locales, "description", script.package?.description ?? "");
  // 拓展声明的能力，排成一行小标签；警示类（资源超限、顶替管理器页面被别的拓展抢先）用警告色。
  const pkg = script.package;
  const joined = (parts: unknown[]) => parts.filter((part): part is string => typeof part === "string" && part !== "").join("、");
  // badge：警示类标签在标题旁显示的文字（没给时就是 text）。
  type CapabilityTag = { text: string; tone?: "warn"; title?: string; badge?: string };
  const capabilityCandidates: Array<CapabilityTag | null> = [
    pkg?.hookEvents?.length ? { text: tf("Codex 钩子：{0}", [pkg.hookEvents.join("、")]) } : null,
    pkg?.tools?.length ? { text: tf("模型工具：{0}", [pkg.tools.join("、")]) } : null,
    pkg?.backend ? { text: t("常驻后台") } : null,
    pkg?.services?.length ? { text: tf("提供服务：{0}", [pkg.services.join("、")]) } : null,
    pkg?.providers?.length ? { text: tf("模型供应商：{0}", [pkg.providers.map((provider) => provider.name || provider.id).join("、")]) } : null,
    pkg?.toolPipeline && (pkg.toolPipeline.preExecute || pkg.toolPipeline.execute || pkg.toolPipeline.postExecute)
      ? { text: tf("工具管道：{0}", [joined([pkg.toolPipeline.preExecute && t("改参数"), pkg.toolPipeline.execute && t("代为执行"), pkg.toolPipeline.postExecute && t("改结果")])]) }
      : null,
    pkg?.gatewayRequest || pkg?.gatewayResponse || pkg?.gatewayError
      ? { text: tf("网关中间件：{0}", [joined([!!pkg.gatewayRequest && t("请求"), !!pkg.gatewayResponse && t("响应流"), !!pkg.gatewayError && t("失败重试")])]) }
      : null,
    pkg?.codex?.skills?.length ? { text: tf("技能：{0}", [pkg.codex.skills.join("、")]) } : null,
    pkg?.codex?.agents?.length ? { text: tf("子 agent：{0}", [pkg.codex.agents.join("、")]) } : null,
    pkg?.codex?.mcpServers?.length ? { text: tf("MCP 服务器：{0}", [pkg.codex.mcpServers.join("、")]) } : null,
    pkg?.codex?.instructions ? { text: t("全局指令") } : null,
    pkg?.codex?.prompts?.length || pkg?.codex?.resources?.length
      ? { text: tf("提示词 / 资源：{0}", [[...(pkg.codex.prompts ?? []), ...(pkg.codex.resources ?? [])].join("、")]) }
      : null,
    pkg?.schedules?.length ? { text: tf("定时任务：{0}", [pkg.schedules.map((item) => item.at ? `${item.method} ${item.at}` : tf("{0} 每 {1} 分钟", [item.method, String(item.everyMinutes ?? "")])).join("、")]) } : null,
    pkg?.http ? { text: tf("HTTP 路由：/ext/{0}/", [pkg.id]) } : null,
    pkg?.launch?.before || pkg?.launch?.after || pkg?.launch?.args?.length
      ? { text: tf("启动前后：{0}", [joined([!!pkg.launch.before && t("启动前脚本"), !!pkg.launch.after && t("退出后脚本"), !!pkg.launch.args?.length && tf("启动参数 {0}", [pkg.launch.args.join(" ")])])]) }
      : null,
    pkg?.preload?.scripts ? { text: t("页面最早期脚本") } : null,
    pkg?.gatewayReplaces?.length ? { text: tf("关掉内置网关环节：{0}", [pkg.gatewayReplaces.join("、")]) } : null,
    pkg?.replaces?.length ? { text: tf("顶替内置拓展：{0}", [pkg.replaces.join("、")]) } : null,
    pkg?.managerPage?.replaces?.length ? { text: tf("顶替管理器页面：{0}", [pkg.managerPage.replaces.map(managerRouteLabel).join("、")]) } : null,
    pkg?.routes?.length ? { text: tf("数据路由：{0}", [pkg.routes.join("、")]) } : null,
    pkg?.skippedAssets?.length
      ? { text: tf("资源超出大小上限未加载：{0}", [pkg.skippedAssets.join("、")]), tone: "warn" as const, title: pkg.skippedAssets.join("\n"), badge: t("资源超限") }
      : null,
    // 非阻塞兼容性提示：脚本照常加载，只在这里说明可能影响页面稳定性的行为。
    script.compatWarning
      ? { text: t(script.compatWarning), tone: "warn" as const, title: t(script.compatWarning), badge: t("兼容性提示") }
      : null,
    // 两个拓展顶替同一页时先声明的生效：这里说清哪一页没顶替上、被谁抢先。
    ...overrideConflicts.map((conflict) => ({
      text: tf("顶替「{0}」未生效：已被「{1}」顶替", [conflict.routes.map(managerRouteLabel).join("、"), conflict.by]),
      tone: "warn" as const,
    })),
  ];
  const capabilityTags = capabilityCandidates.filter((tag): tag is CapabilityTag => tag !== null);
  // 一行只放一句说明：有描述用描述，没有就列能力；完整的能力清单放进悬停。警示类能力单独打橙色标签。
  const plainTags = capabilityTags.filter((tag) => tag.tone !== "warn");
  const warnTags = capabilityTags.filter((tag) => tag.tone === "warn");
  const detailText = displayDescription || plainTags.map((tag) => tag.text).join(" · ");
  const detailHover = [displayDescription, ...plainTags.map((tag) => tag.text)].filter(Boolean).join("\n");
  // 状态点：已加载 = 绿，加载失败 = 红，整体关闭 / 未加载 = 橙，关着 = 灰。
  const stateTone = state === "loaded" ? "ok" : state === "failed" ? "danger" : state === "off" ? "off" : "warn";
  // 开关本身已经说明「开 / 关」，状态文字只在开关之外还有话说时显示（未加载、失败、整体关闭）。
  const quietState = state === "loaded" || state === "off";
  const expanded = Boolean((panelOpen && managerPage) || (configOpen && hasSettings));
  const resolvedIcon = iconUrl && !iconFailed ? iconUrl : "";
  const localDetail: ExtensionDetailInfo | null = detailOpen ? {
    name: displayName,
    subtitle: [source, label].filter(Boolean).join(" · "),
    icon: resolvedIcon || undefined,
    images: extensionImages(script.package),
    readmeKey: script.package?.readme ? script.key : undefined,
    badges: (
      <>
        <CxBadge>{source}</CxBadge>
        {warnTags.map((tag) => <CxBadge key={tag.text} title={tag.title ?? tag.text} tone="warn">{tag.badge ?? tag.text}</CxBadge>)}
      </>
    ),
    description: displayDescription || detailText || t("暂无描述。"),
    metadata: [
      { label: t("状态"), value: stateHint ? `${label} — ${stateHint}` : label },
      { label: t("标识"), value: script.package?.id || script.key },
      { label: t("作者"), value: script.package?.author || "" },
      { label: t("版本"), value: script.package?.version || script.version || "" },
      { label: t("能力声明"), value: plainTags.length ? plainTags.map((tag) => tag.text).join("、") : "" },
      { label: t("主页"), value: script.homepage ? <button className="ext-detail-repo-link" onClick={() => void actions.openExternalUrl(script.homepage!)} type="button">{script.homepage}<ExternalLink size={12} /></button> : "" },
    ],
    actions: (
      <>
        {hasSettings ? (
          <button className="cx-secondary" onClick={() => { setDetailOpen(false); setConfigOpen((open) => !open); }} type="button">
            <Settings aria-hidden="true" />{configOpen ? t("收起设置") : t("设置")}
          </button>
        ) : null}
        {managerPage ? (
          <button className="cx-secondary" onClick={() => { setDetailOpen(false); setPanelOpen((open) => !open); }} type="button">
            <AppWindow aria-hidden="true" />{panelOpen ? t("收起面板") : t("打开面板")}
          </button>
        ) : null}
        {canDelete ? (
          <button className="cx-secondary plugin-market-uninstall" onClick={() => { setDetailOpen(false); void actions.deleteUserScript(script.key); }} type="button">
            <Trash2 aria-hidden="true" />{t("删除")}
          </button>
        ) : null}
        <button className="cx-primary" onClick={() => { setDetailOpen(false); void actions.setUserScriptEnabled(script.key, !enabled); }} type="button">
          {enabled ? t("关闭该拓展") : t("启用该拓展")}
        </button>
      </>
    ),
  } : null;
  const localSub = script.package?.id || script.key;
  const originLabel = script.source === "builtin" ? t("官方") : script.source === "user" ? t("用户") : "";
  const localFootMeta = [!quietState ? label : "", version ? `v${version}` : "", originLabel].filter(Boolean).join(" · ");
  return (
    <div className="ext-market-row-wrap" data-expanded={expanded || undefined}>
    <div className="ext-market-row ext-local-row ext-cover-card" data-muted={!enabled || undefined}>
      <button
        aria-label={tf("查看拓展 {0} 的详情", [displayName])}
        className="ext-market-row-main"
        onClick={() => setDetailOpen(true)}
        title={detailHover || undefined}
        type="button"
      >
        <ExtensionCover
          preview={script.package?.preview}
          badge={
            state === "failed"
              ? <CxBadge tone="danger">{label}</CxBadge>
              : !quietState
                ? <CxBadge tone="warn">{label}</CxBadge>
                : <CxBadge>{sourceKind}</CxBadge>
          }
          name={displayName}
          seed={script.package?.id || script.key || displayName}
          subtitle={localSub}
        />
        <span className="ext-cover-body">
          <span className="ext-cover-head">
            <span aria-hidden="true" className="ext-local-icon-shell">
              <span className="ext-market-icon">
                {resolvedIcon ? (
                  <img alt="" className="ext-row-avatar" decoding="async" loading="lazy" onError={() => setIconFailed(true)} referrerPolicy="no-referrer" src={resolvedIcon} />
                ) : (
                  <Puzzle />
                )}
              </span>
              <i className="ext-local-status-dot" data-tone={stateTone} />
            </span>
            <span className="ext-market-row-text">
              <span className="ext-market-row-title">
                <strong title={displayName}>{displayName}</strong>
              </span>
              {warnTags.length ? (
                <span className="ext-market-row-badges">
                  {warnTags.map((tag) => <CxBadge key={tag.text} title={tag.title ?? tag.text} tone="warn">{tag.badge ?? tag.text}</CxBadge>)}
                </span>
              ) : null}
            </span>
          </span>
          <span className="ext-market-row-description" title={detailHover || undefined}>
            {detailText || t("暂无描述。")}
          </span>
        </span>
      </button>
      <div className="ext-market-row-controls">
        <span className="ext-cover-meta" title={stateHint || localFootMeta}>
          <span className="user-script-state-label" data-state={state} hidden={quietState || undefined} title={stateHint}>{label}</span>
          {quietState ? localFootMeta : null}
        </span>
        <span className="ext-cover-actions">
          {hasSettings ? (
            <button
              type="button"
              className="mg-icon-button"
              title={configOpen ? t("收起设置") : t("设置")}
              aria-label={tf("{0} 设置", [displayName])}
              aria-expanded={configOpen}
              data-active={configOpen || undefined}
              onClick={() => setConfigOpen((open) => !open)}
            >
              <Settings size={16} />
            </button>
          ) : null}
          <label className="relay-bare-switch" title={enabled ? t("关闭该拓展") : t("启用该拓展")}>
            <input
              aria-label={tf("启用 {0}", [script.name])}
              checked={enabled}
              onChange={() => void actions.setUserScriptEnabled(script.key, !enabled)}
              type="checkbox"
            />
            <ToggleVisual />
          </label>
          {canDelete || managerPage ? (
            <span className="ext-market-row-more">
              <Menu label={tf("{0} 的更多操作", [displayName])}>
                {managerPage ? (
                  <MenuItem onClick={() => setPanelOpen((open) => !open)}>
                    <span className="user-script-menu-item"><AppWindow className="h-4 w-4" />{panelOpen ? t("收起面板") : t("打开面板")}</span>
                  </MenuItem>
                ) : null}
                {canDelete ? (
                  <MenuItem danger onClick={() => void actions.deleteUserScript(script.key)}>
                    <span className="user-script-menu-item"><Trash2 className="h-4 w-4" />{t("删除")}</span>
                  </MenuItem>
                ) : null}
              </Menu>
            </span>
          ) : null}
        </span>
      </div>
    </div>
    <ExtensionDetailDialog detail={localDetail} onClose={() => setDetailOpen(false)} />
    {panelOpen && managerPage ? (
      <div className="cx-row-expand"><ExtensionManagerPanel
        scriptKey={script.key}
        config={script.package?.config ?? {}}
        onSaveConfig={(values) => actions.setExtensionConfig(script.key, values, { merge: true })}
        onToast={(message) => actions.showExtensionNotice(managerPage.title || displayName, message)}
        // 行内展开和整页打开是同一个面板：清单声明的只读数据、跳转都要能用（只声明 page 的拓展只有这一个入口）。
        dataSources={managerPage.data ?? []}
        onNavigate={actions.navigateFromExtension}
      /></div>
    ) : null}
    {configOpen && settingsPage ? (
      <div className="cx-row-expand"><ExtensionManagerPanel
        kind="settings"
        scriptKey={script.key}
        config={script.package?.config ?? {}}
        onSaveConfig={(values) => actions.setExtensionConfig(script.key, values, { silent: true, merge: true })}
        onToast={(message) => actions.showExtensionNotice(displayName, message)}
      /></div>
    ) : null}
    {configOpen && !settingsPage && configSchema.length ? (
      <div className="cx-row-expand"><ExtensionConfigForm
        partial
        fields={configSchema}
        values={script.package?.config ?? {}}
        onCancel={() => setConfigOpen(false)}
        onSave={async (values) => {
          if (await actions.setExtensionConfig(script.key, values, { merge: true })) setConfigOpen(false);
        }}
      /></div>
    ) : null}
    </div>
  );
}
