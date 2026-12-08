import { useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { DiffLineAnnotation, FileDiffMetadata } from "@pierre/diffs";
import { Diagram } from "./Diagram";
import { Md } from "./Markdown";
import { FindingsPane } from "./Findings";
import { AskContext } from "./Chat";
import { Resizer } from "./ui";
import { ImpactChip } from "./VerdictChips";
import { launched, type Launch } from "./CreateIssue";
import { failedNotice, isOpen, plural, railCount, verdict, type Impact } from "./verdict";

export type ChangeNote = {
  id: string;
  file: string;
  old_start: number;
  new_start: number;
  additions: number;
  deletions: number;
  note: string | null;
};

export type Finding = {
  id: number;
  kind: "problem" | "improvement";
  severity: "must_fix" | "should_fix" | null;
  pre_existing: boolean;
  category: string;
  confidence: number;
  title: string;
  why: string;
  evidence: string;
  proposed_code: string | null;
  anchor: { file: string; side: "old" | "new" | null; start_line: number | null; end_line: number | null };
  state: "open" | "ignored";
  manual: boolean;
  edited: boolean;
  /** Changed by an applied Proposal. */
  edited_via_chat: boolean;
  /** Why an applied ignore Proposal ignored it. */
  ignore_reason: string | null;
  /** A re-run found it fixed. */
  resolved: boolean;
  /** On a re-run: how this Run left it. Null on a first Run and for manual Findings. */
  marker: "new" | "still_open" | "resolved" | null;
  section: string | null;
  /** The Posted badge: what GitHub made of it. */
  posted: { kind: string; id: string; url: string; commit: string } | null;
  /** The Issue badge: the Issue created from it. */
  issue: { number: number; id: string; url: string } | null;
};

export type Section = {
  id: string;
  title: string;
  kind: string;
  explanation: string;
  impact: Impact | null;
  impact_reason: string | null;
  changes: ChangeNote[];
  additions: number;
  deletions: number;
  size: "S" | "M" | "L";
  diagram: string | null;
  no_diagram: string | null;
  diagram_before: string | null;
};

export type Tour = { page: string; visited: string[] };

export type Review = {
  run: {
    id: number;
    state: "complete" | "incomplete" | "interrupted" | "running" | "queued";
    model: string;
    model_id: string | null;
    model_name: string | null;
    effort: string | null;
    head_sha: string | null;
    started_at: string | null;
    error: string | null;
    summary: string | null;
    impact: Impact | null;
    impact_reason: string | null;
    merge_confidence: number | null;
    merge_reasons: string[];
    uncovered_files: string[];
    cost_estimate_usd: number | null;
  };
  sections: Section[];
  unexplained: ChangeNote[];
  /** Must fix, should fix, improvement; then most confident first. */
  findings: Finding[];
  tour: Tour;
  /** A Run newer than `run` ended so; the Review shown is the earlier one. */
  last_failed: "incomplete" | "interrupted" | null;
};

/** What a diff line carries inline: a Change note or a Finding card. */
export type Ann = { kind: "note"; text: string | null; section?: string; change: string } | { kind: "finding"; finding: Finding };

/** Opens the Thread about `kind` `item`; nothing on a read-only version. */
export function AskButton({ kind, item, className }: { kind: string; item: string; className?: string }) {
  const { ask } = useContext(AskContext);
  return ask ? (
    <button className={className} onClick={() => ask(kind, item)}>
      Ask
    </button>
  ) : null;
}

const CONFIDENCE = ["", "Don't merge", "Risky", "Needs a look", "Likely fine", "Safe"];
export const SEVERITY = { must_fix: "Must fix", should_fix: "Should fix" };

function where(a: Finding["anchor"]) {
  return a.start_line ? `${a.file}:${a.start_line}${a.end_line !== a.start_line ? `–${a.end_line}` : ""}` : a.file;
}

export function SizeChip({ s }: { s: Section }) {
  const tip = `+${s.additions} −${s.deletions}${s.impact_reason ? ` · ${s.impact_reason}` : ""}`;
  return (
    <span className={`size ${s.impact ? `impact-${s.impact}` : "grey"}`} title={tip}>
      {s.size}
    </span>
  );
}

export function SevChip({ f }: { f: Finding }) {
  return <span className={`sev ${f.severity ?? "imp"}`}>{f.severity ? SEVERITY[f.severity] : "Improvement"}</span>;
}

/** A Finding as a dense card, inline in the diff or in a list. */
export function FindingCard({
  f,
  focusable,
  noHead,
  children,
}: {
  f: Finding;
  focusable?: boolean;
  /** Under a summary that already shows severity and title. */
  noHead?: boolean;
  children?: ReactNode;
}) {
  return (
    <div className={`fcard ${f.kind}`} tabIndex={focusable ? 0 : undefined} data-finding={f.id}>
      {!noHead && (
        <div className="fhead">
          <SevChip f={f} />
          <span className="ftitle">{f.title}</span>
        </div>
      )}
      <div className="fmeta">
        <span>{f.category.replace(/_/g, " ")}</span>
        <span>{Math.round(f.confidence * 100)}%</span>
        <code>{where(f.anchor)}</code>
        {f.pre_existing && <span className="tag">pre-existing</span>}
        {f.manual && <span className="tag">manual</span>}
        {f.edited && <span className="tag">edited</span>}
        {f.edited_via_chat && <span className="tag">edited via chat</span>}
        {f.state === "ignored" && f.ignore_reason && <span className="tag" title={f.ignore_reason}>ignored: {f.ignore_reason}</span>}
        {f.marker && <span className="tag">{f.marker.replace("_", " ")}</span>}
        {f.posted && (
          <button
            className="tag linkbtn posted"
            title={`Posted on ${f.posted.commit.slice(0, 7)}`}
            onClick={() => invoke("open_url", { url: f.posted!.url })}
          >
            Posted
          </button>
        )}
        {f.issue && <IssueBadge finding={f.id} issue={f.issue} />}
      </div>
      <Md className="fwhy" text={f.why} />
      {/* Evidence is usually raw code: as Markdown, a `# comment` line would render as a heading. */}
      {f.evidence && (f.evidence.includes("```") ? <Md className="fev" text={f.evidence} /> : <pre className="fev">{f.evidence}</pre>)}
      {f.proposed_code && <pre className="suggest">{f.proposed_code}</pre>}
      {children}
    </div>
  );
}

/**
 * "Issue #N · <Lane>": the Lane read live when shown and when the window regains focus (triage runs elsewhere).
 * While the Issue sits in Triage, a Triage button beside it opens a session on it.
 */
function IssueBadge({ finding, issue }: { finding: number; issue: { number: number; url: string } }) {
  const [lane, setLane] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const triage = () => {
    // The Issue's URL is https://github.com/<owner>/<repo>/issues/<n>.
    const repo = new URL(issue.url).pathname.split("/").slice(1, 3).join("/");
    setNote("Opening…");
    invoke<Launch>("triage", { repo, issue: issue.number }).then(
      (l) => launched(l).then((s) => setNote(`Triage ${s}`)),
      (e) => setNote(String(e)),
    );
  };
  useEffect(() => {
    const load = () => invoke<string>("issue_lane", { finding }).then(setLane, () => {});
    load();
    window.addEventListener("focus", load);
    return () => window.removeEventListener("focus", load);
  }, [finding]);
  return (
    <>
      <button className="tag linkbtn posted" title="Open the Issue" onClick={() => invoke("open_url", { url: issue.url })}>
        Issue #{issue.number}
        {lane && ` · ${lane}`}
      </button>
      {lane === "Triage" && (
        <button className="tag linkbtn" title={`Open a session to triage #${issue.number}`} onClick={triage}>
          Triage
        </button>
      )}
      {note && (
        <span className="muted" role="status">
          {note}
        </span>
      )}
    </>
  );
}

export function Annotation({ a }: { a: Ann }) {
  return (
    <div className="annot">
      {a.kind === "note" ? (
        <div className="cnote">
          {a.section && <span className="schip">{a.section}</span>}
          {a.text && (
            <>
              <span aria-hidden>✎</span>
              <Md inline text={a.text} />
            </>
          )}
          <AskButton kind="change" item={a.change} className="linkbtn" />
        </div>
      ) : (
        <FindingCard f={a.finding}>
          <AskButton kind="finding" item={String(a.finding.id)} className="linkbtn" />
        </FindingCard>
      )}
    </div>
  );
}

/** One Section's notes and Findings for one file, anchored at a Change's last line. */
function annotations(s: Section, findings: Finding[], file: string): DiffLineAnnotation<Ann>[] {
  const out: DiffLineAnnotation<Ann>[] = [];
  for (const c of s.changes.filter((c) => c.file === file && c.note)) {
    const added = c.additions > 0;
    out.push({
      side: added ? "additions" : "deletions",
      lineNumber: added ? c.new_start + c.additions - 1 : c.old_start + c.deletions - 1,
      metadata: { kind: "note", text: c.note!, change: c.id },
    });
  }
  return [...out, ...findingAnnotations(findings, file)];
}

function findingAnnotations(findings: Finding[], file: string): DiffLineAnnotation<Ann>[] {
  return findings
    .filter((f) => f.anchor.file === file)
    .map((f) => ({
      side: f.anchor.side === "old" ? "deletions" : "additions",
      lineNumber: f.anchor.end_line ?? 0,
      metadata: { kind: "finding", finding: f },
    }));
}

/** Every Section's Changes in `file`, each with its Section chip and note, and the file's Findings. */
function fileAnnotations(sections: Section[], findings: Finding[], file: string): DiffLineAnnotation<Ann>[] {
  const out: DiffLineAnnotation<Ann>[] = [];
  for (const s of sections)
    for (const c of s.changes.filter((c) => c.file === file)) {
      const added = c.additions > 0;
      out.push({
        side: added ? "additions" : "deletions",
        lineNumber: added ? c.new_start + c.additions - 1 : c.old_start + c.deletions - 1,
        metadata: { kind: "note", text: c.note, section: s.title, change: c.id },
      });
    }
  return [...out, ...findingAnnotations(findings, file)];
}

const KEYS: [string, string][] = [
  ["→  n", "Next Section or file"],
  ["←  p", "Previous Section or file"],
  ["j  k", "Next / previous Finding"],
  ["⇧J  ⇧K", "Stack child / parent"],
  ["?", "This help"],
  ["Esc", "Close help"],
];

/**
 * A Review as a tour: Overview, then one Section per page, the diff behind a toggle; or, in
 * file order, one changed file per page. `renderDiff` draws one file with its inline
 * annotations; `layout` is the Unified/Split toggle. A `readOnly` tour (an earlier Run)
 * records no progress.
 */
export function ReviewTour({
  prId,
  review,
  files,
  renderDiff,
  layout,
  onChanged,
  readOnly = false,
  onViewFailed,
  onRerun,
}: {
  prId: string;
  review: Review;
  files: FileDiffMetadata[] | null;
  renderDiff: (f: FileDiffMetadata, ann: DiffLineAnnotation<Ann>[]) => ReactNode;
  layout: ReactNode;
  /** A Finding changed: reload the Review. */
  onChanged: () => void;
  readOnly?: boolean;
  /** The failed re-run notice's actions: open that Run read-only, and re-run; each shows only when given. */
  onViewFailed?: () => void;
  onRerun?: () => void;
}) {
  const [tour, setTour] = useState<Tour>(review.tour);
  const [byFile, setByFile] = useState(false);
  const [file, setFile] = useState<string | null>(null);
  const [showDiff, setShowDiff] = useState<Record<string, boolean>>({});
  const [help, setHelp] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Set by a must-fix link: the Section page offers Back, and the Finding's inline card gets focus once drawn.
  const [back, setBack] = useState(false);
  const [target, setTarget] = useState<number | null>(null);
  // Bumped by "and N more": the pane filters to must-fix.
  const [mustOnly, setMustOnly] = useState(0);
  // Close hides it for this visit; a re-run that fails while the workspace is open shows it again.
  const [closed, setClosed] = useState(false);
  useEffect(() => setClosed(false), [review.last_failed]);
  const notice = closed ? null : failedNotice(review.last_failed, review.run.started_at, Date.now());
  const top = useRef<HTMLDivElement>(null);
  useEffect(() => setTour(review.tour), [review]);

  const pages = ["overview", ...review.sections.map((s) => s.id)];
  const at = Math.max(0, pages.indexOf(tour.page));
  const section = review.sections.find((s) => s.id === pages[at]);
  const title = (page: string) => review.sections.find((s) => s.id === page)?.title ?? "Overview";
  // Ignored and resolved Findings stay out of the pages and the inline diff.
  const open = review.findings.filter(isOpen);
  const v = verdict(review);

  const go = (page: string) => {
    setBack(false);
    if (page === pages[at]) return;
    if (readOnly) setTour((t) => ({ page, visited: [...new Set([...t.visited, t.page, page])] }));
    else invoke<Tour>("visit", { id: prId, page }).then(setTour, (e) => setError(String(e)));
    top.current?.scrollIntoView({ block: "start" });
  };
  const paths = files?.map((f) => f.name) ?? [];
  const fileAt = Math.max(0, paths.indexOf(file ?? ""));
  const openFile = (p: string) => {
    setFile(p);
    top.current?.scrollIntoView({ block: "start" });
  };
  const step = (d: number) =>
    byFile
      ? paths.length > 0 && openFile(paths[Math.max(0, Math.min(paths.length - 1, fileAt + d))])
      : go(pages[Math.max(0, Math.min(pages.length - 1, at + d))]);

  // A must-fix link: its Section with the diff shown, then the inline card centred and focused.
  const jump = (f: Finding) => {
    setByFile(false);
    if (f.section) {
      go(f.section);
      setShowDiff((d) => ({ ...d, [f.section!]: true }));
      setBack(true);
    }
    setTarget(f.id);
  };
  useEffect(() => {
    if (target === null) return;
    // The page changes once `visit` answers and the diff draws its annotations later still: wait for the card.
    let tries = 0;
    const t = setInterval(() => {
      const card = top.current?.querySelector<HTMLElement>(`.page [data-finding="${target}"]`);
      if (card || ++tries > 100) {
        clearInterval(t);
        setTarget(null);
      }
      if (!card) return;
      if (!card.hasAttribute("tabindex")) card.tabIndex = -1;
      card.scrollIntoView({ block: "center" });
      card.focus({ preventScroll: true });
    }, 50);
    return () => clearInterval(t);
  }, [target]);

  // Latest `step` for the one keydown listener.
  const stepRef = useRef(step);
  stepRef.current = step;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      if ((e.target as HTMLElement).closest?.("input, textarea, select, [contenteditable]")) return;
      if (e.key === "ArrowRight" || e.key === "n") stepRef.current(1);
      else if (e.key === "ArrowLeft" || e.key === "p") stepRef.current(-1);
      else if (e.key === "?") setHelp((h) => !h);
      else if (e.key === "Escape") setHelp(false);
      else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const run = review.run;
  const loose = open.filter((f) => f.section === null);
  return (
    <div className="tour" ref={top}>
      <Resizer name="rail-w" edge="left" />
      <Resizer name="pane-w" edge="right" />
      <nav className="rail" aria-label="Review pages">
        <span className="seg order" role="group" aria-label="Order">
          <button aria-pressed={!byFile} onClick={() => setByFile(false)}>
            Sections
          </button>
          <button aria-pressed={byFile} onClick={() => setByFile(true)}>
            Files
          </button>
        </span>
        {byFile && files === null && (
          <span className="muted railhint" role="status">
            Building the diff…
          </span>
        )}
        {byFile &&
          paths.map((p, i) => (
            <button
              key={p}
              className="ritem"
              aria-current={i === fileAt ? "page" : undefined}
              title={p}
              onClick={() => openFile(p)}
            >
              <span className="ell">{p}</span>
            </button>
          ))}
        {!byFile && pages.map((page) => {
          const s = review.sections.find((x) => x.id === page);
          const done = page !== pages[at] && tour.visited.includes(page);
          const c = s && railCount(review.findings, s.id);
          return (
            <button
              key={page}
              className={`ritem${done ? " done" : ""}`}
              aria-current={page === pages[at] ? "page" : undefined}
              title={title(page)}
              onClick={() => go(page)}
            >
              {s ? <SizeChip s={s} /> : <span className="size ov" aria-hidden>◎</span>}
              <span className="rtitle">{title(page)}</span>
              {c && (
                <span className={`rcount${c.must ? " must" : ""}`} title={c.tip} aria-label={c.tip}>
                  {c.count}
                </span>
              )}
            </button>
          );
        })}
        <span className="muted railhint">
          <kbd>n</kbd> <kbd>p</kbd> to move · <kbd>?</kbd> help
        </span>
      </nav>

      <div className="page">
        <div className="column">
          {error && <p role="alert">{error}</p>}
          {notice && (
            <div className="setup-notice failnote" role="status">
              <ul>
                <li>
                  <span className="grow">
                    {/* The first sentence, how the latest Run ended, carries the news. */}
                    <b>{notice.ended}</b> {notice.rest}
                  </span>
                  {onViewFailed && (
                    <button className="linkbtn link" onClick={onViewFailed}>
                      {notice.view}
                    </button>
                  )}
                  {onRerun && <button onClick={onRerun}>Re-run</button>}
                  <button onClick={() => setClosed(true)}>
                    Close
                  </button>
                </li>
              </ul>
            </div>
          )}
          {byFile ? (
            files && paths.length > 0 ? (
              <article className="chapter" key={paths[fileAt]}>
                <div className="chead">
                  <h2 className="ell">{paths[fileAt]}</h2>
                  {layout}
                </div>
                {renderDiff(files[fileAt], fileAnnotations(review.sections, open, paths[fileAt]))}
              </article>
            ) : (
              files && <p className="muted">No changes to show.</p>
            )
          ) : !section ? (
            <article className="chapter">
              <div className="verdict">
                {(run.impact || v.unrated) && (
                  <p className="vline">
                    {run.impact ? (
                      <>
                        <ImpactChip impact={run.impact} />
                        {run.impact_reason && <Md inline text={run.impact_reason} />}
                      </>
                    ) : (
                      <span className="warn-ink">{v.unrated}</span>
                    )}
                  </p>
                )}
                {run.merge_confidence != null && (
                  <p className="vline">
                    <b>Merge confidence {run.merge_confidence}/5</b>
                    <span>· {CONFIDENCE[run.merge_confidence]}</span>
                  </p>
                )}
                {v.none ? (
                  <p className="vline nomust">
                    <b>{v.none}</b>
                    {v.should && <span className="muted">{v.should}</span>}
                  </p>
                ) : (
                  <>
                    <p className="vline">
                      <span className="chip mfx">{v.count}</span>
                      {v.soFar && <span className="muted">{v.soFar}</span>}
                    </p>
                    <ol className="mflist">
                      {v.top.map((f) => (
                        <li key={f.id}>
                          <a
                            href={`#finding-${f.id}`}
                            onClick={(e) => {
                              e.preventDefault();
                              jump(f);
                            }}
                          >
                            <Md inline text={f.title} />
                          </a>
                          <span className="muted">
                            {f.section && <>{title(f.section)} · </>}
                            <code>{where(f.anchor)}</code>
                          </span>
                        </li>
                      ))}
                    </ol>
                    {v.more && (
                      <button className="linkbtn more" onClick={() => setMustOnly((n) => n + 1)}>
                        {v.more}
                      </button>
                    )}
                  </>
                )}
              </div>
              {run.summary && <Md className="summary" text={run.summary} />}
              {run.merge_reasons.length > 0 && (
                <>
                  <h3>Why this merge confidence</h3>
                  <ul className="reasons">
                    {run.merge_reasons.map((r) => (
                      <li key={r}>
                        <Md inline text={r} />
                      </li>
                    ))}
                  </ul>
                </>
              )}
              {run.uncovered_files.length > 0 && (
                <>
                  <h3>Not explained in depth</h3>
                  <ul className="reasons">
                    {run.uncovered_files.map((f) => (
                      <li key={f}>
                        <code>{f}</code>
                      </li>
                    ))}
                  </ul>
                </>
              )}
              {review.unexplained.length > 0 && (
                <p className="muted">{plural(review.unexplained.length, "change")} no Section explains.</p>
              )}
              {loose.length > 0 && (
                <>
                  <h3>Findings outside the Sections</h3>
                  {loose.map((f) => (
                    <FindingCard key={f.id} f={f}>
                      <AskButton kind="finding" item={String(f.id)} className="linkbtn" />
                    </FindingCard>
                  ))}
                </>
              )}
            </article>
          ) : (
            <>
              {back && (
                <button className="linkbtn back" onClick={() => go("overview")}>
                  ← Back to Overview
                </button>
              )}
              <SectionPage
                key={section.id}
                s={section}
                findings={open.filter((f) => f.section === section.id)}
                files={files}
                shown={!!showDiff[section.id]}
                toggle={() => setShowDiff((d) => ({ ...d, [section.id]: !d[section.id] }))}
                renderDiff={renderDiff}
                layout={layout}
              />
            </>
          )}
        </div>
        <div className="pager" hidden={byFile}>
          <div className="column">
            <button disabled={at === 0} onClick={() => step(-1)}>
              ← {at > 0 ? title(pages[at - 1]) : ""}
            </button>
            <button className={at < pages.length - 1 ? "primary" : ""} disabled={at === pages.length - 1} onClick={() => step(1)}>
              {at < pages.length - 1 ? `${at === 0 ? "Start: " : ""}${title(pages[at + 1])} →` : "End of review"}
            </button>
          </div>
        </div>
      </div>

      <FindingsPane
        prId={prId}
        review={review}
        page={pages[at]}
        mustOnly={mustOnly}
        onChanged={onChanged}
        readOnly={readOnly}
      />

      {help && (
        <div className="palette-bg" onClick={() => setHelp(false)}>
          <div className="palette help" role="dialog" aria-label="Keyboard shortcuts" onClick={(e) => e.stopPropagation()}>
            <h3>Keyboard</h3>
            <dl>
              {KEYS.map(([k, what]) => (
                <div key={k}>
                  <dt>
                    {k.split("  ").map((x) => (
                      <kbd key={x}>{x}</kbd>
                    ))}
                  </dt>
                  <dd>{what}</dd>
                </div>
              ))}
            </dl>
          </div>
        </div>
      )}
    </div>
  );
}

function SectionPage({
  s,
  findings,
  files,
  shown,
  toggle,
  renderDiff,
  layout,
}: {
  s: Section;
  findings: Finding[];
  files: FileDiffMetadata[] | null;
  shown: boolean;
  toggle: () => void;
  renderDiff: (f: FileDiffMetadata, ann: DiffLineAnnotation<Ann>[]) => ReactNode;
  layout: ReactNode;
}) {
  const paths = [...new Set(s.changes.map((c) => c.file))];
  return (
    <article className="chapter">
      <div className="chead">
        <SizeChip s={s} />
        <h2>{s.title}</h2>
        <span className="muted findings-count">{plural(findings.length, "finding")}</span>
        <AskButton kind="section" item={s.id} />
      </div>
      <Md className="expl" text={s.explanation} />
      <Diagram key={s.id} html={s.diagram} reason={s.no_diagram} before={s.diagram_before} />
      <div className="reveal">
        <button aria-expanded={shown} onClick={toggle} disabled={paths.length === 0}>
          {shown ? "Hide diff" : "Show diff"} ·{" "}
          <span className="muted">
            {plural(paths.length, "file")} · <span className="add">+{s.additions}</span>{" "}
            <span className="del">−{s.deletions}</span>
          </span>
        </button>
        {shown && layout}
      </div>
      {shown &&
        (files === null ? (
          <p className="muted" role="status">
            Building the diff…
          </p>
        ) : (
          paths.map((p) => {
            const f = files.find((x) => x.name === p);
            return f ? (
              <div key={p}>{renderDiff(f, annotations(s, findings, p))}</div>
            ) : (
              <p key={p} className="muted">
                <code>{p}</code> is no longer in the PR's diff.
              </p>
            );
          })
        ))}
    </article>
  );
}
