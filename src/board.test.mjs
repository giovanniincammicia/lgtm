import { test } from "node:test";
import assert from "node:assert/strict";
import { LANES, laneOf, laneShown, stackLines } from "./board.ts";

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
