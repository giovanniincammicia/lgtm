import { useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { DiffLineAnnotation, FileDiffMetadata } from "@pierre/diffs";
import { Diagram } from "./Diagram";
import { Md } from "./Markdown";
import { FindingsPane } from "./Findings";
import { AskContext } from "./Chat";
import { Icon, Resizer } from "./ui";
import { FileTree } from "./FileTree";
import { rows } from "./tree";
import { GhMark, ImpactChip, ImpactTip } from "./VerdictChips";
import { hintDone, OfferHint } from "./Hints";
import { openTriage } from "./CreateIssue";
import { useCommands, type Command, type More } from "./commands";
import { IMPACT, codeLines, failedNotice, isOpen, plural, railCount, verdict, type Impact } from "./verdict";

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
  edited_via_chat: boolean;
  ignore_reason: string | null;
  resolved: boolean;
  marker: "new" | "still_open" | "resolved" | null;
  section: string | null;
  posted: { kind: string; id: string; url: string; commit: string } | null;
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
  findings: Finding[];
  tour: Tour;
  last_failed: "incomplete" | "interrupted" | null;
};

export type Ann = { kind: "note"; text: string | null; section?: string; change: string } | { kind: "finding"; finding: Finding };

export function AskButton({ kind, item, className }: { kind: string; item: string; className?: string }) {
  const { ask } = useContext(AskContext);
  return ask ? (
    <button className={className} onClick={() => ask(kind, item)}>
      Ask AI
    </button>
  ) : null;
}

const CONFIDENCE = ["", "Don't merge", "Risky", "Needs a look", "Likely fine", "Safe"];
export const SEVERITY = { must_fix: "Must fix", should_fix: "Should fix" };

function where(a: Finding["anchor"]) {
  return a.start_line ? `${a.file}:${a.start_line}${a.end_line !== a.start_line ? `–${a.end_line}` : ""}` : a.file;
}

export function SectionMark({ s }: { s: Section }) {
  if (!s.impact) return <i className="imark none" aria-hidden />;
  return (
    <ImpactTip impact={s.impact} reason={s.impact_reason}>
      <i className={`imark impact-${s.impact}`} role="img" aria-label={IMPACT[s.impact]} />
    </ImpactTip>
  );
}

export function SevChip({ f }: { f: Pick<Finding, "severity"> }) {
  return <span className={`sev ${f.severity ?? "imp"}`}>{f.severity ? SEVERITY[f.severity] : "Improvement"}</span>;
}

function Fold({ label, hint, children }: { label: string; hint: string; children: ReactNode }) {
  return (
    <details className="disc fold">
      <summary>
        {label} <span>{hint}</span>
      </summary>
      <div>{children}</div>
    </details>
  );
}

export function FindingCard({ f, noHead, children }: { f: Finding; noHead?: boolean; children?: ReactNode }) {
  const category = f.category.replace(/_/g, " ");
  const confidence = `${Math.round(f.confidence * 100)}%`;
  const status = [
    f.marker && (f.marker === "resolved" ? "fixed" : f.marker.replace("_", " ")),
    f.pre_existing && "pre-existing",
    f.manual && "manual",
    f.edited && "edited",
    f.edited_via_chat && "edited via chat",
  ].filter(Boolean);
  return (
    <div className="fcard" data-finding={f.id}>
      {!noHead && (
        <div className="fhead">
          <SevChip f={f} />
          <span className="ftitle">{f.title}</span>
        </div>
      )}
      {children}
      <div className="fbody">
        {f.state === "ignored" && f.ignore_reason && (
          <p className="muted">
            <b>Ignored:</b> {f.ignore_reason}
          </p>
        )}
        <code className="muted">{where(f.anchor)}</code>
        <Md text={f.why} />
        {(f.posted || f.issue) && (
          <div className="fgh">
            <GhMark />
            {f.posted && (
              <button className="linkbtn" onClick={() => invoke("open_url", { url: f.posted!.url })}>
                Posted on {f.posted.commit.slice(0, 7)}
              </button>
            )}
            {f.issue && <IssueBadge finding={f.id} issue={f.issue} />}
          </div>
        )}
      </div>
      {f.proposed_code?.trim() && (
        <Fold label="Suggested code" hint={plural(codeLines(f.proposed_code), "line")}>
          <pre>{f.proposed_code}</pre>
        </Fold>
      )}
      {f.evidence.trim() && (
        <Fold label="Evidence" hint={plural(codeLines(f.evidence), "line")}>
          {/* Evidence is usually raw code: as Markdown, a `# comment` line would render as a heading. */}
          {f.evidence.includes("```") ? <Md text={f.evidence} /> : <pre>{f.evidence}</pre>}
        </Fold>
      )}
      <Fold label="Details" hint={`${category}, ${confidence}`}>
        <dl>
          <dt>Category</dt>
          <dd>{category}</dd>
          <dt>Confidence</dt>
          <dd>{confidence}</dd>
          {status.length > 0 && (
            <>
              <dt>Status</dt>
              <dd>{status.join(", ")}</dd>
            </>
          )}
        </dl>
      </Fold>
    </div>
  );
}

