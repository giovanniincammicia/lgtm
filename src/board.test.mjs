import { test } from "node:test";
import assert from "node:assert/strict";
import { LANES, laneOf, laneShown, stackLines, step } from "./board.ts";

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

test("a stack line runs from each child up to its parent, past the rows between", () => {
  const past = (depths) => stackLines(depths).map((l) => l.past);
  assert.deepEqual(past([0, 1, 2, 1]), [[], [1], [1], []]);
  assert.deepEqual(past([0, 1, 1, 0, 1]), [[], [1], [], [], []]);
  assert.deepEqual(past([0, 1, 2, 2, 1]), [[], [1], [2, 1], [1], []]);
  assert.deepEqual(stackLines([1, 0, 1, 3]).map((l) => l.joined), [false, false, true, false], "no line without a parent on screen");
});

test("a Lane is hidden only when every repo in scope is known to lack its label", () => {
  const web = { labels: ["bug", "Ready-For-Agent"] };
  const api = { labels: ["bug"] };
  assert.equal(laneShown(null, [api], 0), true, "Triage has no label");
  assert.equal(laneShown("ready-for-agent", [web, api], 0), true, "one repo has it, case aside");
  assert.equal(laneShown("ready-for-agent", [api], 0), false);
  assert.equal(laneShown("ready-for-agent", [api, { labels: null }], 0), true, "unknown labels hide nothing");
  assert.equal(laneShown("ready-for-agent", [api], 2), true, "a Lane holding Issues stays");
});
