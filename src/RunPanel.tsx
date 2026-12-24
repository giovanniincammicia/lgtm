import { Fragment, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { promptTemplate, runLogText, runWhen, step, usage, type Progress, type RunUsage } from "./runLog";
import type { Review } from "./Tour";
import { Icon, Item, MenuGroup, More, Radios, Sep, Sub } from "./ui";

export type Model = {
  value: string;
  displayName: string;
  resolvedModel: string;
  description: string;
  supportedEffortLevels: string[];
};

export type ModelChoice = { model: string; effort: string | null; warning: string | null };

const key = (c: { model: string; effort: string | null }) => `${c.model}|${c.effort ?? ""}`;

function useModelOptions(value: ModelChoice | null) {
  const [models, setModels] = useState<Model[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    invoke<Model[]>("models").then(setModels, (e) => setError(String(e)));
  }, []);
  if (!models || !value) return { error, options: null };
  const options = models.flatMap((m) =>
    (m.supportedEffortLevels.length ? m.supportedEffortLevels : [null]).map((effort) => ({
      choice: { model: m.value, effort, warning: null } as ModelChoice,
      value: key({ model: m.value, effort }),
      label: `${m.description.split(" · ")[0] || m.displayName}${effort ? ` · ${effort}` : ""}`,
    })),
  );
  if (!options.some((o) => o.value === key(value)))
    options.unshift({ choice: value, value: key(value), label: key(value).replace("|", " · ") });
  return { error, options };
}

export function ModelPicker({
  value,
  onChange,
  label,
}: {
  value: ModelChoice | null;
  onChange: (c: ModelChoice) => void;
  label: string;
}) {
  const { error, options } = useModelOptions(value);
  if (error) return <span className="muted" title={error}>Models unavailable</span>;
  if (!options || !value) return null;
  return (
    <select
      aria-label={label}
      value={key(value)}
      onChange={(e) => {
        const o = options.find((o) => o.value === e.target.value);
        if (o) onChange(o.choice);
      }}
    >
      {options.map((o) => (
        <option key={o.value} value={o.value}>
          {o.label}
        </option>
      ))}
    </select>
  );
}

export function ReviewMenu({
  model,
  onModel,
  runs,
  shown,
  onPick,
  onDownload,
  onDelete,
}: {
  model: ModelChoice | null;
  onModel?: (c: ModelChoice) => void;
  runs: Review["run"][];
  shown: number | undefined;
  onPick: (run: number) => void;
  onDownload?: () => void;
  onDelete?: () => void;
}) {
  const { error, options } = useModelOptions(model);
  const pickModel = onModel && (error || (options && model));
  if (!pickModel && !runs.length && !onDownload && !onDelete) return null;
  return (
    <More label="Review options" trigger={<Icon name="down" />}>
      {pickModel && (
        <MenuGroup label="Model for the next review">
          {options && model ? (
            <Sub
              label={options.find((o) => o.value === key(model))!.label}
              value={key(model)}
              options={options}
              onPick={(v) => onModel(options.find((o) => o.value === v)!.choice)}
            />
          ) : (
            <Item disabled title={error ?? undefined} onClick={() => {}}>
              Models unavailable
            </Item>
          )}
        </MenuGroup>
      )}
      {runs.length > 0 && (
        <>
          {pickModel && <Sep />}
          <MenuGroup label="Review history">
            <Radios
              value={shown}
              onPick={(run) => run !== undefined && onPick(run)}
              options={[...runs].reverse().map((r) => ({
                value: r.id,
                label: (
                  <>
                    <span className="grow">{runWhen(r)}</span>
                    <span className="muted">{r.state === "complete" ? r.head_sha?.slice(0, 7) : r.state}</span>
                  </>
                ),
              }))}
            />
          </MenuGroup>
        </>
      )}
      {(onDownload || onDelete) && <Sep />}
      {onDownload && (
        <Item onClick={onDownload}>
          <Icon name="download" />
          Download review log
        </Item>
      )}
      {onDelete && (
        <Item danger onClick={onDelete}>
          <Icon name="trash" />
          Delete review…
        </Item>
      )}
    </More>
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

export async function downloadRunLog(runId: number, repo: string, pr: number) {
  const [progress, run, prompt] = await Promise.all([
    invoke<Progress[]>("run_progress", { run: runId }),
    invoke<RunUsage | null>("run", { run: runId }),
    invoke<string | null>("run_prompt", { run: runId }),
  ]);
  if (!run) throw "This review no longer exists.";
  return invoke<string>("save_run_log", { repo, pr, run: runId, text: runLogText(progress, run, prompt) });
}