/** The Lane is re-read on window focus: triage runs outside the app. */
function IssueBadge({ finding, issue }: { finding: number; issue: { number: number; url: string } }) {
  const [lane, setLane] = useState<string | null>(null);
  // The Issue's URL is https://github.com/<owner>/<repo>/issues/<n>.
  const triage = () => openTriage(new URL(issue.url).pathname.split("/").slice(1, 3).join("/"), issue.number);
  useEffect(() => {
    const load = () => invoke<string>("issue_lane", { finding }).then(setLane, () => {});
    load();
    window.addEventListener("focus", load);
    return () => window.removeEventListener("focus", load);
  }, [finding]);
  return (
    <>
      <button className="linkbtn" title="Open the Issue" onClick={() => invoke("open_url", { url: issue.url })}>
        Issue #{issue.number}
        {lane && ` · ${lane}`}
      </button>
      {lane === "Triage" && (
        <button title={`Open a session to triage #${issue.number}`} onClick={triage}>
          Triage
        </button>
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
        <FindingCard key={a.finding.id} f={a.finding}>
          <AskButton kind="finding" item={String(a.finding.id)} className="linkbtn" />
        </FindingCard>
      )}
    </div>
  );
}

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

export const REVIEW_KEYS: [string, string][] = [
  ["→", "Next Section or file"],
  ["←", "Previous Section or file"],
  ["j  k", "Next / previous Finding"],
  ["⇧J  ⇧K", "Stack child / parent"],
  ["Ctrl/⌘  K", "Command bar: actions, pages, PRs, Issues"],
  ["F6", "Go to the messages in the corner"],
  ["?", "This help"],
  ["Esc", "Close help"],
];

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
  onChanged: () => void;
  readOnly?: boolean;
  onViewFailed?: () => void;
  onRerun?: () => void;
}) {
  const [tour, setTour] = useState<Tour>(review.tour);
  const [byFile, setByFile] = useState(false);
  const [file, setFile] = useState<string | null>(null);
  const [showDiff, setShowDiff] = useState<Record<string, boolean>>({});
  const [error, setError] = useState<string | null>(null);
  const [back, setBack] = useState(false);
  const [target, setTarget] = useState<number | null>(null);
  const [mustOnly, setMustOnly] = useState(0);
  const [closed, setClosed] = useState(false);
  useEffect(() => setClosed(false), [review.last_failed]);
  const notice = closed ? null : failedNotice(review.last_failed, review.run.started_at, Date.now());
  const top = useRef<HTMLDivElement>(null);
  const pageEl = useRef<HTMLDivElement>(null);
  useEffect(() => setTour(review.tour), [review]);

  const pages = ["overview", ...review.sections.map((s) => s.id)];
  const at = Math.max(0, pages.indexOf(tour.page));
  const section = review.sections.find((s) => s.id === pages[at]);
  const title = (page: string) => review.sections.find((s) => s.id === page)?.title ?? "Overview";
  const open = review.findings.filter(isOpen);
  const v = verdict(review);

  const go = (page: string) => {
    setBack(false);
    if (page === pages[at]) return;
    if (readOnly) setTour((t) => ({ page, visited: [...new Set([...t.visited, t.page, page])] }));
    else invoke<Tour>("visit", { id: prId, page }).then(setTour, (e) => setError(String(e)));
    pageEl.current?.scrollTo({ top: 0 });
  };
  const paths = files?.map((f) => f.name) ?? [];
  const treeOrder = rows(paths, new Set(), "").flatMap((r) => (r.node.children ? [] : [r.node.path]));
  const fileAt = Math.max(0, paths.indexOf(file ?? treeOrder[0] ?? ""));
  const treeAt = treeOrder.indexOf(paths[fileAt]);
  const openFile = (p: string) => {
    setFile(p);
    pageEl.current?.scrollTo({ top: 0 });
  };
  const step = (d: number) =>
    byFile
      ? paths.length > 0 && openFile(treeOrder[Math.max(0, Math.min(treeOrder.length - 1, treeAt + d))])
      : go(pages[Math.max(0, Math.min(pages.length - 1, at + d))]);

  const jump = (f: Finding) => {
    setByFile(false);
    go(f.section ?? "overview");
    if (f.section) {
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

  const stepRef = useRef(step);
  stepRef.current = step;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      if ((e.target as HTMLElement).closest?.("input, textarea, select, [contenteditable]")) return;
      if (e.key === "ArrowRight") stepRef.current(1);
      else if (e.key === "ArrowLeft") stepRef.current(-1);
      else return;
      hintDone("sections");
      e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const { ask } = useContext(AskContext);
  const toggleDiff = (id: string) => setShowDiff((d) => ({ ...d, [id]: !d[id] }));
  useCommands(() => {
    const here = (label: string, run: () => void, more?: More): Command => ({ group: "This page", label, run, ...more });
    const [prev, next] = byFile ? [treeOrder[treeAt - 1], treeOrder[treeAt + 1]] : [pages[at - 1], pages[at + 1]];
    const name = (p: string) => (byFile ? p : title(p));
    const what = byFile ? "file" : "Section";
    return [
      ...(next ? [here(`Next ${what}`, () => step(1), { keys: "→", detail: name(next) })] : []),
      ...(prev ? [here(`Previous ${what}`, () => step(-1), { keys: "←", detail: name(prev) })] : []),
      ...(!byFile && section?.changes.length
        ? [here(showDiff[section.id] ? "Hide diff" : "Show diff", () => toggleDiff(section.id), { detail: section.title })]
        : []),
      ...(!byFile && section && ask ? [here("Ask AI about this Section", () => ask("section", section.id, true), { detail: section.title })] : []),
      byFile ? here("Show Sections", () => setByFile(false)) : here("Show Files", () => setByFile(true)),
      ...pages.map(
        (p): Command => ({
          id: p,
          group: "Sections",
          label: title(p),
          words: "section",
          find: true,
          run: () => {
            setByFile(false);
            go(p);
          },
        }),
      ),
      ...open.map(
        (f): Command => ({
          id: String(f.id),
          group: "Findings",
          label: f.title,
          detail: `${f.severity ? SEVERITY[f.severity] : "Improvement"} · ${where(f.anchor)}`,
          words: "finding",
          find: true,
          run: () => jump(f),
        }),
      ),
      ...treeOrder.map(
        (p): Command => ({
          group: "Files",
          label: p,
          words: "file",
          find: true,
          run: () => {
            setByFile(true);
            openFile(p);
          },
        }),
      ),
    ];
  });

  const run = review.run;
  const loose = open.filter((f) => f.section === null);
  return (
    <div className="tour" ref={top}>
      <OfferHint name="sections" when={!byFile && review.sections.length > 0} />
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
        {byFile && files !== null && <FileTree label="Changed files" files={paths} selected={paths[fileAt] ?? null} onSelect={openFile} />}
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
              {s ? <SectionMark s={s} /> : <i className="imark none" aria-hidden />}
              <span className="rtitle">{title(page)}</span>
              {c && (
                <span className={`rcount${c.must ? " must" : ""}`} title={c.tip} aria-label={c.tip}>
                  {c.count}
                </span>
              )}
            </button>
          );
        })}
      </nav>

      <div className="page" ref={pageEl}>
        <div className="column">
          {error && <p role="alert">{error}</p>}
          {notice && (
            <div className="setup-notice failnote" role="status">
              <ul>
                <li>
                  <span className="grow">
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
                        <ImpactChip impact={run.impact} reason={run.impact_reason} />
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
                toggle={() => toggleDiff(section.id)}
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
        onRerun={onRerun}
      />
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
        <SectionMark s={s} />
        <h2>{s.title}</h2>
        <button
          className="icon-btn"
          aria-expanded={shown}
          aria-label={shown ? "Hide diff" : "Show diff"}
          title={`${shown ? "Hide diff" : "Show diff"} · ${plural(paths.length, "file")} · +${s.additions} −${s.deletions}`}
          onClick={toggle}
          disabled={paths.length === 0}
        >
          <Icon name="diff" />
        </button>
        <AskButton kind="section" item={s.id} />
      </div>
      <Md className="expl" text={s.explanation} />
      <Diagram key={s.id} html={s.diagram} reason={s.no_diagram} before={s.diagram_before} />
      {shown && <div className="reveal">{layout}</div>}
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
