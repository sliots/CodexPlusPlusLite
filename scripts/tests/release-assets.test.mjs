import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { test } from "node:test";
import { syncReleaseAssets } from "../release-assets.mjs";

const tag = "v3.0.0-beta.1";
const prefix = `CodexPlusPlus-${tag.slice(1)}-`;
const setup = prefix + "windows-x64-setup.exe";
const zip = prefix + "windows-x64.zip";
const arm = prefix + "windows-arm64-setup.exe";
const dmg = prefix + "macos-arm64.dmg";
const universal = prefix + "macos-universal.dmg";
const deb = prefix + "linux-amd64.deb";
const sums = "SHA256SUMS.txt";
const latest = "latest.json";
const hash = (text) => createHash("sha256").update(text).digest("hex");

function fixture(context, incoming, { fail, corrupt, draft, restoreFailure, badDigest } = {}) {
  const workDir = mkdtempSync(path.join(tmpdir(), "codex-release-"));
  context.after(() => rmSync(workDir, { recursive: true, force: true }));
  const stagedDir = path.join(workDir, "staged");
  mkdirSync(stagedDir);
  for (const name of incoming) writeFileSync(path.join(stagedDir, name), `new ${name}`);
  const original = new Map(draft ? [] : [arm, universal, dmg, setup, zip, sums, latest].map((name) => [name, `old ${name}`]));
  const remote = new Map(original);
  const uploads = [];
  function cli(command, action, releaseTag, ...args) {
    assert.equal(command, "release");
    assert.equal(releaseTag, tag);
    assert.deepEqual(args.slice(-2), ["--repo", "fixture/repo"]);
    if (action === "view") return JSON.stringify({
      tagName: tag,
      isDraft: Boolean(draft),
      body: "release notes",
      assets: [...remote].map(([name, text]) => ({
        name, size: Buffer.byteLength(text), digest: "sha256:" + hash(name === badDigest ? "different" : text),
      })),
    });
    if (action === "download") {
      const folder = args[1];
      mkdirSync(folder, { recursive: true });
      for (let i = 2; i < args.length - 2; i += 2) {
        assert.equal(args[i], "--pattern");
        const name = args[i + 1];
        const damaged = path.basename(folder) === "uploaded" && name === corrupt;
        writeFileSync(path.join(folder, name), damaged ? "bad bytes" : remote.get(name));
      }
      return;
    }
    if (action === "upload") {
      const name = path.basename(args[0]);
      uploads.push(name);
      if (args.includes("--clobber")) remote.delete(name);
      if (fail === name) {
        fail = null;
        throw new Error("模拟上传中断");
      }
      if (restoreFailure === name && path.basename(path.dirname(args[0])) === "original") {
        restoreFailure = null;
        throw new Error("模拟恢复时短暂断网");
      }
      remote.set(name, readFileSync(args[0], "utf8"));
      return;
    }
    if (action === "delete-asset") return remote.delete(args[0]);
    assert.fail(`unexpected gh release ${action}`);
  }
  return {
    remote, original, uploads,
    sync: () => syncReleaseAssets({ tag, repo: "fixture/repo", stagedDir, workDir }, cli),
  };
}

for (const missing of [dmg, setup, zip]) {
  test("补包缺少 " + missing + " 时不改公开附件", async (context) => {
    const f = fixture(context, [dmg, setup, zip].filter((name) => name !== missing));
    await assert.rejects(f.sync(), (error) => error.message.includes(missing));
    assert.deepEqual(f.uploads, []);
    assert.deepEqual(f.remote, f.original);
  });
}

test("拒绝混入其他平台或架构的附件", async (context) => {
  for (const extra of [universal, arm, deb]) {
    const f = fixture(context, [dmg, setup, zip, extra]);
    await assert.rejects(f.sync(), /发布附件无效/);
    assert.deepEqual(f.remote, f.original);
  }
});

test("原附件备份与服务端摘要不符时在首次覆盖前中止", async (context) => {
  const f = fixture(context, [dmg, setup, zip], { badDigest: setup });
  await assert.rejects(f.sync(), /备份校验失败/);
  assert.deepEqual(f.uploads, []);
  assert.deepEqual(f.remote, f.original);
});

for (const draft of [true, false]) {
  test((draft ? "首次发布" : "补跑") + "只列出 macOS ARM64、Windows x64 和校验清单", async (context) => {
    const f = fixture(context, [dmg, setup, zip], { draft });
    await f.sync();
    assert.deepEqual(f.uploads, [dmg, setup, zip, sums, latest]);
    const payload = JSON.parse(f.remote.get(latest));
    assert.equal(payload.version, tag);
    assert.equal(payload.prerelease, true);
    assert.equal(payload.url, "https://github.com/fixture/repo/releases/tag/" + tag);
    assert.deepEqual(payload.assets.map((asset) => asset.name), [dmg, setup, zip, sums]);
    assert.equal(f.remote.get(sums), [dmg, setup, zip].map(name => hash(f.remote.get(name)) + "  " + name + "\n").join(""));
    for (const asset of payload.assets.slice(0, -1)) {
      assert.equal(asset.sha256, hash(f.remote.get(asset.name)));
    }
    assert.equal(f.remote.get(universal), f.original.get(universal));
    if (draft) assert.deepEqual(new Set(f.remote.keys()), new Set([dmg, setup, zip, sums, latest]));
  });
}

for (const fail of [dmg, setup, zip, sums, latest]) {
  test("上传中断后恢复原包、原元数据或撤回草稿新增附件 " + fail, async (context) => {
    for (const draft of [false, true]) {
      const f = fixture(context, [dmg, setup, zip], { fail, draft });
      await assert.rejects(f.sync(), /模拟上传中断/);
      assert.deepEqual(f.remote, f.original);
    }
  });
}

test("上传后读回内容不一致会还原原有附件", async (context) => {
  const f = fixture(context, [dmg, setup, zip], { corrupt: zip });
  await assert.rejects(f.sync(), /上传后校验失败/);
  assert.deepEqual(f.remote, f.original);
});

test("回滚时短暂断网会重新恢复原附件", async (context) => {
  const f = fixture(context, [dmg, setup, zip], { fail: latest, restoreFailure: setup });
  await assert.rejects(f.sync(), /模拟上传中断/);
  assert.deepEqual(f.remote, f.original);
});
