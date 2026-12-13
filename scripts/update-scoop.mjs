// 只消费已发布的稳定版元数据。打标签时安装包还没有 SHA-256，不能提前改 bucket。
import { readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { compareVersions } from "./release-meta.mjs";

const file = new URL("../bucket/codexplusplus-lite.json", import.meta.url);

export function updateScoop(manifest, release, latestTag) {
  if (release.prerelease || release.version !== latestTag) return manifest;
  const version = /^v(\d+\.\d+\.\d+)$/.exec(latestTag)?.[1];
  if (!version) throw new Error("Scoop 只接受正式版标签");
  if (compareVersions(version, manifest.version) < 0) return manifest;

  const name = `CodexPlusPlus-${version}-windows-x64.zip`;
  const url = manifest.autoupdate.architecture["64bit"].url.replaceAll("$version", version);
  const zip = release.assets.find((asset) => asset.name === name);
  if (zip?.url !== url || typeof zip.sha256 !== "string" || !/^[0-9a-f]{64}$/.test(zip.sha256)) {
    throw new Error(`缺少有效的 ${name} 下载地址或 SHA-256`);
  }

  return { ...manifest, version, architecture: { "64bit": { url, hash: zip.sha256 } } };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [metadata, latestTag] = process.argv.slice(2);
  if (!metadata || !latestTag) throw new Error("用法：node scripts/update-scoop.mjs <latest.json> <最新正式标签>");
  const manifest = JSON.parse(readFileSync(file, "utf8"));
  const release = JSON.parse(readFileSync(metadata, "utf8"));
  const next = updateScoop(manifest, release, latestTag);
  if (JSON.stringify(next) !== JSON.stringify(manifest)) {
    writeFileSync(file, JSON.stringify(next, null, 4) + "\n");
    console.log("Scoop 已同步到 " + next.version);
  }
}
