// Run with `pnpm test`.
import { test } from "node:test";
import assert from "node:assert/strict";
import { frameDoc } from "./diagramFrame.ts";

const svg = '<svg viewBox="0 0 960 600" role="img"><text font-size="12">A</text></svg>';

test("one viewBox unit renders as one px at 100%, whatever the frame width", () => {
  const doc = frameDoc(svg, 1, "");
  assert.match(doc, /<svg style="width:960px!important;height:600px!important;max-width:none!important;" viewBox="0 0 960 600"/);
  const styled = frameDoc('<svg style="display:block" viewBox="0 0 400 300.5"></svg>', 1, "");
  assert.match(styled, /<svg style="width:400px!important;height:300.5px!important;max-width:none!important;display:block"/);
});

test("the skin's tokens come in light and dark, so the diagram follows the theme", () => {
  const doc = frameDoc(svg, 1, "");
  const [light, dark] = doc.split("@media (prefers-color-scheme: dark)");
  assert.match(light, /--paper:#ffffff;/);
  assert.match(light, /--accent:#2f6fdb;/);
  assert.match(dark, /--paper:#0f1115;/);
  assert.match(dark, /--accent:#6aa2ff;/);
  assert.match(doc, /--link:var\(--muted\)/);
  assert.match(doc, /body\{[^}]*background:var\(--paper\)/);
});

test("the fonts and zoom go in, ahead of the diagram", () => {
  const doc = frameDoc(svg, 1.5, "@font-face{x}");
  assert.ok(doc.indexOf("@font-face{x}") < doc.indexOf("<svg"));
  assert.match(doc, /zoom:1\.5/);
  assert.match(doc, /font-src data:/);
});
