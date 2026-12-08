import { Fragment, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

/** A model the installed CLI offers. */
export type Model = {
  value: string;
  displayName: string;
  resolvedModel: string;
  description: string;
  supportedEffortLevels: string[];
};

export type ModelChoice = { model: string; effort: string | null; warning: string | null };

type Progress = { at: string; phase: string; tool: string | null; detail: string | null; error: string | null };

type Window = { utilization: number; resetsAt: number };

type Run = {
  id: number;
  state: string;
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

/** "Opus 5.5 · medium": what produced a Review. */
export function modelLabel(run: { model: string; model_id: string | null; model_name?: string | null; effort: string | null }) {
  return `${run.model_name ?? run.model_id ?? run.model}${run.effort ? ` · ${run.effort}` : ""}`;
}

const key = (c: { model: string; effort: string | null }) => `${c.model}|${c.effort ?? ""}`;

/** Every model × effort level the CLI offers, as one dropdown. */
export function ModelPicker({
  value,
  onChange,
  label,
}: {
  value: ModelChoice | null;
  onChange: (c: ModelChoice) => void;
  label: string;
}) {
  const [models, setModels] = useState<Model[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    invoke<Model[]>("models").then(setModels, (e) => setError(String(e)));
  }, []);
  if (error) return <span className="muted" title={error}>Models unavailable</span>;
  if (!models || !value) return null;
  const options = models.flatMap((m) =>
    (m.supportedEffortLevels.length ? m.supportedEffortLevels : [null]).map((effort) => ({
      model: m.value,
      effort,
      text: `${m.description.split(" · ")[0] || m.displayName}${effort ? ` · ${effort}` : ""}`,
    })),
  );
  return (
    <select
      aria-label={label}
      value={key(value)}
      onChange={(e) => {
        const o = options.find((o) => key(o) === e.target.value);
        if (o) onChange({ model: o.model, effort: o.effort, warning: null });
      }}
    >
      {!options.some((o) => key(o) === key(value)) && <option value={key(value)}>{key(value).replace("|", " · ")}</option>}
      {options.map((o) => (
        <option key={key(o)} value={key(o)}>
          {o.text}
        </option>
      ))}
    </select>
  );
}

/** [what happened, its detail]: the log's two columns after the time. */
function step(p: Progress): [string, string | null] {
  if (p.phase === "started") return ["Agent started", null];
  if (p.phase === "section") return ["Section", p.detail];
  if (p.phase === "warning") return ["Warning", p.detail];
  if (p.phase === "ended") return ["Ended", p.error ?? "done"];
  return [(p.tool ?? "").replace(/^mcp__review__/, "").replaceAll("_", " "), p.detail];
}

const fmt = (n: number) => n.toLocaleString();

/** A Run's progress timeline, usage and prompt. Polls while `live`. */
export function RunDetails({ runId, live }: { runId: number; live: boolean }) {
  const [progress, setProgress] = useState<Progress[]>([]);
  const [run, setRun] = useState<Run | null>(null);
  const [prompt, setPrompt] = useState<string | null | undefined>(undefined);
  const log = useRef<HTMLOListElement>(null);

  useEffect(() => {
    let on = true;
    const load = () => {
      invoke<Progress[]>("run_progress", { run: runId }).then((p) => on && setProgress(p));
      invoke<Run | null>("run", { run: runId }).then((r) => on && setRun(r));
    };
    load();
    // shortcut: polls once a second while the Run works; move to a push channel if it ever lags.
    const timer = live ? setInterval(load, 1000) : undefined;
    return () => {
      on = false;
      clearInterval(timer);
    };
  }, [runId, live]);

  // Follow the newest step while the Run works.
  useEffect(() => {
    if (live && log.current) log.current.scrollTop = log.current.scrollHeight;
  }, [live, progress.length]);

  const windows = Object.entries(run?.rate_limit?.unifiedWindows ?? {});
  return (
    <div className="run-details">
      <ol ref={log} className="run-log" aria-label="Review progress" aria-live="polite">
        {progress.map((p, i) => {
          const [what, detail] = step(p);
          return (
            <li key={i} className={p.error || p.phase === "warning" ? "warn" : undefined}>
              <time className="muted">{new Date(p.at).toLocaleTimeString()}</time>
              <span className="what">{what}</span>
              <span className="detail">
                {detail}
                {p.error && p.phase !== "ended" && <span className="muted"> ({p.error})</span>}
              </span>
            </li>
          );
        })}
        {live && (
          <li className="muted">
            <time />
            <span className="what">Working…</span>
          </li>
        )}
      </ol>
      {run && (
        <dl className="run-usage">
          <dt>Model</dt>
          <dd>{modelLabel(run)}</dd>
          {run.tokens && (
            <>
              <dt>Tokens</dt>
              <dd>
                {fmt(run.tokens.input_tokens + run.tokens.cache_creation_input_tokens + run.tokens.cache_read_input_tokens)} in
                · {fmt(run.tokens.output_tokens)} out
              </dd>
            </>
          )}
          {run.cost_estimate_usd != null && (
            <>
              <dt>Cost</dt>
              <dd>${run.cost_estimate_usd.toFixed(2)} estimate</dd>
            </>
          )}
          {windows.map(([name, w]) => (
            <Fragment key={name}>
              <dt>{name.replace("_", "-")} window</dt>
              <dd>
                {Math.round(w.utilization * 100)}% used, resets {new Date(w.resetsAt * 1000).toLocaleTimeString()}
              </dd>
            </Fragment>
          ))}
        </dl>
      )}
      <details
        onToggle={(e) => {
          if ((e.target as HTMLDetailsElement).open && prompt === undefined)
            invoke<string | null>("run_prompt", { run: runId }).then(setPrompt, (e) => setPrompt(String(e)));
        }}
      >
        <summary>
          View prompt{run && <span className="muted"> · {run.prompt_edited ? "edited" : "default"} template</span>}
        </summary>
        {prompt === null ? <p className="muted">Not rendered yet.</p> : <pre className="prompt-view">{prompt}</pre>}
      </details>
    </div>
  );
}
