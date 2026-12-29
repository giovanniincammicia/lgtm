import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { runLogText, runWhen, type Progress, type RunUsage } from "./runLog";
import type { Review } from "./Tour";
import { useCommands } from "./commands";
import { Icon, Item, MenuGroup, More, Radios, Select, Sep, Sub } from "./ui";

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
    <Select label={label} value={key(value)} options={options} onPick={(v) => onChange(options.find((o) => o.value === v)!.choice)} />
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
  useCommands(() =>
    onModel && options && model
      ? options
          .filter((o) => o.value !== key(model))
          .map((o) => ({ id: o.value, group: "Model for the next review", label: o.label, words: "model effort", find: true, run: () => onModel(o.choice) }))
      : [],
  );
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

export async function downloadRunLog(runId: number, repo: string, pr: number) {
  const [progress, run, prompt] = await Promise.all([
    invoke<Progress[]>("run_progress", { run: runId }),
    invoke<RunUsage | null>("run", { run: runId }),
    invoke<string | null>("run_prompt", { run: runId }),
  ]);
  if (!run) throw "This review no longer exists.";
  return invoke<string>("save_run_log", { repo, pr, run: runId, text: runLogText(progress, run, prompt) });
}
