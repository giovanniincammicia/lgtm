// The frame's own policy: nothing remote, no scripts. `sandbox=""` already blocks scripts,
// same-origin access, forms, popups and navigation.
const CSP = "default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:";

// The app's tokens under the names the agent writes.
const LIGHT = {
  paper: "#ffffff",
  "paper-2": "#f4f5f8",
  ink: "#1c2129",
  "ink-strong": "#ffffff",
  muted: "#5d6675",
  rule: "#d9dde4",
  "rule-solid": "#c6ccd5",
  accent: "#2f6fdb",
  "accent-tint": "#e6eefc",
};
const DARK: typeof LIGHT = {
  paper: "#0f1115",
  "paper-2": "#151820",
  ink: "#d9dde5",
  "ink-strong": "#000000",
  muted: "#8a92a3",
  rule: "#2a2f3a",
  "rule-solid": "#363c49",
  accent: "#6aa2ff",
  "accent-tint": "#1a2740",
};
const vars = (t: typeof LIGHT) => Object.entries(t).map(([k, v]) => `--${k}:${v};`).join("");
const SKIN =
  `:root{color-scheme:light dark;${vars(LIGHT)}--soft:var(--muted);--link:var(--muted)}` +
  `@media (prefers-color-scheme: dark){:root{${vars(DARK)}}}` +
  `html,body{margin:0}body{background:var(--paper);color:var(--ink);font-family:"Atkinson Hyperlegible Next",system-ui,sans-serif}`;

type Theme = typeof LIGHT;
type Rect = { x: number; y: number; w: number; h: number; fill: string; alpha: number };

const prop = (tag: string, name: string) =>
  new RegExp(`style="[^"]*\\b${name}:\\s*([^;"]+)`).exec(tag)?.[1] ?? new RegExp(`\\s${name}="([^"]*)"`).exec(tag)?.[1];
const num = (tag: string, name: string) => parseFloat(prop(tag, name) ?? "0") || 0;

function rgb(color: string, t: Theme): number[] | null {
  const token = /^var\(--([\w-]+)\)$/.exec(color.trim())?.[1];
  const hex = token ? t[(token === "soft" || token === "link" ? "muted" : token) as keyof Theme] : color.trim();
  const m = /^#([\da-f]{3}|[\da-f]{6})$/i.exec(hex ?? "");
  if (!m) return null;
  const h = m[1].length === 3 ? [...m[1]].map((c) => c + c).join("") : m[1];
  return [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16));
}

const luminance = (c: number[]) => {
  const [r, g, b] = c.map((v) => ((v /= 255) <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const ratio = (a: number[], b: number[]) => {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
};
const hex = (t: Theme, name: "ink" | "ink-strong") => t[name];

/**
 * Text whose fill is under 3:1 against the rect it sits in (found by its x/y) is recoloured to
 * whichever of ink / ink-strong reads better, per theme.
 */
// shortcut: reads x/y as one coordinate space, so a transform between a rect and its text is not seen; text with no rect under it is left alone.
function repairContrast(body: string): { body: string; css: string; dark: string } {
  const rects: Rect[] = [];
  const css = ["", ""];
  let n = 0;
  const out = body.replace(/<(rect|text)\b[^>]*>/g, (tag, name) => {
    if (name === "rect") {
      const fill = prop(tag, "fill");
      if (fill) rects.push({ x: num(tag, "x"), y: num(tag, "y"), w: num(tag, "width"), h: num(tag, "height"), fill, alpha: parseFloat(prop(tag, "fill-opacity") ?? "1") });
      return tag;
    }
    const [x, y] = [num(tag, "x"), num(tag, "y")];
    const box = [...rects].reverse().find((r) => x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h);
    if (!box) return tag;
    const rules = [LIGHT, DARK].map((t) => {
      const paper = rgb("var(--paper)", t)!;
      const base = rgb(box.fill, t);
      const fg = rgb(prop(tag, "fill") ?? "var(--ink)", t);
      if (!base || !fg) return "";
      const bg = base.map((v, i) => v * box.alpha + paper[i] * (1 - box.alpha));
      if (ratio(fg, bg) >= 3) return "";
      const best = (["ink", "ink-strong"] as const).map((k) => hex(t, k)).sort((a, b) => ratio(rgb(b, t)!, bg) - ratio(rgb(a, t)!, bg))[0];
      return ratio(rgb(best, t)!, bg) > ratio(fg, bg) ? `[data-cfix="${n}"]{fill:${best}!important}` : "";
    });
    if (!rules[0] && !rules[1]) return tag;
    css[0] += rules[0];
    css[1] += rules[1];
    return tag.replace("<text", `<text data-cfix="${n++}"`);
  });
  return { body: out, css: css[0], dark: css[1] };
}

const VIEW_BOX = /\sviewBox="\s*[-\d.]+[\s,]+[-\d.]+[\s,]+([\d.]+)[\s,]+([\d.]+)\s*"/;

/** The zoom that shows the whole diagram in `width` × `height`, in steps of 5% so a resize seldom reloads the frame. */
export function fitZoom(body: string, width: number, height: number, max: number): number {
  const vb = VIEW_BOX.exec(body);
  const fit = vb ? Math.min(width / Number(vb[1]), height / Number(vb[2]), max) : 1;
  return Math.max(0.3, Math.floor(fit * 20 + 1e-6) / 20);
}

/** Every svg is drawn at its viewBox size so a 12px label is 12px at 100% zoom. */
export function frameDoc(body: string, zoom: number, fonts: string): string {
  // shortcut: a nested svg with a viewBox is sized the same way; the skill doesn't nest them.
  const sized = body.replace(/<svg\b[^>]*>/g, (tag) => {
    const vb = VIEW_BOX.exec(tag);
    if (!vb) return tag;
    const size = `width:${vb[1]}px!important;height:${vb[2]}px!important;max-width:none!important;`;
    return / style="/.test(tag) ? tag.replace(' style="', ` style="${size}`) : tag.replace("<svg", `<svg style="${size}"`);
  });
  const fixed = repairContrast(sized);
  const fix = fixed.css + (fixed.dark && `@media (prefers-color-scheme: dark){${fixed.dark}}`);
  return `<!doctype html><meta http-equiv="Content-Security-Policy" content="${CSP}"><style>${fonts}${SKIN}${fix}body{zoom:${zoom}}</style>${fixed.body}`;
}
