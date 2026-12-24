import { Fragment, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { promptTemplate, runLogText, step, usage, type Progress, type RunUsage } from "./runLog";
import { Icon, Tip } from "./ui";

export type Model = {
  value: string;
  displayName: string;
  resolvedModel: string;
  description: string;
  supportedEffortLevels: string[];
};

export type ModelChoice = { model: string; effort: string | null; warning: string | null };

const key = (c: { model: string; effort: string | null }) => `${c.model}|${c.effort ?? ""}`;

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

export function RunDetails({ runId }: { runId: number }) {
  const [progress, setProgress] = useState<Progress[]>([]);
  const [run, setRun] = useState<RunUsage | null>(null);
  const [prompt, setPrompt] = useState<string | null | undefined>(undefined);
  const log = useRef<HTMLOListElement>(null);

  useEffect(() => {
    let on = true;
    const load = () => {
      invoke<Progress[]>("run_progress", { run: runId }).then((p) => on && setProgress(p));
      invoke<RunUsage | null>("run", { run: runId }).then((r) => on && setRun(r));
    };
    load();
    // shortcut: polls once a second while the Run works; move to a push channel if it ever lags.
    const timer = setInterval(load, 1000);
    return () => {
      on = false;
      clearInterval(timer);
    };
  }, [runId]);

  useEffect(() => {
    if (log.current) log.current.scrollTop = log.current.scrollHeight;
  }, [progress.length]);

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
        <li className="muted">
          <time />
          <span className="what">Working…</span>
        </li>
      </ol>
      {run && (
        <dl className="run-usage">
          {usage(run).map(([name, value]) => (
            <Fragment key={name}>
              <dt>{name}</dt>
              <dd>{value}</dd>
            </Fragment>
          ))}
        </dl>
      )}
      <details
        className="disc-box disc"
        onToggle={(e) => {
          if ((e.target as HTMLDetailsElement).open && prompt === undefined)
            invoke<string | null>("run_prompt", { run: runId }).then(setPrompt, (e) => setPrompt(String(e)));
        }}
      >
        <summary>
          View prompt{run && <span className="muted"> · {promptTemplate(run)}</span>}
        </summary>
        {prompt === null ? <p className="muted">Not rendered yet.</p> : <pre className="prompt-view">{prompt}</pre>}
      </details>
    </div>
  );
}

export function RunLogButton({ runId, repo, pr }: { runId: number; repo: string; pr: number }) {
  const [note, setNote] = useState<string | null>(null);
  const download = async () => {
    const [progress, run, prompt] = await Promise.all([
      invoke<Progress[]>("run_progress", { run: runId }),
      invoke<RunUsage | null>("run", { run: runId }),
      invoke<string | null>("run_prompt", { run: runId }),
    ]);
    if (!run) throw "This review no longer exists.";
    return invoke<string>("save_run_log", { repo, pr, run: runId, text: runLogText(progress, run, prompt) });
  };
  return (
    <>
      <Tip text="Download review log">
        <button
          className="icon-btn"
          aria-label="Download review log"
          onClick={() => download().then((path) => setNote(`Saved to ${path}`), (e) => setNote(String(e)))}
        >
          <Icon name="download" />
        </button>
      </Tip>
      {note && (
        <span className="run-meta" role="status">
          {note}
        </span>
      )}
    </>
  );
}
