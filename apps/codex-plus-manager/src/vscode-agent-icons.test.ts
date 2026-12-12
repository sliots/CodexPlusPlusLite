/** Lite 不加载其他客户端的图标，上游原始资源与许可仍保存在源码中。 */
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import test from "node:test";
import { BRAND_ICON_URLS } from "./provider-brand-icons.ts";
import { brandIconIsColor } from "./provider-brands.ts";

const read = (name: string) => readFileSync(new URL(`./${name}`, import.meta.url), "utf8");

test("保留品牌图标资源，接入列表不注册 VS Code 和 Insiders", () => {
  const ui = read("gateway-ui.tsx");
  assert.doesNotMatch(ui, /vscode(-insiders)?-color/);
  assert.match(ui, /codex: new URL/);
  for (const key of ["vscode-color", "vscode-insiders-color"]) {
    assert.ok(brandIconIsColor(key), key);
    assert.equal(BRAND_ICON_URLS[key], undefined);
    assert.ok(existsSync(new URL(`./assets/providers/${key}.svg`, import.meta.url)), key);
  }
});

test("图标是官方配色：VS Code 蓝、Insiders 绿，两者形状相同", () => {
  const stable = read("assets/providers/vscode-color.svg");
  const insiders = read("assets/providers/vscode-insiders-color.svg");
  for (const color of ["#0065A9", "#007ACC", "#1F9CF0"]) assert.ok(stable.includes(color), color);
  for (const color of ["#009A7C", "#00B294", "#24BFA5"]) assert.ok(insiders.includes(color), color);
  assert.ok(!insiders.includes("#007ACC"), "Insiders 不能还是蓝色");
  assert.match(stable, /viewBox="0 0 100 100"/);
  const shape = (svg: string) => svg.replace(/#[0-9A-F]{6}/g, "").replace(/<title>[^<]*<\/title>/, "");
  assert.equal(shape(insiders), shape(stable));
  // 不内联脚本、不引用外部资源。
  for (const svg of [stable, insiders]) assert.doesNotMatch(svg, /<script|href="http/i);
});

test("图标来源写进了 LICENSE", () => {
  const license = read("assets/providers/LICENSE.txt");
  assert.match(license, /vscode-color\.svg、vscode-insiders-color\.svg/);
});
