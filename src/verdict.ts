import type { RowReview } from "./PrRow";
import type { Finding, Review } from "./Tour";

export type Impact = "red" | "amber" | "green";

export type VerdictChip = {
  kind: "github" | "held" | "queued" | "reviewing" | "incomplete" | "stale" | "impact" | "mustfix" | "ci";
  label: string;
  name: string;
  title: string;
  quiet?: boolean;
  impact?: Impact;
  reason?: string | null;
};

export const startsRun = (r: RowReview | null, now = false) => now || (r?.state !== "queued" && r?.state !== "running");

export function waitingText(r: RowReview | null): string | null {
  if (r?.state !== "queued" || r.waitingUntil == null) return null;
  return `Waiting — 5-hour usage is above the subscription guard; auto-review resumes at ${hhmm(r.waitingUntil)}`;
}

const hhmm = (unix: number) => {
  const d = new Date(unix * 1000);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
};

export function staleText(r: RowReview | null): string | null {
  if (r?.stale) return "Stale — new pushes since this review";
  if (r?.staleParent != null) return `Stale — parent #${r.staleParent} has new pushes`;
  return null;
}

export function attention(queue: RowReview | null, run?: Pick<Review["run"], "state" | "error">): string {
  if (!startsRun(queue)) return "";
  const texts: string[] = [];
  if (queue?.stale) texts.push("New commits since this review.");
  if (queue?.staleParent != null) texts.push(`Parent #${queue.staleParent} has new commits.`);
  if (texts.length) texts.push(`Re-run to update ${queue?.stale ? "it" : "this review"}.`);
  if (run && run.state !== "complete")
    texts.push(`This Review is ${run.state}${run.error ? `: ${run.error.replace(/\.$/, "")}` : ""}. It shows what that update submitted.`);
  return texts.join(" ");
}

export const IMPACT = { red: "High impact", amber: "Medium impact", green: "Low impact" } as const;

export const impactTip = (impact: Impact, reason?: string | null) =>
  `${IMPACT[impact]}${reason ? `\nWhy: ${reason}` : ""}`;

const chip = (kind: VerdictChip["kind"], label: string, title = label): VerdictChip => ({ kind, label, name: label, title });

function stateChip(r: RowReview): VerdictChip | null {
  if (r.state === "queued")
    return r.waitingUntil != null ? chip("held", `Held until ${hhmm(r.waitingUntil)}`, waitingText(r)!) : chip("queued", "Review queued");
  if (r.state === "running") return chip("reviewing", "Reviewing");
  const stale = staleText(r);
  if (r.incomplete) {
    const why = "The Review ended Incomplete: it stopped early, so some Findings may be missing";
    return chip("incomplete", "Review Incomplete", stale ? `${why}. ${stale}` : why);
  }
  return stale ? chip("stale", "Review Stale", stale) : null;
}

export function verdictLine({ review: r, ciFailing, ghState }: { review: RowReview | null; ciFailing: boolean; ghState?: string }): VerdictChip[] {
  const chips: VerdictChip[] = [];
  if (ghState) chips.push({ ...chip("github", ghState, `On GitHub: ${ghState}`), name: `On GitHub: ${ghState}` });
  if (r) {
    const state = stateChip(r);
    if (state) chips.push(state);
    const quiet = state?.kind === "stale";
    if (r.impact) {
      chips.push({ ...chip("impact", IMPACT[r.impact], impactTip(r.impact, r.impactReason)), quiet, impact: r.impact, reason: r.impactReason });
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
  unrated: string | null;
  soFar: string | null;
  none: string | null;
  should: string | null;
  count: string | null;
  top: Finding[];
  more: string | null;
};

export function plural(n: number, word: string) {
  return `${n} ${word}${n === 1 ? "" : "s"}`;
}

/** Lines of code in a Finding's text: only what is inside its Markdown fences, when it has some. */
export function codeLines(text: string) {
  const fenced = text
    .split(/^\s*```.*$/m)
    .filter((_, i) => i % 2)
    .map((s) => s.trim());
  return (fenced.join("\n") || text.trim()).split("\n").length;
}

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

export function failedNotice(lastFailed: Review["last_failed"], startedAt: string | null, now: number): { ended: string; rest: string; view: string } | null {
  if (!lastFailed) return null;
  const state = lastFailed === "incomplete" ? "Incomplete" : "Interrupted";
  return {
    ended: `The latest Review ended ${state}.`,
    rest: `This is the previous one${startedAt ? `, from ${ago(startedAt, now)}` : ""}.`,
    view: `View the ${state} Review`,
  };
}
