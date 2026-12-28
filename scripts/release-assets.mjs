// 只在 Windows x64 和 macOS ARM64 产物齐备后更新 Release。先在本地准备完整校验信息，再逐项替换，出错则恢复原附件。
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { createReadStream, lstatSync, mkdirSync, readdirSync, statSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { VERSION_PATTERN } from "./release-meta.mjs";

const sums = "SHA256SUMS.txt";
const latest = "latest.json";
const assetName = /^[a-zA-Z0-9+._-]+$/;

async function sha256(file) {
  const hash = createHash("sha256");
  for await (const chunk of createReadStream(file)) hash.update(chunk);
  return hash.digest("hex");
}

function prepareMetadata(release, repo, hashes, directory) {
  const manifest = [...hashes.keys()].sort().map((name) => `${hashes.get(name)}  ${name}\n`).join("");
  writeFileSync(path.join(directory, sums), manifest);
  const payload = buildReleasePayload(release, repo, hashes);
  writeFileSync(path.join(directory, latest), `${JSON.stringify(payload, null, 2)}\n`);
  return [sums, latest];
}

export function buildReleasePayload(release, repo, hashes) {
  const tag = release.tagName;
  // 旧标签可能还有其他平台的历史附件，Lite 只列出本轮验证过的包和校验清单。
  const assets = [...hashes.keys(), sums]
    .map((name) => ({
      name,
      url: `https://github.com/${repo}/releases/download/${tag}/${encodeURIComponent(name)}`,
      ...(hashes.has(name) ? { sha256: hashes.get(name) } : {}),
    }));
  return {
    version: tag,
    prerelease: tag.includes("-"),
    url: `https://github.com/${repo}/releases/tag/${tag}`,
    body: release.body || "",
    assets,
  };
}

function validateBuilds(staged, tag) {
  const prefix = "CodexPlusPlus-" + tag.slice(1) + "-";
  const required = [prefix + "macos-arm64.dmg", prefix + "windows-x64-setup.exe", prefix + "windows-x64.zip"];
  for (const name of required) {
    const file = staged.get(name);
    const stat = file && lstatSync(file);
    if (!stat?.isFile() || !stat.size) throw new Error("发布附件缺失或为空：" + name);
  }
  for (const name of staged.keys()) {
    if (!required.includes(name)) throw new Error("本轮发布附件无效：" + name);
  }
}

function gh(...args) {
  return execFileSync("gh", args, { encoding: "utf8", stdio: ["ignore", "pipe", "inherit"] });
}

export async function syncReleaseAssets({ tag, repo, stagedDir, workDir }, run = gh) {
  if (!tag?.startsWith("v") || !VERSION_PATTERN.test(tag.slice(1)) || !repo) throw new Error("无效的发布参数");
  const command = (action, ...args) => run("release", action, tag, ...args, "--repo", repo);
  const view = () => JSON.parse(command("view", "--json", "assets,body,tagName"));
  const release = view();
  if (release.tagName !== tag) throw new Error("Release 与请求的标签不一致");
  const existing = new Map(release.assets.map((asset) => [asset.name, asset]));
  const staged = new Map(readdirSync(stagedDir).sort().map((name) => [name, path.join(stagedDir, name)]));
  validateBuilds(staged, tag);

  const original = path.join(workDir, "original");
  const next = path.join(workDir, "next");
  mkdirSync(original, { recursive: true });
  mkdirSync(next, { recursive: true });
  const previous = [...existing.keys()].filter((name) => staged.has(name) || name === sums || name === latest);
  const download = (names, directory) => {
    if (!names.length) return;
    if (names.some((name) => !assetName.test(name))) throw new Error("发布附件名称不合法");
    command("download", "--dir", directory, ...names.flatMap((name) => ["--pattern", name]));
  };
  download(previous, original);
  const oldHashes = new Map();
  for (const name of previous) {
    const file = path.join(original, name);
    if (statSync(file).size !== existing.get(name).size) throw new Error(`原附件备份不完整：${name}`);
    const hash = await sha256(file);
    const digest = existing.get(name).digest;
    if (digest?.startsWith("sha256:") && digest !== `sha256:${hash}`) throw new Error(`原附件备份校验失败：${name}`);
    oldHashes.set(name, hash);
  }
  const hashes = new Map();
  for (const [name, file] of staged) hashes.set(name, await sha256(file));
  const metadata = prepareMetadata(release, repo, hashes, next);
  for (const name of metadata) {
    const file = path.join(next, name);
    staged.set(name, file);
    hashes.set(name, await sha256(file));
  }

  const verifyRemote = async (names, expected, folder) => {
    const directory = path.join(workDir, folder);
    download(names, directory);
    for (const name of names) {
      if (await sha256(path.join(directory, name)) !== expected.get(name)) throw new Error(`上传后校验失败：${name}`);
    }
  };

  // gh --clobber 可能先删除旧文件再报错，因此调用前就要登记回滚项。
  const changed = [];
  try {
    for (const [name, file] of staged) {
      if (oldHashes.get(name) === hashes.get(name)) continue;
      changed.push(name);
      command("upload", file, ...(existing.has(name) ? ["--clobber"] : []));
    }
    await verifyRemote(changed, hashes, "uploaded");
  } catch (error) {
    const failures = [];
    for (const name of changed.reverse()) {
      // 恢复操作可重复执行，避免一次临时网络错误使已删除的原附件缺失。
      for (const attempt of [1, 2]) {
        try {
          if (existing.has(name)) command("upload", path.join(original, name), "--clobber");
          else if (view().assets.some((asset) => asset.name === name)) command("delete-asset", name, "--yes");
          break;
        } catch (rollbackError) {
          if (attempt === 2) failures.push(rollbackError);
        }
      }
    }
    try {
      await verifyRemote(changed.filter((name) => existing.has(name)), oldHashes, "restored");
      const added = new Set(changed.filter((name) => !existing.has(name)));
      if (added.size && view().assets.some((asset) => added.has(asset.name))) {
        throw new Error("恢复原附件时未能撤回本轮新增文件");
      }
    } catch (verificationError) {
      failures.push(verificationError);
    }
    if (failures.length) throw new AggregateError([error, ...failures], `恢复原附件失败，备份目录：${original}`);
    throw error;
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  await syncReleaseAssets({
    tag: process.env.RELEASE_TAG,
    repo: process.env.GITHUB_REPOSITORY,
    stagedDir: path.resolve("staged"),
    workDir: path.join(process.env.RUNNER_TEMP, "release-assets"),
  });
}
