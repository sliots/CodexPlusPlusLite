// 管理器的路由表：页面 id、侧栏分组、按模式过滤、页面标题与说明。
import {
  Cable,
  BookOpen,
  LifeBuoy,
  LayoutDashboard,
  House,
  List,
  FileCode2,
  Network,
  ScrollText,
  Settings,
  Store,
  Trash2,
  AppWindow,
  Server,
  Waypoints,
  Plug,
  Split,
  BarChart3,
  MessagesSquare,
  SlidersHorizontal,
  type LucideIcon,
} from "lucide-react";
import type { GatewayTab } from "./GatewayPage";
import { agentTabGroups, agentTarget } from "./page-groups";
import type { RouteAlias } from "./route-aliases";
import { t } from "@/i18n";

/** 左侧 Agent 切换栏的工具标识。后端 `list_tools` 返回同名字符串。 */
export type ToolId = string;

export type Route = "home" | "relay" | "requestLog" | "sessions" | "context" | "skills" | "prompts" | "enhance" | "userScripts" | "pluginMarket" | "agentCache" | "hub" | "gateway" | "gatewayProviders" | "gatewayRouting" | "gatewayUsage" | "gatewaySettings" | "settings" | "agentSettings" | "extension";
/** 进来的路由可以是旧 id（见 route-aliases.ts），由 `navigate` 换成现在的页面。 */
export type RouteTarget = Route | RouteAlias;
export const isKnownRoute = (target: string): target is Route => routes.some((item) => item.id === target);

/** Codex 工作区和全局页面的导航归属。 */
export const routes: Array<{ id: Route; label: string; icon: LucideIcon; tool?: string; tools?: readonly string[] }> = [
  // 首页展示 Codex 启动台和工作台状态。
  { id: "home", get label() { return t("首页"); }, icon: House },
  // 「Codex 连接」：连接方式（经网关 / 直连）+ 直连供应商 + 高级；原「旧版供应商配置」「旧版代理设置」合成这一页。
  { id: "relay", get label() { return t("连接与供应商"); }, icon: Cable, tool: "codex" },
  // Codex 的会话、MCP 和 Skills。
  { id: "sessions", get label() { return t("会话"); }, icon: MessagesSquare },
  { id: "context", label: "MCP", icon: Network },
  { id: "skills", label: "Skills", icon: BookOpen },
  { id: "prompts", get label() { return t("提示词"); }, icon: ScrollText },
  // 启动急救：增强总开关、独立模式补丁、本地拓展总开关、下次启动跳过拓展都在这一页。
  { id: "enhance", get label() { return t("启动急救"); }, icon: LifeBuoy, tool: "codex" },
  // Codex 本地拓展。
  { id: "userScripts", get label() { return t("万物皆拓展"); }, icon: FileCode2, tool: "codex" },
  // Codex 官方插件目录（和 Codex++ 自己的「万物皆拓展」是两回事）。
  { id: "pluginMarket", get label() { return t("Codex 插件"); }, icon: Store, tool: "codex" },
  // 只管理 Codex 和 Codex++ 的缓存。
  { id: "agentCache", get label() { return t("AI Agent 缓存清理"); }, icon: Trash2 },
  // 总览独立在主侧栏入口（实时拓扑与最近请求）；本地服务页内保留两个页签（服务与接入、路由，见 localServiceRoutes）。
  // 供应商在 Codex 的连接页管理。保留旧路由以兼容拓展和旧链接。
  { id: "hub", get label() { return t("本地服务总览"); }, icon: LayoutDashboard },
  { id: "gatewayProviders", get label() { return t("共享供应商"); }, icon: Server },
  { id: "gateway", get label() { return t("服务与接入"); }, icon: Plug },
  { id: "gatewayRouting", get label() { return t("路由"); }, icon: Split },
  { id: "gatewayUsage", get label() { return t("用量"); }, icon: BarChart3 },
  { id: "gatewaySettings", get label() { return t("设置"); }, icon: SlidersHorizontal },
  // 和侧栏底部齿轮同名；页面标题按选中的分类显示（通用、配置文件…）。
  { id: "settings", get label() { return t("设置"); }, icon: Settings },
  // Agent 专属设置：目前只有 Codex 有专属选项（启动参数等）。
  { id: "agentSettings", get label() { return t("Codex 设置"); }, icon: Settings, tool: "codex" },
  { id: "requestLog", get label() { return t("请求日志"); }, icon: List },
  // 拓展贡献的管理器页面（codexpp.json 的 manager.nav）：侧栏入口按拓展列出，这里只是它们共用的路由。
  { id: "extension", get label() { return t("拓展页面"); }, icon: AppWindow },
];

/**
 * Agent 的页面分组：侧栏只列 Agent，点开后它的全部页面都在内容区顶部的页签里，分组之间用细线隔开。
 * 每个页面仍按 `routes` 里的 `tool` 归属过滤；只有一个页面的 Agent 不显示页签。
 */
