import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fillLinks } from "./site-links.mjs";

const page = readFileSync(new URL("../site/index.html", import.meta.url), "utf8");
const names = ["lgtm_1.2.3_universal.dmg", "lgtm_1.2.3_x64-setup.exe", "lgtm_1.2.3_amd64.deb", "lgtm-1.2.3-1.x86_64.rpm", "lgtm_1.2.3_amd64.AppImage"];
const assets = [...names, ...names.map((n) => `${n}.sig`), "latest.json"].map((name) => ({ name, browser_download_url: `https://example.test/${name}` }));

test("links every installer and shows the version", () => {
  const html = fillLinks(page, { tag_name: "v1.2.3", assets });
  for (const name of names) assert.ok(html.includes(`href="https://example.test/${name}"`), name);
  assert.ok(html.includes("Version 1.2.3 for macOS"));
  assert.ok(!html.includes("data-asset"));
});

test("stops when a Release lacks an installer", () => {
  assert.throws(() => fillLinks(page, { tag_name: "v1.2.3", assets: assets.slice(1) }), /_universal\.dmg/);
});
