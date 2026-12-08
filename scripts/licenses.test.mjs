import { test } from "node:test";
import assert from "node:assert/strict";
import { isAllowed, disallowed, renderRust } from "./licenses.mjs";

test("allows listed licences, any case, and SPDX OR/AND expressions", () => {
  assert.ok(isAllowed("MIT"));
  assert.ok(isAllowed("apache-2.0"));
  assert.ok(isAllowed("(MPL-2.0 OR Apache-2.0)"));
  assert.ok(isAllowed("MIT OR Apache-2.0 OR LGPL-2.1-or-later"));
  assert.ok(isAllowed("MIT AND Unicode-3.0"));
});

test("rejects copyleft, unknown and AND-ed disallowed licences", () => {
  assert.ok(!isAllowed("GPL-3.0"));
  assert.ok(!isAllowed("Unknown"));
  assert.ok(!isAllowed(""));
  assert.ok(!isAllowed("MIT AND GPL-2.0"));
});

test("disallowed lists every offending package from a pnpm licences export", () => {
  const list = {
    MIT: [{ name: "a", versions: ["1.0.0"] }],
    "GPL-3.0": [{ name: "b", versions: ["2.0.0", "2.1.0"] }],
  };
  assert.deepEqual(disallowed(list), ["b@2.0.0,2.1.0 (GPL-3.0)"]);
});

test("Rust section links every crate's crates.io source, so MPL-2.0 sources are pointed to", () => {
  const out = renderRust({
    licenses: [
      {
        id: "MPL-2.0",
        name: "Mozilla Public License 2.0",
        text: "MPL TEXT",
        used_by: [{ crate: { name: "cssparser", version: "0.37.0" } }],
      },
    ],
  });
  assert.match(out, /cssparser 0\.37\.0 — https:\/\/crates\.io\/crates\/cssparser\/0\.37\.0/);
  assert.match(out, /MPL TEXT/);
});
