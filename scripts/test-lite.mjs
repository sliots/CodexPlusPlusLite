import { spawnSync } from "node:child_process";
import { readdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

// 与 tsc 共用精确排除清单。上游新加的测试默认参与，避免用宽泛的文件名匹配漏测。
const root = new URL("../apps/codex-plus-manager/", import.meta.url);
const { exclude } = JSON.parse(readFileSync(new URL("tsconfig.json", root), "utf8"));
const tests = readdirSync(new URL("src/", root))
  .filter((file) => file.endsWith(".test.ts"))
  .map((file) => "src/" + file)
  .filter((file) => !exclude.includes(file));
const result = spawnSync(process.execPath, [...process.execArgv, "--test", ...process.argv.slice(2), ...tests], {
  cwd: fileURLToPath(root),
  stdio: "inherit",
});
if (result.error) throw result.error;
process.exitCode = result.status ?? 1;
