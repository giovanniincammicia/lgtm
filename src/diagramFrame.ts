// The frame's own policy: nothing remote, no scripts. `sandbox=""` already blocks scripts,
// same-origin access, forms, popups and navigation.
const CSP = "default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:";

// The diagram skin (#65): the app's tokens under the names the agent writes. `link` is muted, dashed.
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

/** The frame document for a sanitized diagram: the skin, `fonts` (`@font-face` rules) and
 *  `zoom`, with every svg drawn at its viewBox size so a 12px label is 12px at 100%. */
export function frameDoc(body: string, zoom: number, fonts: string): string {
  // shortcut: a nested svg with a viewBox is sized the same way; the skill doesn't nest them.
  const sized = body.replace(/<svg\b[^>]*>/g, (tag) => {
    const vb = /\sviewBox="\s*[-\d.]+[\s,]+[-\d.]+[\s,]+([\d.]+)[\s,]+([\d.]+)\s*"/.exec(tag);
    if (!vb) return tag;
    const size = `width:${vb[1]}px!important;height:${vb[2]}px!important;max-width:none!important;`;
    return / style="/.test(tag) ? tag.replace(' style="', ` style="${size}`) : tag.replace("<svg", `<svg style="${size}"`);
  });
  return `<!doctype html><meta http-equiv="Content-Security-Policy" content="${CSP}"><style>${fonts}${SKIN}body{zoom:${zoom}}</style>${sized}`;
}
