// Third-party licences.
//   node scripts/licenses.mjs check     fail if a shipped npm package has a licence off the allow-list
//   node scripts/licenses.mjs generate  write dist/THIRD-PARTY-LICENSES (Rust via cargo-about, npm via pnpm)
// The Rust gate is `cargo deny check licenses` (deny.toml); keep the two allow-lists in step.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

// The licence audit (issue #64): permissive, plus MPL-2.0 (file-level, used unmodified),
// Unicode-3.0 (ICU4X), OFL-1.1 (bundled fonts) and LLVM-exception (target-lexicon, build-only).
const ALLOWED = new Set(
  ["MIT", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "0BSD", "Unlicense",
    "Unicode-3.0", "MPL-2.0", "OFL-1.1"].map((l) => l.toLowerCase()),
);

// Dual-licensed dependencies and the licence we take; files for the other licence are left out.
const CHOICES = [
  { name: "dompurify", offered: "MPL-2.0 OR Apache-2.0", taken: "Apache-2.0", skip: ["LICENSE-MPL"] },
  { name: "r-efi", offered: "MIT OR Apache-2.0 OR LGPL-2.1-or-later", taken: "MIT", skip: [] },
];

const RULE = "-".repeat(78);

/** True when an SPDX expression (OR / AND, optional parentheses) is satisfiable from the allow-list. */
export function isAllowed(expr) {
  const alts = expr.replace(/[()]/g, "").trim().toLowerCase().split(/\s+or\s+/);
  return alts.some((alt) => alt.split(/\s+and\s+/).every((id) => ALLOWED.has(id.trim())));
}

/** Offending packages in a `pnpm licenses list --json` export, as "name@versions (licence)". */
export function disallowed(list) {
  return Object.entries(list)
    .filter(([licence]) => !isAllowed(licence))
    .flatMap(([licence, pkgs]) => pkgs.map((p) => `${p.name}@${p.versions.join(",")} (${licence})`));
}

/** The Rust half, from `cargo about generate --format json`: one block per licence. */
export function renderRust(about) {
  return about.licenses
    .map((l) => {
      const crates = l.used_by
        .map(({ crate: c }) => `  ${c.name} ${c.version} — https://crates.io/crates/${c.name}/${c.version}`)
        .join("\n");
      return `${RULE}\n${l.name} (${l.id})\nUsed by:\n${crates}\n\n${l.text.trim()}\n`;
    })
    .join("\n");
}

/** The npm half: each shipped package with its own licence and notice files. */
function renderNpm(list) {
  const pkgs = Object.entries(list)
    .flatMap(([licence, ps]) => ps.map((p) => ({ ...p, licence })))
    .sort((a, b) => a.name.localeCompare(b.name));
  return pkgs
    .map((p) => {
      const skip = CHOICES.find((c) => c.name === p.name)?.skip ?? [];
      const dir = p.paths[0];
      const files = fs
        .readdirSync(dir)
        .filter((f) => /^(licen[cs]e|copying|notice)/i.test(f) && !skip.includes(f))
        .map((f) => fs.readFileSync(path.join(dir, f), "utf8").trim());
      const body = files.length ? files.join("\n\n") : `Licensed under ${p.licence}${p.author ? ` by ${p.author}` : ""}.`;
      const home = p.homepage ? ` — ${p.homepage}` : "";
      return `${RULE}\n${p.name} ${p.versions.join(", ")} (${p.licence})${home}\n\n${body}\n`;
    })
    .join("\n");
}

function header() {
  const choices = CHOICES.map((c) => `  ${c.name} (${c.offered}): used under ${c.taken}`).join("\n");
  return `Third-party licences for lgtm

lgtm is licensed under Apache-2.0 (see LICENSE and NOTICE). It ships the
third-party software listed below; each entry carries its copyright and
licence text. Rust crates come first, grouped by licence, then the frontend's
npm packages.

Licence choices for dual-licensed dependencies:
${choices}

MPL-2.0 source availability: the MPL-2.0 crates (cssparser, cssparser-macros,
selectors, dtoa-short, option-ext) are used unmodified. Their source code is
available at the crates.io link given beside each crate below.
`;
}

function run(cmd, args) {
  // pnpm is a .cmd shim on Windows, which needs a shell.
  const shell = process.platform === "win32" && cmd === "pnpm";
  return execFileSync(cmd, args, { encoding: "utf8", maxBuffer: 256 << 20, shell });
}

const npmList = () => JSON.parse(run("pnpm", ["licenses", "list", "--prod", "--json"]));

function main(mode) {
  if (mode === "check") {
    const bad = disallowed(npmList());
    if (bad.length) {
      console.error(`Disallowed or unknown npm licences (allow-list in scripts/licenses.mjs):\n  ${bad.join("\n  ")}`);
      process.exit(1);
    }
    console.log("npm licences ok");
  } else if (mode === "generate") {
    let about;
    // cargo-about refuses piped stdout under PowerShell, so it writes to a file instead.
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "lgtm-about-"));
    try {
      const json = path.join(tmp, "about.json");
      run("cargo", ["about", "generate", "--format", "json", "--locked", "-o", json]);
      about = JSON.parse(fs.readFileSync(json, "utf8"));
    } catch {
      console.error("cargo-about failed. Install it with `cargo install --locked --features cli cargo-about`.");
      process.exit(1);
    } finally {
      fs.rmSync(tmp, { recursive: true, force: true });
    }
    const out = path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "dist", "THIRD-PARTY-LICENSES");
    fs.mkdirSync(path.dirname(out), { recursive: true });
    fs.writeFileSync(out, `${header()}\n${renderRust(about)}\n${renderNpm(npmList())}`);
    console.log(`wrote ${out}`);
  } else {
    console.error("usage: node scripts/licenses.mjs check|generate");
    process.exit(2);
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) main(process.argv[2]);
