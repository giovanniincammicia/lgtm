// Run with `pnpm test` (node --test; Node strips board.ts's types itself).
import { test } from "node:test";
import assert from "node:assert/strict";
import { LANES, laneOf, step } from "./board.ts";

test("every Inbox status lands in exactly one lane", () => {
  const statuses = [
    "needs_my_review",
    "mine_changes_requested",
    "mine_ready_to_merge",
    "mine_waiting",
    "mine_drafts",
    "reviewed_by_me",
    "other_involvement",
  ];
  assert.deepEqual(
    statuses.map(laneOf),
    [0, 1, 1, 1, 1, 2, 2],
  );
  assert.equal(LANES.flatMap((l) => l.statuses).length, statuses.length);
});

const lanes = [["a1", "a2", "a3"], [], ["c1"]];

test("j/k move within a lane and stop at its ends", () => {
  assert.equal(step(lanes, "a1", "j"), "a2");
  assert.equal(step(lanes, "a3", "j"), "a3");
  assert.equal(step(lanes, "a2", "k"), "a1");
  assert.equal(step(lanes, "a1", "k"), "a1");
});

test("h/l jump to the next non-empty lane, keeping the row where it can", () => {
  assert.equal(step(lanes, "a3", "l"), "c1");
  assert.equal(step(lanes, "c1", "h"), "a1");
  assert.equal(step(lanes, "c1", "l"), "c1");
  assert.equal(step(lanes, "a2", "h"), "a2");
});

test("with nothing focused, any move focuses the first card", () => {
  assert.equal(step(lanes, null, "j"), "a1");
  assert.equal(step(lanes, "gone", "l"), "a1");
  assert.equal(step([[], []], null, "j"), null);
});
