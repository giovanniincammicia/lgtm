// What the Inbox card's verdict line (#111), the Overview's verdict block, the rail counts and the
// failed re-run notice say (#112), kept pure so they can be tested without a DOM.
import type { RowReview } from "./PrRow";
import type { Finding, Review } from "./Tour";

export type Impact = "red" | "amber" | "green";

export type VerdictChip = {
  kind: "github" | "held" | "queued" | "reviewing" | "incomplete" | "stale" | "impact" | "mustfix" | "ci";
  /** Visible text (the ring and the CI chip show it only as their name). */
  label: string;
  /** Accessible name. */
  name: string;
  /** Tooltip. */
  title: string;
  /** A Stale Review's verdict: kept but quieted. */
  quiet?: boolean;
  impact?: Impact;
};

/** Whether the card's Review action starts a Run (so it needs claude) rather than cancels or stops one; `now` is "Review now". */
export const startsRun = (r: RowReview | null, now = false) => now || (r?.state !== "queued" && r?.state !== "running");

/** Why a queued Review hasn't started; null when nothing holds it. */
export function waitingText(r: RowReview | null): string | null {
  if (r?.state !== "queued" || r.waitingUntil == null) return null;
  return `Waiting — 5-hour usage is above the subscription guard; auto-review resumes at ${hhmm(r.waitingUntil)}`;
}

/** 24-hour local time, the one format the Held chip and its tooltip share. */
const hhmm = (unix: number) => {
  const d = new Date(unix * 1000);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
};

/** What a Stale Review's notice says; null when it isn't Stale. */
export function staleText(r: RowReview | null): string | null {
  if (r?.stale) return "Stale — new pushes since this review";
  if (r?.staleParent != null) return `Stale — parent #${r.staleParent} has new pushes`;
  return null;
}

export const IMPACT = { red: "High impact", amber: "Medium impact", green: "Low impact" } as const;

const chip = (kind: VerdictChip["kind"], label: string, title = label): VerdictChip => ({ kind, label, name: label, title });

/** The Review's own state, or null for a fresh, complete Review. */
function stateChip(r: RowReview): VerdictChip | null {
  if (r.state === "queued")
    return r.waitingUntil != null ? chip("held", `Held until ${hhmm(r.waitingUntil)}`, waitingText(r)!) : chip("queued", "Review queued");
  if (r.state === "running") return chip("reviewing", "Reviewing");
  if (r.incomplete) return chip("incomplete", "Review Incomplete", "The Review ended Incomplete: it stopped early, so some Findings may be missing");
  const stale = staleText(r);
  return stale ? chip("stale", "Review Stale", stale) : null;
}

/**
 * The card foot, left to right: GitHub's PR state, the Review's state, Impact, must-fix, CI failing.
 * No Review and no GitHub state: nothing.
 */
export function verdictLine({ review: r, ciFailing, ghState }: { review: RowReview | null; ciFailing: boolean; ghState?: string }): VerdictChip[] {
  const chips: VerdictChip[] = [];
  if (ghState) chips.push({ ...chip("github", ghState, `On GitHub: ${ghState}`), name: `On GitHub: ${ghState}` });
  if (r) {
    const state = stateChip(r);
    if (state) chips.push(state);
    const quiet = state?.kind === "stale";
    if (r.impact) {
      const title = r.impactReason ? `${IMPACT[r.impact]}: ${r.impactReason}` : IMPACT[r.impact];
      chips.push({ ...chip("impact", IMPACT[r.impact], title), quiet, impact: r.impact });
    }
    if (r.mustFix > 0) {
      const name = plural(r.mustFix, "open must-fix Finding");
      chips.push({ kind: "mustfix", label: `${r.mustFix} must-fix`, name, title: name, quiet });
    }
  }
  if (ciFailing) chips.push(chip("ci", "CI failing"));
  return chips;
}

export type Verdict = {
  /** In place of the Impact chip on an Incomplete Review that never rated it. */
  unrated: string | null;
  /** After the count on an Incomplete Review. */
  soFar: string | null;
  /** "No must-fix Findings." when there are none. */
  none: string | null;
  /** The should-fix count, said only when there is no must-fix. */
  should: string | null;
  /** "N must-fix" when there are any. */
  count: string | null;
  /** The first must-fix Findings, listed as links. */
  top: Finding[];
  /** Past the first 3: "and N more in the Findings pane →". */
  more: string | null;
};

export function plural(n: number, word: string) {
  return `${n} ${word}${n === 1 ? "" : "s"}`;
}

/** Open and not resolved by a re-run: what the pages, the pane and the counts show. */
export const isOpen = (f: Finding) => f.state === "open" && !f.resolved;

export function verdict(review: Pick<Review, "run" | "findings">): Verdict {
  const open = review.findings.filter(isOpen);
  const must = open.filter((f) => f.severity === "must_fix");
  const should = open.filter((f) => f.severity === "should_fix").length;
  const incomplete = review.run.state === "incomplete";
  return {
    unrated: incomplete && !review.run.impact ? "Impact not rated: this Review is Incomplete. Re-run it for a verdict." : null,
    soFar: incomplete && must.length ? "so far; the Review stopped early." : null,
    none: must.length ? null : incomplete ? "No must-fix Findings so far." : "No must-fix Findings.",
    should: !must.length && should ? `${plural(should, "should-fix Finding")} in the pane.` : null,
    count: must.length ? `${must.length} must-fix` : null,
    top: must.slice(0, 3),
    more: must.length > 3 ? `and ${must.length - 3} more in the Findings pane →` : null,
  };
}

/** A rail item's count of open Findings: red when one is must-fix; the split by severity goes in the tooltip. */
export function railCount(findings: Finding[], section: string): { count: number; must: boolean; tip: string } | null {
  const here = findings.filter((f) => isOpen(f) && f.section === section);
  if (!here.length) return null;
  const split = (["must_fix", "should_fix", null] as const)
    .map((s) => [here.filter((f) => f.severity === s).length, s ? s.replace("_", " ") : "improvement"] as const)
    .filter(([n]) => n > 0)
    .map(([n, word]) => `${n} ${word}`);
  return { count: here.length, must: here.some((f) => f.severity === "must_fix"), tip: `${plural(here.length, "open Finding")}: ${split.join(", ")}` };
}

export function ago(iso: string, now: number): string {
  const minutes = Math.max(0, Math.floor((now - Date.parse(iso)) / 60000));
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes}m ago`;
  if (minutes < 60 * 24) return `${Math.floor(minutes / 60)}h ago`;
  return `${Math.floor(minutes / (60 * 24))}d ago`;
}

/** After a failed re-run the earlier Review stays shown; this says so. `startedAt` is the shown Run's. */
export function failedNotice(lastFailed: Review["last_failed"], startedAt: string | null, now: number): { ended: string; rest: string; view: string } | null {
  if (!lastFailed) return null;
  const state = lastFailed === "incomplete" ? "Incomplete" : "Interrupted";
  return {
    ended: `The latest Review ended ${state}.`,
    rest: `This is the previous one${startedAt ? `, from ${ago(startedAt, now)}` : ""}.`,
    view: `View the ${state} Review`,
  };
}
