import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const css = readFileSync(new URL("./styles.css", import.meta.url), "utf8");

// The first `:root {…}` is light; the one inside the dark media query overrides it.
const props = (block) =>
  Object.fromEntries([...block.matchAll(/(--[\w-]+):\s*([^;]+);/g)].map((m) => [m[1], m[2].trim()]));
const light = props(css.match(/:root\s*{([^}]*)}/)[1]);
const dark = { ...light, ...props(css.match(/prefers-color-scheme: dark\)\s*{\s*:root\s*{([^}]*)}/)[1]) };
const resolve = (vars, v) => (v.startsWith("var(") ? resolve(vars, vars[v.slice(4, -1)]) : v);

const luminance = (hex) => {
  if (hex.length === 4) hex = hex.replace(/[\da-f]/gi, "$&$&");
  const [r, g, b] = hex.match(/[\da-f]{2}/gi).map((c) => {
    const s = parseInt(c, 16) / 255;
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const contrast = (a, b) => {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
};

test("the contrast helper matches WCAG's worked values", () => {
  assert.equal(contrast("#000000", "#ffffff"), 21);
  assert.ok(Math.abs(contrast("#b7790f", "#ffffff") - 3.65) < 0.01);
});

test("amber ink reads at 4.5:1 on every surface it sits on, light and dark", () => {
  for (const vars of [light, dark]) {
    for (const surface of ["--bg", "--pane", "--raise", "--amber-soft"]) {
      const ratio = contrast(resolve(vars, "var(--amber-ink)"), resolve(vars, `var(${surface})`));
      assert.ok(ratio >= 4.5, `--amber-ink on ${surface}: ${ratio.toFixed(2)}`);
    }
  }
});

test("amber text uses the ink, never the fill", () => {
  assert.deepEqual(css.match(/(?<![-\w])color:\s*var\(--(amber|warn)\)/g), null);
});

const decl = (selector, prop) => {
  const rule = css.match(new RegExp(`(?:^|})\\s*${selector.replaceAll(".", "\\.")}\\s*{([^}]*)}`, "m"));
  return rule?.[1].match(new RegExp(`(?<![-\\w])${prop}:\\s*([^;}]+)`))?.[1].trim();
};

test("text on an amber fill reads at 4.5:1, light and dark (#115)", () => {
  const chips = [
    [".sev.should_fix", ".sev"],
  ];
  for (const [fill, text] of chips) {
    for (const vars of [light, dark]) {
      const ratio = contrast(resolve(vars, decl(text, "color")), resolve(vars, decl(fill, "background")));
      assert.ok(ratio >= 4.5, `${fill}: ${ratio.toFixed(2)}`);
    }
  }
});

test("Lane colours stand out at 3:1 from the Lane and the page, light and dark", () => {
  for (const vars of [light, dark]) {
    for (const n of [1, 2, 3, 4, 5]) {
      for (const surface of ["--pane", "--bg"]) {
        const ratio = contrast(resolve(vars, `var(--lane-${n})`), resolve(vars, `var(${surface})`));
        assert.ok(ratio >= 3, `--lane-${n} on ${surface}: ${ratio.toFixed(2)}`);
      }
    }
  }
});

test("every focusable element gets the accent ring", () => {
  assert.match(css, /^:focus-visible\s*{\s*outline: 2px solid var\(--accent\);\s*outline-offset: 1px;/m);
});
