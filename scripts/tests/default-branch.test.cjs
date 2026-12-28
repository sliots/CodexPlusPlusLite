const assert = require("node:assert/strict");
const { readFileSync, readdirSync } = require("node:fs");
const { join } = require("node:path");
const { test } = require("node:test");
const { runInNewContext } = require("node:vm");

const directory = join(__dirname, "../../.github/workflows");
const read = (file) => readFileSync(join(directory, file), "utf8").replaceAll("\r\n", "\n");
const builds = read("pr-build.yml");
const cache = read("release-cache.yml");

test("Lite 只发布 Windows x64 和 macOS ARM64，Windows CI 与预热只构建 x64", () => {
  const release = read("release-assets.yml");
  for (const source of [builds, cache, release]) {
    assert.match(source, /runs-on: windows-latest/);
    assert.doesNotMatch(source, /windows-11-arm|windows-arm64|apple-darwin|runs-on: macos-|\.dmg|\blinux\b/i);
  }
  for (const source of [builds, release]) {
    assert.match(source, /\/DARCH=x64/);
  }
  assert.doesNotMatch(release, /inputs\.platform|^\s+platform:/m);
  assert.match(release, /\n  latest-json:\n[\s\S]+?needs: prepare\n    steps:/);
  assert.match(release, /dist\/windows\/\*-windows-x64-setup\.exe\s+dist\/windows\/\*-windows-x64\.zip/);
  for (const file of ["release-meta", "release-assets"]) {
    assert.ok(builds.includes("/" + file + ".test.mjs"), "未运行 " + file);
  }
  assert.ok(builds.includes('node --test "assets/inject/*.test.cjs" scripts/tests/check-native-fast.test.cjs'), "运行全部注入回归测试");
  for (const file of ["default-branch", "release-lite"]) {
    assert.ok(builds.includes("/" + file + ".test.cjs"), "未运行 " + file);
  }
});

test("macOS ARM64 复用同一打包流程，发版暂存 DMG，手动打包另附校验清单", () => {
  const source = read("macos-manual.yml");
  assert.match(source, /^on:\n  workflow_call:\n    inputs:\n      release_tag:\n        required: true\n        type: string\n  workflow_dispatch:\n\npermissions:\n  contents: read$/m);
  assert.ok(source.includes("format('refs/tags/{0}', inputs.release_tag)"));
  assert.ok(source.includes('node scripts/release-meta.mjs check "${RELEASE_TAG:-v$version}"'));
  assert.match(source, /if: inputs.release_tag\n        uses: actions\/upload-artifact[\s\S]+name: release-macos-arm64\n          path: dist\/macos\/\*-macos-arm64\.dmg/);
  assert.ok(source.includes("if: ${{ !inputs.release_tag }}"));
  assert.match(source, /runs-on: ubuntu-24\.04-arm/);
  assert.match(source, /uses: owngoal-dev\/xcodebuild-linux-action-arm64@[a-f0-9]{40}\n/);
  assert.match(source, /toolchain-sha256: [a-f0-9]{64}/);
  assert.match(source, /if: always\(\) && steps\.xcode\.outputs\.cleanup/);
  assert.match(source, /cargo fetch --locked --target aarch64-apple-darwin/);
  assert.match(source, /cargo build --locked --release --target aarch64-apple-darwin -p codex-plus-manager --bins/);
  assert.match(source, /check-lite-build\.mjs[\s\S]+package-dmg\.sh "\$VERSION" arm64 --linux[\s\S]+7z t[\s\S]+sha256sum[\s\S]+actions\/upload-artifact/);
  assert.match(source, /dist\/macos\/\*\.dmg\s+dist\/macos\/SHA256SUMS\.txt/);
  assert.doesNotMatch(source, /runs-on: macos-|hdiutil|codesign --|gh workflow run/);
  assert.doesNotMatch(source, /gh release|contents: write|release-assets\.yml/);
});

