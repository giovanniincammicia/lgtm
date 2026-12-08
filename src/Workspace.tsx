import { useEffect, useMemo, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { RowReview } from "./PrRow";
import { parsePatchFiles, type DiffLineAnnotation, type FileDiffMetadata } from "@pierre/diffs";
import { FileDiff } from "@pierre/diffs/react";
import { Annotation, ReviewTour, type Ann, type Review } from "./Tour";
import { AskContext, type Asked } from "./Chat";
import { ModelPicker, RunDetails, modelLabel, type ModelChoice } from "./RunPanel";
import { IssueChips, StackNav, openUrl, repoUrl } from "./Linked";
import { CommentButton, CopyMarkdownButton, PostButton } from "./Post";
import { Notices, RunTimeline, runLabel, type Run } from "./Timeline";
import { Hint } from "./Hints";
import { useClaudeDown } from "./Doctor";

export type OpenPr = {
  id: string;
  number: number;
  title: string;
  url: string;
  repository: { nameWithOwner: string };
  author: { login: string } | null;
};

type PrDiff = {
  base: string;
  head: string;
  patch: string;
  files: { path: string; prev_path: string | null; additions: number; deletions: number }[];
  changes: { id: string; file: string; new_start: number }[];
  stripped: { path: string; reason: "lockfile" | "generated" | "vendored" }[];
  additions: number;
  deletions: number;
};

type Style = "unified" | "split";

function plural(n: number, word: string) {
  return `${n} ${word}${n === 1 ? "" : "s"}`;
}

/** "Delete review…" with an inline confirmation; `onDeleted` runs once it is gone. */
export function DeleteReview({ prId, onDeleted }: { prId: string; onDeleted?: () => void }) {
  const [asking, setAsking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  if (!asking)
    return (
      <button className="danger" onClick={() => setAsking(true)}>
        Delete review…
      </button>
    );
  const confirm = () =>
    invoke("delete_review", { id: prId }).then(
      () => {
        setAsking(false);
        onDeleted?.();
      },
      (e) => setError(String(e)),
    );
  return (
    <span className="confirm" role="group" aria-label="Confirm delete">
      {error ? (
        <span role="alert">{error}</span>
      ) : (
        <>
          <span>Delete this Review? The PR goes back to Not reviewed and isn't auto-reviewed again.</span>
          <button className="danger" autoFocus onClick={confirm}>
            Delete
          </button>
        </>
      )}
      <button
        onClick={() => {
          setAsking(false);
          setError(null);
        }}
      >
        Cancel
      </button>
    </span>
  );
}

/** A PR's workspace: its Review as a tour or, before there is one, its raw diff. */
export function Workspace({ pr, onBack, onOpen }: { pr: OpenPr; onBack: () => void; onOpen: (pr: OpenPr) => void }) {
  const [diff, setDiff] = useState<PrDiff | null>(null);
  const [error, setError] = useState<string | null>(null);
  // undefined while loading, null when the PR has no Review.
  const [review, setReview] = useState<Review | null | undefined>(undefined);
  const [queue, setQueue] = useState<RowReview | null>(null);
  // The timeline, and the earlier Run shown read-only instead of the Review (with its diff).
  const [runs, setRuns] = useState<Run[]>([]);
  const [viewing, setViewing] = useState<number | null>(null);
  const [earlier, setEarlier] = useState<{ review: Review; diff: PrDiff | null } | null>(null);
  const claudeDown = useClaudeDown();
  // The model and effort the Review button runs with; starts at the setting.
  const [choice, setChoice] = useState<ModelChoice | null>(null);
  useEffect(() => {
    invoke<ModelChoice>("review_model").then(setChoice, () => setChoice(null));
  }, []);
  // Leaving the PR ends its idle chat sessions; the next message resumes them.
  useEffect(() => () => void invoke("leave_pr", { id: pr.id }), [pr.id]);
  const [style, setStyle] = useState<Style>(() => {
    try {
      return localStorage.getItem("diff_style") === "split" ? "split" : "unified";
    } catch {
      return "unified";
    }
  });

  const [viewed, setViewed] = useState<Set<string>>(new Set());
  const [asked, setAsked] = useState<Asked | null>(null);
  // A diff range selected for Ask: `file:start-end`, with " (old)" for removed lines.
  const [range, setRange] = useState<string | null>(null);
  // Open in editor shows only when the repo has a linked clone.
  const [linked, setLinked] = useState(false);

  useEffect(() => {
    let live = true;
    setDiff(null);
    setError(null);
    setViewed(new Set());
    setReview(undefined);
    setViewing(null);
    invoke<Review | null>("review", { id: pr.id }).then(
      (r) => live && setReview(r),
      (e) => live && setError(String(e)),
    );
    const name = pr.repository.nameWithOwner.toLowerCase();
    invoke<{ name: string; clone: string | null }[]>("repos").then(
      (repos) => live && setLinked(repos.some((r) => r.name.toLowerCase() === name && r.clone !== null)),
      () => live && setLinked(false),
    );
    return () => {
      live = false;
    };
  }, [pr.id, pr.repository.nameWithOwner]);

  // The Review renders from the commits its Run reviewed, so pushes since (Stale) can't
  // misalign it; with no Review yet, from the PR's current diff. Viewed marks go with that head.
  const diffRun = review === undefined ? undefined : review?.run.head_sha ? review.run.id : null;
  useEffect(() => {
    if (diffRun === undefined) return;
    let live = true;
    const get =
      diffRun === null ? invoke<PrDiff>("pr_diff", { id: pr.id }) : invoke<PrDiff>("run_diff", { id: pr.id, run: diffRun });
    get
      .then(async (d) => {
        const marks = await invoke<string[]>("viewed_files", { id: pr.id, head: d.head });
        if (!live) return;
        setViewed(new Set(marks));
        setDiff(d);
      })
      .catch((e) => live && setError(String(e)));
    return () => {
      live = false;
    };
  }, [pr.id, diffRun]);

  // The PR's place in the Run queue; the Review reloads as the queue moves.
  useEffect(() => {
    let live = true;
    const load = () => {
      invoke<RowReview | null>("review_state", { id: pr.id }).then(
        (s) => live && setQueue(s),
        (e) => live && setError(String(e)),
      );
      invoke<Review | null>("review", { id: pr.id }).then((r) => live && setReview(r));
      invoke<Run[]>("runs", { id: pr.id }).then((r) => live && setRuns(r));
    };
    invoke<RowReview | null>("review_state", { id: pr.id }).then((s) => live && setQueue(s));
    invoke<Run[]>("runs", { id: pr.id }).then((r) => live && setRuns(r));
    const off = listen("runs-changed", load);
    return () => {
      live = false;
      off.then((f) => f());
    };
  }, [pr.id]);

  // An earlier Run renders from the commits it reviewed, not the PR's current diff.
  useEffect(() => {
    let live = true;
    setEarlier(null);
    if (viewing === null) return;
    invoke<Review | null>("review_at", { id: pr.id, run: viewing }).then(
      (r) => {
        if (!live || !r) return;
        setEarlier({ review: r, diff: null });
        invoke<PrDiff>("run_diff", { id: pr.id, run: viewing }).then(
          (d) => live && setEarlier({ review: r, diff: d }),
          (e) => live && setError(String(e)),
        );
      },
      (e) => live && setError(String(e)),
    );
    return () => {
      live = false;
    };
  }, [pr.id, viewing]);

  const queued = queue?.state === "queued";
  const running = queue?.state === "running";
  const generate = () => {
    setError(null);
    const call = queued
      ? invoke("cancel_run", { run: queue!.run })
      : running
        ? invoke("stop_run", { run: queue!.run })
        : invoke("queue_review", { id: pr.id, model: choice?.model ?? null, effort: choice?.effort ?? null });
    call
      .then(() => invoke<RowReview | null>("review_state", { id: pr.id }))
      .then(setQueue, (e) => setError(String(e)));
  };

  const shownDiff = viewing === null ? diff : (earlier?.diff ?? null);

  const markViewed = (file: string, on: boolean) => {
    if (!diff) return;
    invoke("set_viewed", { id: pr.id, head: diff.head, file, viewed: on }).then(
      () =>
        setViewed((prev) => {
          const next = new Set(prev);
          if (on) next.add(file);
          else next.delete(file);
          return next;
        }),
      (e) => setError(String(e)),
    );
  };

  const openInEditor = (file: string, line: number) => {
    invoke("open_in_editor", { id: pr.id, file, line }).catch((e) => setError(String(e)));
  };

  // Where a file's header button opens it: its first changed line.
  const firstLine = (file: string) => diff?.changes.find((c) => c.file === file)?.new_start ?? 1;

  const pick = (s: Style) => {
    setStyle(s);
    try {
      localStorage.setItem("diff_style", s);
    } catch {
      // Remembering the choice is a convenience only.
    }
  };

  // Parsed once per diff: the widget hydrates these objects in place when context is expanded.
  const files = useMemo(
    () => (shownDiff ? parsePatchFiles(shownDiff.patch, `${pr.id}-${shownDiff.head}`).flatMap((p) => p.files) : []),
    [shownDiff, pr.id],
  );

  const load = async (f: FileDiffMetadata) => {
    if (!shownDiff) throw new Error("no diff");
    const at = (commit: string, path: string) => invoke<string | null>("pr_file", { id: pr.id, commit, path });
    const [old, now] = await Promise.all([at(shownDiff.base, f.prevName ?? f.name), at(shownDiff.head, f.name)]);
    return {
      oldFile: { name: f.prevName ?? f.name, contents: old ?? "" },
      newFile: { name: f.name, contents: now ?? "" },
    };
  };

  const layout = (
    <span className="seg" role="group" aria-label="Diff layout">
      <button aria-pressed={style === "unified"} onClick={() => pick("unified")}>
        Unified
      </button>
      <button aria-pressed={style === "split"} onClick={() => pick("split")}>
        Split
      </button>
    </span>
  );

  const renderDiff = (f: FileDiffMetadata, annotations: DiffLineAnnotation<Ann>[] = []) => (
    <div className="diffwrap" key={f.cacheKey ?? f.name}>
      <FileDiff<Ann>
        fileDiff={f}
        lineAnnotations={annotations}
        renderAnnotation={(a) => <Annotation a={a.metadata} />}
        renderHeaderMetadata={() => (
          <span className="file-actions">
            {linked && (
              <button className="linkbtn" onClick={() => openInEditor(f.name, firstLine(f.name))}>
                Open in editor
              </button>
            )}
            {/* Viewed marks belong to the current head; an earlier Run's diff can't set them. */}
            {viewing === null && (
              <label>
                <input type="checkbox" checked={viewed.has(f.name)} onChange={(e) => markViewed(f.name, e.target.checked)} />{" "}
                Viewed
              </label>
            )}
          </span>
        )}
        options={{
          collapsed: viewing === null && viewed.has(f.name),
          // With a linked clone, a new-side line number opens that line in the editor.
          onLineNumberClick: linked
            ? (l) => l.annotationSide === "additions" && openInEditor(f.name, l.lineNumber)
            : undefined,
          // Selecting lines offers Ask on that range (the latest version only).
          enableLineSelection: viewing === null && !!review,
          onLineSelectionEnd: (r) => {
            if (!r) return setRange(null);
            // shortcut: a selection spanning both sides takes its start's side; refine if users select across them.
            const [a, b] = [Math.min(r.start, r.end), Math.max(r.start, r.end)];
            setRange(`${f.name}:${a}-${b}${r.side === "deletions" ? " (old)" : ""}`);
          },
          diffStyle: style,
          theme: { dark: "pierre-dark", light: "pierre-light" },
          themeType: "system",
          hunkSeparators: "line-info",
          expansionLineCount: 20,
          lineDiffType: "word",
          overflow: "scroll",
          loadDiffFiles: load,
        }}
      />
    </div>
  );

  const ask = (kind: string, item: string) =>
    invoke<{ id: number }>("ask", { id: pr.id, kind, item }).then(
      (t) => setAsked((a) => ({ id: t.id, n: (a?.n ?? 0) + 1 })),
      (e) => setError(String(e)),
    );

  const run = review?.run;
  const shown = viewing === null ? review : earlier?.review;
  // The header's model and cost describe the version on screen, an earlier one included.
  const metaRun = viewing === null ? run : runs.find((r) => r.id === viewing);
  const pickRun = (id: number) => setViewing(id === run?.id ? null : id);
  const lastRun = runs[runs.length - 1];
  // The newer Run that ended Incomplete or Interrupted, which the Review's notice opens.
  const failedRun = run && lastRun && lastRun.id > run.id && lastRun.state !== "complete" ? lastRun.id : null;
  const notices: ReactNode[] = [];
  if (queue?.stale) notices.push(<>Stale — new pushes since this review.</>);
  if (queue?.staleParent != null) notices.push(<>Stale — parent #{queue.staleParent} has new pushes.</>);
  if (viewing !== null && shown) notices.push(<>Showing an earlier version: {runLabel(shown.run)}. It is read-only.</>);
  if (shown && shown.run.state !== "complete")
    notices.push(
      <>
        This Review is {shown.run.state}
        {shown.run.error ? `: ${shown.run.error}` : ""}. It shows what that update submitted.
      </>,
    );
  return (
    <div className="workspace">
      <header className="ws-head">
        <button className="linkbtn" onClick={onBack}>
          ← Inbox
        </button>
        <StackNav prId={pr.id} onOpen={onOpen} />
        <div className="titleline">
          <h2>
            {pr.title}{" "}
            <button className="linkbtn ghlink" onClick={() => openUrl(pr.url)} title="Open on GitHub">
              #{pr.number}
            </button>
          </h2>
          <span className="actions">
            <RunTimeline runs={runs} shown={shown?.run.id} onPick={pickRun} />
            <Notices items={notices} />
            {metaRun && (
              <span className="muted run-meta">
                {modelLabel(metaRun)}
                {metaRun.cost_estimate_usd != null ? ` · $${metaRun.cost_estimate_usd.toFixed(2)} estimate` : ""}
              </span>
            )}
            {review !== undefined && !queued && !running && (
              <ModelPicker value={choice} onChange={setChoice} label="Model and effort for this review" />
            )}
            {review !== undefined && (
              <button onClick={generate} disabled={!!claudeDown && !queued && !running} title={claudeDown ?? undefined}>
                {queued ? "Cancel" : running ? "Stop" : review ? "↻ Re-run" : "Generate review"}
              </button>
            )}
            {review && viewing === null && !queued && !running && (
              <PostButton
                prId={pr.id}
                onRerun={generate}
                onPosted={() => invoke<Review | null>("review", { id: pr.id }).then(setReview, (e) => setError(String(e)))}
              />
            )}
            {review && viewing === null && !queued && !running && (
              <>
                <CommentButton
                  prId={pr.id}
                  onPosted={() => invoke<Review | null>("review", { id: pr.id }).then(setReview, (e) => setError(String(e)))}
                />
                <CopyMarkdownButton prId={pr.id} />
              </>
            )}
            {review && !queued && !running && <DeleteReview prId={pr.id} onDeleted={() => setReview(null)} />}
          </span>
        </div>
        <div className="muted meta-line">
          <button className="linkbtn ghlink" onClick={() => openUrl(repoUrl(pr))} title="Open the repo on GitHub">
            {pr.repository.nameWithOwner}
          </button>{" "}
          · {pr.author?.login ?? "ghost"}
          <IssueChips prId={pr.id} repo={pr.repository.nameWithOwner} />
        </div>
      </header>
      {error && <p role="alert">{error}</p>}
      {claudeDown && (
        <p className="notice" role="status">
          {claudeDown}
        </p>
      )}
      <Hint name="review">
        A Review explains this PR a Section at a time, with a one-line note on each Change; the diff sits behind a toggle. Findings sit on the
        right: ignore them, ask about them, or post them to GitHub from a preview.
      </Hint>
      {choice?.warning && !queued && !running && (
        <p className="muted" role="status">
          {choice.warning}
        </p>
      )}
      {(queued || running) && (
        <p className="muted" role="status">
          {running
            ? "Reviewing this PR. This can take several minutes."
            : "Queued: it starts when the reviews ahead of it finish."}
        </p>
      )}
      {viewing !== null && (
        <div className="latest-bar" role="status">
          <span>Earlier version · {shown ? runLabel(shown.run) : "loading…"} · read-only</span>
          <button onClick={() => setViewing(null)}>Back to latest</button>
        </div>
      )}
      {running && <RunDetails runId={queue!.run} live />}
      {shown && !running && (
        <details className="run-panel">
          <summary className="muted">Review details</summary>
          <RunDetails runId={shown.run.id} live={false} />
        </details>
      )}
      {shown ? (
        <AskContext.Provider value={{ ask: viewing === null ? ask : undefined, asked }}>
          <ReviewTour
            key={shown.run.id}
            prId={pr.id}
            review={shown}
            files={shownDiff ? files : null}
            renderDiff={renderDiff}
            layout={layout}
            readOnly={viewing !== null}
            onViewFailed={failedRun !== null ? () => setViewing(failedRun) : undefined}
            onRerun={!queued && !running && !claudeDown ? generate : undefined}
            onChanged={() => invoke<Review | null>("review", { id: pr.id }).then(setReview, (e) => setError(String(e)))}
          />
          {range && viewing === null && (
            <div className="askbar" role="dialog" aria-label="Ask about the selected lines">
              <button
                className="primary"
                onClick={() => {
                  ask("range", range);
                  setRange(null);
                }}
              >
                Ask about <code>{range}</code>
              </button>
              <button className="linkbtn" aria-label="Dismiss" onClick={() => setRange(null)}>
                ×
              </button>
            </div>
          )}
        </AskContext.Provider>
      ) : viewing !== null ? null : (
        <>
          {!diff && !error && (
            <p className="muted" role="status">
              Fetching the PR and building its diff…
            </p>
          )}
          {diff && (
            <>
              <div className="ws-bar">
                <span>
                  {plural(diff.files.length, "file")} · <span className="add">+{diff.additions}</span>{" "}
                  <span className="del">−{diff.deletions}</span> · {plural(diff.changes.length, "change")} ·{" "}
                  {diff.files.filter((f) => viewed.has(f.path)).length} of {diff.files.length} viewed
                </span>
                {diff.stripped.length > 0 && (
                  <details className="stripped">
                    <summary className="muted">{plural(diff.stripped.length, "file")} hidden</summary>
                    <ul>
                      {diff.stripped.map((s) => (
                        <li key={s.path}>
                          <code>{s.path}</code> <span className="muted">{s.reason}</span>
                        </li>
                      ))}
                    </ul>
                  </details>
                )}
                {layout}
              </div>
              {files.length === 0 && <p className="muted">No changes to show.</p>}
              {/* shortcut: every file renders at once; move to the library's Virtualizer if large diffs jank. */}
              {files.map((f) => renderDiff(f))}
            </>
          )}
        </>
      )}
    </div>
  );
}
