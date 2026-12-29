import { test } from "node:test";
import assert from "node:assert/strict";
import { markSeen, seen } from "./seen.ts";

test("the news of a version shows until seen, and again for the next version", () => {
  const disk = new Map();
  globalThis.localStorage = { getItem: (k) => disk.get(k) ?? null, setItem: (k, v) => disk.set(k, v) };
  assert.equal(seen("0.1.3"), false);
  markSeen("0.1.3");
  assert.equal(seen("0.1.3"), true);
  assert.equal(seen("0.1.4"), false);
});

test("without storage nothing shows", () => {
  delete globalThis.localStorage;
  markSeen("0.1.3");
  assert.equal(seen("0.1.3"), true);
});
