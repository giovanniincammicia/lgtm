import type { Review } from "./Tour";

export type Progress = { at: string; phase: string; tool: string | null; detail: string | null; error: string | null };

type Window = { utilization: number; resetsAt: number };

export type RunUsage = {
  model: string;
  model_id: string | null;
  model_name: string | null;
  effort: string | null;
  tokens: {
    input_tokens: number;
    output_tokens: number;
    cache_creation_input_tokens: number;
    cache_read_input_tokens: number;
  } | null;
  cost_estimate_usd: number | null;
  prompt_edited: boolean;
  rate_limit: { status: string; unifiedWindows: Record<string, Window> } | null;
};

export function modelLabel(run: { model: string; model_id: string | null; model_name?: string | null; effort: string | null }) {
  return `${run.model_name ?? run.model_id ?? run.model}${run.effort ? ` · ${run.effort}` : ""}`;
}

export function runWhen(r: Review["run"]) {
  return r.started_at
    ? new Date(r.started_at).toLocaleString(undefined, { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" })
    : "not started";
}

export function runLabel(r: Review["run"]) {
  return [runWhen(r), r.head_sha?.slice(0, 7), r.model_id ?? r.model].filter(Boolean).join(" · ");
}

export function step(p: Progress): [string, string | null] {
  if (p.phase === "started") return ["Agent started", null];
  if (p.phase === "section") return ["Section", p.detail];
  if (p.phase === "warning") return ["Warning", p.detail];
  if (p.phase === "ended") return ["Ended", p.error ?? "done"];
  return [(p.tool ?? "").replace(/^mcp__review__/, "").replaceAll("_", " "), p.detail];
}

const fmt = (n: number) => n.toLocaleString();

export function usage(run: RunUsage): [string, string][] {
  const rows: [string, string][] = [["Model", modelLabel(run)]];
  const t = run.tokens;
  if (t)
    rows.push([
      "Tokens",
      `${fmt(t.input_tokens + t.cache_creation_input_tokens + t.cache_read_input_tokens)} in · ${fmt(t.output_tokens)} out`,
    ]);
  if (run.cost_estimate_usd != null) rows.push(["Cost", `$${run.cost_estimate_usd.toFixed(2)} estimate`]);
  for (const [name, w] of Object.entries(run.rate_limit?.unifiedWindows ?? {}))
    rows.push([
      `${name.replace("_", "-")} window`,
      `${Math.round(w.utilization * 100)}% used, resets ${new Date(w.resetsAt * 1000).toLocaleTimeString()}`,
    ]);
  return rows;
}

export const promptTemplate = (run: RunUsage) => `${run.prompt_edited ? "edited" : "default"} template`;

export function runLogText(progress: Progress[], run: RunUsage, prompt: string | null) {
  const steps = progress.map((p) => {
    const [what, detail] = step(p);
    const error = p.error && p.phase !== "ended" ? `(${p.error})` : null;
    const line = [what, detail, error].filter(Boolean).map((s) => s!.replace(/\s+/g, " "));
    return [new Date(p.at).toLocaleString(), ...line].join("  ");
  });
  const numbers = usage(run).map(([name, value]) => `${name}: ${value}`);
  return [...steps, "", ...numbers, "", `Prompt (${promptTemplate(run)})`, "", prompt ?? "Not rendered yet.", ""].join("\n");
}
