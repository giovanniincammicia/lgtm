import { test } from "node:test";
import assert from "node:assert/strict";
import { buildTree, rows } from "./tree.ts";

const shape = (nodes) => nodes.map((n) => (n.children ? { [n.name]: shape(n.children) } : n.name));

test("a folder with one child folder shows as one row with the joined path", () => {
  assert.deepEqual(shape(buildTree(["src/app/main.ts", "src/app/ui.ts", "README.md"])), [{ "src/app": ["main.ts", "ui.ts"] }, "README.md"]);
});

const flat = (r) => r.map(({ node, depth }) => `${"  ".repeat(depth)}${node.name}`);
const files = ["src/a.ts", "src/lib/b.ts", "docs/c.md", "x.md"];

test("rows list every open folder's contents, indented, and skip what is inside a closed folder", () => {
  assert.deepEqual(flat(rows(files, new Set(["src/lib"]), "")), ["docs", "  c.md", "src", "  lib", "  a.ts", "x.md"]);
});

test("a search keeps only matching files, case-insensitive, with their folders open", () => {
  assert.deepEqual(flat(rows(files, new Set(["src", "src/lib"]), "B.T")), ["src/lib", "  b.ts"]);
});
