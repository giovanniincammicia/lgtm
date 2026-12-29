import { test } from "node:test";
import assert from "node:assert/strict";
import { runLogText } from "./runLog.ts";

const progress = (o) => ({ at: "2026-03-04T10:20:30Z", phase: "tool", tool: null, detail: null, error: null, ...o });
const run = {
  model: "opus",
  model_id: "claude-opus-5-6",
  model_name: "Opus 5.6",
  effort: "high",
  tokens: { input_tokens: 1, output_tokens: 20, cache_creation_input_tokens: 2, cache_read_input_tokens: 4 },
  cost_estimate_usd: 1.5,
  prompt_edited: false,
  rate_limit: null,
};
const withoutTimes = (text) => text.split("\n").map((l) => l.replace(/^.*2026.*?  /, "<time>  "));

test("review log: one line per step with its time, then model, tokens and cost, then the prompt", () => {
  const steps = [
    progress({ phase: "started" }),
    progress({ tool: "mcp__review__add_finding", detail: "Two\n  lines", error: "bad path" }),
    progress({ phase: "ended", error: "Stopped" }),
  ];
  assert.deepEqual(withoutTimes(runLogText(steps, run, "Review this PR.\nBe brief.")), [
    "<time>  Agent started",
    "<time>  add finding  Two lines  (bad path)",
    "<time>  Ended  Stopped",
    "",
    "Model: Opus 5.6 · high",
    "Tokens: 7 in · 20 out",
    "Cost: $1.50 estimate",
    "",
    "Prompt (default template)",
    "",
    "Review this PR.",
    "Be brief.",
    "",
  ]);
});

test("review log: a Run with no tokens, cost or prompt leaves out the numbers and says so for the prompt", () => {
  const bare = { ...run, effort: null, tokens: null, cost_estimate_usd: null, prompt_edited: true };
  assert.equal(runLogText([], bare, null), "\nModel: Opus 5.6\n\nPrompt (edited template)\n\nNot rendered yet.\n");
});
