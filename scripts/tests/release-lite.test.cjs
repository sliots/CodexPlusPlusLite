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

// 对实际的工作流脚本传入模拟附件，避免连接 GitHub 或写入工作区。
function generate(names, macos) {
  const code = workflow.split("node <<'NODE'\n")[1].split("\n          NODE")[0];
  const assets = names.map((name) => ({ name, size: 123 }));
  const files = new Map([
    ["release.json", JSON.stringify({ tagName: "v1.2.3", assets })],
    ["SHA256SUMS.txt", names.map((name) => "a".repeat(64) + "  " + name).join("\n")],
  ]);
  const fs = {
    existsSync: (file) => files.has(file),
    readFileSync: (file) => files.get(file),
    writeFileSync: (file, content) => files.set(file, content),
  };
  runInNewContext(code, {
    require: (id) => { assert.equal(id, "fs"); return fs; },
    process: { env: { REPO: "test/lite", REQUIRE_MACOS: String(macos) } },
  });
  return JSON.parse(files.get("latest.json"));
}

test("Windows x64 两个附件均必需，启用 macOS 时还要求 DMG", () => {
  const setup = "CodexPlusPlus-1.2.3-windows-x64-setup.exe";
  const zip = "CodexPlusPlus-1.2.3-windows-x64.zip";
  const dmg = "CodexPlusPlus-1.2.3-macos-arm64.dmg";
  assert.throws(() => generate([zip], false), /windows-x64-setup/);
  assert.throws(() => generate([setup], false), /windows-x64.zip/);
  assert.throws(() => generate([setup, zip], true), /macos-arm64.dmg/);
  assert.equal(generate([setup, zip, dmg], true).assets.length, 3);
  const release = generate([setup, zip], false);
  assert.equal(release.url, "https://github.com/test/lite/releases/tag/v1.2.3");
  assert.equal(release.assets.length, 2);
  assert.ok(release.assets.every((asset) => asset.sha256 === "a".repeat(64)));
});

test("补跑只列出 Windows x64 与启用的 Apple Silicon 附件", () => {
  const setup = "CodexPlusPlus-1.2.3-windows-x64-setup.exe";
  const zip = "CodexPlusPlus-1.2.3-windows-x64.zip";
  const mac = "CodexPlusPlus-1.2.3-macos-arm64.dmg";
  const old = ["windows-arm64.zip", "windows-arm64-setup.exe", "linux-amd64.deb", "macos-universal.dmg", "macos-x64.dmg"]
    .map((suffix) => "CodexPlusPlus-1.2.3-" + suffix);
  assert.throws(() => generate([setup, zip, ...old], true), /macos-arm64/);
  const names = [setup, zip, mac, "SHA256SUMS.txt", ...old];
  assert.deepEqual(generate(names, false).assets.map((asset) => asset.name), [setup, zip, "SHA256SUMS.txt"]);
  assert.deepEqual(generate(names, true).assets.map((asset) => asset.name), [setup, zip, mac, "SHA256SUMS.txt"]);
});
