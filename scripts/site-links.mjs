// Usage: gh api repos/<owner>/<repo>/releases/latest | node scripts/site-links.mjs site/index.html
import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

export function fillLinks(html, release) {
  return html
    .replace(/data-asset="([^"]+)" href="[^"]*"/g, (_, suffix) => {
      const found = release.assets.filter((a) => a.name.endsWith(suffix));
      if (found.length !== 1) throw new Error(`${release.tag_name}: ${found.length} files end in ${suffix}`);
      return `href="${found[0].browser_download_url}"`;
    })
    .replace(/<span data-version>[^<]*<\/span>/, `Version ${release.tag_name.replace(/^v/, "")}`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const page = process.argv[2];
  writeFileSync(page, fillLinks(readFileSync(page, "utf8"), JSON.parse(readFileSync(0, "utf8"))));
}
