import assert from "node:assert/strict";
import { it } from "node:test";
import { readAppSource } from "./app-source.test-helper.ts";

it("Lite 启动加载工具、设置并释放隐藏窗口，不请求广告或应用更新", async () => {
  const source = readAppSource();
  const effect = source.slice(source.indexOf("    void refreshTools(true);"));
  const startup = effect.slice(0, effect.indexOf("  }, []);"));
  const events: string[] = [];
  const noOp = async () => {};
  const dependencies = {
    refreshTools: async () => { events.push("tools"); },
    run: async (task: () => Promise<unknown>) => await task(),
    consumePendingManagerNavigation: async () => false,
    setRoute: noOp,
    refreshOverview: noOp,
    refreshSettings: async () => { events.push("settings"); return null; },
    setupChecking: false,
    resolveSetupAutoOpen: async () => false,
    markSetupSeen: noOp,
    setSetupOpen: noOp,
    setWizardOpen: noOp,
    setSetupChecking: noOp,
    setSettingsFocus: noOp,
    refreshEnvConflicts: noOp,
    refreshProviderSyncTargets: noOp,
    refreshPendingProviderImport: noOp,
    refreshPendingExtensionInstall: noOp,
    refreshPendingResourceImport: noOp,
    releaseMainWindowWhenHidden: () => { events.push("release"); },
  };
  new Function(...Object.keys(dependencies), startup)(
    ...Object.values(dependencies),
  );
  await new Promise((resolve) => setImmediate(resolve));
  assert.doesNotMatch(startup, /refreshAds|checkUpdate|startup_options/);
  for (const event of ["tools", "settings", "release"]) assert.ok(events.includes(event), event);
});
