import assert from "node:assert/strict";
import test from "node:test";
import { loadExtensionPreview, renderCodexPlusMarkdown } from "./extension-markdown.js";

test("同一图片合并读取，文件版本变化后重新读取，失败可重试", async () => {
  const requests: string[] = [];
  const request = async (action: "preview", { src }: { src: string }) => {
    assert.equal(action, "preview");
    requests.push(src);
    if (requests.length === 2) throw new Error("expired");
    return { url: `image-${requests.length}` };
  };
  const src = "codexpp-preview:user:test:1";
  const next = "codexpp-preview:user:test:2";
  assert.equal(await loadExtensionPreview("https://example.org/img", request), "https://example.org/img");
  assert.deepEqual(await Promise.all([loadExtensionPreview(src, request), loadExtensionPreview(src, request)]), ["image-1", "image-1"]);
  assert.equal(await loadExtensionPreview(src, request), "image-1");
  await assert.rejects(loadExtensionPreview(next, request), /expired/);
  assert.equal(await loadExtensionPreview(next, request), "image-3");
  assert.deepEqual(requests, [src, next, next]);
});

test("README 支持仓库内相对图片与嵌套行内格式，属性里不能还原 HTML", () => {
  const baseUrl = "https://example.org/owner/project/ref/";
  const html = renderCodexPlusMarkdown('[`docs`](https://example.org) ![a](assets/cover.png) ![b](../private.png) ![`x`](https://example.org/y) ![c](https://example.org/`x`)', { baseUrl });
  assert.match(html, /<code>docs<\/code><\/a>/);
  assert.ok(html.includes(`src="${baseUrl}assets/cover.png"`));
  assert.doesNotMatch(html, /private\.png|alt="<code>|\/<code>|\0/);
  assert.equal(renderCodexPlusMarkdown(">".repeat(10000) + "text").match(/<blockquote>/g)?.length, 32);
});

test("本地 README 只加载包内资源和内嵌图片，不自动联网", () => {
  const png = "data:image/png;base64,iVBORw==";
  const html = renderCodexPlusMarkdown("![ok](assets/cover.png) ![remote](https://example.org/pixel.png) ![missing](logo.png) <script>bad()</script>", {
    assets: { "assets/cover.png": png }, baseUrl: "https://example.org/", localOnly: true,
  });
  assert.ok(html.includes(png));
  assert.doesNotMatch(html, /example\.org|<script>/);
  assert.equal(html.match(/<img /g)?.length, 1);
});
