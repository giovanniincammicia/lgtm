import { test } from "node:test";
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import { attention, codeLines, failedNotice, impactTip, railCount, startsRun, verdict, verdictLine } from "./verdict.ts";

const reviewed = (o = {}) => ({
  state: "reviewed",
  run: 1,
  impact: "red",
  impactReason: "Touches every request",
  mustFix: 0,
  incomplete: false,
  stale: false,
  staleParent: null,
  waitingUntil: null,
  ...o,
});
const labels = (chips) => chips.map((c) => c.label);

test("no Review and no GitHub state shows nothing", () => {
  assert.deepEqual(verdictLine({ review: null, ciFailing: false }), []);
});

test("the Review action starts a Run unless it cancels a queued one or stops a running one", () => {
  assert.equal(startsRun(null), true);
  assert.equal(startsRun(reviewed()), true);
  assert.equal(startsRun(reviewed({ state: "queued" })), false);
  assert.equal(startsRun(reviewed({ state: "running" })), false);
  assert.equal(startsRun(reviewed({ state: "queued" }), true), true);
});

test("a Review shows its Impact in words, then the must-fix count, hidden at 0", () => {
  assert.deepEqual(labels(verdictLine({ review: reviewed({ impact: "red", mustFix: 3 }), ciFailing: false })), ["High impact", "3 must-fix"]);
  assert.deepEqual(labels(verdictLine({ review: reviewed({ impact: "amber", mustFix: 1 }), ciFailing: false })), ["Medium impact", "1 must-fix"]);
  assert.deepEqual(labels(verdictLine({ review: reviewed({ impact: "green", mustFix: 0 }), ciFailing: false })), ["Low impact"]);
});

test("the Review's state comes before its verdict, in names that don't clash with GitHub", () => {
  const queued = { ...reviewed(), state: "queued", impact: null, mustFix: 0 };
  assert.deepEqual(labels(verdictLine({ review: queued, ciFailing: false })), ["Review queued"]);
  const running = reviewed({ state: "running", impact: "amber", mustFix: 2 });
  assert.deepEqual(labels(verdictLine({ review: running, ciFailing: false })), ["Reviewing", "Medium impact", "2 must-fix"]);
  assert.equal(verdictLine({ review: running, ciFailing: false })[0].kind, "reviewing");
  assert.deepEqual(labels(verdictLine({ review: reviewed({ stale: true, impact: "green", mustFix: 1 }), ciFailing: false })), [
    "Review Stale",
    "Low impact",
    "1 must-fix",
  ]);
  assert.deepEqual(labels(verdictLine({ review: reviewed({ staleParent: 40 }), ciFailing: false })), ["Review Stale", "High impact"]);
});

test("an Incomplete Review with no Impact shows no Impact chip", () => {
  assert.deepEqual(labels(verdictLine({ review: reviewed({ incomplete: true, impact: null, mustFix: 1 }), ciFailing: false })), [
    "Review Incomplete",
    "1 must-fix",
  ]);
});

test("a Stale verdict is quieted; a fresh one isn't", () => {
  const stale = verdictLine({ review: reviewed({ stale: true, mustFix: 1 }), ciFailing: false });
  assert.deepEqual(stale.map((c) => !!c.quiet), [false, true, true]);
  const fresh = verdictLine({ review: reviewed({ mustFix: 1 }), ciFailing: false });
  assert.deepEqual(fresh.map((c) => !!c.quiet), [false, false]);
});

test("a held Review says until when, in 24-hour local time", () => {
  const at = new Date(2026, 11, 5, 14, 0).getTime() / 1000;
  const held = { ...reviewed(), state: "queued", impact: null, waitingUntil: at };
  assert.deepEqual(labels(verdictLine({ review: held, ciFailing: false })), ["Held until 14:00"]);
  const early = new Date(2026, 11, 5, 9, 5).getTime() / 1000;
  assert.deepEqual(labels(verdictLine({ review: { ...held, waitingUntil: early }, ciFailing: false })), ["Held until 09:05"]);
});

test("GitHub's PR state leads and CI failing closes the line, with or without a Review", () => {
  assert.deepEqual(labels(verdictLine({ review: null, ciFailing: true, ghState: "Approved" })), ["Approved", "CI failing"]);
  const line = verdictLine({ review: reviewed({ state: "running", mustFix: 4 }), ciFailing: true, ghState: "Changes requested" });
  assert.deepEqual(
    line.map((c) => c.kind),
    ["github", "reviewing", "impact", "mustfix", "ci"],
  );
});

