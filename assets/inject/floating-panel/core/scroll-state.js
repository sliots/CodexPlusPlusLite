/* Shared panel view scroll state and content fade tracking. */

// Shared view scroll state belongs to the shell, not to Outline parsing.

  function viewScrollTargets(body = state.panel?.querySelector(".csw-body[data-view-body]")) {
    return body ? [body] : [];
  }
  function captureViewScroll() {
    const body = state.panel?.querySelector(".csw-body[data-view-body]");
    if (!body || body.dataset.viewBody !== state.activeTab) return null;
    return {
      view: state.activeTab,
      top: body.scrollTop,
    };
  }

  function restoreViewScroll(snapshot) {
    if (!snapshot || snapshot.view !== state.activeTab) return;
    const body = state.panel?.querySelector(".csw-body[data-view-body]");
    if (!body || body.dataset.viewBody !== snapshot.view) return;
    const maxTop = Math.max(0, body.scrollHeight - body.clientHeight);
    body.scrollTop = clamp(snapshot.top, 0, maxTop);
  }

  function syncContentFade() {
    const popover = state.popover;
    const body = state.panel?.querySelector(".csw-body[data-view-body]");
    if (!popover || !body) return;

    const view = body.dataset.viewBody || "";
    const compressed = popover.dataset.compressed === "true";
    const eligible = compressed && view === "outline";
    const scrollStates = viewScrollTargets(body).map((target) => ({
      target,
      maxTop: Math.max(0, target.scrollHeight - target.clientHeight),
    }));
    const overflowing = eligible && scrollStates.some(({ maxTop }) => maxTop > 2);
    const atEnd = !overflowing || scrollStates.every(({ target, maxTop }) => (
      maxTop <= 2 || target.scrollTop >= maxTop - 2
    ));

    popover.dataset.contentOverflow = String(overflowing);
    popover.dataset.contentAtEnd = String(atEnd);
    popover.dataset.contentFade = String(overflowing && !atEnd);
  }

  function installContentFadeTracking() {
    state.contentFadeCleanup?.();
    state.contentFadeCleanup = null;

    const body = state.panel?.querySelector(".csw-body[data-view-body]");
    const targets = viewScrollTargets(body);
    if (!body || !targets.length) return;

    const onScroll = () => syncContentFade();
    targets.forEach((target) => target.addEventListener("scroll", onScroll, { passive: true }));

    const resizeObserver = typeof window.ResizeObserver === "function"
      ? new window.ResizeObserver(onScroll)
      : null;
    const resizeTargets = new Set();
    targets.forEach((target) => {
      resizeTargets.add(target);
      if (target.firstElementChild) resizeTargets.add(target.firstElementChild);
    });
    resizeTargets.forEach((target) => resizeObserver?.observe(target));

    state.contentFadeCleanup = () => {
      targets.forEach((target) => target.removeEventListener("scroll", onScroll));
      resizeObserver?.disconnect();
    };

    syncContentFade();
    window.requestAnimationFrame(() => {
      if (body.isConnected && state.panel?.contains(body)) syncContentFade();
    });
  }
