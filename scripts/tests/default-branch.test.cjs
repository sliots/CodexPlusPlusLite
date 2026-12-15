const assert = require("node:assert/strict");
const { readFileSync, readdirSync } = require("node:fs");
const { join } = require("node:path");
const { test } = require("node:test");
const { runInNewContext } = require("node:vm");

const directory = join(__dirname, "../../.github/workflows");
const read = (file) => readFileSync(join(directory, file), "utf8").replaceAll("\r\n", "\n");
const builds = read("pr-build.yml");
const cache = read("release-cache.yml");

test("Lite 构建、打包与预热仅包含 Windows x64 和 macOS arm64", () => {
  const release = read("release-assets.yml");
  for (const source of [builds, cache, release]) {
    assert.match(source, /runs-on: windows-latest/);
    assert.match(source, /runs-on: macos-(?:\d+|latest)\n/);
    assert.match(source, /aarch64-apple-darwin/);
    assert.doesNotMatch(source, /windows-11-arm|windows-arm64|x86_64-apple|macos-universal|\blinux\b/i);
  }
  for (const source of [builds, release]) {
    assert.match(source, /\/DARCH=x64/);
    assert.match(source, /package-dmg\.sh "\$VERSION" arm64/);
    assert.match(source, /lipo -archs "\$binary"/);
  }
  const windows = builds.split("  macos-dmg:")[0];
  assert.ok(windows.includes('node --test "assets/inject/*.test.cjs" scripts/tests/check-native-fast.test.cjs'), "运行全部注入回归测试");
  for (const file of ["default-branch", "release-lite"]) {
    assert.ok(windows.includes("/" + file + ".test.cjs"), "未运行 " + file);
  }
  assert.match(release, /--pattern "\$base-macos-arm64\.dmg"/);
  assert.match(release, /xcrun stapler validate/);
});

test("手动打包和正式发版都在交付前检查各自的 Lite 二进制", () => {
  for (const [file, windows, macos, macosStage] of [
    ["pr-build.yml", "windows-artifacts", "macos-dmg", "bash scripts/installer/macos/package-dmg.sh"],
    ["release-assets.yml", "windows-installer", "macos-build", "uses: actions/upload-artifact@"],
  ]) {
    const source = read(file);
    for (const [job, target, stage] of [
      [windows, "", "Copy-Item target/release/codex-plus-plus.exe"],
      [macos, "aarch64-apple-darwin", macosStage],
    ]) {
      const body = source.split("\n  " + job + ":\n")[1]?.split(/\n  [\w-]+:\n/)[0] ?? "";
      const build = body.indexOf("cargo build --locked --release" + (target ? " --target " + target : "") + "\n");
      const check = body.indexOf("node scripts/check-lite-build.mjs" + (target ? " target/" + target + "/release" : "") + "\n");
      assert.ok(build >= 0 && build < check && check < body.indexOf(stage), file + " " + job);
    }
  }
});

test("官方 Actions 不回退到 Node.js 20 运行时", () => {
  const minimum = {
    checkout: 5, "setup-node": 5, "setup-python": 6, "upload-artifact": 5,
    "download-artifact": 6, "configure-pages": 6, "upload-pages-artifact": 5, "deploy-pages": 5,
  };
  for (const file of readdirSync(directory).filter((file) => /\.ya?ml$/.test(file))) {
    const source = read(file);
    for (const [, action, major] of source.matchAll(/uses: actions\/([\w-]+)@v(\d+)/g)) {
      if (action in minimum) assert.ok(Number(major) >= minimum[action], file + " " + action);
    }
    assert.doesNotMatch(source, /FORCE_JAVASCRIPT_ACTIONS_TO_NODE24|ACTIONS_ALLOW_USE_UNSECURE_NODE_VERSION/);
  }
});

// 这些条件只用到布尔运算、相等比较和单参数 format，可直接传入模拟事件验证。
function matches(expression, ref, { event = "push", branch = "codex/lite", pages = true, deleted = false } = {}) {
  return runInNewContext(expression, {
    github: { ref, event_name: event, event: { deleted, repository: { default_branch: branch, has_pages: pages } } },
    format: (pattern, value) => pattern.replace("{0}", value),
  });
}

