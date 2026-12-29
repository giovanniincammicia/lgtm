import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fitZoom, frameDoc } from "./diagramFrame.ts";

const svg = '<svg viewBox="0 0 960 600" role="img"><text font-size="12">A</text></svg>';

test("one viewBox unit renders as one px at 100%, whatever the frame width", () => {
  const doc = frameDoc(svg, 1, "");
  assert.match(doc, /<svg style="width:960px!important;height:600px!important;max-width:none!important;" viewBox="0 0 960 600"/);
  const styled = frameDoc('<svg style="display:block" viewBox="0 0 400 300.5"></svg>', 1, "");
  assert.match(styled, /<svg style="width:400px!important;height:300.5px!important;max-width:none!important;display:block"/);
});

test("a diagram opens as large as fits, and never over the limit", () => {
  assert.equal(fitZoom(svg, 960, Infinity, 1), 1);
  assert.equal(fitZoom(svg, 750, Infinity, 1), 0.75);
  assert.equal(fitZoom(svg, 2000, Infinity, 1), 1);
  assert.equal(fitZoom(svg, 2000, 900, 2), 1.5);
  assert.equal(fitZoom(svg, 100, Infinity, 1), 0.3);
  assert.equal(fitZoom("<p>no svg</p>", 100, Infinity, 1), 1);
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

const box = (fill, text, extra = "") =>
  `<svg viewBox="0 0 200 100"><rect x="10" y="10" width="100" height="40" fill="${fill}"${extra}/><text x="60" y="30" fill="${text}">A</text></svg>`;

test("light text on a light fill is repaired in both themes, each with its own ink", () => {
  const doc = frameDoc(box("var(--accent-tint)", "var(--ink-strong)"), 1, "");
  assert.match(doc, /<text data-cfix="0"/);
  assert.match(doc, /\}\[data-cfix="0"\]\{fill:#1c2129!important\}@media \(prefers-color-scheme: dark\)\{\[data-cfix="0"\]\{fill:#d9dde5!important\}\}/);
  const literal = frameDoc(box("#f4f5f8", "#ffffff"), 1, "");
  assert.match(literal, /<text data-cfix="0"/);
});

test("pairs that already read are left alone", () => {
  for (const doc of [
    box("var(--paper-2)", "var(--ink)"),
    box("var(--accent)", "var(--ink-strong)", ' fill-opacity="0.85"'),
    '<svg viewBox="0 0 200 100"><rect x="10" y="10" width="20" height="20" fill="#ffffff"/><text x="150" y="80" fill="#ffffff">A</text></svg>',
  ]) {
    assert.doesNotMatch(frameDoc(doc, 1, ""), /data-cfix/);
  }
});

test("the app's policy lets the frame load its data: fonts, since a srcdoc frame inherits it", () => {
  const { csp, devCsp } = JSON.parse(readFileSync(new URL("../src-tauri/tauri.conf.json", import.meta.url), "utf8")).app.security;
  for (const policy of [csp, devCsp]) assert.match(policy, /font-src [^;]*\bdata:/);
});