test("every chip has an accessible name and a tooltip that say what it is", () => {
  const at = new Date(2026, 11, 5, 14, 0).getTime() / 1000;
  const names = (review, o = {}) => verdictLine({ review, ciFailing: false, ...o }).map((c) => [c.name, c.title]);
  assert.deepEqual(names(reviewed({ mustFix: 1 }), { ghState: "Draft", ciFailing: true }), [
    ["On GitHub: Draft", "On GitHub: Draft"],
    ["High impact", impactTip("red", "Touches every request")],
    ["1 open must-fix Finding", "1 open must-fix Finding"],
    ["CI failing", "CI failing"],
  ]);
  assert.deepEqual(names(reviewed({ state: "running", impact: null, mustFix: 2 })), [
    ["Reviewing", "Reviewing"],
    ["2 open must-fix Findings", "2 open must-fix Findings"],
  ]);
  assert.deepEqual(names({ ...reviewed(), state: "queued", impact: null, waitingUntil: at }), [
    [
      "Held until 14:00",
      "Waiting — 5-hour usage is above the subscription guard; auto-review resumes at 14:00",
    ],
  ]);
  assert.deepEqual(names(reviewed({ staleParent: 40, impact: null }))[0], ["Review Stale", "Stale — parent #40 has new pushes"]);
  assert.deepEqual(names(reviewed({ incomplete: true, impact: null }))[0], [
    "Review Incomplete",
    "The Review ended Incomplete: it stopped early, so some Findings may be missing",
  ]);
  assert.deepEqual(names(reviewed({ incomplete: true, stale: true, impact: null })), [
    [
      "Review Incomplete",
      "The Review ended Incomplete: it stopped early, so some Findings may be missing. Stale — new pushes since this review",
    ],
  ]);
});

test("10 or more must-fix keeps the exact count", () => {
  assert.deepEqual(labels(verdictLine({ review: reviewed({ mustFix: 12 }), ciFailing: false })), ["High impact", "12 must-fix"]);
});

const f = (id, severity, more = {}) => ({ id, severity, kind: severity ? "problem" : "improvement", state: "open", resolved: false, section: "s1", ...more });
const review = (findings, run = {}) => ({ run: { state: "complete", impact: "amber", ...run }, findings });

test("no Findings: says there is no must-fix, with no should-fix line", () => {
  const v = verdict(review([]));
  assert.equal(v.none, "No must-fix Findings.");
  assert.equal(v.should, null);
  assert.equal(v.count, null);
  assert.deepEqual(v.top, []);
});

test("no must-fix: gives the open should-fix count, leaving out ignored and resolved ones", () => {
  const v = verdict(review([
    f(1, "should_fix"),
    f(2, "should_fix"),
    f(3, "should_fix", { state: "ignored" }),
    f(4, "must_fix", { resolved: true }),
    f(5, null),
  ]));
  assert.equal(v.none, "No must-fix Findings.");
  assert.equal(v.should, "2 should-fix Findings in the pane.");
  assert.equal(verdict(review([f(1, "should_fix")])).should, "1 should-fix Finding in the pane.");
});

test("1 to 3 must-fix: counts them and lists them all in the Review's order", () => {
  const v = verdict(review([f(7, "must_fix"), f(3, "must_fix"), f(9, "should_fix")]));
  assert.equal(v.none, null);
  assert.equal(v.should, null);
  assert.equal(v.count, "2 must-fix");
  assert.deepEqual(v.top.map((x) => x.id), [7, 3]);
  assert.equal(v.more, null);
});

test("more than 3 must-fix: lists the first 3 and points to the rest in the pane", () => {
  const v = verdict(review([1, 2, 3, 4, 5, 6].map((id) => f(id, "must_fix"))));
  assert.equal(v.count, "6 must-fix");
  assert.deepEqual(v.top.map((x) => x.id), [1, 2, 3]);
  assert.equal(v.more, "and 3 more in the Findings pane →");
});

test("Incomplete without Impact: says Impact wasn't rated and the count is so far", () => {
  const v = verdict(review([f(1, "must_fix")], { state: "incomplete", impact: null }));
  assert.equal(v.unrated, "Impact not rated: this Review is Incomplete. Re-run it for a verdict.");
  assert.equal(v.count, "1 must-fix");
  assert.equal(v.soFar, "so far; the Review stopped early.");
  assert.equal(verdict(review([], { state: "incomplete", impact: null })).none, "No must-fix Findings so far.");
});

