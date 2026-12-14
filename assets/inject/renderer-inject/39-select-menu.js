  // Codex 原生菜单的两个图标：按钮上的下箭头、选中项的对勾（取自 Codex 菜单）。
  const codexPlusMenuIcons = {
    chevron: '<svg viewBox="0 0 12 12" width="12" height="12" aria-hidden="true"><path d="M2.72 4.22a.4.4 0 0 1 .56 0L6 6.93l2.72-2.71a.4.4 0 1 1 .56.56L6.46 7.61a.65.65 0 0 1-.92 0L2.72 4.78a.4.4 0 0 1 0-.56Z" fill="currentColor"/></svg>',
    check: '<svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true"><path d="M12.7216 2.99666C12.8863 2.75824 13.2125 2.69837 13.4511 2.86287C13.6895 3.0274 13.75 3.35377 13.5858 3.59236L7.20011 12.8472C6.97922 13.1685 6.52057 13.2111 6.24405 12.9361L2.45987 9.18123C2.25451 8.97704 2.25305 8.64475 2.45694 8.43904C2.66115 8.23343 2.99433 8.23205 3.20011 8.43611L6.62296 11.8326L12.7216 2.99666Z" fill="currentColor"/></svg>',
  };

  /**
   * 菜单弹出层靠近视口（或外层裁切滚动容器）底部时自动向上翻转展开，避免被裁切；
   * 水平方向越界时切换靠左 / 靠右对齐。
   */
  function codexPlusPositionMenuPopover(trigger, menu) {
    if (!trigger || !menu || typeof trigger.getBoundingClientRect !== "function" || typeof menu.getBoundingClientRect !== "function") return;
    menu.removeAttribute("data-placement");
    menu.removeAttribute("data-align");
    const triggerRect = trigger.getBoundingClientRect();
    const menuRect = menu.getBoundingClientRect();
    const margin = 8;
    const viewportHeight = window.innerHeight || document.documentElement?.clientHeight || 0;
    if (!viewportHeight) return;
    let boundTop = margin;
    let boundBottom = viewportHeight - margin;
    for (let parent = menu.parentElement; parent && parent !== document.body; parent = parent.parentElement) {
      if (typeof getComputedStyle !== "function") break;
      const overflowY = getComputedStyle(parent).overflowY;
      if (overflowY === "auto" || overflowY === "scroll" || overflowY === "hidden" || overflowY === "clip") {
        const rect = parent.getBoundingClientRect();
        if (rect.height > 0) {
          boundTop = Math.max(boundTop, rect.top + margin);
          boundBottom = Math.min(boundBottom, rect.bottom - margin);
        }
      }
    }
    const spaceBelow = boundBottom - triggerRect.bottom;
    const spaceAbove = triggerRect.top - boundTop;
    if (menuRect.height > spaceBelow && spaceAbove > spaceBelow) {
      menu.setAttribute("data-placement", "top");
    }
    const viewportWidth = window.innerWidth || document.documentElement?.clientWidth || 0;
    if (viewportWidth) {
      const updatedRect = menu.getBoundingClientRect();
      if (updatedRect.left < margin && triggerRect.left + updatedRect.width <= viewportWidth - margin) {
        menu.setAttribute("data-align", "left");
      } else if (updatedRect.right > viewportWidth - margin && triggerRect.right - updatedRect.width >= margin) {
        menu.setAttribute("data-align", "right");
      }
    }
  }

  /**
   * 通用命令式 Codex 原生下拉菜单（复用 .codex-plus-menu-trigger / .codex-plus-menu-popover / .codex-plus-menu-item），
   * 替代原生 <select>（给 Feature Lab、Hooks 编辑器等 DOM 构建型界面使用）。
   */
  let codexPlusActiveSelectMenuClose = null;

  function codexPlusCreateSelectMenu({
    value = "",
    options = [],
    ariaLabel = "",
    className = "",
    disabled = false,
    align = "",
    onChange = null,
  } = {}) {
    let currentOptions = Array.isArray(options) ? options.map(([id, text]) => [String(id ?? ""), String(text ?? "")]) : [];
    let currentValue = String(value ?? "");
    let isDisabled = Boolean(disabled);
    let popover = null;

    const wrapper = document.createElement("div");
    wrapper.className = `codex-plus-select-menu${className ? ` ${className}` : ""}`;
    wrapper.setAttribute("data-codex-plus-ext", "builtin-select-menu");

    const trigger = document.createElement("button");
    trigger.type = "button";
    trigger.className = "codex-plus-menu-trigger";
    trigger.setAttribute("aria-haspopup", "menu");
    trigger.setAttribute("aria-expanded", "false");
    trigger.disabled = isDisabled;

    const labelSpan = document.createElement("span");
    labelSpan.className = "codex-plus-select-menu-label";
    trigger.appendChild(labelSpan);
    trigger.insertAdjacentHTML("beforeend", codexPlusMenuIcons.chevron);
    wrapper.appendChild(trigger);

    const currentEntry = () => currentOptions.find(([id]) => id === currentValue) || currentOptions[0] || ["", ""];

    const syncTrigger = () => {
      const [id, text] = currentEntry();
      currentValue = id;
      trigger.dataset.value = id;
      labelSpan.textContent = text;
      trigger.title = text;
      trigger.setAttribute("aria-label", ariaLabel ? `${ariaLabel}：${text}` : text);
      trigger.disabled = isDisabled;
    };

    const onPointerDown = (event) => {
      const target = event.target instanceof Element ? event.target : null;
      if (target && wrapper.contains(target)) return;
      close(false);
    };

    const onKeyDown = (event) => {
      if (!popover || !popover.isConnected) {
        close(false);
        return;
      }
      const items = Array.from(popover.querySelectorAll(".codex-plus-menu-item:not(:disabled)"));
      if (!items.length) return;
      const index = items.indexOf(document.activeElement);
      let next = null;
      if (event.key === "ArrowDown") next = items[(index + 1) % items.length];
      else if (event.key === "ArrowUp") next = items[(index - 1 + items.length) % items.length];
      else if (event.key === "Home") next = items[0];
      else if (event.key === "End") next = items[items.length - 1];
      else if (event.key === "Enter" || event.key === " ") {
        if (index < 0) return;
        event.preventDefault();
        event.stopPropagation();
        items[index].click();
        return;
      } else if (event.key === "Escape" || event.key === "Tab") {
        event.preventDefault();
        event.stopPropagation();
        close(event.key === "Escape");
        return;
      } else {
        return;
      }
      event.preventDefault();
      event.stopPropagation();
      next?.focus({ preventScroll: true });
    };

    const close = (refocus = false) => {
      window.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("pointerdown", onPointerDown, true);
      if (codexPlusActiveSelectMenuClose === close) codexPlusActiveSelectMenuClose = null;
      if (popover) {
        popover.remove();
        popover = null;
      }
      trigger.setAttribute("aria-expanded", "false");
      if (refocus && trigger.isConnected) trigger.focus({ preventScroll: true });
    };

    const open = () => {
      if (isDisabled || !currentOptions.length) return;
      if (codexPlusActiveSelectMenuClose && codexPlusActiveSelectMenuClose !== close) {
        codexPlusActiveSelectMenuClose(false);
      }
      close(false);
      popover = document.createElement("div");
      popover.className = "codex-plus-menu-popover codex-plus-select-menu-popover";
      popover.setAttribute("data-codex-plus-ext", "builtin-select-menu");
      popover.setAttribute("role", "menu");
      if (ariaLabel) popover.setAttribute("aria-label", ariaLabel);
      if (align) popover.setAttribute("data-align", align);
      popover.innerHTML = currentOptions
        .map(([id, text]) => `<button type="button" class="codex-plus-menu-item" role="menuitemradio" aria-checked="${String(id === currentValue)}" data-codex-select-value="${escapeHtml(id)}" title="${escapeHtml(text)}"><span class="codex-plus-menu-item-label">${escapeHtml(text)}</span>${id === currentValue ? codexPlusMenuIcons.check : ""}</button>`)
        .join("");
      popover.addEventListener("click", (event) => {
        const item = event.target instanceof Element ? event.target.closest(".codex-plus-menu-item") : null;
        if (!item || item.disabled) return;
        const nextValue = item.getAttribute("data-codex-select-value") ?? "";
        const changed = nextValue !== currentValue;
        currentValue = nextValue;
        syncTrigger();
        close(true);
        if (changed && typeof onChange === "function") onChange(currentValue);
      });
      if (typeof codexPlusTranslateInjectedSubtree === "function" && codexPlusUiIsEnglish()) {
        codexPlusTranslateInjectedSubtree(popover);
      }
      wrapper.appendChild(popover);
      trigger.setAttribute("aria-expanded", "true");
      codexPlusPositionMenuPopover(trigger, popover);
      if (align && !popover.hasAttribute("data-align")) popover.setAttribute("data-align", align);
      codexPlusActiveSelectMenuClose = close;
      window.addEventListener("keydown", onKeyDown, true);
      window.addEventListener("pointerdown", onPointerDown, true);
      (popover.querySelector('[aria-checked="true"]') || popover.querySelector(".codex-plus-menu-item"))?.focus({ preventScroll: true });
    };

    trigger.addEventListener("click", (event) => {
      event.stopPropagation();
      if (popover) close(false);
      else open();
    });

    syncTrigger();

    return {
      element: wrapper,
      trigger,
      getValue: () => currentValue,
      setValue(next) {
        currentValue = String(next ?? "");
        syncTrigger();
      },
      setOptions(nextOptions, nextValue) {
        currentOptions = Array.isArray(nextOptions) ? nextOptions.map(([id, text]) => [String(id ?? ""), String(text ?? "")]) : [];
        if (nextValue !== undefined) currentValue = String(nextValue ?? "");
        if (popover) close(false);
        syncTrigger();
      },
      setDisabled(next) {
        isDisabled = Boolean(next);
        if (isDisabled && popover) close(false);
        syncTrigger();
      },
      close: () => close(false),
    };
  }