export const navigationSections: Array<{ id: string; routes: Route[] }> = [
  // Agent 不再有概览页：「连接与供应商」排第一，直连模式的老用户每天在这里切供应商，想改用网关也从这里开始。
  // Codex 的启动 / 重启并挂载在侧栏 Codex 行的播放键上，用量在「用量」页，调试连接状态在设置里。
  { id: "providers", routes: ["relay"] },
  { id: "enhance", routes: ["enhance", "pluginMarket", "userScripts"] },
  // Codex 设置（含安装维护）在齿轮的设置模式里，不再占 Agent 的页签。
];
export const routeTool = (routeId: Route) => routes.find((candidate) => candidate.id === routeId)?.tool;
/** 某个 Agent 能看到的全部页面，按页签顺序。 */
export const agentRoutes = (toolId: ToolId) => agentTabGroups(navigationSections, routeTool, toolId).flatMap((entry) => entry.routes);
/** 每个 Agent 上次打开的页面：在侧栏点 Agent 时回到那里。 */
export const lastAgentRoute = new Map<string, Route>();

/**
 * 与具体 Agent 无关的应用级页面：网关、工具、关于、整体设置。打开它们时侧栏里没有 Agent 处于选中态。
 */
export const globalNavigationRoutes: Route[] = ["home", "extension", "hub", "gatewayProviders", "gateway", "gatewayRouting", "gatewayUsage", "gatewaySettings", "requestLog", "sessions", "context", "skills", "prompts", "agentCache", "settings"];
/** 本地服务的几页：⌘K 里的顺序（供应商在各 Agent 页管理，服务设置已并入「服务与接入」）。 */
// 「用量」并进全局管理：统计（gatewayUsage）与请求日志（requestLog）是同一页的两个页签。
export const gatewayNavigationRoutes: Route[] = ["gateway", "gatewayRouting"];
/** ⌘K「全局管理」分组：用量、会话、MCP、Skills。万物皆拓展按 Agent 拆开，在各 Agent 的页面里。 */
export const managementNavigationRoutes: Route[] = ["gatewayUsage", "sessions", "context", "skills", "prompts"];
/** 侧栏里同一个入口的别名路由：请求日志是「用量」页的第二个页签。 */
export const navAliasRoute: Partial<Record<Route, Route>> = { requestLog: "gatewayUsage" };
/** 网关的各个页签由侧栏直接选中，页内不再显示标签条。 */
export const gatewayTabByRoute: Partial<Record<Route, GatewayTab>> = {
  gateway: "agents",
  gatewayProviders: "providers",
  gatewayRouting: "routing",
  gatewayUsage: "usage",
  gatewaySettings: "gateway",
};
export const gatewayRouteByTab = Object.fromEntries(Object.entries(gatewayTabByRoute).map(([route, tab]) => [tab, route])) as Record<GatewayTab, Route>;
/**
 * 每个 Agent 在侧栏里的落脚页：点 Agent 名字先到这里。
 */
export const agentHomeRoute: Record<string, Route> = {
  codex: "relay",
};
export const agentEntryRoute = (toolId: ToolId) => agentTarget(agentRoutes(toolId), lastAgentRoute.get(toolId), agentHomeRoute[toolId] ?? "relay");

/** 进入设置模式的路由：侧栏切成设置目录。 */
export const settingsModeRoutes = new Set<Route>(["settings", "agentSettings", "agentCache"]);
/** 「本地服务」一页的两个页签（服务与接入、路由），侧栏里只有一个「本地服务」入口；旧的设置路由也算这一页。 */
export const localServiceRoutes: Route[] = ["gateway", "gatewayRouting"];
export const isLocalServiceRoute = (route: Route) => route === "gatewaySettings" || localServiceRoutes.includes(route);
/** 「工具与提示词」一页：三个胶囊切换（MCP / Skills / 提示词）。万物皆拓展在各 Agent 的页签里，不放在这里。 */
export const customizeRoutes: Route[] = ["context", "skills", "prompts"];

export function routeTitle(route: Route) {
  return routes.find((item) => item.id === route)?.label ?? t("首页");
}

/** 页面副标题。 */
export function routeSubtitle(route: Route) {
  const subtitles: Record<Route, string> = {
    home: t("Codex 启动台、本地服务与今日状态概览"),
    relay: t("管理 API 供应商、协议、Key 与配置文件"),
    requestLog: t("查看 Codex 请求的状态、模型、重试、token 用量与缓存命中"),
    sessions: t("查看、删除、归档和修复 Codex 本地会话"),
    context: t("管理 Codex 的 MCP 服务器"),
    prompts: t("管理 Codex 的全局提示词预设"),
    skills: t("从 GitHub 仓库安装 Skill，启用到 Codex"),
    enhance: t("管理启动选项、独立模式补丁、Web 搜索和本地拓展"),
    userScripts: t("管理本地拓展，查看运行状态和配置"),
    pluginMarket: t("Codex 官方插件目录：检索插件，按需下载并安装到 Codex"),
    agentCache: t("扫描 Codex 与 Codex++ 的已知缓存目录，由你选择清理项目。"),
    hub: t("查看 Codex 的接入状态、请求路由和供应商健康状况"),
    gateway: t("管理 Codex 的本地服务连接和默认模型"),
    gatewayProviders: t("管理本地服务的供应商、密钥轮换、故障切换和协议转换"),
    gatewayRouting: t("多家都有的模型怎么分、你建的组怎么走：路由方式、会话固定、出错换谁"),
    gatewayUsage: t("按供应商与模型查看 Codex 的 token 用量、缓存与费用"),
    gatewaySettings: t("本地服务的监听地址、Key 轮换方式与退出时的恢复策略"),
    settings: t("主题、配置文件与日志诊断"),
    agentSettings: t("Codex 专属设置"),
    extension: t("由拓展提供的页面"),
  };
  return subtitles[route];
}
