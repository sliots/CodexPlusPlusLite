const assert = require("node:assert/strict");
const { readFileSync, readdirSync } = require("node:fs");
const { join } = require("node:path");
const { test } = require("node:test");
const { runInNewContext } = require("node:vm");

const directory = join(__dirname, "../../.github/workflows");
const read = (file) => readFileSync(join(directory, file), "utf8").replaceAll("\r\n", "\n");
const builds = read("pr-build.yml");
const cache = read("release-cache.yml");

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
  assert.match(builds, /  linux-pacman:\n    if: github.event_name == 'workflow_dispatch'/);
});

for (const [file, jobs] of [
  ["pr-build.yml", ["windows-artifacts", "macos-dmg", "linux-deb"]],
  ["release-cache.yml", ["windows", "macos"]],
  ["image-overlay-regressions.yml", ["image-overlay-regressions"]],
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
      if (file === "pr-build.yml" || file === "image-overlay-regressions.yml") {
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
  for (const [source, count] of [[builds, 3], [cache, 2]]) {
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