test("手动打包和正式发版都在交付前检查 Windows Lite 二进制", () => {
  for (const [source, job] of [[builds, "windows-artifacts"], [read("release-assets.yml"), "windows-installer"]]) {
    const body = source.split("\n  " + job + ":\n")[1]?.split(/\n  [\w-]+:\n/)[0] ?? "";
    const build = body.indexOf("cargo build --locked --release\n");
    const check = body.indexOf("node scripts/check-lite-build.mjs\n");
    const stage = body.indexOf("Copy-Item target/release/codex-plus-plus.exe");
    assert.ok(build >= 0 && build < check && check < stage, job);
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

test("普通提交和 PR 均不触发工作流，只有发版监听版本标签", () => {
  for (const file of readdirSync(directory).filter((file) => /\.ya?ml$/.test(file))) {
    const source = read(file);
    assert.doesNotMatch(source, /^  pull_request(?:_target)?:/m, file);
    if (file !== "release-assets.yml") assert.doesNotMatch(source, /^  push:/m, file);
  }
  for (const source of [builds, cache, read("pages.yml")]) assert.match(source, /^  workflow_dispatch:/m);
  assert.match(cache, /^  schedule:/m);
});

test("发布和补包校验标签后并行测试和打包，全部通过才准备草稿", () => {
  const release = read("release-assets.yml");
  const jobBody = (job) => release.split("\n  " + job + ":\n")[1].split(/\n  [\w-]+:\n/)[0];
  const condition = jobBody("validate").match(/if: (.+)/)[1];
  assert.equal(matches(condition, "refs/tags/v1.0.0", { deleted: true }), false);
  assert.equal(matches(condition, "refs/tags/v1.0.0"), true);
  assert.equal(matches(condition, "refs/heads/dev", { event: "workflow_dispatch" }), true);
  for (const job of ["ci", "macos", "windows-installer"]) {
    assert.match(jobBody(job), /needs: validate\n    permissions:\n      contents: read/);
  }
  for (const [job, file] of [["ci", "pr-build"], ["macos", "macos-manual"]]) {
    assert.ok(jobBody(job).includes("uses: ./.github/workflows/" + file + ".yml"));
    assert.ok(jobBody(job).includes("release_tag: ${{ inputs.tag || github.ref_name }}"));
  }
  assert.ok(jobBody("prepare").includes("needs: [ci, windows-installer, macos]"));
  assert.equal(release.split("ref: refs/tags/${{ env.RELEASE_TAG }}").length - 1, 2);
  assert.match(builds, /workflow_call:\n    inputs:\n      release_tag:\n        required: true/);
  assert.ok(builds.includes("format('refs/tags/{0}', inputs.release_tag)"));
  for (const step of ["Frontend tests", "TypeScript check", "Rust tests", "Data tests (shared memory budget)"]) {
    assert.ok(builds.includes("      - name: " + step + "\n"), step);
  }
  const packaging = builds.split("      - name: Build release application\n")[1];
  for (const step of packaging.split("      - name: ")) {
    assert.ok(step.includes("if: ${{ !inputs.release_tag }}"), step);
  }
});

test("缓存写入和手动包版本号使用完整分支引用，同名标签和 PR 不算默认分支", () => {
  for (const source of [builds, cache]) {
    const condition = source.match(/IS_DEFAULT_BRANCH: \$\{\{ (.+) \}\}/)?.[1];
    assert.ok(condition);
    assert.equal(matches(condition, "refs/heads/codex/lite"), true);
    assert.equal(matches(condition, "refs/heads/codex-lite"), false);
    assert.equal(matches(condition, "refs/tags/codex/lite"), false);
    assert.equal(matches(condition, "refs/pull/1/merge"), false);
    assert.equal(matches(condition, "refs/heads/vNext/dev", { branch: "vNext/dev" }), true);
  }
  assert.ok(builds.includes("save-if: ${{ !inputs.release_tag && env.IS_DEFAULT_BRANCH == 'true' }}"));
  assert.ok(cache.includes("save-if: ${{ env.IS_DEFAULT_BRANCH }}"));
  assert.match(builds, /\$env:IS_DEFAULT_BRANCH -eq "true"/);
});
