const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const { test } = require("node:test");
const { runInNewContext } = require("node:vm");

const root = join(__dirname, "../..");
const workflow = readFileSync(join(root, ".github/workflows/release-assets.yml"), "utf8").replaceAll("\r\n", "\n");

test("Lite 的版本提交只连同本次标签推送到独立分支", () => {
  const source = readFileSync(join(root, "scripts/release.mjs"), "utf8");
  assert.match(source, /branch !== "codex\/lite"/);
  assert.match(source, /"push", "--atomic", "origin", .HEAD:refs\/heads\/\$\{branch\}., .refs\/tags\/\$\{tag\}./);
  assert.doesNotMatch(source, /refs\/heads\/main|gh workflow run pages\.yml/);
  assert.doesNotMatch(workflow, /gh workflow run pages\.yml/);
});

test("所有版本文件都能在当前检出环境更新，包含 npm 锁文件的两个版本", async () => {
  const { VERSION_FILES, readText, readVersions } = await import("../release-meta.mjs");
  const from = readVersions()[0].version;
  assert.ok(from);
  const to = "99.99.99";
  for (const { file, read, bump } of VERSION_FILES) {
    const before = readText(file);
    assert.equal(read(before), from, file);
    assert.equal(read(bump(before, from, to)), to, file);
  }
});

test("Windows x64 和 macOS ARM64 三个附件一并暂存，读回校验后才发布和更新 Scoop", () => {
  const stage = workflow.split("  latest-json:")[0];
  assert.match(stage, /dist\/windows\/\*-windows-x64-setup\.exe\s+dist\/windows\/\*-windows-x64\.zip/);
  assert.doesNotMatch(stage, /gh release upload/);
  for (const name of ["release-windows-x64", "release-macos-arm64"]) {
    assert.ok(workflow.split("  latest-json:")[1].split("run: node scripts/release-assets.mjs")[0]
      .includes("name: " + name + "\n          path: staged"));
  }
  assert.match(workflow, /actions\/download-artifact@v\d+[\s\S]+path: staged[\s\S]+run: node scripts\/release-assets\.mjs[\s\S]+- name: Publish Release/);
  assert.ok(workflow.includes('node scripts/update-scoop.mjs "$RUNNER_TEMP/release-assets/next/latest.json" "$latest"'));
});

const scoop = JSON.parse(readFileSync(join(root, "bucket/codexplusplus-lite.json"), "utf8"));

test("Scoop 从 Lite 正式版安装 x64 ZIP，使用独立命令和开始菜单入口", () => {
  const { version, architecture, homepage } = scoop;
  assert.match(version, /^\d+\.\d+\.\d+$/);
  assert.equal(homepage, "https://github.com/sliots/CodexPlusPlusLite");
  assert.deepEqual(Object.keys(architecture), ["64bit"]);
  assert.equal(architecture["64bit"].url, `${homepage}/releases/download/v${version}/CodexPlusPlus-${version}-windows-x64.zip`);
  assert.match(architecture["64bit"].hash, /^[a-f0-9]{64}$/);
  assert.deepEqual(scoop.bin, [["codex-plus-plus.exe", "codexplusplus-lite"]]);
  assert.deepEqual(scoop.shortcuts, [["codex-plus-plus.exe", "Codex++ Lite"]]);
  assert.match(scoop.uninstaller.script, /^if \(\$cmd -eq 'uninstall'\) \{ .*--codex-plus-uninstall-cleanup.*-Wait \}$/);
});

test("中英文 README 引用 Lite 指南，Scoop 安装与更新命令集中在指南中", () => {
  const guide = readFileSync(join(root, "docs/LITE.md"), "utf8");
  assert.ok(guide.includes("scoop install https://raw.githubusercontent.com/sliots/CodexPlusPlusLite/HEAD/bucket/codexplusplus-lite.json"));
  assert.ok(guide.includes("scoop update codexplusplus-lite"));
  for (const file of ["README.md", "README_EN.md"]) {
    const text = readFileSync(join(root, file), "utf8");
    assert.ok(text.includes("](docs/LITE.md)"), file);
    assert.doesNotMatch(text, /^#{1,6}\s+(?:安装|Installation)\s*$|scoop (?:install|update) |\/releases\/download\//im, file);
  }
});

test("Scoop 跟踪已发布的 Latest，补包可更新摘要，旧版与预发布不覆盖正式版", async () => {
  const { updateScoop } = await import("../update-scoop.mjs");
  const manifest = { ...scoop, version: "1.2.2" };
  const zip = "CodexPlusPlus-1.2.3-windows-x64.zip";
  const { buildReleasePayload } = await import("../release-assets.mjs");
  const assets = ["CodexPlusPlus-1.2.3-windows-x64-setup.exe", zip];
  const hashes = new Map(assets.map((name) => [name, "a".repeat(64)]));
  const release = buildReleasePayload({ tagName: "v1.2.3" }, "sliots/CodexPlusPlusLite", hashes);
  const updated = updateScoop(manifest, release, "v1.2.3");
  assert.equal(updated.version, "1.2.3");
  assert.deepEqual(updated.architecture["64bit"], { url: release.assets[1].url, hash: "a".repeat(64) });
  assert.deepEqual(updateScoop(updated, release, "v1.2.3"), updated);
  assert.equal(updateScoop(manifest, release, "v1.2.4"), manifest);
  const newer = { ...manifest, version: "1.10.0" };
  assert.equal(updateScoop(newer, release, "v1.2.3"), newer);
  const rc = { ...release, version: "v1.2.3-rc.1", prerelease: true };
  assert.equal(updateScoop(manifest, rc, rc.version), manifest);
  release.assets[1].sha256 = "b".repeat(64);
  assert.equal(updateScoop(updated, release, "v1.2.3").architecture["64bit"].hash, "b".repeat(64));
  for (const patch of [{ sha256: undefined }, { sha256: "bad" }, { sha256: ["a".repeat(64)] }, { url: "https://example.org/other.zip" }, { name: "other.zip" }]) {
    const invalid = { ...release, assets: [{ ...release.assets[1], ...patch }] };
    assert.throws(() => updateScoop(manifest, invalid, "v1.2.3"), /windows-x64\.zip/);
  }
});

test("Scoop 清单仅在正式发布或公开版补跑后推到默认分支", () => {
  const sync = workflow.split("- name: Checkout Scoop bucket")[1];
  const guard = sync.split("if: >-")[1].split("uses:")[0].trim();
  const runs = (outcome, isDraft, tag) => runInNewContext(guard, {
    env: { RELEASE_TAG: tag },
    steps: { publish: { outcome } },
    needs: { prepare: { outputs: { is_draft: String(isDraft) } } },
    contains: (text, pattern) => text.includes(pattern),
  });
  assert.ok(runs("success", true, "v1.2.3"));
  assert.ok(runs("skipped", false, "v1.2.3"));
  assert.ok(!runs("skipped", true, "v1.2.3"));
  assert.ok(!runs("success", true, "v1.2.3-beta.1"));
  assert.match(sync, /ref: \$\{\{ github\.event\.repository\.default_branch \}\}/);
  assert.match(sync, /git push origin "HEAD:refs\/heads\/\$DEFAULT_BRANCH"/);
  assert.doesNotMatch(sync, /--force/);
});
