import type { ReactNode } from "react";
import type { Review } from "./Tour";

export type Run = Review["run"];

export function runLabel(r: Run) {
  const when = r.started_at
    ? new Date(r.started_at).toLocaleString(undefined, { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" })
    : "not started";
  return [when, r.head_sha?.slice(0, 7), r.model_id ?? r.model].filter(Boolean).join(" · ");
}

export function RunTimeline({
  runs,
  shown,
  onPick,
}: {
  runs: Run[];
  shown: number | undefined;
  onPick: (run: number) => void;
}) {
  if (runs.length === 0) return null;
  const current = runs.find((r) => r.id === shown);
  return (
    <span className="timeline" role="group" aria-label="Versions">
      {runs.map((r) => (
        <button
          key={r.id}
          className={`tl-dot${r.state === "complete" ? "" : " failed"}`}
          aria-current={r.id === shown ? "true" : undefined}
          aria-label={`${runLabel(r)}${r.state === "complete" ? "" : ` (${r.state})`}`}
          title={`${runLabel(r)}${r.state === "complete" ? "" : ` · ${r.state}`}`}
          onClick={() => onPick(r.id)}
        />
      ))}
      {current && <span className="muted tl-label">{runLabel(current)}</span>}
    </span>
  );
}

export function Notices({ items }: { items: ReactNode[] }) {
  if (items.length === 0) return null;
  return (
    <span className="notices" tabIndex={0} aria-label={`${items.length} notice${items.length === 1 ? "" : "s"}`}>
      <span aria-hidden>⚠</span>
      <b>{items.length}</b>
      <span className="notices-pop" role="list">
        {items.map((n, i) => (
          <span role="listitem" key={i}>
            {n}
          </span>
        ))}
      </span>
    </span>
  );
}
