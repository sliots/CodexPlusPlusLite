  /**
   * 原生悬浮侧栏开合用的弹簧（motion 的 spring，bounce 0.1）按同一条曲线采样成 linear()；
   * 原生打开 0.3s、收起 0.2s，卡片淡入淡出，同时横移 1.5 个 --spacing。
   */
  const codexPlusSidebarPeekEase = "linear(0, 0.07, 0.218, 0.383, 0.537, 0.666, 0.768, 0.844, 0.899, 0.937, 0.962, 0.979, 0.989, 0.995, 0.999, 1 75%, 1)";
  const codexPlusHideIdleSidebarIcons = typeof window === "undefined" || window.__CODEX_PLUS_SIDEBAR_SCROLL_OPTIMIZATION__ !== false;

  /**
   * 装上 / 换掉样式表。版本 = 手写版本号前缀 + 样式全文的哈希：改了任何 CSS，重新注入（不刷新页面）时
   * 都会换成新样式表。以前只比手写版本号，改样式忘了 +1 时新 JS 配旧样式，新界面全没样式。
   * 样式全文与哈希每次注入只算一次（挂在函数上）：installStyle 在每轮轻量扫描里都会调。
   */
  function installStyle() {
    if (!installStyle.sheet) {
      const text = `
      html[${codexPlusVirtualAccountAttribute}] ${codexPlusHomeModeToggleSelector},
      html[${codexPlusVirtualAccountAttribute}] [${codexPlusTemporaryChatAttribute}] { display: none !important; }
      .${actionGroupClass} {
        position: absolute;
        right: var(--codex-session-actions-right, 28px);
        top: 50%;
        transform: translateY(-50%);
        z-index: 20;
        opacity: 0;
        pointer-events: none;
        display: inline-flex;
        align-items: center;
        gap: 2px;
        background: transparent;
      }
      .${actionButtonClass} {
        flex: 0 0 auto;
        -webkit-app-region: no-drag;
      }
      /* 外观优先套用同一行原生「置顶 / 归档」按钮的类名与 data-* 属性（见
         90-action-groups.js 的 syncNativeSessionActionStyle），套上后带
         data-codex-native-style，下面这组兜底规则就不再生效。兜底按 Codex 原生
         secondary / transparent / 3xs 图标按钮复刻：20px 方形、14px 图标、
         默认三级文字色，悬停只提亮颜色、不铺底色。 */
      .${actionButtonClass}:not([data-codex-native-style]) {
        position: relative;
        width: var(--control-size-4xs, 20px);
        height: var(--control-size-4xs, 20px);
        display: inline-flex;
        align-items: center;
        justify-content: center;
        border: 0;
        border-radius: var(--control-radius-sm, var(--radius-sm, 6px));
        background: transparent;
        color: var(--color-text-secondary-ghost, var(--color-text-tertiary, var(--color-token-text-tertiary, var(--codex-plus-text-tertiary, rgba(255,255,255,.5)))));
        font: inherit;
        padding: 0;
        cursor: default;
        text-align: center;
        transition: color var(--transition-duration-basic, .15s) var(--transition-ease-basic, ease);
      }
      .${actionButtonClass}:not([data-codex-native-style]) svg {
        display: block;
        width: var(--control-icon-size-xs, 14px);
        height: var(--control-icon-size-xs, 14px);
      }
      .codex-session-action-inner {
        display: flex;
        align-items: center;
        justify-content: center;
        width: 100%;
        height: 100%;
        pointer-events: none;
      }
      [data-codex-plus-ext="side-chat-save"] > .codex-plus-side-chat-save-spinner {
        display: inline-block;
        width: 12px;
        height: 12px;
        box-sizing: border-box;
        border: 1.5px solid currentColor;
        border-right-color: transparent;
        border-radius: 50%;
        margin-inline-start: 4px;
        vertical-align: -1px;
        animation: codex-plus-side-chat-save-spin .8s linear infinite;
      }
      @keyframes codex-plus-side-chat-save-spin { to { transform: rotate(360deg); } }
      .${actionButtonClass}:not([data-codex-native-style]):hover,
      .${actionButtonClass}:not([data-codex-native-style]):focus-visible,
      .${actionButtonClass}:not([data-codex-native-style])[aria-expanded="true"] {
        background: transparent;
        color: var(--color-text-secondary-ghost-hover, var(--color-text, var(--color-token-text-primary, #f4f4f5)));
        outline: none;
      }
      .${moreMenuClass} {
        position: fixed;
        z-index: 2147483201;
        min-width: 104px;
        border: 1px solid var(--codex-plus-border);
        border-radius: var(--border-radius-lg, 8px);
        background: var(--codex-plus-bg-elevated);
        color: var(--codex-plus-text);
        box-shadow: var(--ui-menu-shadow, var(--shadow-300, 0 8px 24px rgba(0,0,0,.16)));
        padding: 4px;
      }
      .${moreMenuClass}[hidden] { display: none !important; }
      .${moreMenuClass}.codex-session-more-menu-open-up {
        transform: translateY(calc(-100% - 34px));
      }
      .codex-session-more-menu-item {
        width: 100%;
        border: 0;
        border-radius: var(--border-radius-sm, 6px);
        background: transparent;
        color: inherit;
        cursor: default;
        display: flex;
        align-items: center;
        gap: 8px;
        font: inherit;
        font-size: 13px;
        line-height: 18px;
        padding: 6px 8px;
        text-align: left;
      }
      .codex-session-more-menu-item:hover,
      .codex-session-more-menu-item:focus-visible {
        background: var(--codex-plus-bg-hover);
        outline: none;
      }
      .codex-session-more-menu-icon {
        width: 16px;
        text-align: center;
      }
      .${threadIdBadgeClass} {
        flex: 0 0 auto;
        display: inline-flex;
        align-items: center;
        max-width: 152px;
        margin-right: 8px;
        color: var(--text-secondary, var(--color-token-text-secondary, var(--codex-plus-text-secondary, rgba(142,142,160,.95))));
        font: 11px/1.1 ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, "Liberation Mono", monospace;
        letter-spacing: .01em;
        opacity: .9;
        white-space: nowrap;
        user-select: text;
      }
      ${selectors.sidebarThread} [data-codex-thread-id-badge-wrap="true"] {
        display: inline-flex;
        align-items: center;
        min-width: 0;
        max-width: 100%;
      }
      ${selectors.sidebarThread} [data-codex-thread-id-badge-wrap="true"] ${selectors.threadTitle},
      ${selectors.sidebarThread} [data-codex-thread-id-badge-wrap="true"] .truncate.select-none,
      ${selectors.sidebarThread} [data-codex-thread-id-badge-wrap="true"] .truncate.text-base {
        min-width: 0;
      }
      .codex-archive-row-button {
        border: 1px solid var(--color-token-border-light, var(--color-token-border-default, rgba(0,0,0,.12)));
        border-radius: var(--border-radius-sm, 6px);
        background: var(--color-token-bg-secondary, transparent);
        color: var(--color-token-text-secondary, inherit);
        font: inherit;
        font-size: 13px;
        line-height: 16px;
        padding: 3px 8px;
        cursor: pointer;
      }
      .codex-archive-row-button.${buttonClass} {
        border-color: var(--color-border-danger, #dc2626);
        background: var(--color-background-danger-soft, rgba(220,38,38,.1));
        color: var(--color-text-danger, #dc2626);
      }
      .codex-archive-row-button.${exportButtonClass} {
        border-color: var(--color-token-border-light, var(--color-token-border-default, rgba(0,0,0,.12)));
        background: var(--color-token-bg-secondary, transparent);
        color: var(--color-token-text-primary, inherit);
      }
      ${codexPlusHideIdleSidebarIcons ? `
      /* 不让整列透明按钮的 SVG 也参与图层合成（#3858）。保留按钮、可访问名称和占位，
         悬停、键盘焦点及打开菜单时沿用原生图标。 */
      [data-codex-delete-row="true"]:not(:hover):not(:focus-within):not(.codex-session-more-open) .${actionGroupClass} .codex-session-action-inner {
        visibility: hidden;
      }
      ` : ""}
      [data-codex-delete-row="true"] .${actionGroupClass}:focus-within,
      [data-codex-delete-row="true"]:hover .${actionGroupClass} {
        opacity: 1;
        pointer-events: auto;
      }
      [data-codex-delete-row="true"]:hover ${selectors.threadTitle},
      [data-codex-delete-row="true"]:focus-within ${selectors.threadTitle},
      [data-codex-delete-row="true"].codex-session-more-open ${selectors.threadTitle} {
        flex: 0 1 auto;
        width: var(--codex-session-title-max-width, auto);
        max-width: var(--codex-session-title-max-width, 100%);
        overflow: hidden;
      }
      [data-codex-delete-row="true"].codex-session-more-open .${actionGroupClass} {
        opacity: 1;
        pointer-events: auto;
        z-index: 2147483201;
      }
      [data-codex-delete-row="true"].codex-archive-confirm-visible .${actionGroupClass} {
        right: max(66px, var(--codex-session-actions-right, 28px));
      }
      .${actionTooltipClass} {
        position: fixed;
        z-index: 2147483201;
        max-width: min(220px, calc(100vw - 32px));
        border: 1px solid var(--codex-plus-border);
        border-radius: var(--border-radius-md, 6px);
        background: var(--codex-plus-bg-elevated);
        color: var(--codex-plus-text);
        font: inherit;
        font-size: 13px;
        line-height: 16px;
        padding: 6px 8px;
        box-shadow: var(--tooltip-box-shadow, var(--shadow-200, 0 4px 12px rgba(0,0,0,.14)));
        pointer-events: none;
        white-space: nowrap;
      }
      .codex-archive-delete-all {
        border: 1px solid var(--color-border-danger, #dc2626);
        border-radius: var(--border-radius-sm, 6px);
        background: var(--color-background-danger-soft, rgba(220,38,38,.1));
        color: var(--color-text-danger, #dc2626);
        font: inherit;
        font-size: 13px;
        line-height: 16px;
        padding: 3px 8px;
        cursor: pointer;
      }
      .codex-archive-action-bar {
        position: fixed;
        right: 28px;
        top: 86px;
        z-index: 2147482999;
        box-shadow: var(--shadow-dropdown-overlay, 0 8px 24px rgba(0,0,0,.18));
      }
      /*
       * 提示照 Codex 原生（sonner 提示）：右上角、标题栏下面，浮层底色 + 自带 0.5px 描边的浮层阴影，最宽 320px。
       * 类型用前面的小图标区分（成功绿、警告橙、失败红），不再给整条描彩边。纵向位置由 layoutCodexPlusToasts 写 top。
       */
      .codex-delete-toast {
        position: fixed;
        top: 56px;
        right: 24px;
        /* 同页重新注入后，上一代脚本收提示时会给所有提示写行内 bottom（旧版从下往上排），
           和这里的 top 一起就把提示从上拉到下。行内样式只有 !important 压得住。 */
        bottom: auto !important;
        height: auto !important;
        z-index: 2147483000;
        box-sizing: border-box;
        display: flex;
        align-items: center;
        gap: 8px;
        max-width: 320px;
        padding: 10px 14px;
        border: 0;
        border-radius: calc(12px * var(--codex-corner-radius-scale, 1));
        background: var(--color-surface-elevated-secondary, var(--codex-plus-bg-elevated));
        color: var(--color-text-foreground, var(--codex-plus-text));
        font: inherit;
        font-size: 13px;
        line-height: 18px;
        overflow-wrap: anywhere;
        box-shadow: var(--shadow-dropdown-overlay, 0 0 0 .5px var(--codex-plus-border), 0 8px 24px rgba(0,0,0,.18));
        pointer-events: none;
        transition: top .2s ease;
        animation: codex-plus-toast-in .2s ease;
      }
      @keyframes codex-plus-toast-in { from { opacity: 0; transform: translateY(-6px); } to { opacity: 1; transform: none; } }
      .codex-delete-toast[data-toast-has-action="true"] { max-width: min(520px, calc(100vw - 32px)); }
      .codex-delete-toast-icon { display: flex; flex: none; width: 16px; height: 16px; }
      .codex-delete-toast-icon svg { width: 16px; height: 16px; }
      .codex-delete-toast-text { min-width: 0; }
      .codex-delete-toast button { flex: none; margin-left: 4px; padding: 2px 8px; border: 0; border-radius: calc(8px * var(--codex-corner-radius-scale, 1)); background: var(--color-token-list-hover-background, var(--codex-plus-bg-hover)); color: inherit; font: inherit; font-size: 12px; white-space: nowrap; cursor: pointer; pointer-events: auto; }
      .codex-delete-toast .codex-delete-toast-close { display: inline-flex; align-items: center; justify-content: center; width: 20px; height: 20px; padding: 0; margin-left: 2px; border-radius: 6px; background: transparent; color: var(--color-text-tertiary, var(--codex-plus-text-secondary)); font-size: 15px; line-height: 1; }
      .codex-delete-toast .codex-delete-toast-close:hover,
      .codex-delete-toast .codex-delete-toast-close:focus-visible { background: var(--color-token-list-hover-background, var(--codex-plus-bg-hover)); color: var(--color-text-foreground, var(--codex-plus-text)); }
      .codex-delete-toast[data-toast-type="success"] .codex-delete-toast-icon { color: var(--codex-plus-success, #10a37f); }
      .codex-delete-toast[data-toast-type="warn"] .codex-delete-toast-icon,
      .codex-delete-toast[data-toast-type="warning"] .codex-delete-toast-icon { color: var(--codex-plus-warning, #d97706); }
      .codex-delete-toast[data-toast-type="error"] .codex-delete-toast-icon { color: var(--codex-plus-danger, #dc2626); }
      .codex-delete-confirm-overlay {
        position: fixed;
        inset: 0;
        z-index: 2147483200;
        display: flex;
        align-items: center;
        justify-content: center;
        background: var(--modal-backdrop-dim-shadow, rgba(0,0,0,.32));
        backdrop-filter: blur(1px);
      }
      .codex-delete-confirm-content {
        width: min(420px, calc(100vw - 48px));
        border: 1px solid var(--codex-plus-border);
        border-radius: var(--border-radius-xl, 12px);
        background: var(--codex-plus-bg-elevated);
        color: var(--codex-plus-text);
        font: inherit;
        font-size: 14px;
        box-shadow: var(--shadow-400, 0 16px 48px rgba(0,0,0,.2));
        padding: 20px;
      }
      .codex-delete-confirm-title { font-size: 16px; font-weight: 650; }
      .codex-delete-confirm-message { margin-top: 8px; color: var(--codex-plus-text-secondary); line-height: 1.45; }
      .codex-delete-confirm-actions {
        display: flex;
        justify-content: flex-end;
        gap: 10px;
        margin-top: 18px;
      }
      .codex-delete-confirm-actions button {
        min-height: 32px;
        border: 1px solid var(--codex-plus-border);
        border-radius: var(--border-radius-lg, 8px);
        padding: 5px 12px;
        background: var(--codex-plus-bg-secondary);
        color: var(--codex-plus-text);
        font: inherit;
        font-size: 13px;
        cursor: pointer;
      }
      .codex-delete-confirm-actions button:hover,
      .codex-delete-confirm-actions button:focus-visible {
        background: var(--codex-plus-bg-hover);
        outline: none;
      }
      .codex-delete-confirm-actions [data-codex-delete-confirm="true"] {
        border-color: var(--color-border-danger, #dc2626);
        background: var(--color-background-danger-solid, #dc2626);
        color: var(--color-text-danger-solid, #fff);
      }
      .codex-plus-modal-overlay {
        position: fixed;
        top: 0;
        left: 0;
        /*
         * overlay 自身带 zoom（见 applyCodexPlusZoom），而它的 inset: 0 与 100vw
         * 都按未缩放的视口算，再乘 zoom 就溢出（实测 zoom=1.2 时 100vw 得到 2072px，
         * 视口只有 1727px）。用 calc(100vw / var(--codex-plus-zoom)) 抵消；zoom 缺失
         * 时分母回落到 1，行为与改造前一致。
         * 内部子元素用百分比即可——它们在缩放空间里，百分比本来就对。
         * 注意：本段在 JS 模板字符串里，注释中不能出现反引号，否则会提前闭合。
         */
        width: calc(100vw / var(--codex-plus-zoom, 1));
        height: calc(100vh / var(--codex-plus-zoom, 1));
        z-index: 2147483646;
        display: flex;
        align-items: center;
        justify-content: center;
        background: var(--modal-backdrop-dim-shadow, rgba(0,0,0,.32));
        backdrop-filter: blur(1px);
        pointer-events: auto;
        -webkit-app-region: no-drag;
      }
      .codex-plus-modal-content {
        width: min(520px, calc(100% - 48px));
        max-height: min(680px, calc(100% - 40px));
        display: flex;
        flex-direction: column;
        overflow: hidden;
        border: 1px solid var(--codex-plus-border);
        border-radius: var(--border-radius-xl, 12px);
        background: var(--codex-plus-bg-primary);
        color: var(--codex-plus-text);
        font: inherit;
        font-size: 14px;
        box-shadow: var(--shadow-400, 0 16px 48px rgba(0,0,0,.2));
        pointer-events: auto;
        -webkit-app-region: no-drag;
      }
      .codex-plus-modal-header {
        display: flex;
        align-items: center;
        justify-content: space-between;
        padding: 16px 20px 8px;
        flex: 0 0 auto;
        -webkit-app-region: no-drag;
      }
      .codex-plus-modal-title { display: flex; align-items: center; gap: 8px; font-size: 18px; font-weight: 600; }
      .codex-plus-backend-indicator { width: 8px; height: 8px; border-radius: 999px; background: var(--codex-plus-text-tertiary); display: inline-block; }
      .codex-plus-backend-indicator[data-status="ok"] { background: var(--codex-plus-success); }
      .codex-plus-backend-indicator[data-status="failed"] { background: var(--codex-plus-danger); }
      .codex-plus-backend-indicator[data-status="checking"] { background: var(--codex-plus-warning); }
      .codex-plus-backend-indicator[data-status="degraded"] { background: var(--codex-plus-warning); }
      .codex-plus-project-index {
        margin-inline: var(--padding-row-x, 8px); font-size: 13px; color: var(--color-text-primary, inherit);
        -webkit-app-region: no-drag;
      }
      .codex-plus-project-index button {
        display: block; height: var(--height-token-row, 30px); padding-inline: 8px;
        border-radius: var(--radius-row, 10px); text-align: start; white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
      }
      .codex-plus-project-index button:hover { background: var(--color-token-list-hover-background, var(--codex-plus-bg-selected)); }
      .cpp-index-row { display: flex; align-items: center; min-width: 0; }
      .cpp-index-row > button:first-child { flex: 1; min-width: 0; }
      .cpp-index-row > button:not(:first-child) { width: 28px; color: var(--color-text-tertiary, inherit); padding: 0; text-align:center; }
      .cpp-index-row[data-marked="true"] { color: var(--color-text-accent, light-dark(#0169cc,#339cff)); font-weight: 500; }
      .cpp-index-row[data-marked="true"] > button:last-child { color: inherit; }
      .codex-plus-project-index > .cpp-index-row:first-child, .cpp-index-hint { color: var(--color-text-tertiary, inherit); font-size: 13px; }
      .cpp-index-items { max-height: min(38vh, 360px); overflow-y: auto; overscroll-behavior: contain; }
      .cpp-index-items > button, .cpp-index-choices > button { padding-inline-start: 25px; width: 100%; }
      .cpp-index-hint { padding: 6px 8px; }
      .cpp-index-search { box-sizing: border-box; width: 100%; min-width: 0; height: var(--height-token-row,30px); margin-block: 3px; padding-inline: 8px; border-radius: 8px; background: var(--color-token-list-hover-background,var(--codex-plus-bg-selected)); }
      .codex-plus-quota {
        display: grid; grid-template-columns: auto minmax(16px, 1fr) auto auto; align-items: center;
        flex: 0 0 auto; gap: 1px 8px; margin: 2px 8px; padding: 4px 8px; border-radius: 8px;
        font-size: 12px; color: var(--color-text-secondary, inherit); font-variant-numeric: tabular-nums;
        line-height: 18px; white-space: nowrap; -webkit-app-region: no-drag;
      }
      .codex-plus-quota[data-compact="true"] { display: flex; gap: 6px; align-items: center; justify-content: center; white-space: nowrap; }
      .codex-plus-quota[data-compact="true"] > span:nth-child(3) { border-inline-start: 1px solid var(--codex-plus-border); padding-inline-start: 7px; }
      .codex-plus-quota[data-slot="toolbar"] { margin: 0; height: 28px; max-width: 200px; overflow: hidden; }
      .codex-plus-quota[data-slot="composer"] { width: min(100%, 260px); margin: 4px auto 0; }
      .codex-plus-quota [data-low="true"] { color: var(--color-text-warning, var(--color-text-primary, currentColor)); font-weight: 600; }
      .codex-plus-quota-options[hidden] { display: none; }
      .codex-plus-quota:hover { background: var(--color-token-list-hover-background, var(--codex-plus-bg-selected)); }
      .codex-plus-quota[data-compact="false"] > :nth-child(4n) { color: var(--color-text-tertiary, inherit); text-align: end; }
      .codex-plus-quota-track { height: 4px; border-radius: 4px; background: var(--color-border-subtle, var(--codex-plus-border)); }
      .codex-plus-quota-track span { display: block; height: 100%; border-radius: inherit; background: var(--color-text-accent, light-dark(#0169cc, #339cff)); }
      @media (forced-colors: active) { .codex-plus-quota-track span { forced-color-adjust: none; background: Highlight; } }
      #${codexPlusSidebarNavId} {
        position: relative;
        flex: 0 0 auto;
        display: flex;
        flex-direction: column;
      }
      #${codexPlusSidebarNavId} button[hidden] { display: none; }
      [data-sidebar-nav-list] > #${codexPlusSidebarNavId} { display: contents; }
      [data-sidebar-nav-list]:has(> [style*="--sidebar-customization-row-count"]) > #${codexPlusSidebarNavId} { display: none; }
      [data-codex-plus-more]:hover { background: var(--color-secondary-ghost-hover, var(--codex-plus-bg-selected)); }
      .sidebar-navigation[style*="--codex-plus-sidebar-rows"]:has([data-codex-plus-customize]) {
        --sidebar-customization-row-count: var(--codex-plus-sidebar-rows) !important;
      }
      [data-codex-plus-customize] .w-4 svg, [data-codex-plus-more] [data-leading-icon-slot] svg { width: 100%; height: auto; }
      /* 落点圆圈保持在滚动容器内，避免首尾拖动时溢出 4px、突然挤出滚动条。 */
      [data-codex-plus-drop="first"] { --codex-plus-drop-y: 4px; }
      [data-codex-plus-drop="last"] { --codex-plus-drop-y: calc(100% - 4px); }
      [data-codex-plus-drop]::before, [data-codex-plus-drop]::after {
        content: ""; position: absolute; pointer-events: none; border-radius: 999px;
        top: var(--codex-plus-drop-y, 0%); transform: translateY(-50%); z-index: 1;
      }
      [data-codex-plus-drop="after"] { --codex-plus-drop-y: 100%; }
      [data-codex-plus-drop]::before { left: 8px; right: 8px; height: 2px; background: var(--color-ring, Highlight); }
      [data-codex-plus-drop]::after {
        left: 4px; width: 8px; height: 8px; border: 2px solid var(--color-ring, Highlight);
        background: var(--color-surface-secondary, Canvas);
      }
      #${codexPlusSidebarNavId} .codex-plus-sidebar-nav-icon {
        width: var(--icon-leading-size, 16px);
        height: var(--icon-leading-size, 16px);
        flex: 0 0 var(--icon-leading-size, 16px);
        display: inline-flex;
        align-items: center;
        justify-content: center;
      }
      #${codexPlusSidebarNavId} .codex-plus-sidebar-nav-icon :is(svg, .codex-plus-ext-icon) {
        width: 100%;
        height: 100%;
        display: block;
      }
      #${codexPlusSidebarNavId} .codex-plus-sidebar-nav-status {
        width: 7px;
        height: 7px;
        margin-left: auto;
        border-radius: 999px;
        background: var(--codex-plus-text-tertiary, #a1a1aa);
        opacity: .9;
      }
      #${codexPlusSidebarNavId} .codex-plus-sidebar-nav-status[data-status="ok"] {
        background: var(--codex-plus-success, #10a37f);
        box-shadow: 0 0 7px color-mix(in srgb, var(--codex-plus-success, #10a37f) 65%, transparent);
      }
      #${codexPlusSidebarNavId} .codex-plus-sidebar-nav-status[data-status="failed"] { background: var(--codex-plus-danger, #dc2626); }
      #${codexPlusSidebarNavId} .codex-plus-sidebar-nav-status[data-status="checking"] { background: var(--codex-plus-warning, #d97706); }
      #${codexPlusSidebarNavId} button:hover { background: var(--color-secondary-ghost-hover, var(--codex-plus-bg-selected)); }
      #${codexPlusSidebarNavId} button[data-active="true"] { background: var(--codex-plus-bg-selected); color: var(--codex-plus-text); }
      html[data-codex-plus-page-open] [data-sidebar-primary-navigation] .sidebar-item[aria-current="page"]:not([data-codex-plus-sidebar-nav] *, :hover, [aria-expanded="true"])
        { background-color: transparent !important; }
      /* 插件页「公开」页签的本机分类标题：点了看这一类的全部（选择器与 62-plugin-market-adapter 的 codexPlusPluginCategoryTitle 一致）。 */
      html[data-codex-plus-plugin-categories] section[id^="plugins-"]:not([id^="plugins-marketplace-"], #plugins-created-by-you, #plugins-shared-with-you) > [data-slot="section-header"] > h2:not(:has(*)) { cursor: pointer; }
      html[data-codex-plus-plugin-categories] section[id^="plugins-"]:not([id^="plugins-marketplace-"], #plugins-created-by-you, #plugins-shared-with-you) > [data-slot="section-header"] > h2:not(:has(*))::after {
        content: "›"; color: var(--color-token-text-tertiary, currentColor); font-weight: 400; transition: transform 0.15s ease-out;
      }
      html[data-codex-plus-plugin-categories] section[id^="plugins-"]:not([id^="plugins-marketplace-"], #plugins-created-by-you, #plugins-shared-with-you) > [data-slot="section-header"] > h2:not(:has(*)):hover::after { transform: translateX(2px); }
      /* 「供应商」页（43-provider-page.js）：左侧列表 + 右侧详情，13px 紧凑，沿用 --codex-plus-* 变量。 */
      .${codexPlusPageClass} .codex-plus-modal-content[data-codex-plus-active-tab="provider"] { background: var(--codex-plus-settings-page-bg, var(--codex-plus-bg-primary)) !important; }
      .${codexPlusPageClass} .codex-plus-modal-content[data-codex-plus-active-tab="provider"] .codex-plus-modal-body { box-sizing: border-box; padding: 0; height: 100%; overflow: hidden; }
      .codex-plus-provider-panel { height: 100%; font-size: 13px; line-height: 18px; color: var(--codex-plus-text); position: relative; }
      .codex-plus-provider-shell { display: flex; flex-direction: column; height: 100%; min-height: 0; }
      /* Tabs → segment control（分段选择器），更像原生 App。 */
      .codex-plus-provider-tabs { display: flex; align-items: center; padding: 8px 14px; border-bottom: 1px solid var(--codex-plus-border-subtle, var(--codex-plus-border)); flex: 0 0 auto; background: var(--codex-plus-nav-bg, var(--codex-plus-bg-secondary)); }
      .codex-plus-provider-tab-group { display: inline-flex; gap: 1px; padding: 2px; background: rgba(127,127,127,.1); border-radius: 7px; border: 1px solid var(--codex-plus-border-subtle, var(--codex-plus-border)); }
      .codex-plus-provider-tabs button { display: inline-flex; align-items: center; gap: 5px; padding: 4px 12px; border: 0; border-radius: 5px; background: transparent; color: var(--codex-plus-text-secondary); font: inherit; font-size: 12px; cursor: pointer; white-space: nowrap; }
      .codex-plus-provider-tabs button:hover:not([aria-selected="true"]):not([aria-checked="true"]) { background: rgba(127,127,127,.08); }
      .codex-plus-provider-tabs button[aria-selected="true"],
      .codex-plus-provider-tabs button[aria-checked="true"] { background: var(--codex-plus-bg-primary); color: var(--codex-plus-text); font-weight: 600; box-shadow: 0 1px 3px rgba(0,0,0,.12), 0 0 0 .5px rgba(0,0,0,.07); }
      .codex-plus-provider-layout { display: flex; flex: 1; min-height: 0; }
      .codex-plus-provider-item[data-disabled="true"] .codex-plus-provider-item-name { color: var(--codex-plus-text-tertiary, var(--codex-plus-text-secondary)); text-decoration: line-through; }
      .codex-plus-provider-badge[data-tone="off"] { color: var(--codex-plus-danger, #dc2626); }
      .codex-plus-provider-detail > .codex-plus-provider-note { margin-bottom: 12px; }
      .codex-plus-gateway-modal { position: absolute; inset: 0; z-index: 5; display: flex; align-items: center; justify-content: center; background: rgba(0,0,0,.35); }
      .codex-plus-gateway-modal-box { box-sizing: border-box; width: min(720px, calc(100% - 48px)); max-height: calc(100% - 48px); overflow-y: auto; display: flex; flex-direction: column; gap: 10px; padding: 18px 20px; border-radius: 10px; border: 1px solid var(--codex-plus-border); background: var(--codex-plus-bg-primary); box-shadow: var(--shadow-dropdown-overlay, 0 12px 40px rgba(0,0,0,.28)); }
      .codex-plus-gateway-modal-box .codex-plus-provider-actions { margin-top: 4px; }
      .codex-plus-gateway-warnings { margin: 0; padding-left: 18px; color: var(--codex-plus-warning, #d97706); font-size: 12px; }
      .codex-plus-gateway-diffs { display: flex; flex-direction: column; gap: 8px; }
      .codex-plus-gateway-diff-head { display: flex; justify-content: space-between; gap: 8px; font-size: 12px; color: var(--codex-plus-text-secondary); }
      .codex-plus-gateway-diff pre { margin: 4px 0 0; max-height: 220px; overflow: auto; padding: 8px; border-radius: 6px; background: var(--codex-plus-bg-secondary); font: 12px/17px ui-monospace, SFMono-Regular, Menlo, monospace; white-space: pre; }
      .codex-plus-gateway-diff pre span[data-kind="add"] { color: var(--codex-plus-success, #10a37f); }
      .codex-plus-gateway-diff pre span[data-kind="remove"] { color: var(--codex-plus-danger, #dc2626); }
      .codex-plus-provider-sidebar { box-sizing: border-box; width: 240px; flex: 0 0 240px; overflow-y: auto; padding: 10px 8px; border-right: 1px solid var(--codex-plus-border-subtle, var(--codex-plus-border)); background: var(--codex-plus-nav-bg, var(--codex-plus-bg-secondary)); }
      .codex-plus-provider-sidebar-header { display: flex; align-items: center; justify-content: space-between; padding: 2px 8px 8px; font-size: 12px; font-weight: 600; color: var(--codex-plus-text-secondary); letter-spacing: .02em; }
      .codex-plus-provider-list { display: flex; flex-direction: column; gap: 1px; }
      /* 侧栏条目：照 Codex 原生侧栏，选中只用圆角底色，不加彩条。 */
      .codex-plus-provider-item { display: flex; align-items: center; gap: 6px; padding: 7px 8px 7px 10px; border-radius: 8px; cursor: pointer; }
      .codex-plus-provider-item:hover { background: var(--codex-plus-bg-hover); }
      .codex-plus-provider-item:focus-visible { outline: 2px solid var(--codex-plus-focus, var(--codex-plus-switch-on, #3485ff)); outline-offset: -2px; }
      .codex-plus-provider-item[data-selected="true"] { background: var(--codex-plus-nav-selected-bg, var(--codex-plus-bg-selected)); }
      /* 活跃供应商的绿点指示器 */
      .codex-plus-provider-item-dot { display: inline-block; width: 6px; height: 6px; border-radius: 50%; background: var(--codex-plus-success, #10a37f); vertical-align: middle; margin-right: 4px; margin-bottom: 1px; flex-shrink: 0; }
      .codex-plus-provider-item-main { flex: 1; min-width: 0; }
      .codex-plus-provider-item-name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
      /* 名称下面一行小字，照原生侧栏的次要文字：「Responses · 24 个模型 · 默认」，放不下就省略号，
         不再是一排小方块（侧栏窄时方块会被挤成一字一行）。 */
      .codex-plus-provider-item-meta { display: block; min-width: 0; margin-top: 2px; overflow: hidden; color: var(--codex-plus-text-tertiary, var(--codex-plus-text-secondary)); font-size: 12px; line-height: 16px; text-overflow: ellipsis; white-space: nowrap; }
      .codex-plus-provider-item-meta > .codex-plus-provider-badge { display: inline; padding: 0; border-radius: 0; background: none; font-size: inherit; line-height: inherit; color: inherit; }
      .codex-plus-provider-item-meta > .codex-plus-provider-badge + .codex-plus-provider-badge::before { content: "·"; margin: 0 4px; color: var(--codex-plus-text-tertiary, var(--codex-plus-text-secondary)); }
      .codex-plus-provider-item-meta > .codex-plus-provider-badge[data-tone="off"] { color: var(--codex-plus-danger, #dc2626); }
      .codex-plus-provider-item-meta > .codex-plus-provider-badge[data-tone="active"] { color: var(--codex-plus-success, #10a37f); }
      .codex-plus-provider-item-meta > .codex-plus-provider-badge[data-tone="new"] { color: var(--codex-plus-warning, #d97706); }
      .codex-plus-provider-readings { display: flex; align-items: center; flex-wrap: wrap; gap: 4px 8px; margin-top: 4px; color: var(--codex-plus-text-secondary); font-size: 11px; line-height: 16px; font-variant-numeric: tabular-nums; overflow-wrap: anywhere; }
      .codex-plus-provider-windows { display: inline-grid; grid-template-columns: minmax(18px,max-content) 30px minmax(5.5em,max-content) minmax(3.5em,max-content); gap: 2px 5px; text-align: left; }
      .codex-plus-provider-quota { display: grid; grid-column: 1 / -1; grid-template-columns: subgrid; align-items: center; white-space: nowrap; --quota-color: currentColor; }
      .codex-plus-provider-quota[data-tone="ok"] { --quota-color: var(--codex-plus-success, #10a37f); }
      .codex-plus-provider-quota[data-tone="mid"] { --quota-color: var(--codex-plus-warning, #d97706); }
      .codex-plus-provider-quota[data-tone="low"] { --quota-color: var(--codex-plus-danger, #dc2626); color: var(--quota-color); }
      .codex-plus-provider-quota progress { appearance: none; width: 30px; height: 4px; border: 0; border-radius: 2px; background: transparent; }
      .codex-plus-provider-quota progress::-webkit-progress-bar { border-radius: inherit; background: var(--codex-plus-bg-hover); }
      .codex-plus-provider-quota:not([data-tone="unknown"]) progress::-webkit-progress-bar { background: color-mix(in srgb, var(--quota-color) 24%, transparent); }
      .codex-plus-provider-quota progress::-webkit-progress-value { border-radius: inherit; background: var(--quota-color); }
      .codex-plus-provider-reset-chip { padding: 0 6px; border-radius: 8px; background: var(--codex-plus-bg-hover); white-space: nowrap; }
      .codex-plus-provider-readings [data-tone="warning"] { color: var(--codex-plus-warning, #d97706); }
      .codex-plus-provider-readings [data-tone="danger"] { color: var(--codex-plus-danger, #dc2626); }
      .codex-plus-provider-item-actions { display: none; gap: 2px; }
      .codex-plus-provider-item:hover .codex-plus-provider-item-actions { display: flex; }
      .codex-plus-provider-item-actions button { width: 20px; height: 20px; padding: 0; border: 0; border-radius: 4px; background: transparent; color: var(--codex-plus-text-secondary); cursor: pointer; }
      .codex-plus-provider-item-actions button:hover:not(:disabled) { background: var(--codex-plus-bg-hover); }
      .codex-plus-provider-item-actions button:disabled { opacity: .3; cursor: default; }
      /* 顶部的连接方式（聚合 / 直连），和管理器「连接与供应商」同一个切换；当前那段按下去不能再点。 */
      .codex-plus-provider-mode-switch { gap: 12px; }
      .codex-plus-provider-mode-info { display: flex; flex-direction: column; gap: 6px; padding: 0 8px 12px; }
      .codex-plus-provider-mode-info > .codex-plus-provider-help { line-height: 16px; }
      .codex-plus-provider-default-model { display: flex; align-items: center; justify-content: space-between; gap: 8px; min-width: 0; color: var(--codex-plus-text-secondary); font-size: 12px; }
      .codex-plus-provider-default-model > span { flex: none; }
      .codex-plus-provider-default-model .codex-plus-provider-menu { min-width: 0; }
      .codex-plus-provider-default-model .codex-plus-menu-trigger { max-width: 100%; }
      .codex-plus-provider-mode-switch button:disabled { cursor: default; }
      .codex-plus-provider-mode-switch button:disabled:not([aria-selected="true"]) { opacity: .5; }
      /* 聚合时每行一个开关；「Codex 登录身份」贴在侧栏底部。 */
      .codex-plus-provider-item > .codex-plus-toggle { flex: 0 0 auto; }
      .codex-plus-provider-sidebar { display: flex; flex-direction: column; }
      .codex-plus-provider-sidebar > * { flex-shrink: 0; }
      .codex-plus-provider-login { margin-top: auto; padding: 12px 0 2px; border-top: 1px solid var(--codex-plus-border-subtle, var(--codex-plus-border)); }
      .codex-plus-provider-login-controls { display: flex; flex-direction: column; gap: 6px; padding: 0 4px; box-sizing: border-box; }
      .codex-plus-provider-login .codex-plus-provider-menu, .codex-plus-provider-login .codex-plus-menu-trigger { width: 100%; }
      .codex-plus-provider-login .codex-plus-provider-menu { position: relative; padding: 0 4px; box-sizing: border-box; }
      .codex-plus-provider-login-controls > .codex-plus-provider-menu { padding: 0; }
      .codex-plus-provider-login-controls > .codex-plus-provider-login-restart { align-self: stretch; padding: 0 10px; white-space: nowrap; }
      .codex-plus-provider-login > .codex-plus-provider-help { padding: 6px 8px 0; line-height: 16px; }
      .codex-plus-provider-login-error { margin-top: 4px; color: var(--codex-plus-danger, #dc2626); }
      .codex-plus-provider-menu-popover .codex-plus-menu-item:disabled { opacity: .45; cursor: default; }
      .codex-plus-provider-badge { display: inline-block; padding: 0 6px; border-radius: 4px; font-size: 11px; line-height: 16px; color: var(--codex-plus-text-secondary); background: var(--codex-plus-bg-elevated, var(--codex-plus-bg-hover)); }
      .codex-plus-provider-badge[data-tone="active"] { color: var(--codex-plus-success, #10a37f); }
      .codex-plus-provider-badge[data-tone="new"] { color: var(--codex-plus-warning, #d97706); }
      .codex-plus-provider-detail { flex: 1; min-width: 0; overflow-y: auto; box-sizing: border-box; padding: 14px 20px 24px; }
      /* 详情头部：标题 + 按钮分组 */
      .codex-plus-provider-detail-header { display: flex; align-items: flex-start; justify-content: space-between; gap: 12px; padding-bottom: 12px; border-bottom: 1px solid var(--codex-plus-border-subtle, var(--codex-plus-border)); }
      .codex-plus-provider-title { font-size: 15px; font-weight: 600; line-height: 22px; }
      .codex-plus-provider-subtitle, .codex-plus-provider-help { color: var(--codex-plus-text-tertiary, var(--codex-plus-text-secondary)); font-size: 12px; }
      .codex-plus-provider-actions { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 6px; }
      .codex-plus-provider-actions .codex-plus-action-button[data-primary="true"]:not(:disabled) { background: var(--codex-plus-text); color: var(--codex-plus-bg-primary); }
      .codex-plus-provider-actions .codex-plus-action-button[data-danger="true"]:not(:disabled) { color: var(--codex-plus-danger, #dc2626); }
      .codex-plus-provider-page .codex-plus-action-button:disabled { opacity: .5; cursor: default; }
      /* Section 分组：标题改成 macOS 系统偏好设置风格（11px 大写小标签） */
      .codex-plus-provider-section { padding: 16px 0; border-bottom: 1px solid var(--codex-plus-border-subtle, var(--codex-plus-border)); display: flex; flex-direction: column; gap: 8px; }
      .codex-plus-provider-section:last-of-type { border-bottom: 0; padding-bottom: 4px; }
      .codex-plus-provider-section > summary { cursor: pointer; }
      details.codex-plus-provider-section:not([open]) { gap: 0; }
      .codex-plus-provider-section-title { font-size: 11px; font-weight: 600; letter-spacing: .07em; text-transform: uppercase; color: var(--codex-plus-text-tertiary, var(--codex-plus-text-secondary)); }
      .codex-plus-provider-field { display: flex; flex-direction: column; gap: 4px; min-width: 0; flex: 1; }
      .codex-plus-provider-label { color: var(--codex-plus-text-secondary); font-size: 12px; }
      .codex-plus-provider-input { box-sizing: border-box; width: 100%; min-height: 28px; padding: 4px 8px; border: 1px solid var(--codex-plus-border); border-radius: 6px; background: var(--codex-plus-bg-primary); color: var(--codex-plus-text); font: inherit; }
      .codex-plus-provider-input:focus { outline: none; border-color: var(--codex-plus-focus, #2563eb); }
      .codex-plus-provider-code { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; line-height: 17px; resize: vertical; }
      .codex-plus-provider-row { display: flex; gap: 12px; }
      /* Key 列表：悬停高亮，让点替换 / 删除的目标更清晰 */
      .codex-plus-provider-key { display: flex; align-items: center; gap: 8px; padding: 4px 6px; border-radius: 5px; }
      .codex-plus-provider-key:hover { background: var(--codex-plus-bg-hover); }
      .codex-plus-provider-key label { display: flex; align-items: center; gap: 6px; flex: 1; min-width: 0; cursor: pointer; }
      .codex-plus-provider-key code { color: var(--codex-plus-text-secondary); font-size: 12px; }
      .codex-plus-provider-key[data-temp-disabled="true"] code { opacity: .55; text-decoration: line-through; }
      .codex-plus-provider-key-badge { font-size: 11px; line-height: 16px; padding: 0 6px; border-radius: 999px; color: var(--codex-plus-warning, #d97706); background: color-mix(in srgb, var(--codex-plus-warning, #d97706) 14%, transparent); white-space: nowrap; }
      /* 原生单选框替换为与 Codex 主题一致的圆形指示器；不再使用 appearance: auto 原生控件。 */
      .codex-plus-provider-key input[type="radio"] {
        appearance: none !important;
        -webkit-appearance: none !important;
        display: inline-grid !important;
        place-items: center;
        position: static !important;
        flex: 0 0 auto;
        width: 15px !important;
        height: 15px !important;
        margin: 0 !important;
        padding: 0 !important;
        border: 1.5px solid var(--codex-plus-control-border, color-mix(in srgb, var(--codex-plus-text) 28%, transparent)) !important;
        border-radius: 999px !important;
        background: var(--codex-plus-control-bg, transparent) !important;
        opacity: 1 !important;
        clip: auto !important;
        cursor: pointer;
        transition: border-color .12s ease, background-color .12s ease;
      }
      .codex-plus-provider-key input[type="radio"]::after {
        content: "";
        width: 7px;
        height: 7px;
        border-radius: 999px;
        background: var(--codex-plus-switch-thumb, #fff);
        transform: scale(0);
        transition: transform .12s ease;
      }
      .codex-plus-provider-key input[type="radio"]:checked {
        border-color: var(--codex-plus-switch-on, #0285ff) !important;
        background: var(--codex-plus-switch-on, #0285ff) !important;
      }
      .codex-plus-provider-key input[type="radio"]:checked::after {
        transform: scale(1);
      }
      .codex-plus-provider-key input[type="radio"]:focus-visible {
        outline: 2px solid var(--codex-plus-focus, currentColor);
        outline-offset: 2px;
      }
      /* 注入页统一的主题复选框（Feature Lab / Hooks 编辑器 / 上下文微调等共用，替代原生 appearance: auto）。 */
      :is(.cpl-panel, .codex-plus-hooks-editor, .codex-plus-context-tuning) input[type="checkbox"],
      input[type="checkbox"].codex-plus-checkbox {
        appearance: none !important;
        -webkit-appearance: none !important;
        display: inline-grid !important;
        place-items: center;
        flex: 0 0 auto;
        width: 15px;
        height: 15px;
        margin: 0;
        padding: 0;
        border: 1.5px solid var(--codex-plus-control-border, color-mix(in srgb, var(--codex-plus-text) 28%, transparent));
        border-radius: 4px;
        background: var(--codex-plus-control-bg, transparent);
        color: var(--codex-plus-switch-thumb, #fff);
        cursor: pointer;
        transition: border-color .12s ease, background-color .12s ease;
      }
      :is(.cpl-panel, .codex-plus-hooks-editor, .codex-plus-context-tuning) input[type="checkbox"]::after,
      input[type="checkbox"].codex-plus-checkbox::after {
        content: "";
        width: 4px;
        height: 8px;
        margin-top: -1px;
        border-right: 1.8px solid currentColor;
        border-bottom: 1.8px solid currentColor;
        transform: rotate(42deg) scale(0);
        transition: transform .12s ease;
      }
      :is(.cpl-panel, .codex-plus-hooks-editor, .codex-plus-context-tuning) input[type="checkbox"]:checked,
      input[type="checkbox"].codex-plus-checkbox:checked {
        border-color: var(--codex-plus-switch-on, #0285ff);
        background: var(--codex-plus-switch-on, #0285ff);
      }
      :is(.cpl-panel, .codex-plus-hooks-editor, .codex-plus-context-tuning) input[type="checkbox"]:checked::after,
      input[type="checkbox"].codex-plus-checkbox:checked::after {
        transform: rotate(42deg) scale(1);
      }
      :is(.cpl-panel, .codex-plus-hooks-editor, .codex-plus-context-tuning) input[type="checkbox"]:focus-visible,
      input[type="checkbox"].codex-plus-checkbox:focus-visible {
        outline: 2px solid var(--codex-plus-focus, currentColor);
        outline-offset: 2px;
      }
      :is(.cpl-panel, .codex-plus-hooks-editor, .codex-plus-context-tuning) input[type="checkbox"]:disabled,
      input[type="checkbox"].codex-plus-checkbox:disabled {
        opacity: .45;
        cursor: not-allowed;
      }
      /* 设置页「语音输入服务」的行内控件（46-service-settings.js） */
      .codex-plus-service-controls { display: flex; flex-wrap: wrap; align-items: center; justify-content: flex-end; gap: 8px; flex-shrink: 0; max-width: 60%; }
      .codex-plus-service-input { width: min(320px, 46vw); }
      .codex-plus-service-input-short { width: 180px; }
      .codex-plus-service-input:disabled { opacity: .55; cursor: not-allowed; }
      .codex-plus-service-status { color: var(--codex-plus-text-secondary); font-size: 12px; }
      .codex-plus-service-status[data-tone="error"] { color: var(--codex-plus-danger, #dc2626); }
      .codex-plus-provider-key button, .codex-plus-provider-link { border: 0; padding: 0; background: transparent; color: var(--codex-plus-text-secondary); font: inherit; font-size: 12px; cursor: pointer; text-decoration: underline; text-underline-offset: 2px; align-self: flex-start; }
      .codex-plus-provider-key-add { display: flex; gap: 6px; }
      .codex-plus-provider-key-add input { flex: 1; min-width: 0; }
      .codex-plus-provider-key-add input[data-codex-provider-new-key-name] { flex: 0 0 120px; }
      /* 状态消息：从内容区挪到底部状态栏，这里只留内联用（如弹窗里）。 */
      .codex-plus-provider-status { margin: 0 0 10px; padding: 7px 10px; border-radius: 6px; background: var(--codex-plus-bg-elevated, var(--codex-plus-bg-hover)); white-space: pre-wrap; font-size: 12px; }
      .codex-plus-provider-status[data-tone="error"] { color: var(--codex-plus-danger, #dc2626); background: var(--codex-plus-danger-bg, rgba(220,38,38,.08)); }
      .codex-plus-provider-status[data-tone="ok"] { color: var(--codex-plus-success, #10a37f); }
      /* 底部状态栏：固定在面板底部，不再插入内容区。 */
      .codex-plus-provider-footer { flex: 0 0 auto; min-height: 24px; padding: 3px 16px; border-top: 1px solid var(--codex-plus-border-subtle, var(--codex-plus-border)); background: var(--codex-plus-nav-bg, var(--codex-plus-bg-secondary)); display: flex; align-items: center; font-size: 11px; color: var(--codex-plus-text-tertiary, var(--codex-plus-text-secondary)); user-select: none; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
      .codex-plus-provider-footer[data-tone="ok"] { color: var(--codex-plus-success, #10a37f); }
      .codex-plus-provider-footer[data-tone="error"] { color: var(--codex-plus-danger, #dc2626); }
      .codex-plus-provider-footer[data-tone="warn"] { color: var(--codex-plus-warning, #d97706); }
      /* 网关 / 直连模式 banner：更醒目的全宽横幅（比普通 note 更有存在感）。 */
      .codex-plus-provider-note { padding: 8px 10px; border-radius: 6px; background: var(--codex-plus-bg-elevated, var(--codex-plus-bg-hover)); color: var(--codex-plus-text-secondary); font-size: 12px; }
      .codex-plus-provider-empty { padding: 48px 24px; color: var(--codex-plus-text-secondary); }
      /* 详情改版：照 Codex 原生设置页——居中窄栏、14px 小节标题、圆角卡片里一行一项（左标题右控件）。 */
      .codex-plus-provider-detail { padding: 20px 32px 32px; }
      .codex-plus-provider-detail > * { max-width: 760px; margin-left: auto; margin-right: auto; }
      .codex-plus-provider-detail-header { align-items: center; padding: 0 0 4px; border-bottom: 0; }
      .codex-plus-provider-title { font-size: 20px; font-weight: 500; line-height: 28px; }
      .codex-plus-provider-group { gap: 0; padding: 0; margin-top: 24px; border-bottom: 0; }
      .codex-plus-provider-group > .codex-plus-provider-section-title { display: flex; align-items: center; min-height: 32px; padding: 0 0 6px; color: var(--codex-plus-text); font-size: 14px; font-weight: 500; letter-spacing: 0; line-height: 21px; text-transform: none; }
      .codex-plus-provider-card { box-sizing: border-box; min-width: 0; padding: 0 16px; border: 1px solid var(--codex-plus-settings-card-border); border-radius: var(--codex-plus-card-radius); background: var(--codex-plus-settings-card-bg); }
      .codex-plus-provider-card > * + * { border-top: 1px solid var(--codex-plus-border-subtle, var(--codex-plus-border)); }
      .codex-plus-provider-group-note { margin: 6px 4px 0; color: var(--codex-plus-text-secondary); font-size: 12px; line-height: 16px; }
      .codex-plus-provider-line { display: flex; align-items: center; justify-content: space-between; gap: 24px; box-sizing: border-box; min-height: 52px; padding: 12px 0; }
      .codex-plus-provider-line-copy { display: flex; flex: 1 1 auto; flex-direction: column; gap: 2px; min-width: 0; overflow-wrap: anywhere; }
      .codex-plus-provider-line-title { color: var(--codex-plus-text); font-size: 13px; font-weight: 500; line-height: 18px; }
      .codex-plus-provider-line-help { color: var(--codex-plus-text-secondary); font-size: 12px; line-height: 16px; }
      .codex-plus-provider-line-control { display: flex; flex: 0 1 60%; align-items: center; justify-content: flex-end; gap: 8px; min-width: 0; }
      .codex-plus-provider-line[data-stack="true"] { flex-direction: column; align-items: stretch; gap: 8px; }
      .codex-plus-provider-line[data-stack="true"] .codex-plus-provider-line-control { flex: none; width: 100%; }
      .codex-plus-provider-card .codex-plus-provider-input { min-height: 28px; padding: 4px 10px; border-color: var(--codex-plus-control-border); border-radius: var(--codex-plus-control-radius); background: var(--codex-plus-control-bg); }
      .codex-plus-provider-card .codex-plus-provider-input:focus { border-color: var(--codex-plus-focus, #2563eb); }
      .codex-plus-provider-card .codex-plus-provider-key { padding: 12px 0; border-radius: 0; }
      .codex-plus-provider-card .codex-plus-provider-key:hover { background: transparent; }
      .codex-plus-provider-card .codex-plus-provider-key-add { padding: 12px 0; }
      .codex-plus-provider-card .codex-plus-provider-help { padding: 12px 0; }
      .codex-plus-provider-page .codex-plus-action-button { box-sizing: border-box; min-height: 28px; border: 1px solid var(--codex-plus-control-border); border-radius: var(--codex-plus-control-radius); background: var(--codex-plus-button-bg); color: var(--codex-plus-text); font: inherit; font-size: 13px; cursor: pointer; }
      .codex-plus-provider-page .codex-plus-action-button:hover:not(:disabled):not([data-primary="true"]) { background: var(--codex-plus-button-hover-bg); }
      /* 重新设计：标题行吸顶，操作按钮始终可见；横向铺满详情区，内容仍对齐 760px 居中栏。 */
      .codex-plus-provider-detail > .codex-plus-provider-detail-header { position: sticky; top: -20px; z-index: 3; max-width: none; margin: 0 -32px; padding: 14px max(32px, calc((100% - 760px) / 2)); background: var(--codex-plus-settings-page-bg); border-bottom: 1px solid var(--codex-plus-border-subtle, var(--codex-plus-border)); }
      .codex-plus-provider-card .codex-plus-action-button[data-danger="true"]:not(:disabled) { color: var(--codex-plus-danger, #dc2626); }
      .codex-plus-provider-card .codex-plus-action-button:disabled { opacity: .5; cursor: default; }
      /* 结果提示：保存、测试、获取模型的结果贴在标题行下面，不再只在底部状态栏的小字里。 */
      .codex-plus-provider-banner { box-sizing: border-box; margin-top: 12px; padding: 8px 12px; border: 1px solid var(--codex-plus-settings-card-border); border-radius: var(--codex-plus-control-radius); background: var(--codex-plus-settings-card-bg); color: var(--codex-plus-text-secondary); font-size: 12px; line-height: 17px; white-space: pre-wrap; overflow-wrap: anywhere; }
      .codex-plus-provider-banner[data-tone="ok"] { color: var(--codex-plus-success, #10a37f); border-color: color-mix(in srgb, var(--codex-plus-success, #10a37f) 35%, transparent); }
      .codex-plus-provider-banner[data-tone="warn"] { color: var(--codex-plus-warning, #d97706); border-color: color-mix(in srgb, var(--codex-plus-warning, #d97706) 40%, transparent); }
      .codex-plus-provider-banner[data-tone="error"] { color: var(--codex-plus-danger, #dc2626); background: var(--codex-plus-danger-bg, rgba(220,38,38,.08)); border-color: color-mix(in srgb, var(--codex-plus-danger, #dc2626) 40%, transparent); }
      .codex-plus-provider-banner-action { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
      .codex-plus-provider-banner-action > button { flex: 0 0 auto; }
      /* 模型行编辑器：星标 | 模型名 | 窗口下拉 | 移除。 */
      .codex-plus-provider-model-list { display: flex; flex-direction: column; gap: 6px; width: 100%; min-width: 0; }
      .codex-plus-provider-model-row { display: grid; grid-template-columns: 28px minmax(0, 1fr) 120px auto; align-items: center; gap: 8px; }
      .codex-plus-provider-star { width: 28px; height: 28px; padding: 0; border: 0; border-radius: var(--codex-plus-control-radius); background: transparent; color: var(--codex-plus-text-tertiary, var(--codex-plus-text-secondary)); font-size: 15px; line-height: 1; cursor: pointer; }
      .codex-plus-provider-star:hover { background: var(--codex-plus-bg-hover); }
      .codex-plus-provider-star[data-active="true"] { color: var(--codex-plus-warning, #d97706); }
      .codex-plus-provider-model-remove { padding: 0 4px; border: 0; background: transparent; color: var(--codex-plus-text-secondary); font: inherit; font-size: 12px; text-decoration: underline; text-underline-offset: 2px; cursor: pointer; }
      .codex-plus-provider-model-add { align-self: flex-start; }
      /* 左侧列表：名称、模式标签下面补一行「默认模型 · 接口域名」。 */
      .codex-plus-provider-item-sub { margin-top: 3px; overflow: hidden; color: var(--codex-plus-text-tertiary, var(--codex-plus-text-secondary)); font-size: 11px; line-height: 15px; text-overflow: ellipsis; white-space: nowrap; }
      /* 卡片行收尾：没有控件的行不占右半边；「配置文件」折叠标题可点；网关接入提示在详情栏里做成圆角横幅。 */
      .codex-plus-provider-line-control:empty { display: none; }
      .codex-plus-provider-line-help .codex-plus-provider-link { vertical-align: baseline; }
      /* 吸顶标题行：top 抵掉详情区 20px 的上内边距，否则滚动时标题上方会漏出一条正文。 */
      /* 只有按钮的行：控件区按内容收窄，不占 60%，说明文字不被挤断。 */
      .codex-plus-provider-line[data-kind="action"] .codex-plus-provider-line-control { flex: 0 0 auto; }
      /* 供应商页的下拉：.codex-plus-menu-* 胶囊按钮和菜单，这里只管定位。
         菜单靠右对齐按钮，选项多（测试用模型）时限高滚动。 */
      .codex-plus-provider-menu { position: relative; display: inline-flex; min-width: 0; }
      .codex-plus-provider-menu .codex-plus-menu-trigger { max-width: 100%; }
      .codex-plus-provider-menu-label { min-width: 0; overflow: hidden; text-overflow: ellipsis; }
      .codex-plus-provider-menu-popover { top: calc(100% + 4px); right: 0; max-height: 320px; overflow-y: auto; }
      .codex-plus-provider-model-row .codex-plus-provider-menu { justify-self: end; }
      /* 聚合供应商：成员行（名称 + 标签 | 权重 / 模型数 + 开关），路由行（匹配 | 目标 | 优先级 | 移除）。 */
      .codex-plus-provider-agg-member .codex-plus-provider-line-title { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
      .codex-plus-provider-agg-member[data-selected="false"] .codex-plus-provider-line-title { color: var(--codex-plus-text-secondary); }
      .codex-plus-provider-card .codex-plus-provider-agg-number { width: 64px; text-align: right; }
      .codex-plus-provider-card .codex-plus-provider-agg-number:disabled { opacity: .45; }
      .codex-plus-provider-agg-label { color: var(--codex-plus-text-secondary); font-size: 12px; white-space: nowrap; }
      .codex-plus-provider-agg-route { display: grid; grid-template-columns: minmax(0, 1fr) auto auto 64px auto; align-items: center; gap: 8px; padding: 12px 0; }
      .codex-plus-provider-agg-route-error { grid-column: 1 / -1; color: var(--codex-plus-danger, #dc2626); font-size: 12px; }
      .codex-plus-provider-agg-route-add { padding: 12px 0; }
      /* 「配置文件」折叠标题：小节标题是 flex，原生三角会消失，自己画一个会转的箭头。 */
      details.codex-plus-provider-group > summary { cursor: pointer; list-style: none; gap: 6px; user-select: none; }
      details.codex-plus-provider-group > summary::-webkit-details-marker { display: none; }
      details.codex-plus-provider-group > summary::before { content: ""; width: 6px; height: 6px; margin: 0 2px 2px 1px; border-right: 1.5px solid var(--codex-plus-text-secondary); border-bottom: 1.5px solid var(--codex-plus-text-secondary); transform: rotate(-45deg); transition: transform .15s ease; }
      details.codex-plus-provider-group[open] > summary::before { transform: rotate(45deg); margin-bottom: 4px; }
      details.codex-plus-provider-group > summary:hover { color: var(--codex-plus-text); }
      details.codex-plus-provider-group > summary::after { content: "config.toml / auth.json"; margin-left: 4px; color: var(--codex-plus-text-tertiary, var(--codex-plus-text-secondary)); font-size: 12px; font-weight: 400; }
      details.codex-plus-provider-group:not([open]) > summary { padding-bottom: 0; }
      .codex-plus-provider-detail > .codex-plus-provider-note { box-sizing: border-box; margin-bottom: 12px; padding: 8px 12px; border: 1px solid var(--codex-plus-settings-card-border); border-radius: var(--codex-plus-control-radius); }
      .codex-plus-provider-sidebar-header { padding: 4px 8px 10px; color: var(--codex-plus-text-secondary); font-weight: 500; letter-spacing: 0; }
      .codex-plus-provider-sidebar-header .codex-plus-action-button { min-height: 24px; padding: 0 8px; font-size: 12px; }
      /*
       * 新版导航图标栏里的 Codex++ / 拓展入口：原生按钮只放图标，
       * 这里对齐它的尺寸。
       *
       * 用 [data-codex-plus-rail] 而不是逐个列 id——早先按 id 写，加第三个入口时
       * 漏掉了对应的选择器，那个图标容器就没有 20px 约束、撑成整个按钮宽，
       * 表现为图标偏左不居中。
       */
      [data-codex-plus-rail] {
        position: relative;
        flex: 0 0 auto;
        display: flex;
        align-items: center;
        justify-content: center;
      }
      [data-codex-plus-rail] > button {
        position: relative;
      }
      [data-codex-plus-rail] .codex-plus-rail-icon {
        width: var(--codex-plus-rail-icon-size, 20px);
        height: var(--codex-plus-rail-icon-size, 20px);
        display: inline-flex;
        align-items: center;
        justify-content: center;
      }
      [data-codex-plus-rail] .codex-plus-rail-icon svg {
        width: var(--codex-plus-rail-icon-size, 19px);
        height: var(--codex-plus-rail-icon-size, 19px);
        display: block;
      }
      [data-codex-plus-rail] .codex-plus-rail-icon .codex-plus-rail-logo {
        width: var(--codex-plus-rail-icon-size, 20px);
        height: var(--codex-plus-rail-icon-size, 20px);
        display: block;
        pointer-events: none;
        user-select: none;
      }
      /* 图标栏是纯图标，状态点挂在按钮右上角，不占布局。 */
      #${codexPlusRailNavId} .codex-plus-sidebar-nav-status {
        position: absolute;
        top: 2px;
        right: 2px;
        margin-left: 0;
        width: 6px;
        height: 6px;
      }
      /*
       * 我们的页面是叠加在 Codex 之上的，Codex 并不知道，所以它自己那个
       * 原生入口的选中态会一直留着，看起来像 rail 上同时亮两个。
       * 「探索」入口没有 data-sidebar-destination，也要一起处理。
       * 页面打开时给根节点打标记，用 CSS 把原生选中项压成未选中；
       * 关掉页面即移除标记，原生状态自动恢复——比改它的按钮属性稳，
       * 不会和 React 的重渲染打架。
       * 颜色取自当前主题下真实未选中项（见 syncCodexPlusRailNativeSelection），
       * 主题切换时下次同步会重算。
       */
      html[data-codex-plus-page-open] nav[data-app-navigation-rail] button[aria-current="page"]:not([data-codex-plus-rail] button, :hover, [aria-expanded="true"], [data-state="open"]) {
        color: var(--codex-plus-rail-dim, var(--codex-plus-text-tertiary, currentColor)) !important;
      }
      html[data-codex-plus-page-open] nav[data-app-navigation-rail] button[aria-current="page"]:not([data-codex-plus-rail] button, :hover, [aria-expanded="true"], [data-state="open"])::before {
        opacity: 0 !important;
      }
      html[data-codex-plus-page-open] nav[data-app-navigation-rail] button[aria-current="page"]:not([data-codex-plus-rail] button, :hover, [aria-expanded="true"], [data-state="open"]) * {
        color: var(--codex-plus-rail-dim, var(--codex-plus-text-tertiary, currentColor)) !important;
      }
      /*
       * 页面 overlay 的 left 由 positionCodexPlusPage 按图标栏右边界算好写进来。
       *
       * 关键：写进来的必须是**布局坐标**（视觉值 / zoom），因为 overlay 自己在缩放
       * 空间里布局，宽度也要用同一个空间的量。width 的 calc(100vw / zoom - left - right)
       * 把右边贴到原生内容区的右边缘；三个量都除过 zoom，缩放后才正好补齐。
       * 注意：本段在 JS 模板字符串里，注释里不能出现反引号，否则会提前闭合。
       *
       * 右/下各留一圈槽（原生是 4px）并给四角加圆角，对齐官方面板的观感：
       * 官方页面面板 [_PageSurface_] 的 rect 与我们这块 overlay 完全相同（都是
       * [52, 44, 1663, 940]），四角 12px；它外面套了一个 padding: 0 4px 4px 0 的槽，
       * 右、下能看到底色。我们原先 right/bottom 贴 0 且无圆角，于是方角并且比官方
       * 多占 4px，用户反馈「少一个圆角」就是这个。
       * 圆角值由 positionCodexPlusPage 量官方面板写入，四个角一起用，不做左右区分。
       * overflow: hidden 让圆角真正裁到内容；内容都在 .codex-plus-modal-content 内，
       * 没有依赖溢出显示的全屏浮层，切掉是安全的。
       */
      .${codexPlusPageClass} {
        position: fixed;
        top: var(--codex-plus-page-top, 0px);
        right: var(--codex-plus-page-right, 0px);
        bottom: var(--codex-plus-page-bottom, 0px);
        left: var(--codex-plus-page-left, 0px);
        width: calc(100vw / var(--codex-plus-zoom, 1) - var(--codex-plus-page-left, 0px) - var(--codex-plus-page-right, 0px));
        height: calc(100vh / var(--codex-plus-zoom, 1) - var(--codex-plus-page-top, 0px) - var(--codex-plus-page-bottom, 0px));
        border-radius: var(--codex-plus-page-radius, 0px) var(--codex-plus-page-radius-end, var(--codex-plus-page-radius, 0px)) var(--codex-plus-page-radius-end, var(--codex-plus-page-radius, 0px)) var(--codex-plus-page-radius, 0px);
        overflow: hidden;
        /* 旧外壳直接挂到 body，保留原来的覆盖层级。 */
        z-index: 2147482000;
        display: block;
        background: var(--codex-plus-bg-primary, #fff);
        pointer-events: auto;
        -webkit-app-region: no-drag;
      }
      .${codexPlusPageClass}[data-codex-plus-workspace-page] {
        position: absolute;
        /* 原生工作区内只占内容层，浮层由宿主排序。 */
        z-index: 1;
        width: auto;
        height: auto;
      }
      html[data-codex-plus-legacy-page-open] [data-app-shell-titlebar] {
        visibility: visible !important;
        z-index: 2147482001 !important;
      }
      /* 只在旧外壳整页覆盖时提层；原生悬浮状态由侧栏局部观察器同步，避免根节点 :has 的全页样式失效。 */
      html[data-codex-plus-legacy-page-open] aside.app-shell-left-panel[data-codex-plus-native-peek-open] {
        z-index: 2147482002 !important;
      }
      html[data-codex-plus-legacy-page-open] .codex-plus-rail-peek {
        z-index: 2147482003;
      }
      /* 图标栏按钮提示的兜底外观：找不到原生提示样式类时使用，优先复用 Codex 原生 tooltip 令牌（#3573）。 */
      .codex-plus-rail-tooltip-fallback {
        max-width: 320px;
        padding: var(--tooltip-padding-block, 5px) var(--tooltip-padding-inline, 12px);
        border: 1px solid var(--tooltip-border-color, rgba(255, 255, 255, 0.12));
        border-radius: var(--tooltip-border-radius, 20px);
        background: var(--tooltip-background-color, #181818);
        box-shadow: var(--tooltip-box-shadow, var(--shadow-dropdown-overlay, 0 8px 18px 0 rgba(0, 0, 0, 0.24)));
        color: var(--tooltip-text-color, #ffffff);
        font-size: 13px;
        font-weight: 430;
        line-height: 18px;
        letter-spacing: -0.15px;
        white-space: nowrap;
      }
      /*
       * 新外壳下页面从窗口顶边铺起（positionCodexPlusPage 量到标题栏叠在原生面板上时打 inset 标记）：
       * 原生标题栏本身透明，按宿主原有叠层浮在工作区内容上；
       * 只比页面高一级，仍在我们的弹窗、提示之下。
       * 页面内容让出标题栏的高度；让出的那条不能再声明 no-drag，否则会盖掉标题栏的拖动区，
       * 页面开着时就拖不动窗口了，所以 no-drag 只给内容区里的元素。
       * 清掉要写 initial：Chromium 把写出来的 none 也算成 no-drag，只有 initial / unset 才真是「不声明」。
       */
      .${codexPlusPageClass}[data-codex-plus-titlebar="inset"],
      .${codexPlusPageClass}[data-codex-plus-titlebar="inset"] > .codex-plus-modal-content {
        -webkit-app-region: initial;
      }
      .${codexPlusPageClass}[data-codex-plus-titlebar="inset"] > .codex-plus-modal-content {
        box-sizing: border-box;
        padding-top: var(--codex-plus-page-inset-top, 0px);
      }
      .${codexPlusPageClass}[data-codex-plus-titlebar="inset"] > .codex-plus-modal-content > * {
        -webkit-app-region: no-drag;
      }
      .${codexPlusPageClass} .codex-plus-modal-content {
        width: auto;
        height: 100%;
        max-height: none;
        border: 0;
        border-radius: 0;
        background: var(--codex-plus-bg-primary, #fff);
        box-shadow: none;
      }
      .${codexPlusPageClass} .codex-plus-modal-header {
        width: 100%;
        margin: 0;
        padding: 16px 24px 10px;
      }
      .${codexPlusPageClass} .codex-plus-modal-body {
        width: 100%;
        margin: 0;
        padding: 4px 32px 32px;
      }
      /* 两栏：左侧自己的面板（导航 / 列表），右侧内容区。观感对齐 Codex 原生页面。 */
      .${codexPlusPageClass} .codex-plus-page-layout {
        display: flex;
        flex: 1 1 auto;
        min-height: 0;
        width: 100%;
      }
      :is(.${codexPlusPageClass}, .codex-plus-rail-peek) .codex-plus-page-nav {
        width: 260px;
        flex: 0 0 260px;
        display: flex;
        flex-direction: column;
        min-height: 0;
        border-right: 1px solid var(--codex-plus-border-subtle);
      }
      :is(.${codexPlusPageClass}, .codex-plus-rail-peek) .codex-plus-page-nav-header {
        flex: 0 0 auto;
        padding: 4px 16px 10px;
      }
      :is(.${codexPlusPageClass}, .codex-plus-rail-peek) .codex-plus-page-nav-title {
        font-size: 15px;
        font-weight: 600;
        color: var(--codex-plus-text);
      }
      :is(.${codexPlusPageClass}, .codex-plus-rail-peek) .codex-plus-page-nav-body {
        flex: 1 1 auto;
        min-height: 0;
        overflow-y: auto;
        overscroll-behavior: contain;
        padding: 4px 10px 16px;
        scrollbar-width: thin;
        scrollbar-color: color-mix(in srgb, var(--codex-plus-text, currentColor) 24%, transparent) transparent;
        /*
         * 左面板是导航/列表，不是内容：拖动时不该把条目文字或分组标题选蓝
         * （列表项本来就是整行可点，选中态由 data-active 表达）。
         * 右侧详情区不设，那里的描述文字要能复制。
         */
        user-select: none;
        -webkit-user-select: none;
      }
      .${codexPlusPageClass} .codex-plus-page-main {
        flex: 1 1 auto;
        min-width: 0;
        display: flex;
        flex-direction: column;
        min-height: 0;
      }
      .codex-plus-page-nav-item {
        display: flex;
        align-items: center;
        gap: 8px;
        width: 100%;
        padding: 7px 10px;
        border: 0;
        border-radius: 8px;
        background: transparent;
        color: var(--codex-plus-text-secondary);
        font: inherit;
        font-size: 13px;
        text-align: left;
        cursor: pointer;
      }
      .codex-plus-page-nav-item:hover { background: var(--codex-plus-bg-hover); }
      .codex-plus-page-nav-item[data-active="true"] {
        background: var(--codex-plus-bg-selected);
        color: var(--codex-plus-text);
      }
      .codex-plus-page-nav-item-text { flex: 1 1 auto; min-width: 0; display: flex; flex-direction: column; gap: 1px; }
      .codex-plus-page-nav-item-name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
      .codex-plus-page-nav-item-meta { font-size: 13px; color: var(--codex-plus-text-tertiary); }
      .codex-plus-page-nav-item-state {
        flex: 0 0 auto;
        width: 7px;
        height: 7px;
        border-radius: 999px;
        background: var(--codex-plus-text-tertiary);
      }
      .codex-plus-page-nav-item-state[data-state="on"] { background: var(--codex-plus-success, #10a37f); }
      .codex-plus-page-nav-group { margin-bottom: 10px; }
      .codex-plus-page-nav-group-head {
        display: flex;
        align-items: center;
        justify-content: space-between;
        padding: 4px 10px;
        color: var(--codex-plus-text-tertiary);
        font-size: 13px;
        text-transform: uppercase;
        letter-spacing: .04em;
      }
      .codex-plus-page-nav-group-count {
        min-width: 16px;
        padding: 0 5px;
        border-radius: 999px;
        background: var(--codex-plus-bg-hover);
        text-align: center;
        font-size: 13px;
      }
      .codex-plus-page-nav-group-tail { display: inline-flex; align-items: center; gap: 6px; }
      .codex-plus-page-nav-group-action {
        border: 0;
        background: transparent;
        color: var(--codex-plus-text-tertiary);
        font: inherit;
        font-size: 13px;
        cursor: pointer;
        padding: 0 2px;
      }
      .codex-plus-page-nav-group-action:hover { color: var(--codex-plus-text); }
      .codex-plus-page-nav-item-action {
        flex: 0 0 auto;
        padding: 2px 8px;
        border: 1px solid var(--codex-plus-border);
        border-radius: 6px;
        color: var(--codex-plus-text-secondary);
        font-size: 13px;
      }
      .codex-plus-page-nav-item:hover .codex-plus-page-nav-item-action {
        background: var(--codex-plus-bg-selected);
        color: var(--codex-plus-text);
      }
      .codex-plus-modal-close {
        border: 0;
        background: transparent;
        color: var(--codex-plus-text-secondary);
        font-size: 20px;
        cursor: pointer;
        pointer-events: auto;
        -webkit-app-region: no-drag;
      }
      .codex-plus-modal-body {
        flex: 1 1 auto;
        min-height: 0;
        overflow-y: auto;
        overscroll-behavior: contain;
        scrollbar-gutter: stable;
        padding: 4px 20px 16px;
        scrollbar-width: thin;
        scrollbar-color: color-mix(in srgb, var(--codex-plus-text, currentColor) 24%, transparent) transparent;
      }
      .codex-plus-modal-body::-webkit-scrollbar { width: 10px; }
      .codex-plus-modal-body::-webkit-scrollbar-track { background: transparent; }
      .codex-plus-modal-body::-webkit-scrollbar-thumb {
        border: 2px solid transparent;
        border-radius: 999px;
        background: color-mix(in srgb, var(--codex-plus-text, currentColor) 24%, transparent);
        background-clip: padding-box;
      }
      .codex-plus-modal-body::-webkit-scrollbar-thumb:hover { background: color-mix(in srgb, var(--codex-plus-text, currentColor) 36%, transparent); background-clip: padding-box; }
      .codex-plus-row {
        display: flex;
        align-items: flex-start;
        justify-content: space-between;
        gap: 12px;
        padding: 10px 0;
        border-top: 1px solid var(--codex-plus-border);
      }
      .codex-plus-row:first-child { border-top: 0; }
      .codex-plus-row-title { font-weight: 550; line-height: 1.35; }
      .codex-plus-row-description { margin-top: 2px; color: var(--codex-plus-text-secondary); font-size: 13px; line-height: 1.4; }
      .codex-plus-row-description[data-codex-plus-native-fast-status][data-failed="true"] { color: var(--codex-plus-warning, #d97706); }
      .codex-plus-model-compat-warning { margin-top: 6px; color: var(--codex-plus-warning, #d97706); font-size: 13px; line-height: 1.45; }
      .codex-plus-toggle {
        width: 42px;
        height: 24px;
        border: 0;
        border-radius: 999px;
        background: var(--codex-plus-switch-off);
        padding: 2px;
      }
      .codex-plus-toggle span {
        display: block;
        width: 20px;
        height: 20px;
        border-radius: 999px;
        background: var(--codex-plus-switch-thumb, #fff);
        transition: transform .12s ease;
      }
      .codex-plus-toggle,
      .codex-plus-action-button,
      .codex-plus-issue-button,
      .codex-plus-backend-status {
        flex-shrink: 0;
        align-self: center;
      }
      .codex-plus-toggle[data-enabled="true"] { background: var(--codex-plus-switch-on); }
      .codex-plus-toggle[data-enabled="true"] span { transform: translateX(18px); }
      .codex-plus-toggle[data-pending="true"],
      .codex-plus-toggle:disabled { cursor: not-allowed; opacity: .55; }
      .codex-plus-width-control { display: flex; align-items: center; justify-content: flex-end; gap: 8px; min-width: 176px; align-self: center; }
      .codex-plus-width-input {
        width: 78px;
        height: 26px;
        box-sizing: border-box;
        border: 1px solid var(--codex-plus-control-border, var(--codex-plus-border));
        border-radius: 7px;
        background: var(--codex-plus-control-bg, var(--codex-plus-bg-secondary));
        color: var(--codex-plus-text);
        font-size: 13px;
        font-family: inherit;
        padding: 0 8px;
      }
      .codex-plus-width-input:disabled { opacity: .55; cursor: not-allowed; }
      .codex-plus-settings input.codex-plus-daily-project-path { width: min(20em, 32%); min-width: 5em; text-align: start; }
      .codex-plus-about { color: var(--codex-plus-text-secondary); line-height: 1.5; }
      .codex-plus-panel[hidden] { display: none; }
      .codex-plus-action-button,
      .codex-plus-issue-button { border: 1px solid var(--codex-plus-control-border, var(--codex-plus-border)); border-radius: 7px; background: var(--codex-plus-button-bg); color: var(--codex-plus-text); font-size: 13px;
        font-family: inherit; padding: 6px 8px; }
      .codex-plus-form-field {
        display: grid;
        gap: 4px;
        margin-top: 10px;
        /* issue #2359：原来是写死的 #d4d4d8，浅色主题下对比度只有 1.38:1（≈看不见）。
           标签文字改跟主题走。 */
        color: var(--codex-plus-text-secondary);
        font-size: 13px;
        font-family: inherit;
        text-align: left;
      }
      .codex-plus-form-field input {
        width: min(520px, 72vw);
        border: 1px solid rgba(255,255,255,.18);
        border-radius: 8px;
        background: #18181b;
        color: #f4f4f5;
        padding: 8px 10px;
        font: 13px ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
      }
      .codex-plus-form-message {
        min-height: 18px;
        margin-top: 10px;
        color: #a1a1aa;
        font-size: 13px;
        font-family: inherit;
        text-align: left;
      }
      .codex-plus-form-message[data-status="ok"] { color: var(--codex-plus-success, #10a37f); }
      .codex-plus-form-message[data-status="failed"] { color: var(--codex-plus-danger, #dc2626); }
      .codex-plus-form-message[data-status="loading"] { color: var(--codex-plus-warning, #d97706); }
      .codex-plus-backend-status { display: grid; gap: 4px; min-width: 132px; justify-items: end; }
      .codex-plus-backend-label { color: #a1a1aa; font-size: 13px; }
      .codex-plus-backend-label[data-status="ok"] { color: var(--codex-plus-success, #10a37f); }
      .codex-plus-backend-label[data-status="failed"] { color: var(--codex-plus-danger, #dc2626); }
      .codex-plus-backend-label[data-status="degraded"] { color: var(--codex-plus-warning, #d97706); }
      /*
       * 注入面板的语义色板：前景/背景必须取自同一套 token，且都要能被主题切换带走。
       *
       * issue #2359（Windows 浅色主题下黑底黑字）：旧写法在中间塞了一整层
       * --token-* 回退名（--token-bg-primary / --token-text-primary /
       * --token-border / --token-list-hover-background / --token-text-default /
       * --token-bg-fog / --token-text-tertiary …）。实测 Codex 客户端（26.9xx）
       * 的产物里这些名字**一个都不存在**——真正在用的一套是 --color-token-*。
       * 于是三级回退链的中间那级永远落空，浅色主题下只靠最后一级写死的深色值
       * 兜底，前景与背景各自独立兜底时明度撞在一起，就成了黑底黑字。
       * 这里把死名删掉，直接接到确实存在、且**由 Codex 自己按主题重算**的
       * --color-token-* 上；末级兜底仅作最后保险，不再承担主题判断。
       */
      :root {
        --codex-plus-bg-primary: var(--color-token-bg-primary, var(--color-token-main-surface-primary, #fff));
        --codex-plus-bg-secondary: var(--color-token-bg-secondary, var(--codex-plus-bg-primary));
        --codex-plus-bg-elevated: var(--color-token-dropdown-background, var(--color-token-bg-secondary, var(--codex-plus-bg-primary)));
        --codex-plus-bg-hover: var(--color-token-interactive-bg-secondary-hover, var(--color-token-list-hover-background, rgba(0,0,0,.06)));
        --codex-plus-bg-selected: var(--color-token-interactive-bg-secondary-selected, var(--codex-plus-bg-hover));
        --codex-plus-text: var(--color-token-text-primary, var(--color-token-foreground, #171717));
        --codex-plus-text-secondary: var(--color-token-text-secondary, var(--codex-plus-text));
        --codex-plus-text-tertiary: var(--color-token-text-tertiary, var(--codex-plus-text-secondary));
        --codex-plus-border: var(--color-token-border-light, var(--color-token-border, var(--color-token-border-default, rgba(0,0,0,.12))));
        --codex-plus-border-subtle: var(--codex-plus-border);
        --codex-plus-focus: var(--color-token-focus-border, var(--color-border-focus, currentColor));
        --codex-plus-danger: var(--color-text-danger, #dc2626);
        --codex-plus-danger-bg: var(--color-background-danger-soft, rgba(220,38,38,.1));
        --codex-plus-success: var(--color-text-success, #15803d);
        --codex-plus-warning: var(--color-text-warning, #a16207);
        /*
         * 设置类页面（设置主页、拓展、供应商）直接取 Codex 原生设置页用的那几个变量：
         * 开关是原生 Switch 的 --switch-*，卡片是 --color-background-panel，内容区是 --color-surface，
         * 左栏照原生侧栏「surface 65% 叠在工作区底色上」混出来。主题、强调色切换都跟着走。
         * 这几个名字以前只有引用、从没定义过，一直落在写死的兜底色上。
         */
        --codex-plus-switch-on: var(--switch-track-color-checked, var(--color-token-focus-border, #0285ff));
        --codex-plus-switch-off: var(--switch-track-color, color-mix(in oklab, var(--codex-plus-text) 10%, transparent));
        --codex-plus-switch-thumb: var(--switch-thumb-color, #fff);
        --codex-plus-settings-page-bg: var(--color-surface, var(--color-token-main-surface-primary, var(--codex-plus-bg-primary)));
        --codex-plus-settings-card-bg: var(--color-background-panel, var(--codex-plus-bg-secondary));
        --codex-plus-settings-card-border: var(--color-token-border, var(--codex-plus-border));
        --codex-plus-nav-bg: color-mix(in oklab, var(--codex-plus-settings-page-bg) 65%, var(--app-color-background-elevated-secondary-opaque, var(--codex-plus-bg-primary)));
        --codex-plus-nav-hover-bg: var(--color-background-secondary-ghost-hover, var(--codex-plus-bg-hover));
        --codex-plus-nav-selected-bg: var(--color-background-secondary-soft-alpha, var(--codex-plus-bg-selected));
        --codex-plus-control-bg: var(--color-background-primary-soft-alpha, transparent);
        --codex-plus-control-border: var(--color-token-border, var(--codex-plus-border));
        --codex-plus-button-bg: var(--color-background-secondary-soft-alt, color-mix(in oklab, var(--codex-plus-text) 5%, transparent));
        --codex-plus-button-hover-bg: var(--color-background-secondary-soft-hover, var(--codex-plus-bg-hover));
        /* 原生圆角都乘 --codex-corner-radius-scale：按钮 / 导航项 10px、卡片 16px（缩放 1.25 时即 12.5 / 20）。 */
        --codex-plus-control-radius: calc(10px * var(--codex-corner-radius-scale, 1));
        --codex-plus-card-radius: calc(16px * var(--codex-corner-radius-scale, 1));
        /* 注入浮层统一层级阶梯，避免各分片散落魔数 z-index。 */
        --codex-plus-z-popover: 2147483640;
        --codex-plus-z-hints: 2147483645;
        --codex-plus-z-modal: 2147483646;
        --codex-plus-z-toast: 2147483647;
      }
      :where(.${moreMenuClass}, .${actionTooltipClass}, .codex-delete-toast, .codex-delete-confirm-overlay, .codex-plus-modal-overlay, .${codexPlusPageClass}) {
        color: var(--codex-plus-text);
        font-family: inherit;
      }
      .${moreMenuClass} {
        border-color: var(--codex-plus-border);
        border-radius: var(--border-radius-lg, 8px);
        background: var(--codex-plus-bg-elevated);
        color: var(--codex-plus-text);
        box-shadow: var(--ui-menu-shadow, var(--shadow-300, 0 8px 24px rgba(0,0,0,.16)));
      }
      .codex-session-more-menu-item { border-radius: var(--border-radius-sm, 6px); font-family: inherit; }
      .codex-session-more-menu-item:hover,
      .codex-session-more-menu-item:focus-visible { background: var(--codex-plus-bg-hover); }
      .${actionTooltipClass} {
        border-color: var(--codex-plus-border);
        border-radius: var(--border-radius-md, 6px);
        background: var(--codex-plus-bg-elevated);
        color: var(--codex-plus-text);
        font-family: inherit;
        font-size: 13px;
        line-height: 16px;
        padding: 6px 8px;
        box-shadow: var(--tooltip-box-shadow, var(--shadow-200, 0 4px 12px rgba(0,0,0,.14)));
      }
      .codex-delete-confirm-overlay,
      .codex-plus-modal-overlay { background: var(--color-background-surface-under, rgba(0,0,0,.32)); backdrop-filter: blur(1px); }
      .codex-delete-confirm-content,
      .codex-plus-modal-content {
        border-color: var(--codex-plus-border);
        border-radius: var(--border-radius-xl, 12px);
        background: var(--codex-plus-bg-primary);
        color: var(--codex-plus-text);
        font-family: inherit;
        box-shadow: var(--shadow-400, 0 16px 48px rgba(0,0,0,.2));
      }
      .codex-delete-confirm-message,
      .codex-plus-row-description,
      .codex-plus-about,
      .codex-plus-backend-label,
      .codex-plus-form-message,
      .codex-delete-confirm-actions button,
      .codex-plus-action-button,
      .codex-plus-issue-button {
        min-height: 32px;
        border: 1px solid var(--codex-plus-border);
        border-radius: var(--border-radius-lg, 8px);
        background: var(--codex-plus-bg-secondary);
        color: var(--codex-plus-text);
        font: inherit;
        font-size: 13px;
        line-height: 18px;
        padding: 5px 10px;
      }
      .codex-delete-confirm-actions button:hover,
      .codex-delete-confirm-actions button:focus-visible,
      .codex-plus-action-button:hover,
      .codex-plus-action-button:focus-visible,
      .codex-plus-issue-button:hover,
      .codex-plus-issue-button:focus-visible {
        border-color: var(--codex-plus-border);
        background: var(--codex-plus-bg-hover);
        color: var(--codex-plus-text);
      }
      .codex-delete-confirm-actions button:focus-visible,
      .codex-plus-action-button:focus-visible,
      .codex-plus-issue-button:focus-visible {
        outline: 2px solid var(--codex-plus-focus, var(--codex-plus-switch-on, #3485ff));
        outline-offset: 1px;
      }
      .codex-delete-confirm-actions [data-codex-delete-confirm="true"],
      .codex-delete-confirm-actions [data-codex-delete-confirm="true"]:hover,
      .codex-delete-confirm-actions [data-codex-delete-confirm="true"]:focus-visible {
        border-color: var(--color-border-danger, #dc2626);
        background: var(--color-background-danger-solid, #dc2626);
        color: var(--color-text-danger-solid, #fff);
      }
      .codex-plus-modal-close { border-color: var(--codex-plus-border); color: var(--codex-plus-text-secondary); border-radius: var(--border-radius-lg, 8px); }
      .codex-plus-modal-close:hover,
      .codex-plus-modal-close:focus-visible { background: var(--codex-plus-bg-hover); color: var(--codex-plus-text); outline: none; }
      .${codexPlusPageClass},
      .${codexPlusPageClass} .codex-plus-modal-content {
        background: var(--codex-plus-bg-primary) !important;
        color: var(--codex-plus-text) !important;
      }
      .${codexPlusPageClass} .codex-plus-modal-content { border-color: transparent; }
      /*
       * 新外壳下原生页面只有面板一个底色：positionCodexPlusPage 量到面板颜色时打 surface 标记，
       * 页面底、内容区、左栏、顶部页签栏和底部状态栏统一用它（内联的主题变量要用 !important 才压得住）。
       * 梦皮壁纸模式的规则选择器更具体，仍由它把这些变量改成透明。
       */
      .${codexPlusPageClass}[data-codex-plus-surface="native"] {
        --codex-plus-bg-primary: var(--codex-plus-shell-surface) !important;
        --codex-plus-settings-page-bg: var(--codex-plus-shell-surface) !important;
        --codex-plus-nav-bg: var(--codex-plus-shell-surface) !important;
      }
      .${codexPlusPageClass}[data-codex-plus-surface="native"] :is(.codex-plus-page-nav, .codex-plus-provider-sidebar, .codex-plus-task-sidebar) {
        border-right-color: transparent !important;
      }
      /*
       * 侧栏展开时照原生页面画：原生是「侧栏一层灰，面板从侧栏右边起、带圆角」。
       * 有左栏的页面整块透明，左栏宽度对齐原生侧栏，于是左栏底下透出的就是原生侧栏的灰，
       * 内容区底下透出的就是原生面板，拐角是原生面板自己的圆角，颜色、半透明都和原生同源。
       * 被透出来的原生会话列表和原生页面内容在页面开着时藏起来（只是 visibility，不动布局）。
       * 没有左栏的页面仍是不透明的整块面板，不受影响。
       */
      .${codexPlusPageClass}[data-codex-plus-surface="native"][data-codex-plus-sidebar="open"]:has(:is(.codex-plus-page-nav, .codex-plus-provider-sidebar, .codex-plus-task-sidebar)) {
        border-radius: 0 !important;
        background: transparent !important;
      }
      .${codexPlusPageClass}[data-codex-plus-surface="native"][data-codex-plus-sidebar="open"]:has(:is(.codex-plus-page-nav, .codex-plus-provider-sidebar, .codex-plus-task-sidebar)) :is(.codex-plus-modal-content, .codex-plus-task-list-pane, .codex-plus-task-detail, .codex-plus-provider-tabs, .codex-plus-provider-footer, .codex-plus-task-status) {
        background: transparent !important;
        border-top-color: transparent !important;
        border-bottom-color: transparent !important;
      }
      .${codexPlusPageClass}[data-codex-plus-surface="native"][data-codex-plus-sidebar="open"] :is(.codex-plus-page-nav, .codex-plus-provider-sidebar, .codex-plus-task-sidebar) {
        box-sizing: border-box;
        width: var(--codex-plus-native-sidebar-width) !important;
        flex-basis: var(--codex-plus-native-sidebar-width) !important;
        background: transparent !important;
      }
      html[data-codex-plus-page-open] [data-app-shell-active-page="true"] {
        visibility: hidden !important;
      }
      /* 旧外壳会把外层标题栏提层。功能页打开期间单独隐藏其中的会话标题和操作。 */
      html[data-codex-plus-page-open] [data-app-shell-titlebar] [data-app-shell-main-titlebar] {
        visibility: hidden !important;
      }
      /* 新外壳把标题栏也放在活动页内。只露出原生导航，避免同时露出被覆盖的会话标题和操作。 */
      html[data-codex-plus-page-open] [data-app-shell-active-page="true"] [data-app-shell-titlebar] :is([data-app-shell-sidebar-history], [data-app-shell-sidebar-trigger]) {
        visibility: visible !important;
      }
      html[data-codex-plus-page-sidebar="open"] aside.app-shell-left-panel {
        pointer-events: none;
      }
      html[data-codex-plus-page-sidebar="open"] aside.app-shell-left-panel nav[data-app-navigation-rail] {
        pointer-events: auto;
      }
      html[data-codex-plus-page-sidebar="open"] [data-sidebar-navigation-root] {
        visibility: hidden !important;
      }
      /*
       * 侧栏收起时原生侧栏是悬浮的：内容铺满，鼠标停在图标栏入口（或窗口左边缘）上才浮出一张圆角卡片，移开就收起。
       * 设置页（以及在它里面打开的供应商）和拓展的左栏照着浮（开合由 installCodexPlusNavPeek 打 data-codex-plus-nav-peek）。
       * 卡片的位置和样式照原生悬浮侧栏：上下左各留 4px（my-1 ms-1），圆角、底色、描边、阴影取原生的令牌。
       * modal-content 是 inline-size 容器，自带布局包含，就是卡片的定位参照。
       */
      .${codexPlusPageClass}[data-codex-plus-sidebar="floating"] .codex-plus-modal-content > .codex-plus-page-layout > .codex-plus-page-nav {
        position: absolute;
        z-index: 3;
        top: calc(var(--codex-plus-page-inset-top, 0px) + 4px);
        bottom: 4px;
        left: 4px;
        box-sizing: border-box;
        width: var(--codex-plus-native-peek-width, 284px) !important;
        flex-basis: auto !important;
        overflow: hidden;
        border-right: 0 !important;
        border-radius: var(--app-shell-sidebar-popover-radius, 12px);
        background: var(--app-shell-sidebar-popover-background, var(--codex-plus-nav-bg)) !important;
        box-shadow: inset 0 0 0 var(--hairline, .5px) var(--app-shell-sidebar-popover-border, var(--codex-plus-border)), var(--shadow-card, 0 8px 24px rgba(0, 0, 0, .24));
        opacity: 0;
        transform: translateX(calc(var(--spacing, 4px) * -1.5));
        visibility: hidden;
        pointer-events: none;
        transition: opacity .2s ${codexPlusSidebarPeekEase}, transform .2s ${codexPlusSidebarPeekEase}, visibility 0s linear .2s;
      }
      .${codexPlusPageClass}[data-codex-plus-sidebar="floating"][data-codex-plus-nav-peek="true"] .codex-plus-modal-content > .codex-plus-page-layout > .codex-plus-page-nav {
        opacity: 1;
        transform: none;
        visibility: visible;
        pointer-events: auto;
        transition: opacity .3s ${codexPlusSidebarPeekEase}, transform .3s ${codexPlusSidebarPeekEase};
      }
      /*
       * 别的入口（没打开的页面，或者正在看原生页面时）浮出的独立卡片（showCodexPlusRailPeek）：
       * 外框照原生悬浮侧栏，位置由脚本量好写在 left / top / bottom / width；里面的左栏和页面里的同一套样式。
       */
      .codex-plus-rail-peek {
        position: fixed;
        z-index: 40;
        box-sizing: border-box;
        display: flex;
        overflow: hidden;
        border-radius: var(--app-shell-sidebar-popover-radius, 12px);
        background: var(--app-shell-sidebar-popover-background, var(--codex-plus-nav-bg));
        box-shadow: inset 0 0 0 var(--hairline, .5px) var(--app-shell-sidebar-popover-border, var(--codex-plus-border)), var(--shadow-card, 0 8px 24px rgba(0, 0, 0, .24));
        color: var(--codex-plus-text);
        opacity: 0;
        transform: translateX(calc(var(--spacing, 4px) * -1.5));
        visibility: hidden;
        pointer-events: none;
        transition: opacity .2s ${codexPlusSidebarPeekEase}, transform .2s ${codexPlusSidebarPeekEase}, visibility 0s linear .2s;
        -webkit-app-region: no-drag;
      }
      .codex-plus-rail-peek[data-open="true"] {
        opacity: 1;
        transform: none;
        visibility: visible;
        pointer-events: auto;
        transition: opacity .3s ${codexPlusSidebarPeekEase}, transform .3s ${codexPlusSidebarPeekEase};
      }
      .codex-plus-rail-peek-content { display: flex; flex: 1 1 auto; min-width: 0; min-height: 0; }
      .codex-plus-rail-peek .codex-plus-page-nav {
        width: 100% !important;
        flex: 1 1 auto !important;
        border-right: 0 !important;
        background: transparent !important;
      }
      .codex-plus-modal-body { scrollbar-color: var(--codex-plus-text-tertiary) transparent; }
      .codex-plus-modal-body::-webkit-scrollbar-thumb { background: color-mix(in srgb, var(--codex-plus-text-tertiary) 45%, transparent); background-clip: padding-box; }
      .codex-plus-modal-body::-webkit-scrollbar-thumb:hover { background: var(--codex-plus-text-tertiary); background-clip: padding-box; }
      .codex-plus-row { border-top-color: var(--codex-plus-border-subtle); }
      .codex-plus-toggle { background: var(--color-background-secondary-solid, var(--codex-plus-text-tertiary)); }
      .codex-plus-toggle span { background: var(--color-token-bg-primary, #fff); box-shadow: var(--switch-thumb-shadow, 0 1px 2px rgba(0,0,0,.16)); }
      .codex-plus-toggle[data-enabled="true"] { background: var(--color-background-primary-solid, var(--color-background-success-solid, #10a37f)); }
      .codex-plus-width-input,
      .codex-plus-form-field input {
        border: 1px solid var(--codex-plus-border);
        border-radius: var(--border-radius-lg, 8px);
        background: var(--codex-plus-bg-secondary);
        color: var(--codex-plus-text);
        font-family: inherit;
      }
      .codex-plus-width-input:focus,
      .codex-plus-form-field input:focus { border-color: var(--codex-plus-focus); outline: 2px solid color-mix(in srgb, var(--codex-plus-focus) 25%, transparent); outline-offset: 0; }
      #${codexPlusSidebarNavId} .codex-plus-sidebar-nav-status,
      .codex-plus-backend-indicator { box-shadow: none; }
      #${codexPlusSidebarNavId} .codex-plus-sidebar-nav-status[data-status="ok"],
      .codex-plus-backend-indicator[data-status="ok"] { background: var(--codex-plus-success); }
      #${codexPlusSidebarNavId} .codex-plus-sidebar-nav-status[data-status="failed"],
      .codex-plus-backend-indicator[data-status="failed"] { background: var(--codex-plus-danger); }
      #${codexPlusSidebarNavId} .codex-plus-sidebar-nav-status[data-status="checking"],
      .codex-plus-backend-indicator[data-status="checking"] { background: var(--codex-plus-warning); }
      #${codexPlusSidebarNavId} .codex-plus-sidebar-nav-status[data-status="degraded"],
      .codex-plus-backend-indicator[data-status="degraded"] { background: var(--codex-plus-warning); }
      .codex-plus-form-message[data-status="ok"], .codex-plus-backend-label[data-status="ok"] { color: var(--codex-plus-success); }
      .codex-plus-form-message[data-status="failed"], .codex-plus-backend-label[data-status="failed"] { color: var(--codex-plus-danger); }
      .codex-plus-backend-label[data-status="degraded"] { color: var(--codex-plus-warning); }
      .codex-plus-form-message[data-status="loading"], .codex-plus-model-compat-warning { color: var(--codex-plus-warning); }
      /* Codex++ 设置主页：对齐原生设置页，保持其它页面与弹窗的布局独立。 */
      .${codexPlusPageClass} .codex-plus-modal-content[data-codex-plus-active-tab="home"] {
        background: var(--codex-plus-settings-page-bg, var(--codex-plus-bg-primary)) !important;
      }
      .${codexPlusPageClass} .codex-plus-modal-content[data-codex-plus-active-tab="home"] .codex-plus-modal-body {
        box-sizing: border-box;
        padding: 16px 20px 64px;
      }
      /*
       * 设置页左栏：尺寸、字号、选中态照原生设置页的侧栏（288 宽、30 高的行、14px、10px 圆角乘缩放），
       * 版本号与后端状态点在顶上，位置对应原生的「设置」标题。
       * 在设置页里面打开的供应商（data-codex-plus-section-nav，见 installCodexPlusEmbeddedNav）用同一套。
       */
      :is(.${codexPlusPageClass} .codex-plus-modal-content, .codex-plus-rail-peek-content):is([data-codex-plus-active-tab="home"], [data-codex-plus-section-nav]) .codex-plus-page-nav {
        box-sizing: border-box;
        width: 288px;
        flex-basis: 288px;
        background: var(--codex-plus-nav-bg);
      }
      :is(.${codexPlusPageClass} .codex-plus-modal-content, .codex-plus-rail-peek-content):is([data-codex-plus-active-tab="home"], [data-codex-plus-section-nav]) .codex-plus-page-nav-header { padding: 14px 16px 10px; }
      .${codexPlusPageClass} .codex-plus-modal-content[data-codex-plus-active-tab="home"] .codex-plus-page-nav-header > .codex-plus-modal-header { padding: 0; }
      .${codexPlusPageClass} .codex-plus-modal-content[data-codex-plus-active-tab="home"] .codex-plus-page-nav-header .codex-plus-modal-title,
      :is(.${codexPlusPageClass} .codex-plus-modal-content, .codex-plus-rail-peek-content)[data-codex-plus-section-nav] .codex-plus-page-nav-title { font-family: var(--font-openai-sans, inherit); font-synthesis: weight style small-caps; font-size: 18px; font-weight: 600; line-height: 24px; }
      :is(.${codexPlusPageClass} .codex-plus-modal-content, .codex-plus-rail-peek-content):is([data-codex-plus-active-tab="home"], [data-codex-plus-section-nav]) .codex-plus-page-nav-body { display: flex; flex-direction: column; gap: 1px; padding: 4px 8px 8px; }
      :is(.${codexPlusPageClass} .codex-plus-modal-content, .codex-plus-rail-peek-content):is([data-codex-plus-active-tab="home"], [data-codex-plus-section-nav]) .codex-plus-page-nav-item {
        box-sizing: border-box;
        height: 30px;
        min-height: 30px;
        padding: 5px 8px;
        border-radius: var(--codex-plus-control-radius);
        color: var(--codex-plus-text);
        font-size: 14px;
        font-weight: 400;
        line-height: 21px;
      }
      :is(.${codexPlusPageClass} .codex-plus-modal-content, .codex-plus-rail-peek-content):is([data-codex-plus-active-tab="home"], [data-codex-plus-section-nav]) .codex-plus-page-nav-item:hover { background: var(--codex-plus-nav-hover-bg); }
      :is(.${codexPlusPageClass} .codex-plus-modal-content, .codex-plus-rail-peek-content):is([data-codex-plus-active-tab="home"], [data-codex-plus-section-nav]) .codex-plus-page-nav-item[data-active="true"] { background: var(--codex-plus-nav-selected-bg); }
      :is(.${codexPlusPageClass} .codex-plus-modal-content, .codex-plus-rail-peek-content):is([data-codex-plus-active-tab="home"], [data-codex-plus-section-nav]) .codex-plus-page-nav-item-icon { width: 16px; height: 16px; border-radius: 0; background: none; color: inherit; }
      :is(.${codexPlusPageClass} .codex-plus-modal-content, .codex-plus-rail-peek-content):is([data-codex-plus-active-tab="home"], [data-codex-plus-section-nav]) .codex-plus-page-nav-item-icon svg { width: 16px; height: 16px; }
      :is(.${codexPlusPageClass} .codex-plus-modal-content, .codex-plus-rail-peek-content):is([data-codex-plus-active-tab="home"], [data-codex-plus-section-nav]) .codex-plus-page-nav-item-name { flex: 1 1 auto; min-width: 0; }
      /* 分区小标题照原生：14px/500、次要灰、30 高；分区之间空 16px，标题和第一项之间空 4px（nav-body 自带 1px 间距）。 */
      :is(.${codexPlusPageClass} .codex-plus-modal-content, .codex-plus-rail-peek-content):is([data-codex-plus-active-tab="home"], [data-codex-plus-section-nav]) .codex-plus-page-nav-section-title {
        display: flex;
        align-items: center;
        box-sizing: border-box;
        min-height: 30px;
        margin: 15px 0 3px;
        padding: 0 6px 0 8px;
        color: var(--codex-plus-text-tertiary);
        font-size: 14px;
        font-weight: 500;
        line-height: 21px;
      }
      :is(.${codexPlusPageClass} .codex-plus-modal-content, .codex-plus-rail-peek-content):is([data-codex-plus-active-tab="home"], [data-codex-plus-section-nav]) .codex-plus-page-nav-section-title:first-child { margin-top: 0; }
      :is(.${codexPlusPageClass} .codex-plus-modal-content, .codex-plus-rail-peek-content)[data-codex-plus-section-nav] .codex-plus-page-nav-title .codex-plus-feature-tag { margin-left: 6px; vertical-align: 3px; }
      /* 分页后横幅（出错、提示）在大标题上面，不再往上贴页面标题。 */
      .codex-plus-settings[data-codex-plus-settings-paged="true"] > .codex-plus-remote-banner { margin: 0 0 16px; }
      /* 窗口窄时左栏让出宽度，同设置页。三个页面的 modal-content 各自是 inline-size 容器。 */
      @container (max-width: 800px) {
        .${codexPlusPageClass} .codex-plus-modal-content[data-codex-plus-section-nav] .codex-plus-page-nav { width: 220px; flex-basis: 220px; }
      }
      @container (max-width: 480px) {
        .${codexPlusPageClass} .codex-plus-modal-content[data-codex-plus-section-nav] .codex-plus-page-nav { width: 168px; flex-basis: 168px; }
      }
      /*
       * 收进 Codex++ 的页面（installCodexPlusEmbeddedNav）：最左边是 Codex++ 的分组栏，右边是这一页。
       * 子页面的分组缩进挂在左栏那一项下面；那一项本身不再整行高亮，选中的是分组。
       */
      .codex-plus-embedded-nav-title { display: flex; align-items: center; gap: 8px; }
      :is(.${codexPlusPageClass} .codex-plus-modal-content, .codex-plus-rail-peek-content):is([data-codex-plus-active-tab="home"], [data-codex-plus-section-nav]) .codex-plus-page-nav-children { display: flex; flex-direction: column; gap: 1px; }
      :is(.${codexPlusPageClass} .codex-plus-modal-content, .codex-plus-rail-peek-content):is([data-codex-plus-active-tab="home"], [data-codex-plus-section-nav]) .codex-plus-page-nav-item.codex-plus-page-nav-subitem { padding-left: 32px; color: var(--codex-plus-text-secondary); }
      :is(.${codexPlusPageClass} .codex-plus-modal-content, .codex-plus-rail-peek-content):is([data-codex-plus-active-tab="home"], [data-codex-plus-section-nav]) .codex-plus-page-nav-item.codex-plus-page-nav-subitem[data-active="true"] { color: var(--codex-plus-text); }
      :is(.${codexPlusPageClass} .codex-plus-modal-content, .codex-plus-rail-peek-content):is([data-codex-plus-active-tab="home"], [data-codex-plus-section-nav]) .codex-plus-page-nav-item-name .codex-plus-feature-tag { margin-left: 6px; vertical-align: 1px; }
      /*
       * 供应商页在 Codex++ 里面是两层：列表页（连接、供应商列表）和详情页，都在居中的 760 栏里，样子照原生设置页。
       * 列表一行一家：名字 + 一行次要文字，右边开关和一个进入详情的箭头；整行可点。
       */
      .codex-plus-provider-detail-header .codex-plus-provider-tabs { padding: 0; border: 0; background: transparent !important; }
      .codex-plus-provider-group > .codex-plus-provider-section-title { justify-content: space-between; gap: 12px; }
      /* 不能 overflow: hidden，否则行尾三点菜单的弹层会被卡片裁掉；悬停底色的圆角只给首尾两行。 */
      .codex-plus-provider-list-card .codex-plus-provider-list > .codex-plus-provider-item:first-child { border-top-left-radius: calc(var(--codex-plus-card-radius, 12px) - 1px); border-top-right-radius: calc(var(--codex-plus-card-radius, 12px) - 1px); }
      .codex-plus-provider-list-card .codex-plus-provider-list > .codex-plus-provider-item:last-child { border-bottom-left-radius: calc(var(--codex-plus-card-radius, 12px) - 1px); border-bottom-right-radius: calc(var(--codex-plus-card-radius, 12px) - 1px); }
      .codex-plus-provider-list-card .codex-plus-provider-list { gap: 0; }
      .codex-plus-provider-list-card .codex-plus-provider-item { box-sizing: border-box; min-height: 54px; margin: 0 -16px; padding: 8px 16px; gap: 12px; border-radius: 0; }
      .codex-plus-provider-list-card .codex-plus-provider-item + .codex-plus-provider-item { border-top: 1px solid var(--codex-plus-border-subtle, var(--codex-plus-border)); }
      .codex-plus-provider-list-card .codex-plus-provider-item[data-selected="true"] { background: transparent; }
      .codex-plus-provider-list-card .codex-plus-provider-item:hover { background: var(--codex-plus-bg-hover); }
      .codex-plus-provider-list-card .codex-plus-provider-item::after { content: ""; flex: none; width: 6px; height: 6px; margin: 0 2px 0 2px; border-right: 1.5px solid var(--codex-plus-text-tertiary, var(--codex-plus-text-secondary)); border-bottom: 1.5px solid var(--codex-plus-text-tertiary, var(--codex-plus-text-secondary)); transform: rotate(-45deg); }
      .codex-plus-provider-list-card .codex-plus-provider-item:not([data-codex-provider-open])::after { visibility: hidden; }
      /* 当前模式下没在用的（聚合没打开、直连已停用、折叠在底下的）：名字和摘要变淡，同管理器的 muted 行。 */
      .codex-plus-provider-list-card .codex-plus-provider-item[data-muted="true"] .codex-plus-provider-item-main,
      .codex-plus-provider-list-card .codex-plus-provider-item[data-muted="true"] .codex-plus-provider-item-aside { opacity: .55; }
      .codex-plus-provider-item-aside { display: flex; flex: 0 1 auto; min-width: 0; flex-direction: column; align-items: flex-end; justify-content: center; gap: 2px; margin-left: auto; text-align: right; font-variant-numeric: tabular-nums; }
      .codex-plus-provider-item-aside:empty { display: none; }
      .codex-plus-provider-item-aside .codex-plus-provider-readings { justify-content: flex-end; flex-wrap: nowrap; margin-top: 0; font-size: 12px; white-space: nowrap; }
      .codex-plus-provider-item:has(.codex-plus-provider-windows) { container: provider-row / inline-size; flex-wrap: wrap; row-gap: 4px; }
      .codex-plus-provider-item-aside .codex-plus-provider-readings:has(.codex-plus-provider-windows) { flex-wrap: wrap; white-space: normal; }
      @container provider-row (max-width: 560px) {
        .codex-plus-provider-item-aside { order: 1; flex-basis: 100%; align-items: flex-start; }
        .codex-plus-provider-item-aside .codex-plus-provider-readings { justify-content: flex-start; }
      }
      .codex-plus-provider-key-count { display: inline-flex; align-items: center; gap: 3px; font-variant-numeric: tabular-nums; }
      .codex-plus-provider-key-count svg { width: 12px; height: 12px; opacity: .75; }
      .codex-plus-extensions-icon-img[data-loading="true"] { position: absolute; width: 1px !important; height: 1px !important; opacity: 0; pointer-events: none; }
      .codex-plus-extension-icon-letter { font-size: 12px; font-weight: 600; color: var(--codex-plus-text-secondary); line-height: 1; }
      .codex-plus-provider-list-card .codex-plus-provider-item > .codex-plus-action-button { flex: none; min-height: 26px; padding: 2px 12px; font-size: 12px; }
      .codex-plus-provider-list-card .codex-plus-provider-in-use { flex: none; padding: 1px 8px; border-radius: 999px; background: color-mix(in srgb, var(--codex-plus-success, #10a37f) 14%, transparent); font-size: 12px; line-height: 18px; }
      .codex-plus-provider-item-meta > .codex-plus-provider-badge[data-tone="warn"] { color: var(--codex-plus-warning, #d97706); }
      /* 行首的字母头像（同管理器 .gw-avatar[data-size="sm"]：中性灰，不按名字配色），行尾的三点菜单。 */
      .codex-plus-provider-avatar { display: inline-flex; flex: none; align-items: center; justify-content: center; width: 28px; height: 28px; border-radius: calc(8px * var(--codex-corner-radius-scale, 1)); background: var(--color-token-list-hover-background, var(--codex-plus-bg-hover)); color: var(--codex-plus-text-secondary); font-size: 11px; font-weight: 600; letter-spacing: -.02em; }
      .codex-plus-provider-list-card .codex-plus-provider-item[data-muted="true"] .codex-plus-provider-avatar { opacity: .55; }
      .codex-plus-provider-row-menu { flex: none; }
      .codex-plus-provider-more { display: inline-flex; align-items: center; justify-content: center; width: 26px; height: 26px; padding: 0; border: 0; border-radius: var(--codex-plus-control-radius, 6px); background: transparent; color: var(--codex-plus-text-secondary); cursor: pointer; }
      .codex-plus-provider-more svg { width: 16px; height: 16px; }
      .codex-plus-provider-more:hover:not(:disabled), .codex-plus-provider-more[aria-expanded="true"] { background: var(--codex-plus-bg-hover); color: var(--codex-plus-text); }
      .codex-plus-provider-more:disabled { opacity: .4; cursor: default; }
      .codex-plus-provider-row-menu .codex-plus-provider-menu-popover { min-width: 140px; }
      /* 有三点菜单就不再画进入详情的箭头（同管理器的行：菜单在最右）。 */
      .codex-plus-provider-list-card .codex-plus-provider-item:has(.codex-plus-provider-row-menu)::after { display: none; }
      /* 列表底下「N 家仅支持聚合模式」：点开才列出来（同管理器 gw-pool-off-toggle）。 */
      .codex-plus-provider-folded-toggle { display: inline-flex; align-items: center; gap: 6px; margin: 10px 0 0 2px; padding: 2px 6px 2px 2px; border: 0; border-radius: var(--codex-plus-control-radius, 6px); background: transparent; color: var(--codex-plus-text-secondary); font: inherit; font-size: 12px; cursor: pointer; }
      .codex-plus-provider-folded-toggle:hover { background: var(--codex-plus-bg-hover); color: var(--codex-plus-text); }
      .codex-plus-provider-folded-toggle > span { width: 5px; height: 5px; margin: 0 3px; border-right: 1.5px solid currentColor; border-bottom: 1.5px solid currentColor; transform: rotate(-45deg); transition: transform .15s ease; }
      .codex-plus-provider-folded-toggle[aria-expanded="true"] > span { transform: rotate(45deg); }
      .codex-plus-provider-folded-toggle + .codex-plus-provider-list-card { margin-top: 8px; }
      .codex-plus-provider-list-card .codex-plus-provider-item-name { font-size: 13px; font-weight: 500; line-height: 18px; }
      /* 「连接」一卡：默认模型、Codex 登录身份，各一行（左标题 + 说明，右下拉）。 */
      .codex-plus-provider-connection-card > .codex-plus-provider-default-model { box-sizing: border-box; min-height: 52px; padding: 12px 0; color: var(--codex-plus-text); font-size: 13px; }
      .codex-plus-provider-connection-card > .codex-plus-provider-default-model > span { font-weight: 500; }
      .codex-plus-provider-connection-card > .codex-plus-provider-login { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: center; column-gap: 24px; row-gap: 2px; margin: 0; padding: 12px 0; }
      .codex-plus-provider-connection-card > .codex-plus-provider-login > .codex-plus-provider-sidebar-header { grid-column: 1; grid-row: 1; padding: 0; color: var(--codex-plus-text); font-size: 13px; font-weight: 500; line-height: 18px; }
      .codex-plus-provider-connection-card > .codex-plus-provider-login > .codex-plus-provider-login-controls,
      .codex-plus-provider-connection-card > .codex-plus-provider-login > .codex-plus-provider-menu { grid-column: 2; grid-row: 1 / span 2; width: auto; padding: 0; }
      .codex-plus-provider-connection-card > .codex-plus-provider-login > .codex-plus-provider-login-controls { flex-direction: row; flex-wrap: wrap; align-items: center; justify-content: flex-end; gap: 8px; }
      .codex-plus-provider-connection-card > .codex-plus-provider-login > .codex-plus-provider-login-controls > .codex-plus-provider-login-restart { align-self: center; }
      .codex-plus-provider-connection-card > .codex-plus-provider-login .codex-plus-provider-menu,
      .codex-plus-provider-connection-card > .codex-plus-provider-login .codex-plus-menu-trigger { width: auto; }
      .codex-plus-provider-connection-card > .codex-plus-provider-login > .codex-plus-provider-help { grid-column: 1; grid-row: 2; padding: 0; color: var(--codex-plus-text-secondary); line-height: 16px; }
      /* 详情页左上角回列表。外面套一层 div，才能和下面的内容对齐在同一条居中的 760 栏里。 */
      .codex-plus-provider-back-row { margin-bottom: 4px; }
      .codex-plus-provider-back { display: inline-flex; align-items: center; gap: 4px; margin-left: -6px; padding: 2px 8px 2px 4px; border: 0; border-radius: var(--codex-plus-control-radius, 6px); background: transparent; color: var(--codex-plus-text-secondary); font: inherit; font-size: 13px; line-height: 20px; cursor: pointer; }
      .codex-plus-provider-back > span { font-size: 18px; line-height: 1; }
      .codex-plus-provider-back:hover { background: var(--codex-plus-bg-hover); color: var(--codex-plus-text); }
      .codex-plus-settings {
        width: 100%;
        max-width: 728px;
        min-width: 0;
        margin: 0 auto;
        container: codex-plus-settings / inline-size;
      }
      .codex-plus-settings > .codex-plus-modal-header {
        width: 100%;
        box-sizing: border-box;
        padding: 0;
        margin: 0 0 48px;
        gap: 16px;
      }
      .codex-plus-settings .codex-plus-modal-title {
        min-width: 0;
        font-size: 28px;
        font-weight: 600;
        line-height: 36px;
        letter-spacing: -.02em;
        overflow-wrap: anywhere;
      }
      .codex-plus-settings-section { margin: 0 0 44px; }
      .codex-plus-settings-section:last-child { margin-bottom: 0; }
      /* 小节标题照原生：14px/500，46 高的标题行里文字居中、底下留 6px，紧贴卡片。 */
      .codex-plus-settings-section-title {
        display: flex;
        align-items: center;
        box-sizing: border-box;
        min-height: 46px;
        margin: 0;
        padding: 0 0 6px;
        color: var(--codex-plus-text);
        font-size: 14px;
        font-weight: 500;
        line-height: 21px;
      }
      .codex-plus-settings-section-description {
        margin: -4px 0 12px;
        color: var(--codex-plus-text-secondary);
        font-size: 12px;
        line-height: 16px;
      }
      .codex-plus-settings-group + .codex-plus-settings-group { margin-top: 48px; }
      .codex-plus-settings-group[data-codex-plus-settings-group="ext-menu"]:not(:has([data-codex-plus-ext-menu])) { display: none; }
      /* 分页：左栏选分组，右边只显示当前这一组；组里第一节的标题当页面标题，后面的服务配置节是小节。 */
      .codex-plus-settings[data-codex-plus-settings-paged="true"] > .codex-plus-settings-group:not([data-active="true"]) { display: none; }
      .codex-plus-settings[data-codex-plus-settings-paged="true"] > .codex-plus-settings-group { margin-top: 0; }
      .codex-plus-settings[data-codex-plus-settings-paged="true"] > .codex-plus-settings-group > .codex-plus-settings-section { margin-bottom: 44px; }
      .codex-plus-settings[data-codex-plus-settings-paged="true"] > .codex-plus-settings-group > .codex-plus-settings-section:last-child { margin-bottom: 0; }
      /*
       * 分页时组里第一节的标题当页面标题，位置照原生：60 高的标题块（上下 13px）、隔 21px 是 46 高的小节标题行。
       * 分组说明就放在那一行里（次要色），卡片和原生第一张卡片落在同一高度。
       */
      .codex-plus-settings[data-codex-plus-settings-paged="true"] > .codex-plus-settings-group > .codex-plus-settings-section:first-child > .codex-plus-settings-section-title {
        display: block;
        min-height: 0;
        padding: 13px 0;
        font-size: 28px;
        font-weight: 500;
        line-height: 1.2;
      }
      .codex-plus-settings[data-codex-plus-settings-paged="true"] > .codex-plus-settings-group > .codex-plus-settings-section:first-child > .codex-plus-settings-section-title + .codex-plus-settings-card { margin-top: 21px; }
      /* 拓展注册的设置分区（registerSettingsSection）：标题由外壳给，内容是拓展自己画的。 */
      .codex-plus-settings-section-title + .codex-plus-settings-extension-section { margin-top: 21px; }
      .codex-plus-settings-extension-section { min-width: 0; }
      .codex-plus-daily-ui { display: flex; flex-direction: column; gap: 18px; }
      .codex-plus-daily-section { display: flex; flex-direction: column; gap: 8px; }
      .codex-plus-daily-heading { margin: 0; font-size: 13px; font-weight: 500; line-height: 18px; color: var(--codex-plus-text); }
      .codex-plus-daily-project-controls { display: flex; align-items: center; gap: 8px; flex: 0 0 auto; margin-left: auto; }
      .codex-plus-daily-status { padding: 0 0 10px; }
      .codex-plus-daily-status:empty { display: none; }
      .codex-plus-daily-bookmarks > .codex-plus-row { border-top: 1px solid var(--codex-plus-settings-card-border); }
      /* 拓展设置分区（Feature Lab / 上下文与子代理 / Hooks）的复选框统一单色主题样式，跟随深浅主题。 */
      .codex-plus-settings-extension-section input[type="checkbox"] {
        appearance: none;
        -webkit-appearance: none;
        position: relative;
        display: inline-grid;
        place-items: center;
        flex: none;
        width: 15px;
        height: 15px;
        margin: 0;
        border: 1.5px solid color-mix(in srgb, var(--codex-plus-text) 28%, transparent);
        border-radius: 4px;
        background: var(--codex-plus-control-bg);
        cursor: pointer;
        transition: background-color 120ms ease, border-color 120ms ease;
      }
      .codex-plus-settings-extension-section input[type="checkbox"]::before {
        content: "";
        width: 9px;
        height: 9px;
        background: var(--codex-plus-bg-primary);
        clip-path: polygon(14% 52%, 0 65%, 42% 100%, 100% 24%, 86% 12%, 40% 74%);
        transform: scale(0);
        transition: transform 110ms ease;
      }
      .codex-plus-settings-extension-section input[type="checkbox"]:checked {
        border-color: var(--codex-plus-text);
        background: var(--codex-plus-text);
      }
      .codex-plus-settings-extension-section input[type="checkbox"]:checked::before {
        transform: scale(1);
      }
      .codex-plus-settings-extension-section input[type="checkbox"]:hover:not(:disabled):not(:checked) {
        border-color: var(--codex-plus-text-secondary);
      }
      .codex-plus-settings-extension-section input[type="checkbox"]:disabled {
        opacity: .45;
        cursor: default;
      }
      .codex-plus-settings[data-codex-plus-settings-paged="true"] > .codex-plus-settings-group > .codex-plus-settings-section:first-child > .codex-plus-settings-section-description {
        display: flex;
        align-items: center;
        box-sizing: border-box;
        min-height: 46px;
        margin: 21px 0 0;
        padding: 0 0 6px;
        font-size: 13px;
        line-height: 18px;
      }
      .codex-plus-settings-card,
      .codex-plus-settings [data-codex-plus-ext-menu] {
        box-sizing: border-box;
        min-width: 0;
        padding: 0 16px;
        border: 1px solid var(--codex-plus-settings-card-border);
        border-radius: var(--codex-plus-card-radius);
        background: var(--codex-plus-settings-card-bg);
      }
      .codex-plus-settings > [data-codex-plus-ext-menu] { margin-top: 48px; }
      .codex-plus-settings .codex-plus-row {
        box-sizing: border-box;
        min-height: 52px;
        align-items: center;
        gap: 24px;
        padding: 12px 0;
        font-size: 13px;
        line-height: 18px;
      }
      .codex-plus-settings .codex-plus-row[hidden] { display: none; }
      /* 内置拓展的子选项缩进挂在所属拓展下面；被顶替时的小字用警示色。 */
      .codex-plus-settings .codex-plus-row[data-codex-plus-builtin-param] { padding-left: 20px; }
      .codex-plus-settings .codex-plus-row-description[data-codex-builtin-replaced]::after {
        content: " · " attr(data-codex-builtin-replaced);
        color: var(--color-token-text-warning, #d97706);
      }
      .codex-plus-settings .codex-plus-row > :first-child {
        flex: 1 1 auto;
        min-width: 0;
        overflow-wrap: anywhere;
      }
      .codex-plus-settings .codex-plus-row > :not(:first-child) { max-width: 48%; }
      /* 行高与原生 text-sm 一致：13px × 1.25/0.875。 */
      .codex-plus-settings .codex-plus-row-title { font-size: 13px; font-weight: 500; line-height: calc(1.25 / .875); }
      /* 设置项标题旁的小标签：实验 / 需重启，与管理器增强页一致。 */
      :is(.codex-plus-settings, .codex-plus-page-nav-title, .codex-plus-page-nav-item-name) .codex-plus-feature-tag {
        display: inline-flex;
        align-items: center;
        margin-left: 6px;
        padding: 0 5px;
        border: 1px solid var(--codex-plus-border);
        border-radius: 4px;
        color: var(--codex-plus-text-secondary);
        font-size: 10.5px;
        font-style: normal;
        font-weight: 500;
        line-height: 16px;
        vertical-align: 1px;
      }
      :is(.codex-plus-settings, .codex-plus-page-nav-title, .codex-plus-page-nav-item-name) .codex-plus-feature-tag[data-tone="experimental"] {
        border-color: color-mix(in srgb, var(--codex-plus-warning) 40%, transparent);
        color: var(--codex-plus-warning);
      }
      .codex-plus-settings .codex-plus-row-description,
      .codex-plus-settings .codex-plus-about {
        margin-top: 2px;
        color: var(--codex-plus-text-secondary);
        font-size: 12px;
        line-height: 16px;
        overflow-wrap: anywhere;
      }
      .codex-plus-settings .codex-plus-toggle,
      .codex-plus-provider-page .codex-plus-toggle {
        flex: 0 0 32px;
        width: 32px;
        height: 20px;
        min-height: 20px;
        box-sizing: border-box;
        padding: 2px;
        background: var(--codex-plus-switch-off);
        cursor: pointer;
      }
      .codex-plus-settings .codex-plus-toggle span,
      .codex-plus-provider-page .codex-plus-toggle span {
        width: 16px;
        height: 16px;
        background: var(--codex-plus-switch-thumb);
        box-shadow: var(--switch-thumb-shadow, 0 1px 2px rgba(0,0,0,.2));
      }
      .codex-plus-settings .codex-plus-toggle[data-enabled="true"], .codex-plus-provider-page .codex-plus-toggle[data-enabled="true"] { background: var(--codex-plus-switch-on); }
      .codex-plus-settings .codex-plus-toggle[data-enabled="true"] span, .codex-plus-provider-page .codex-plus-toggle[data-enabled="true"] span { background: var(--switch-thumb-color-checked, var(--codex-plus-switch-thumb)); }
      .codex-plus-settings .codex-plus-toggle[data-enabled="true"] span, .codex-plus-provider-page .codex-plus-toggle[data-enabled="true"] span { transform: translateX(12px); }
      .codex-plus-settings .codex-plus-toggle[data-pending="true"],
      .codex-plus-settings .codex-plus-toggle:disabled { cursor: not-allowed; opacity: .55; }
      .codex-plus-settings .codex-plus-width-control {
        flex: 0 0 auto;
        min-width: 0;
        flex-wrap: wrap;
        gap: 10px;
      }
      .codex-plus-settings .codex-plus-inline-number {
        display: inline-flex;
        align-items: center;
        gap: 5px;
        color: var(--codex-plus-text-secondary);
        font-size: 12px;
        white-space: nowrap;
      }
      .codex-plus-settings .codex-plus-inline-number-label,
      .codex-plus-settings .codex-plus-inline-number-unit {
        color: var(--codex-plus-text-secondary);
        font-size: 12px;
        line-height: 1;
      }
      .codex-plus-settings .codex-plus-backend-status { overflow-wrap: anywhere; text-align: right; }
      .codex-plus-settings .codex-plus-action-button,
      .codex-plus-settings .codex-plus-issue-button,
      .codex-plus-settings .codex-plus-width-input,
      .codex-plus-settings .codex-plus-service-input {
        box-sizing: border-box;
        min-height: 28px;
        border: 1px solid var(--codex-plus-control-border);
        border-radius: var(--codex-plus-control-radius);
        background: var(--codex-plus-control-bg);
        color: var(--codex-plus-text);
        font-family: inherit;
        font-size: 13px;
        line-height: 18px;
      }
      .codex-plus-settings .codex-plus-action-button,
      .codex-plus-settings .codex-plus-issue-button {
        padding: 4px 10px;
        border-color: transparent;
        background: var(--codex-plus-button-bg);
      }
      .codex-plus-settings .codex-plus-width-input,
      .codex-plus-settings .codex-plus-service-input { height: 28px; padding: 0 10px; }
      .codex-plus-settings .codex-plus-width-input { width: 60px; min-width: 48px; }
      .codex-plus-settings .codex-plus-width-input[name="usageHistoryStorageMiB"] {
        width: 96px;
        text-align: right;
        font-variant-numeric: tabular-nums;
        appearance: textfield;
      }
      .codex-plus-settings .codex-plus-width-input[name="usageHistoryStorageMiB"]::-webkit-inner-spin-button { appearance: none; }
      .codex-plus-settings .codex-plus-usage-unit { width: 52px; padding-inline: 6px; }
      .codex-plus-settings .codex-plus-usage-unit:disabled { opacity: .55; cursor: default; }
      .codex-plus-settings .codex-plus-daily-project-controls .codex-plus-daily-project-path { width: 220px; min-width: 140px; text-align: left; }
      .codex-plus-settings .codex-plus-action-button,
      .codex-plus-settings .codex-plus-issue-button { white-space: normal; overflow-wrap: anywhere; }
      .codex-plus-settings .codex-plus-action-button:hover,
      .codex-plus-settings .codex-plus-action-button:focus-visible,
      .codex-plus-settings .codex-plus-issue-button:hover,
      .codex-plus-settings .codex-plus-issue-button:focus-visible {
        border-color: transparent;
        background: var(--codex-plus-button-hover-bg);
        color: var(--codex-plus-text);
      }
      .codex-plus-settings .codex-plus-width-input:focus,
      .codex-plus-settings .codex-plus-service-input:focus { border-color: var(--color-token-input-border, var(--codex-plus-border)); outline: none; }
      .codex-plus-settings button:focus-visible,
      .codex-plus-settings input:focus-visible,
      .codex-plus-settings select:focus-visible {
        outline: 2px solid var(--codex-plus-focus);
        outline-offset: 2px;
      }
      .${codexPlusPageClass} .codex-plus-modal-content[data-codex-plus-active-tab="home"] { container: codex-plus-settings-page / inline-size; }
      @container codex-plus-settings-page (max-width: 800px) {
        .${codexPlusPageClass} .codex-plus-modal-content[data-codex-plus-active-tab="home"] .codex-plus-modal-body { padding: 24px 16px 48px; }
        /* 窗口窄时左栏让出宽度，和原生侧栏可拖窄的观感一致。 */
        .${codexPlusPageClass} .codex-plus-modal-content[data-codex-plus-active-tab="home"] .codex-plus-page-nav { width: 220px; flex-basis: 220px; }
      }
      @container codex-plus-settings-page (max-width: 480px) {
        .${codexPlusPageClass} .codex-plus-modal-content[data-codex-plus-active-tab="home"] .codex-plus-modal-body { padding: 16px 12px 32px; }
        .${codexPlusPageClass} .codex-plus-modal-content[data-codex-plus-active-tab="home"] .codex-plus-page-nav { width: 168px; flex-basis: 168px; }
      }
      .codex-plus-remote-banner { margin: -24px 0 24px; padding: 8px 12px; border-radius: 8px; font-size: 13px; line-height: 18px;
        background: var(--codex-plus-bg-elevated, var(--codex-plus-bg-hover)); color: var(--codex-plus-text-secondary); }
      .codex-plus-remote-banner[data-tone="warn"] { color: var(--codex-plus-warning); }
      .codex-plus-remote-banner[data-tone="ok"] { color: var(--codex-plus-success); }
      .codex-plus-provider-segmented { display: inline-flex; border: 1px solid var(--codex-plus-border); border-radius: 8px; overflow: hidden; }
      .codex-plus-provider-segmented button { min-height: 30px; padding: 0 10px; border: 0; border-left: 1px solid var(--codex-plus-border);
        background: transparent; color: var(--codex-plus-text-secondary); font: inherit; font-size: 12.5px; cursor: pointer; white-space: nowrap; }
      .codex-plus-provider-segmented button:first-child { border-left: 0; }
      .codex-plus-provider-segmented button[aria-checked="true"] { background: var(--codex-plus-bg-hover); color: var(--codex-plus-text); font-weight: 550; }
      .codex-plus-provider-segmented button:disabled { cursor: default; opacity: .6; }
      @container codex-plus-settings (max-width: 560px) {
        .codex-plus-settings .codex-plus-row { gap: 16px; }
      }
      /* 和 Codex 原生下拉一致的胶囊按钮 + 菜单（实测 Codex 的「更改权限」「推理强度」菜单）：
         按钮 28px 高、13px 次要色、悬停 / 展开淡底；菜单半透明浮层 + 8px 模糊、20px 圆角、4px 内边距；
         选项 5px 8px、15px 圆角、悬停用列表悬停色，选中项右侧对勾。颜色都取 Codex 自己的变量，浅色主题跟着变。 */
      .codex-plus-menu-trigger {
        display: inline-flex;
        align-items: center;
        gap: 4px;
        height: 28px;
        border: 1px solid transparent;
        border-radius: 9999px;
        padding: 0 8px 0 10px;
        background: transparent;
        color: var(--color-text-tertiary, var(--codex-plus-text-secondary));
        font: inherit;
        font-size: 13px;
        line-height: 18px;
        white-space: nowrap;
        cursor: pointer;
      }
      .codex-plus-menu-trigger:is(:hover, [aria-expanded="true"]) { background: var(--color-token-list-hover-background, var(--codex-plus-bg-hover)); color: var(--codex-plus-text); }
      .codex-plus-menu-trigger:focus-visible { outline: 2px solid var(--codex-plus-switch-on, #3485ff); outline-offset: 0; }
      .codex-plus-menu-trigger svg { flex: 0 0 auto; opacity: .75; }
      .codex-plus-menu-popover {
        position: absolute;
        z-index: 50;
        display: flex;
        flex-direction: column;
        min-width: 160px;
        box-sizing: border-box;
        border-radius: 20px;
        padding: 4px;
        background: color-mix(in srgb, var(--color-surface-elevated-secondary, var(--codex-plus-bg-elevated)) 90%, transparent);
        color: var(--codex-plus-text);
        box-shadow: var(--shadow-dropdown-overlay, 0 0 0 .5px var(--codex-plus-border), 0 8px 16px -4px rgba(0, 0, 0, .12));
        backdrop-filter: blur(8px);
        -webkit-backdrop-filter: blur(8px);
      }
      .codex-plus-extensions-sort-menu { top: calc(100% + 4px); right: 0; }
      .codex-plus-select-menu { position: relative; display: inline-flex; min-width: 0; max-width: 100%; }
      .codex-plus-select-menu .codex-plus-menu-trigger { max-width: 100%; }
      .codex-plus-select-menu .codex-plus-menu-trigger:disabled { cursor: default; opacity: .55; }
      .codex-plus-select-menu-label { min-width: 0; overflow: hidden; text-overflow: ellipsis; }
      .codex-plus-select-menu-popover { top: calc(100% + 4px); right: 0; max-width: min(360px, 80vw); max-height: 320px; overflow-y: auto; }
      .codex-plus-menu-popover[data-placement="top"] { top: auto; bottom: calc(100% + 4px); }
      .codex-plus-menu-popover[data-align="left"] { left: 0; right: auto; }
      .codex-plus-menu-popover[data-align="right"] { right: 0; left: auto; }
      .codex-plus-menu-item {
        display: flex;
        align-items: center;
        gap: 6px;
        width: 100%;
        border: 0;
        border-radius: 15px;
        padding: 5px 8px;
        background: transparent;
        color: var(--codex-plus-text);
        font: inherit;
        font-size: 13px;
        line-height: 18.5px;
        text-align: left;
        white-space: nowrap;
        cursor: pointer;
      }
      .codex-plus-menu-item:is(:hover, :focus-visible) { background: var(--color-token-list-hover-background, var(--codex-plus-bg-hover)); outline: none; }
      .codex-plus-menu-item-label { flex: 1 1 auto; min-width: 0; overflow: hidden; text-overflow: ellipsis; }
      .codex-plus-menu-item svg { flex: 0 0 auto; opacity: .75; }
      .codex-plus-menu-item:is(:hover, :focus-visible) svg { opacity: 1; }
      /* 原生下拉的弹出层不跟主题：深色下选项是浅色字配白底，没选中的项几乎看不见。
         选项显式用 Codex 下拉菜单的底色与正文色（供应商等页面共用）。 */
      :is(.${codexPlusPageClass}, .codex-plus-modal-overlay) select option {
        background-color: var(--codex-plus-bg-elevated);
        color: var(--codex-plus-text);
      }
    `;
      // 32 位 FNV-1a，只用来区分样式表内容。
      let hash = 0x811c9dc5;
      for (let index = 0; index < text.length; index += 1) {
        hash ^= text.charCodeAt(index);
        hash = Math.imul(hash, 0x01000193);
      }
      installStyle.sheet = { text, version: `${codexDeleteStyleVersion}-${(hash >>> 0).toString(36)}` };
    }
    const { text, version } = installStyle.sheet;
    const existingStyle = document.getElementById(styleId);
    if (existingStyle?.dataset.codexDeleteStyleVersion === version) return;
    existingStyle?.remove();
    const style = document.createElement("style");
    style.id = styleId;
    style.setAttribute?.("data-codex-plus-ext", "core-style");
    style.dataset.codexDeleteStyleVersion = version;
    style.textContent = text;
    document.documentElement.appendChild(style);
  }


  function defaultCodexPlusSettings() {
    // capacityAutoRetry* 必须写成字面量：backend-settings-sync 等测试
    // 把 defaultCodexPlusSettings 切片到不带 prelude 的沙箱里执行，
    // 引用 prelude 常量会直接 ReferenceError。与 00-prelude.js 里
    // capacityAutoRetryDefaultMaxAttempts / capacityAutoRetryDefaultIntervalSeconds 的一致性
    // 由 capacity-auto-retry.test.ts 的防漂移用例守住。
    return { sideChatSave: false, pluginMarketplaceUnlock: true, modelWhitelistUnlock: true, sessionDelete: true, sessionDeleteSkipConfirm: false, markdownExport: true, pasteFix: false, promptArgs: true, slashSkillsBar: true, offlineAutoReview: false, offlinePersonalChat: false, statsigOverrides: false, reportedUsageCompaction: false, threadIdBadge: false, conversationView: false, conversationViewMaxWidth: conversationViewDefaultWidth, threadScrollRestore: true, historyTurnRecovery: false, nativeMenuPlacement: true, nativeFastUnlock: false, answerOutline: false, turnRewind: false, capacityAutoRetry: false, quotaAutoContinue: false, capacityAutoRetryMaxAttempts: 15, capacityAutoRetryIntervalSeconds: 0 };
  }

  const codexPlusBackendSettingMap = {
    pluginMarketplaceUnlock: "codexAppPluginMarketplaceUnlock",
    modelWhitelistUnlock: "codexAppModelWhitelistUnlock",
    sessionDelete: "codexAppSessionDelete",
    sessionDeleteSkipConfirm: "codexAppSessionDeleteSkipConfirm",
    sideChatSave: "codexAppSideChatSave",
    markdownExport: "codexAppMarkdownExport",
    threadIdBadge: "codexAppThreadIdBadge",
    conversationView: "codexAppConversationView",
    threadScrollRestore: "codexAppThreadScrollRestore",
    historyTurnRecovery: "codexAppHistoryTurnRecovery",
    nativeMenuPlacement: "codexAppNativeMenuPlacement",
    nativeFastUnlock: "codexAppNativeFastUnlock",
    answerOutline: "codexAppAnswerOutlineEnabled",
    capacityAutoRetry: "codexAppCapacityAutoRetry",
    quotaAutoContinue: "codexAppQuotaAutoContinue",
    turnRewind: "codexAppTurnRewind",
    pasteFix: "codexAppPasteFix",
    promptArgs: "codexAppPromptArgs",
    slashSkillsBar: "codexAppSlashSkillsBar",
    offlineAutoReview: "codexAppOfflineAutoReview",
    offlinePersonalChat: "codexAppOfflinePersonalChat",
    statsigOverrides: "codexAppStatsigOverrides",
    reportedUsageCompaction: "codexAppReportedUsageCompaction",
  };
  const codexPlusBackendMappedSettings = new Set(Object.keys(codexPlusBackendSettingMap));

  function backendCodexPlusSettings() {
    const settings = {};
    Object.entries(codexPlusBackendSettingMap).forEach(([localKey, backendKey]) => {
      const value = codexPlusBackendSettings[backendKey];
      if (typeof value === "boolean" || typeof value === "string" || (value && typeof value === "object" && !Array.isArray(value))) {
        settings[localKey] = value;
      }
    });
    return settings;
  }

  /**
   * 功能侧读到的设置：设置项开着、且对应的内置拓展在用（没停用、没被顶替）才算开。
   * 设置页的开关要显示 / 切换用户自己存的值，传 { ignoreBuiltins: true }。
   * 映射写在函数里：多个测试把本函数单独切片到沙箱里执行。
   */
  function codexPlusSettings(options) {
    const withBuiltins = (settings) => {
      const inactive = globalThis.__codexPlusBuiltinInactive;
      if (options?.ignoreBuiltins || !inactive?.size) return settings;
      const builtinSettings = {
        sessionDelete: "session-delete",
        markdownExport: "markdown-export",
        threadIdBadge: "thread-id-badge",
        threadScrollRestore: "thread-scroll-restore",
        conversationView: "conversation-view",
        pasteFix: "paste-fix",
        promptArgs: "prompt-args",
        offlineAutoReview: "offline-auto-review",
        offlinePersonalChat: "offline-personal-chat",
        statsigOverrides: "statsig-overrides",
        reportedUsageCompaction: "reported-usage-compaction",
        answerOutline: "answer-outline",
      };
      Object.entries(builtinSettings).forEach(([key, id]) => {
        if (inactive.has(id)) settings[key] = false;
      });
      return settings;
    };
    if (codexPlusBackendSettings.enhancementsEnabled === false) {
      return {
        pluginMarketplaceUnlock: false,
        modelWhitelistUnlock: false,
        sessionDelete: false,
        sessionDeleteSkipConfirm: false,
        markdownExport: false,
        sideChatSave: false,
        pasteFix: false,
        promptArgs: false,
        slashSkillsBar: false,
        offlineAutoReview: false,
        offlinePersonalChat: false,
        statsigOverrides: false,
        reportedUsageCompaction: false,
        threadIdBadge: false,
        conversationView: false,
        conversationViewMaxWidth: conversationViewDefaultWidth,
        threadScrollRestore: false,
        historyTurnRecovery: false,
        nativeMenuPlacement: false,
        nativeFastUnlock: false,
        answerOutline: false,
        capacityAutoRetry: false,
        quotaAutoContinue: false,
        turnRewind: false,
        capacityAutoRetryMaxAttempts: 15,
        capacityAutoRetryIntervalSeconds: 0,
      };
    }
    try {
      const settings = { ...defaultCodexPlusSettings(), ...JSON.parse(localStorage.getItem(codexPlusSettingsKey) || "{}"), ...backendCodexPlusSettings() };
      delete settings.customLayout;
      delete settings.serviceTierControls;
      return withBuiltins(settings);
    } catch {
      const settings = { ...defaultCodexPlusSettings(), ...backendCodexPlusSettings() };
      return withBuiltins(settings);
    }
  }

  function setCodexPlusSetting(key, value) {
    const backendKey = codexPlusBackendSettingMap[key];
    if (backendKey) {
      // 跟着开关走的功能由各自的内置拓展订阅 setBackendSetting 发的 settings/changed，这里不点名。
      void setBackendSetting(backendKey, value).catch(() => {
        void loadBackendSettings();
      });
      return;
    }
    let stored = {};
    try {
      stored = JSON.parse(localStorage.getItem(codexPlusSettingsKey) || "{}");
    } catch {
      stored = {};
    }
    const next = { ...stored, [key]: value };
    localStorage.setItem(codexPlusSettingsKey, JSON.stringify(next));
    if (typeof emitCodexPlusSettingsChanged === "function") emitCodexPlusSettingsChanged(key, value, true);
    renderCodexPlusMenu();
    scan();
  }

  /** 滚动位置恢复关掉时（设置关、或内置拓展停用）撤掉排着的保存 / 恢复定时器，作废进行中的轮次。 */
  function stopThreadScrollRestore() {
    if (window.__codexThreadScrollRuntime?.activeScroller) bindThreadScrollListener(null);
    clearTimeout(window.__codexThreadScrollSaveTimer);
    window.__codexThreadScrollSaveTimer = null;
    window.__codexThreadScrollRestoreRevision = (window.__codexThreadScrollRestoreRevision || 0) + 1;
    window.__codexThreadScrollSyncRevision = (window.__codexThreadScrollSyncRevision || 0) + 1;
    (window.__codexThreadScrollRestoreTimers || []).forEach((timer) => clearTimeout(timer));
    window.__codexThreadScrollRestoreTimers = [];
    (window.__codexThreadScrollSyncTimers || []).forEach((timer) => clearTimeout(timer));
    window.__codexThreadScrollSyncTimers = [];
    window.__codexThreadScrollRuntime = null;
  }

  function syncAnswerOutlinePanel(answerOutlineEnabled = codexPlusSettings().answerOutline) {
    try {
      window.__codexPlusFloatingPanel?.syncSettings?.({
        answerOutlineEnabled: !!answerOutlineEnabled,
      });
    } catch (error) {
      sendCodexPlusDiagnostic("answer_outline_sync_failed", {
        errorName: error?.name || "",
        errorMessage: error?.message || String(error),
      });
    }
  }

  function normalizeConversationViewWidth(value) {
    if (value === null || value === undefined || String(value).trim() === "") return null;
    const number = Number(value);
    if (!Number.isFinite(number)) return null;
    return Math.max(conversationViewMinWidth, Math.min(conversationViewMaxAllowedWidth, Math.round(number)));
  }

  function conversationViewWidth() {
    const settingsWidth = normalizeConversationViewWidth(codexPlusSettings().conversationViewMaxWidth);
    if (settingsWidth) return settingsWidth;
    const legacyWidth = normalizeConversationViewWidth(localStorage.getItem(conversationViewLegacyWidthKey));
    return legacyWidth || conversationViewDefaultWidth;
  }

  function refreshConversationViewControls() {
    const enabled = !!codexPlusSettings().conversationView;
    const width = conversationViewWidth();
    document.querySelectorAll("[data-codex-plus-conversation-view-width]").forEach((input) => {
      input.value = String(width);
      input.disabled = !enabled;
    });
  }

  function setConversationViewWidth(value) {
    const width = normalizeConversationViewWidth(value);
    if (!width) return;
    setCodexPlusSetting("conversationViewMaxWidth", width);
  }
