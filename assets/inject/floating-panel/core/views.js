/* Floating-panel views: markup, status presentation, settings, and view events. */

  function faceEyeHtml() {
    return `<span class="csw-fab-eye"><svg class="csw-fab-happy-arc" viewBox="0 0 18 12" aria-hidden="true" focusable="false"><path d="M1.5 9 C4.6 3.2 13.4 3.2 16.5 9"></path></svg></span>`;
  }

  function faceHtml() {
    return `
      <span class="csw-fab-face" aria-hidden="true">
        ${faceEyeHtml()}
        ${faceEyeHtml()}
      </span>
    `;
  }

  function statusStageHtml() {
    return `<span class="csw-status-stage">${faceHtml()}</span>`;
  }

  function isSafeFloatingPanelSvg(raw) {
    const text = String(raw ?? "").trim();
    if (!/^<svg[\s>]/i.test(text) || !/<\/svg>$/i.test(text)) return false;
    if (text.toLowerCase().indexOf("</svg>") !== text.length - 6) return false;
    if (/<!(?:doctype|entity|\[cdata\[)/i.test(text) || /<\?/.test(text)) return false;
    const decodeEntities = (value) => String(value ?? "")
      .replace(/&#x([0-9a-f]+);?/gi, (_, hex) => {
        const code = parseInt(hex, 16);
        return Number.isFinite(code) && code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : "";
      })
      .replace(/&#([0-9]+);?/g, (_, dec) => {
        const code = parseInt(dec, 10);
        return Number.isFinite(code) && code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : "";
      })
      .replace(/&colon;/gi, ":")
      .replace(/&tab;|&newline;/gi, "");
    const hasDangerousValue = (value) => {
      const decoded = decodeEntities(value);
      const compact = decoded.replace(/[\u0000-\u0020]+/g, "").toLowerCase();
      if (/(?:javascript|vbscript|data|file|http|https):/.test(compact)) return true;
      for (const match of decoded.matchAll(/url\s*\(\s*([^)]*)\)/gi)) {
        const inner = match[1].trim().replace(/^['"]|['"]$/g, "");
        if (!/^#[a-zA-Z0-9_-]+$/.test(inner)) return true;
      }
      return false;
    };
    if (/<(?:script|foreignobject|iframe|object|embed|style|use|image|feimage|animate|animatemotion|animatetransform|set|a|handler|listener|link|meta|base)\b/i.test(text)) return false;
    if (/\bon[a-z]+\s*=/i.test(text)) return false;
    if (/\b(?:href|xlink:href|src|action|formaction|style)\s*=/i.test(text)) return false;
    const decodedCompact = decodeEntities(text).replace(/[\u0000-\u0020]+/g, "").toLowerCase();
    if (/(?:javascript|vbscript|data:text\/html|data:image\/svg)/.test(decodedCompact)) return false;
    if (typeof DOMParser === "function") {
      try {
        const doc = new DOMParser().parseFromString(text, "image/svg+xml");
        const root = doc?.documentElement;
        if (!root || (root.localName || root.tagName || "").toLowerCase() !== "svg") return false;
        if (doc.querySelector("parsererror")) return false;
        const allowedTags = new Set([
          "svg", "g", "path", "circle", "ellipse", "rect", "line", "polyline", "polygon",
          "defs", "lineargradient", "radialgradient", "stop", "clippath", "mask", "title", "desc",
          "symbol", "pattern", "filter", "fegaussianblur", "feoffset", "feblend", "fecolormatrix",
          "fecomponenttransfer", "fefunca", "fefuncr", "fefuncg", "fefuncb", "fecomposite", "femerge", "femergenode",
          "text", "tspan",
        ]);
        for (const node of [root, ...root.querySelectorAll("*")]) {
          const tag = (node.localName || node.tagName || "").toLowerCase();
          if (!allowedTags.has(tag)) return false;
          for (const attr of Array.from(node.attributes || [])) {
            const name = (attr.name || "").toLowerCase();
            const val = attr.value || "";
            if (name.startsWith("on") || name === "style" || name === "href" || name === "xlink:href" || name === "src") return false;
            if (name === "xmlns" || name.startsWith("xmlns:")) {
              if (!/^https?:\/\/www\.w3\.org\/(?:2000\/svg|1999\/xlink)$/i.test(val.trim())) return false;
              continue;
            }
            if (hasDangerousValue(val)) return false;
          }
        }
      } catch {
        return false;
      }
    }
    return true;
  }

  function viewTabHtml(view) {
    const extension = extensionTab(view);
    if (extension) {
      const active = state.activeTab === view;
      const label = escapeAttr(extension.title || extension.id);
      const icon = typeof extension.icon === "string" && isSafeFloatingPanelSvg(extension.icon)
        ? extension.icon.trim()
        : `<span class="csw-ext-glyph" aria-hidden="true">${escapeHtml(extension.icon || "◇")}</span>`;
      return `<button class="csw-icon" type="button" data-view="${escapeAttr(view)}" data-active="${active}" role="tab" aria-selected="${active}" title="${label}" aria-label="${label}" data-codex-plus-ext="${escapeAttr(extension.scriptKey || "floating-tab")}">${icon}</button>`;
    }
    const active = state.activeTab === view;
    return `<button class="csw-icon" type="button" data-view="outline" data-active="${active}" role="tab" aria-selected="${active}" title="回答大纲" aria-label="回答大纲">${iconSvg("outline")}</button>`;
  }

  function sourceTrackHtml(paneCue = { direction: "single", angle: null }, trackHeight = CHIP_HEIGHT) {
    const angle = Number.isFinite(state.sourceCueAngle) && paneCue.direction !== "single"
      ? state.sourceCueAngle
      : paneCue.angle;
    const cue = paneCueForTrack({ direction: paneCue.direction, angle }, trackHeight);
    return `<span class="csw-source-track" style="--csw-source-track-height:${trackHeight}px" aria-hidden="true"><span class="csw-source-dot" data-direction="${escapeAttr(cue.direction)}" style="--csw-source-x:${cue.x}px;--csw-source-y:${cue.y}px"></span></span>`;
  }

  function normalizeSourceCueDelta(fromAngle, toAngle) {
    return ((toAngle - fromAngle + Math.PI * 3) % (Math.PI * 2)) - Math.PI;
  }

  function cancelSourceCueAnimation() {
    if (!state.sourceCueAnimation) return;
    cancelAnimationFrame(state.sourceCueAnimation);
    state.sourceCueAnimation = 0;
  }

  function applySourceCueAngle(angle, direction) {
    state.sourceCueAngle = angle;
    [
      [state.fab?.querySelector(".csw-source-dot"), CHIP_HEIGHT],
      [state.panel?.querySelector(".csw-head-face .csw-source-dot"), 32],
    ].forEach(([dot, trackHeight]) => {
      if (!dot) return;
      dot.setAttribute("data-direction", direction);
      if (!Number.isFinite(angle)) return;
      const point = capsuleBoundaryPoint(angle, CHIP_WIDTH, trackHeight);
      dot.style.setProperty("--csw-source-x", `${point.x}px`);
      dot.style.setProperty("--csw-source-y", `${point.y}px`);
    });
  }

  function animateSourceCue(paneCue) {
    if (!isCurrentRuntime()) return;
    cancelSourceCueAnimation();
    if (paneCue.direction === "single" || !Number.isFinite(paneCue.angle)) {
      applySourceCueAngle(null, "single");
      return;
    }

    const targetAngle = paneCue.angle;
    if (!Number.isFinite(state.sourceCueAngle) || prefersReducedMotion()) {
      applySourceCueAngle(targetAngle, paneCue.direction);
      return;
    }

    const startAngle = state.sourceCueAngle;
    const delta = normalizeSourceCueDelta(startAngle, targetAngle);
    if (Math.abs(delta) < 0.001) {
      applySourceCueAngle(targetAngle, paneCue.direction);
      return;
    }

    const duration = 180 + Math.min(1, Math.abs(delta) / Math.PI) * 120;
    const generation = state.runtimeGeneration;
    const startedAt = performance.now();
    const tick = (now) => {
      if (!isCurrentRuntime(generation)) return;
      const progress = clamp((now - startedAt) / duration, 0, 1);
      const eased = 1 - Math.pow(1 - progress, 3);
      applySourceCueAngle(startAngle + delta * eased, paneCue.direction);
      if (progress < 1) state.sourceCueAnimation = requestAnimationFrame(tick);
      else {
        state.sourceCueAnimation = 0;
        applySourceCueAngle(targetAngle, paneCue.direction);
      }
    };
    state.sourceCueAnimation = requestAnimationFrame(tick);
  }

  function outlineErrorTitle(error = state.outlineError) {
    const text = normalizeText(error);
    if (/找不到对应的小节/i.test(text)) return "找不到对应内容，刷新后再试";
    return "大纲暂不可用，稍后重试";
  }

  function statusTone(expression) {
    if (expression === "error") return "error";
    if (expression === "answering" || expression === "generating") return "busy";
    if (expression === "ready" || expression === "surprise") return "ready";
    return "idle";
  }

  function statusToneForView(expression) {
    if (state.activeTab === "outline") {
      if (state.outlineStatus === "pending") return "busy";
      if (state.outlineStatus === "error") return "error";
      if (state.outlineItems.length) return "ready";
      return "idle";
    }
    if (state.activeTab === "settings") return "ready";
    return statusTone(expression);
  }

  function refreshControlState() {
    if (extensionTab(state.activeTab)) return { blocked: false, title: "刷新" };
    const blocked = state.outlineStatus === "pending";
    return { blocked, title: blocked ? "正在整理大纲" : "刷新大纲" };
  }

  function refreshCurrentView() {
    if (extensionTab(state.activeTab)) return renderFloat();
    return refreshOutline();
  }

  function cleanupExtensionView() {
    const cleanup = state.extensionViewCleanup;
    state.extensionViewCleanup = null;
    if (typeof cleanup === "function") {
      try { cleanup(); } catch {}
    }
  }

  // Rendering preserves scroll, active view, and in-flight morph state while replacing only view content.
  function renderFloat(options = {}) {
    if (!isCurrentRuntime()) return;
    if (!options.allowDuringTransition && (state.viewTransitioning || state.morphAnimation)) {
      deferRender();
      return;
    }
    state.activeTab = normalizeActiveTab();
    const viewScroll = captureViewScroll();
    cancelViewAnimation();
    installStyle();
    installFloat();
    if (!state.fab || !state.popover || !state.panel || !state.glass) return;
    syncTheme();
    const expression = resolveFabExpression();
    const expressionCount = state.outlineItems.length;
    const expressionLabel = fabExpressionLabel(expression);
    const featureLabel = "回答大纲";
    const hidden = expression === "hidden";
    if (hidden) {
      settleMorph(0);
    }
    state.fabExpression = expression;
    state.fab.dataset.expression = expression;
    state.fab.dataset.count = String(expressionCount);
    state.fab.title = state.open ? "收起" : `${featureLabel} · ${expressionLabel}`;
    state.fab.setAttribute("aria-label", state.open
      ? "收起"
      : expressionCount > 0 && expression === "ready"
        ? `${featureLabel} · ${expressionLabel} · ${expressionCount} 个章节`
        : `${featureLabel} · ${expressionLabel}`);
    state.fab.setAttribute("aria-expanded", String(state.open));
    state.root.dataset.hidden = String(hidden);
    state.popover.dataset.open = state.open ? "true" : "false";
    state.popover.dataset.expression = expression;
    state.popover.dataset.view = state.activeTab;
    applyPosition();

    const refreshState = refreshControlState();
    const refreshBlocked = refreshState.blocked;
    const refreshTitle = refreshState.title;
    const headExpression = state.activeTab === "settings" ? "curious" : expression;
    const tone = statusToneForView(expression);
    const paneCue = activePaneCue();
    const viewTabs = enabledViewOrder().map(viewTabHtml).join("");
    cleanupExtensionView();
    const extension = extensionTab(state.activeTab);
    state.panel.innerHTML = `
      <div class="csw-head">
        <div class="csw-head-side csw-head-left">
          <div class="csw-tabs csw-view-tabs" role="tablist" aria-label="悬浮球视图">
            <span class="csw-view-indicator" aria-hidden="true"></span>
            ${viewTabs}
          </div>
        </div>
        <button class="csw-head-face" type="button" data-action="collapse" data-expression="${escapeAttr(headExpression)}" data-tone="${tone}" title="收起" aria-label="收起">${statusStageHtml()}${sourceTrackHtml(paneCue, 32)}</button>
        <div class="csw-head-side csw-head-right">
          <button class="csw-icon" type="button" data-action="refresh" ${state.activeTab === "settings" ? "hidden" : ""} title="${escapeAttr(refreshTitle)}" aria-label="${escapeAttr(refreshTitle)}" ${refreshBlocked ? "disabled" : ""}>${iconSvg("refresh")}</button>
          <button class="csw-icon" type="button" data-action="theme" title="${escapeAttr(themeLabel())}" aria-label="${escapeAttr(themeLabel())}">${themeIcon()}</button>
          <button class="csw-icon" type="button" data-view="settings" data-active="${state.activeTab === "settings"}" aria-pressed="${state.activeTab === "settings"}" title="设置" aria-label="设置">${iconSvg("settings")}</button>
        </div>
      </div>
      <div class="csw-body" data-view-body="${escapeAttr(state.activeTab)}">
        <div class="csw-mouth-stage" data-mouth-stage="${escapeAttr(state.activeTab)}">${extension ? `<div class="csw-ext-view" data-codex-plus-ext="${escapeAttr(extension.scriptKey || "floating-tab")}"></div>` : state.activeTab === "settings" ? settingsHtml() : outlineHtml()}</div>
      </div>
    `;
    if (state.activeTab === "outline") alignOutlineNestedText();
    animateViewTabSelection(options.viewIndicatorFrom ?? state.activeTab, state.activeTab);
    animateSourceCue(paneCue);
    restoreViewScroll(viewScroll);
    installContentFadeTracking();
    state.panel.querySelectorAll("[data-view]").forEach((button) => {
      button.addEventListener("click", () => {
        const nextTab = button.dataset.view || "outline";
        if (nextTab === state.activeTab) return;
        void switchView(nextTab);
      });
    });
    const headFace = state.panel.querySelector("[data-action='collapse']");
    headFace?.addEventListener("click", onHeadFaceClick);
    bindGlassPointerSurface(headFace);
    state.panel.querySelector("[data-action='refresh']")?.addEventListener("click", () => void refreshCurrentView());
    state.panel.querySelector("[data-action='theme']")?.addEventListener("click", toggleCodexTheme);
    applyMaterial({ animate: false });

    if (extension) {
      const container = state.panel.querySelector(".csw-ext-view");
      try {
        const cleanup = container && extension.render({ container, close: () => setOpen(false, "panel") });
        if (typeof cleanup === "function") state.extensionViewCleanup = cleanup;
      } catch (error) {
        if (container) container.textContent = String(error?.message || error);
        try { extension.fail?.(error); } catch {}
      }
    } else if (state.activeTab === "settings") attachSettingsEvents();
    else attachOutlineEvents();
    installPanelDrag();
    syncEyeTracking();
    if (!options.preserveMorph && !state.morphAnimation) settleMorph(state.open ? 1 : 0);
  }

  function settingsHtml() {
    return `
      <div class="csw-settings" aria-label="回答大纲设置">
      <div class="csw-control-deck" aria-label="外观与字号">
        <div class="csw-control-group">
          <span class="csw-control-label">外观</span>
          <span class="csw-control-row">
            <button class="csw-control-button" type="button" data-action="material" data-material="${state.material}" title="${escapeAttr(materialButtonLabel())}" aria-label="${escapeAttr(materialButtonLabel())}"><span data-material-value>${materialValueLabel()}</span></button>
          </span>
        </div>
        <div class="csw-control-group">
          <span class="csw-control-label" title="调整大纲内容字号">字号</span>
          <span class="csw-stepper" aria-label="大纲内容字号">
            <button class="csw-step-button" type="button" data-action="font-dec" title="减小字体" aria-label="减小字体" ${effectiveFontSize() <= MIN_FONT ? "disabled" : ""}>−</button>
            <span class="csw-step-value" aria-live="polite">${fontSizeLabel()}</span>
            <button class="csw-step-button" type="button" data-action="font-inc" title="增大字体" aria-label="增大字体" ${effectiveFontSize() >= MAX_FONT ? "disabled" : ""}>+</button>
          </span>
        </div>
      </div>
    `;
  }

  function attachSettingsEvents() {
    state.panel.querySelector("[data-action='material']")?.addEventListener("click", toggleMaterial);
    state.panel.querySelector("[data-action='font-dec']")?.addEventListener("click", () => bumpFontSize(-1));
    state.panel.querySelector("[data-action='font-inc']")?.addEventListener("click", () => bumpFontSize(1));
  }