test("a complete Review has no Incomplete wording", () => {
  const v = verdict(review([f(1, "must_fix")]));
  assert.equal(v.unrated, null);
  assert.equal(v.soFar, null);
});

test("rail count: a Section's open Findings, red with a must-fix, split by severity in the tooltip", () => {
  const findings = [
    f(1, "must_fix"),
    f(2, "should_fix"),
    f(3, "should_fix"),
    f(4, null),
    f(5, "must_fix", { state: "ignored" }),
    f(6, "must_fix", { section: "s2", resolved: true }),
    f(7, "should_fix", { section: "s2" }),
  ];
  assert.deepEqual(railCount(findings, "s1"), {
    count: 4,
    must: true,
    tip: "4 open Findings: 1 must fix, 2 should fix, 1 improvement",
  });
  assert.deepEqual(railCount(findings, "s2"), { count: 1, must: false, tip: "1 open Finding: 1 should fix" });
  assert.equal(railCount(findings, "s3"), null);
});

test("failed re-run notice: names how the latest Run ended and how old the shown Review is", () => {
  const now = Date.parse("2026-12-05T14:00:00Z");
  assert.deepEqual(failedNotice("incomplete", "2026-12-05T12:00:00Z", now), {
    ended: "The latest Review ended Incomplete.",
    rest: "This is the previous one, from 2h ago.",
    view: "View the Incomplete Review",
  });
  assert.deepEqual(failedNotice("interrupted", "2026-12-05T13:55:00Z", now), {
    ended: "The latest Review ended Interrupted.",
    rest: "This is the previous one, from 5m ago.",
    view: "View the Interrupted Review",
  });
  assert.deepEqual(failedNotice("incomplete", "2026-12-02T13:00:00Z", now), {
    ended: "The latest Review ended Incomplete.",
    rest: "This is the previous one, from 3d ago.",
    view: "View the Incomplete Review",
  });
  assert.deepEqual(failedNotice("interrupted", null, now), {
    ended: "The latest Review ended Interrupted.",
    rest: "This is the previous one.",
    view: "View the Interrupted Review",
  });
  assert.equal(failedNotice(null, "2026-12-05T12:00:00Z", now), null);
});

test("a failed re-run has one notice, and no copy calls an Incomplete Run partial (#116)", () => {
  const workspace = readFileSync(new URL("./Workspace.tsx", import.meta.url), "utf8");
  assert.doesNotMatch(workspace, /partial|didn't finish/i);
});

test("the Impact tip gives the level and the Review's reason, without a definition", () => {
  assert.equal(impactTip("red", "Adds a migration"), "High impact\nWhy: Adds a migration");
  assert.equal(impactTip("amber"), "Medium impact");
  const chip = verdictLine({ review: reviewed(), ciFailing: false }).find((c) => c.kind === "impact");
  assert.equal(chip.title, impactTip("red", "Touches every request"));
});

test("the Re-run dot says what needs attention, one short text per reason, and is off otherwise", () => {
  const done = { state: "complete", error: null };
  assert.equal(attention(reviewed(), done), "");
  assert.equal(attention(null, undefined), "");
  assert.equal(attention(reviewed({ stale: true }), done), "New commits since this review. Re-run to update it.");
  assert.equal(attention(reviewed({ staleParent: 12 }), done), "Parent #12 has new commits. Re-run to update this review.");
  assert.equal(
    attention(reviewed(), { state: "incomplete", error: "The agent quit early." }),
    "This Review is incomplete: The agent quit early. It shows what that update submitted.",
  );
  assert.equal(
    attention(reviewed({ stale: true, staleParent: 12 }), { state: "interrupted", error: null }),
    "New commits since this review. Parent #12 has new commits. Re-run to update it. This Review is interrupted. It shows what that update submitted.",
  );
});

test("the Re-run dot is off while a review is queued or running", () => {
  for (const state of ["queued", "running"]) assert.equal(attention(reviewed({ state, stale: true }), { state: "incomplete", error: null }), "");
});

test("a Finding's code is counted without its fences, prose or outer blank lines", () => {
  assert.equal(codeLines("a();\n\nb();\n"), 3);
  assert.equal(codeLines("Nobody reads it:\n\n```ts\na();\nb();\n```\n"), 2);
  assert.equal(codeLines("```\na();\n```\nand\n```\nb();\n```"), 2);
});
