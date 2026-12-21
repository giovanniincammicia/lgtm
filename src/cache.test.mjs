import { test } from "node:test";
import assert from "node:assert/strict";

const disk = new Map();
globalThis.localStorage = {
  getItem: (k) => (disk.has(k) ? disk.get(k) : null),
  setItem: (k, v) => disk.set(k, String(v)),
};
const { due, recall, remember } = await import("./cache.ts");

test("a remembered value comes back with the time it was stored", () => {
  remember("issues:1", { lanes: [] }, 1000);
  assert.deepEqual(recall("issues:1"), { at: 1000, value: { lanes: [] } });
  assert.equal(recall("issues:2"), undefined);
});

test("a remembered value outlives the page that stored it, through storage", async () => {
  remember("issues:7", [1, 2], 5);
  const fresh = await import(`./cache.ts?restart`);
  assert.deepEqual(fresh.recall("issues:7"), { at: 5, value: [1, 2] });
});

test("data is due a refresh once older than its freshness, or when never fetched", () => {
  assert.equal(due(undefined, 60_000, 0), true);
  assert.equal(due(0, 60_000, 59_999), false);
  assert.equal(due(0, 60_000, 60_000), true);
});