test("工作流不固定本仓库分支，发版仍只监听版本标签", () => {
  for (const file of readdirSync(directory).filter((file) => /\.ya?ml$/.test(file))) {
    // 外部 action 的 @main 和源码路径 main.rs 不属于本仓库的分支配置。
    assert.doesNotMatch(read(file), /(?:refs\/heads\/|branches:\s*\[?["']?|ref:\s*["']?|["'])(?:main|codex\/lite)(?=["'\]\s]|$)/m, file);
  }
  const release = read("release-assets.yml").split("  workflow_dispatch:")[0];
  assert.match(release, /  push:\n    tags:\n      - "v\*"/);
  assert.doesNotMatch(release, /branches:/);
});

test("Lite 不自动运行已移除模块的上游工作流", () => {
  for (const file of ["check-claude-local.yml", "image-overlay-regressions.yml"]) {
    const source = read(file);
    assert.match(source, /^on:\n  workflow_dispatch:\n\npermissions:/m, file);
    assert.match(source, /^    if: github\.repository == 'BigPizzaV3\/CodexPlusPlus'$/m, file);
  }
});

for (const [file, jobs] of [
  ["pr-build.yml", ["windows-artifacts", "macos-dmg"]],
  ["release-cache.yml", ["windows", "macos"]],
  ["pages.yml", ["deploy"]],
]) {
  test(file + " 的自动任务跟随默认分支，其他事件保留原有入口", () => {
    const source = read(file);
    assert.match(source, /  push:\n(?:    #.*\n)*    branches: \["\*\*"\]\n    paths(?:-ignore)?:/);
    assert.match(source, /^  workflow_dispatch:/m);
    for (const job of jobs) {
      const condition = source.match(new RegExp("^  " + job + ":\\n    if: (.+)$", "m"))?.[1];
      assert.ok(condition, job);
      assert.equal(matches(condition, "refs/heads/codex/lite"), true);
      assert.equal(matches(condition, "refs/heads/main"), false);
      assert.equal(matches(condition, "refs/heads/stable", { branch: "stable" }), true);
      assert.equal(matches(condition, "refs/heads/codex/lite", { branch: "stable" }), false);
      assert.equal(matches(condition, "refs/heads/codex/lite", { deleted: true }), false);
      assert.equal(matches(condition, "refs/heads/codex/lite", { pages: false }), job !== "deploy");
      assert.equal(matches(condition, "refs/heads/dev", { event: "workflow_dispatch" }), true);
      if (file === "pr-build.yml") {
        assert.match(source, /^  pull_request:/m);
        assert.equal(matches(condition, "refs/pull/1/merge", { event: "pull_request" }), true);
      }
      if (file === "release-cache.yml") {
        assert.match(source, /^  schedule:/m);
        assert.equal(matches(condition, "refs/heads/codex/lite", { event: "schedule" }), true);
      }
    }
  });
}

test("缓存写入和手动包版本号使用完整分支引用，同名标签和 PR 不算默认分支", () => {
  for (const [source, count] of [[builds, 2], [cache, 2]]) {
    const condition = source.match(/IS_DEFAULT_BRANCH: \$\{\{ (.+) \}\}/)?.[1];
    assert.ok(condition);
    assert.equal(matches(condition, "refs/heads/codex/lite"), true);
    assert.equal(matches(condition, "refs/heads/codex-lite"), false);
    assert.equal(matches(condition, "refs/tags/codex/lite"), false);
    assert.equal(matches(condition, "refs/pull/1/merge"), false);
    assert.equal(matches(condition, "refs/heads/vNext/dev", { branch: "vNext/dev" }), true);
    assert.equal(source.match(/save-if: \$\{\{ env\.IS_DEFAULT_BRANCH \}\}/g)?.length, count);
  }
  assert.match(builds, /\$env:IS_DEFAULT_BRANCH -eq "true"/);
  assert.match(builds, /"\$IS_DEFAULT_BRANCH" = "true"/);
});
