/* Runtime settings synchronization and feature enablement. */

  function syncSettings({ answerOutlineEnabled } = {}) {
    if (!isCurrentInstance()) return;
    if (typeof answerOutlineEnabled === "boolean") state.settings.answerOutlineEnabled = answerOutlineEnabled;
    if (!outlineEnabled()) {
      if (state.runtimeActive) stopRuntime();
      return;
    }
    if (!state.runtimeActive) {
      activateRuntime();
      renderFloat();
    }
  }

  function destroy() {
    state.destroyed = true;
    state.latestTurnAnchor = null;
    state.pinnedPaneKey = "";
    state.pinnedSessionId = "";
    state.pinnedThreadRoot = null;
    cancelSourceCueAnimation();
    cancelViewAnimation();
    stopRuntime();
    if (window[API_KEY]?.instanceId === INSTANCE_ID) delete window[API_KEY];
  }

  function escapeHtml(value) {
    return String(value ?? "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;")
      .replace(/'/g, "&#39;");
  }

  function escapeAttr(value) {
    return escapeHtml(value);
  }

  function start() {
    syncSettings();
  }
