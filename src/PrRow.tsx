import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { openUrl, repoUrl } from "./Linked";
import { Item, Modal, More, Sep, Tip } from "./ui";
import { ago, startsRun, verdictLine, waitingText, type Impact } from "./verdict";
import { VerdictChipView } from "./VerdictChips";
import { copyText } from "./Post";
import { toast, toastError } from "./toast";
import { useCommands, type Command } from "./commands";

// Only the fields the Inbox shows; the Rust `Pr` carries the whole poll data.
export type Pr = {
  id: string;
  number: number;
  title: string;
  url: string;
  updatedAt: string;
  repository: { nameWithOwner: string };
  author: { login: string } | null;
  statusCheckRollup: { state: string } | null;
  review: RowReview | null;
};

export type RowReview = {
  state: "queued" | "running" | "reviewed";
  run: number;
  impact: Impact | null;
  impactReason: string | null;
  mustFix: number;
  incomplete: boolean;
  stale: boolean;
  staleParent: number | null;
  /** Unix seconds: when the subscription's 5-hour window resets. */
  waitingUntil: number | null;
};

export function matches(pr: Pr, query: string): boolean {
  const q = query.trim().toLowerCase();
  const text = `${pr.title} ${pr.repository.nameWithOwner} ${pr.author?.login ?? ""} #${pr.number}`;
  return !q || text.toLowerCase().includes(q);
}

/** The lines of later children in the stack, where they run past this row. */
export function StackLines({ depth, past }: { depth: number; past: number[] }) {
  return [...new Set(past)].map((d) => (
    <span key={d} className="stack-past" aria-hidden style={{ marginLeft: `calc(${d - depth} * var(--s4))` }} />
  ));
}

export function PrCard({
  pr,
  chip,
  depth = 0,
  lines,
  stackedOn,
  now,
  onReview,
  claudeDown,
  onOpen,
  onDeleted,
}: {
  pr: Pr;
  chip?: string;
  depth?: number;
  lines?: { joined: boolean; past: number[] };
  stackedOn?: number;
  now: number;
  onReview?: (pr: Pr, now?: boolean) => void;
  claudeDown?: string | null;
  onOpen?: (pr: Pr) => void;
  onDeleted?: () => void;
}) {
  const r = pr.review;
  const [deleting, setDeleting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const ci = pr.statusCheckRollup?.state;
  const ciFailed = ci === "FAILURE" || ci === "ERROR";
  const review =
    r?.state === "queued" ? "Cancel queued review" : r?.state === "running" ? "Stop review" : r ? "Re-run review" : "Review";

  const copyLink = () => copyText(pr.url).then(() => toast("Link copied"), toastError);

  const remove = () =>
    invoke("delete_review", { id: pr.id }).then(
      () => {
        setDeleting(false);
        onDeleted?.();
      },
      (e) => setError(String(e)),
    );

  const command = (verb: string, run: () => void, off?: string | null): Command => ({
    id: `${verb} ${pr.id}`,
    group: "PR actions",
    label: `${verb} · #${pr.number} ${pr.title}`,
    verb,
    off,
    run,
  });
  useCommands(() => [
    ...(onReview && waitingText(r) ? [command("Review now", () => onReview(pr, true), claudeDown)] : []),
    ...(onReview ? [command(review, () => onReview(pr), startsRun(r) ? claudeDown : null)] : []),
    command("Open on GitHub", () => openUrl(pr.url)),
    command("Copy PR link", copyLink),
    command("Open the repo on GitHub", () => openUrl(repoUrl(pr))),
    ...(r?.state === "reviewed" ? [command("Delete review…", () => setDeleting(true))] : []),
  ]);

  return (
    <li
      className={lines?.joined ? "card child" : "card"}
      style={depth ? { marginLeft: `calc(${depth} * var(--s4))` } : undefined}
    >
      <StackLines depth={depth} past={lines?.past ?? []} />
      {stackedOn && <span className="muted small stacked-on">stacked on #{stackedOn}</span>}
      <Tip text={pr.title}>
        <button className="pr-title linkbtn" disabled={!onOpen} onClick={() => onOpen?.(pr)} aria-label={pr.title}>
          <span>{pr.title}</span>
        </button>
      </Tip>
      <span className="muted small card-meta">
        <button className="linkbtn prnum" onClick={() => openUrl(pr.url)} title="Open on GitHub">
          #{pr.number}
        </button>
        ·<span className="repo" title={pr.repository.nameWithOwner}>{pr.repository.nameWithOwner}</span>·
        <span className="who">{pr.author?.login ?? "ghost"}</span>·<span>{ago(pr.updatedAt, now)}</span>
      </span>
      <span className="card-foot">
        {verdictLine({ review: r, ciFailing: ciFailed, ghState: chip }).map((c) => (
          <VerdictChipView key={c.kind} c={c} />
        ))}
        <span className="grow" />
        <More label={`Actions for #${pr.number}`}>
          {waitingText(r) && (
            <Item onClick={() => onReview?.(pr, true)} disabled={!onReview || !!claudeDown} title={claudeDown ?? undefined}>
              Review now
            </Item>
          )}
          <Item onClick={() => onReview?.(pr)} disabled={!onReview || (!!claudeDown && startsRun(r))} title={(startsRun(r) && claudeDown) || undefined}>
            {review}
          </Item>
          <Item onClick={() => openUrl(pr.url)}>Open on GitHub</Item>
          <Item onClick={copyLink}>Copy PR link</Item>
          <Item onClick={() => openUrl(repoUrl(pr))}>Open the repo on GitHub</Item>
          {r?.state === "reviewed" && (
            <>
              <Sep />
              <Item danger onClick={() => setDeleting(true)}>
                Delete review…
              </Item>
            </>
          )}
        </More>
      </span>
      <Modal open={deleting} onClose={() => setDeleting(false)} error={error} title={`Delete the Review of #${pr.number}?`}>
        <p className="muted">The PR goes back to Not reviewed and isn't auto-reviewed again.</p>
        <footer className="row end">
          <button className="ghost" onClick={() => setDeleting(false)}>
            Keep
          </button>
          <button className="danger" onClick={remove}>
            Delete review
          </button>
        </footer>
      </Modal>
    </li>
  );
}
