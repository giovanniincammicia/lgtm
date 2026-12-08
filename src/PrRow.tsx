import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Popover } from "@base-ui/react/popover";
import { openUrl, repoUrl } from "./Linked";
import { Item, Modal, More, Sep } from "./ui";
import { ago, staleText, startsRun, verdictLine, waitingText, type Impact } from "./verdict";
import { VerdictChipView } from "./VerdictChips";

// Only the fields the Inbox shows; the Rust `Pr` carries the whole poll data.
export type Pr = {
  id: string;
  number: number;
  title: string;
  url: string;
  updatedAt: string;
  repository: { nameWithOwner: string };
  author: { login: string } | null;
  additions: number;
  deletions: number;
  changedFiles: number;
  statusCheckRollup: { state: string } | null;
  size: "S" | "M" | "L" | null;
  /** None reads "Not reviewed". */
  review: RowReview | null;
};

export type RowReview = {
  state: "queued" | "running" | "reviewed";
  /** The queued or running Run (what Cancel and Stop act on), else the Run shown. */
  run: number;
  impact: Impact | null;
  impactReason: string | null;
  mergeConfidence: number | null;
  /** Open, unresolved must-fix Findings of the Run shown (manual ones included). */
  mustFix: number;
  /** The Run shown ended Incomplete. */
  incomplete: boolean;
  /** The PR's head moved since the Run shown. */
  stale: boolean;
  /** A Stack child's parent (this number) moved since the Run shown saw it. */
  staleParent: number | null;
  /** An automatic queued Run held by the subscription guard: when the 5-hour window resets (Unix seconds). */
  waitingUntil: number | null;
};

type FailingCheck = { name: string; url: string | null };

/** Substring match on title, repo, author and `#number`. */
export function matches(pr: Pr, query: string): boolean {
  const q = query.trim().toLowerCase();
  const text = `${pr.title} ${pr.repository.nameWithOwner} ${pr.author?.login ?? ""} #${pr.number}`;
  return !q || text.toLowerCase().includes(q);
}

const CI: Record<string, string> = {
  SUCCESS: "passed",
  FAILURE: "failed",
  ERROR: "failed",
  PENDING: "running",
  EXPECTED: "waiting",
};

const files = (n: number) => `${n} file${n === 1 ? "" : "s"}`;

/**
 * One Inbox card: title, meta line (number, repo, author, age) and the verdict line.
 * Details show in a popover while it is hovered or focused; actions sit in the "⋯" menu.
 * `onReview` queues a Review, or cancels or stops the PR's queued or running one; with
 * `now`, it starts a Review the subscription guard holds anyway.
 */
export function PrCard({
  pr,
  chip,
  depth = 0,
  now,
  focused,
  onFocus,
  onReview,
  claudeDown,
  onOpen,
  onDeleted,
}: {
  pr: Pr;
  /** The Mine lane's sub-state, which is GitHub's state of the PR. */
  chip?: string;
  depth?: number;
  now: number;
  focused: boolean;
  onFocus: () => void;
  onReview?: (pr: Pr, now?: boolean) => void;
  /** Why a Review can't start now (from `useClaudeDown`); cancelling and stopping still work. */
  claudeDown?: string | null;
  onOpen?: (pr: Pr) => void;
  onDeleted?: () => void;
}) {
  const r = pr.review;
  const card = useRef<HTMLLIElement>(null);
  const [hover, setHover] = useState(false);
  const [within, setWithin] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [checks, setChecks] = useState<FailingCheck[] | string | null>(null);
  const open = hover || within || focused;
  const ci = pr.statusCheckRollup?.state;
  const ciFailed = ci === "FAILURE" || ci === "ERROR";
  const review =
    r?.state === "queued" ? "Cancel queued review" : r?.state === "running" ? "Stop review" : r ? "Re-run review" : "Review";

  // Failing checks are fetched the first time the details open.
  useEffect(() => {
    if (!open || !ciFailed || checks !== null) return;
    setChecks("Loading…");
    invoke<FailingCheck[]>("failing_checks", { pr: pr.id }).then(setChecks, (e) => setChecks(String(e)));
  }, [open, ciFailed, checks, pr.id]);

  const remove = () =>
    invoke("delete_review", { id: pr.id }).then(
      () => {
        setDeleting(false);
        onDeleted?.();
      },
      (e) => setError(String(e)),
    );

  return (
    <li
      ref={card}
      className={focused ? "card focused" : "card"}
      style={depth ? { marginLeft: `calc(${depth} * var(--s4))` } : undefined}
      data-pr={pr.id}
      aria-current={focused || undefined}
      onClick={onFocus}
      onMouseEnter={() => setHover(true)}
      onMouseLeave={() => setHover(false)}
      onFocus={() => setWithin(true)}
      onBlur={() => setWithin(false)}
    >
      <button className="pr-title linkbtn" disabled={!onOpen} onClick={() => onOpen?.(pr)} title={pr.title}>
        {pr.title}
      </button>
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
          <Item onClick={() => openUrl(pr.url)} >
            Open on GitHub
          </Item>
          <Item onClick={() => openUrl(repoUrl(pr))}>Open the repo on GitHub</Item>
          {/* Only a Review no Run is working on can be deleted. */}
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
      <Popover.Root open={open}>
        <Popover.Portal>
          <Popover.Positioner className="details-pos" anchor={card} side="right" align="start" sideOffset={8}>
            <Popover.Popup className="details" initialFocus={false} finalFocus={false}>
              <dl>
                <dt>PR</dt>
                <dd>#{pr.number}</dd>
                <dt>Size</dt>
                <dd>
                  {pr.size ?? "–"} · +{pr.additions} −{pr.deletions}, {files(pr.changedFiles)}
                </dd>
                <dt>Impact</dt>
                <dd>
                  {r?.impact ? (
                    <>
                      <span className={`size ${r.impact}`}>{r.impact}</span> {r.impactReason}
                    </>
                  ) : (
                    "–"
                  )}
                </dd>
                <dt>Merge confidence</dt>
                <dd>{r?.mergeConfidence != null ? `${r.mergeConfidence} of 5` : "–"}</dd>
                <dt>CI</dt>
                <dd>
                  {ci ? CI[ci] ?? ci.toLowerCase() : "none"}
                  {ciFailed &&
                    (typeof checks === "string" ? (
                      <div className="muted">{checks}</div>
                    ) : checks?.length === 0 ? (
                      <div className="muted">No failing checks now</div>
                    ) : (
                      <ul>
                        {checks?.map((c, i) => (
                          <li key={i}>{c.name}</li>
                        ))}
                      </ul>
                    ))}
                </dd>
                <dt>Updated</dt>
                <dd>{ago(pr.updatedAt, now)}</dd>
              </dl>
              {r?.state === "reviewed" && staleText(r) && <p className="stale">{staleText(r)}</p>}
              {waitingText(r) && <p className="stale">{waitingText(r)}</p>}
              <p className="muted small">
                <kbd>Enter</kbd> open · <kbd>v</kbd> {review.toLowerCase()} · <kbd>o</kbd> GitHub
              </p>
            </Popover.Popup>
          </Popover.Positioner>
        </Popover.Portal>
      </Popover.Root>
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
