import { test } from "node:test";
import assert from "node:assert/strict";
import { search } from "./commands.ts";

const c = (group, label, more = {}) => ({ group, label, run() {}, ...more });
const labels = (commands, query) => search(commands, query).flatMap((g) => g.hits.map((h) => h.label));

test("words match in any order and case, and all of them must", () => {
  const all = [c("PRs", "#12 Add a crop calendar", { detail: "acme/orchard", words: "sam" }), c("PRs", "#7 Fix login")];
  assert.deepEqual(labels(all, "CALENDAR add"), ["#12 Add a crop calendar"]);
  assert.deepEqual(labels(all, "sam #12"), ["#12 Add a crop calendar"], "detail and words count too");
  assert.deepEqual(labels(all, "crop login"), []);
});

test("a whole word comes before the start of one, then the middle, then the detail", () => {
  const all = [c("Files", "x", { detail: "port" }), c("Files", "export.ts"), c("Files", "portal.ts"), c("Files", "port.ts")];
  assert.deepEqual(labels(all, "port"), ["port.ts", "portal.ts", "export.ts", "x"]);
});

test("the group with the best match leads, and actions win a tie", () => {
  const all = [c("PRs", "#1 Refresh tokens"), c("This page", "Refresh"), c("Go to", "Issues")];
  assert.deepEqual(search(all, "refresh").map((g) => g.group), ["This page", "PRs"]);
  assert.deepEqual(search(all, "tokens").map((g) => g.group), ["PRs"]);
});

test("with nothing typed only actions show; an action on a card needs its verb", () => {
  const all = [c("PRs", "#1 Fix", { find: true }), c("PR actions", "Copy PR link · #1 Fix", { verb: "Copy PR link" }), c("Go to", "Inbox")];
  assert.deepEqual(labels(all, " "), ["Inbox"]);
  assert.deepEqual(labels(all, "fix"), ["#1 Fix"]);
  assert.deepEqual(labels(all, "fix copy"), ["Copy PR link · #1 Fix"]);
});

test("a long group is cut, and says how many matched", () => {
  const [g] = search(Array.from({ length: 30 }, (_, i) => c("Files", `file ${i}`)), "file");
  assert.equal(g.hits.length, 20);
  assert.equal(g.total, 30);
});
