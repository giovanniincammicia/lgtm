import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { RowReview } from "./PrRow";
import { FileDiff as DiffView, parsePatchFiles, type DiffLineAnnotation, type FileDiffMetadata } from "@pierre/diffs";
import { FileDiff } from "@pierre/diffs/react";
import { Annotation, ReviewTour, type Ann, type Review } from "./Tour";
import { AskContext, type Asked } from "./Chat";
import { ReviewMenu, downloadRunLog, type ModelChoice } from "./RunPanel";
import { runLabel, runWhen } from "./runLog";
import { IssueChips, StackNav, openUrl, repoUrl } from "./Linked";
import { ApproveButton, copyText } from "./Post";
import { Icon, Modal, Tip } from "./ui";
import { attention } from "./verdict";
import { hintDone, OfferHint } from "./Hints";
import { useClaudeDown } from "./Doctor";
import { toast, toastError } from "./toast";
import { useCommands, type Command, type More } from "./commands";

// WebKit sends the scroll to the top when a diff redraws (bugs.webkit.org/show_bug.cgi?id=308027). The library
// holds the diff's height against that, but only while editing.
DiffView.prototype["shouldGuardRebuildScroll"] = () => !navigator.userAgent.includes("Chrome");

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

const REVIEWING = "Reviewing this PR. This can take several minutes.";

function plural(n: number, word: string) {
  return `${n} ${word}${n === 1 ? "" : "s"}`;
}

function DeleteReview({ prId, open, onClose, onDeleted }: { prId: string; open: boolean; onClose: () => void; onDeleted: () => void }) {
  const [error, setError] = useState<string | null>(null);
  const close = () => {
    setError(null);
    onClose();
  };
  const confirm = () =>
    invoke("delete_review", { id: prId }).then(
      () => {
        close();
        onDeleted();
      },
      (e) => setError(String(e)),
    );
  return (
    <Modal open={open} onClose={close} error={error} title="Delete this Review?">
      <p className="muted">The PR goes back to Not reviewed and isn't auto-reviewed again.</p>
      <footer className="row end">
        <button className="ghost" onClick={close}>
          Cancel
        </button>
        <button className="danger" onClick={confirm}>
          Delete
        </button>
      </footer>
    </Modal>
  );
}

/** Offers what the header of a file's diff does. */
function FileCommands({ file, viewed, onEditor, onViewed }: { file: string; viewed: boolean; onEditor?: () => void; onViewed?: () => void }) {
  useCommands(() => {
    const command = (verb: string, run: () => void): Command => ({ group: "File actions", label: `${verb} · ${file}`, verb, run });
    return [
      ...(onEditor ? [command("Open in editor", onEditor)] : []),
      ...(onViewed ? [command(viewed ? "Mark as not viewed" : "Mark as viewed", onViewed)] : []),
    ];
  });
  return null;
}

export function Workspace({ pr, onOpen }: { pr: OpenPr; onOpen: (pr: OpenPr) => void }) {
  const [diff, setDiff] = useState<PrDiff | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [review, setReview] = useState<Review | null | undefined>(undefined);
  const [queue, setQueue] = useState<RowReview | null>(null);
  const [runs, setRuns] = useState<Review["run"][]>([]);
  const [viewing, setViewing] = useState<number | null>(null);
  const [earlier, setEarlier] = useState<{ review: Review; diff: PrDiff | null } | null>(null);
  const claudeDown = useClaudeDown();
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
  const [range, setRange] = useState<string | null>(null);
  const [linked, setLinked] = useState(false);
  const [deleting, setDeleting] = useState(false);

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

  useEffect(() => {
    let live = true;
    const load = () => {
      invoke<RowReview | null>("review_state", { id: pr.id }).then(
        (s) => live && setQueue(s),
        (e) => live && setError(String(e)),
      );
      invoke<Review | null>("review", { id: pr.id }).then((r) => live && setReview(r));
      invoke<Review["run"][]>("runs", { id: pr.id }).then((r) => live && setRuns(r));
    };
    invoke<RowReview | null>("review_state", { id: pr.id }).then((s) => live && setQueue(s));
    invoke<Review["run"][]>("runs", { id: pr.id }).then((r) => live && setRuns(r));
    const off = listen("runs-changed", load);
    return () => {
      live = false;
      off.then((f) => f());
    };
  }, [pr.id]);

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
    <div className="diffwrap" key={f.cacheKey ?? f.name} data-file={f.name}>
      <FileCommands
        file={f.name}
        viewed={viewed.has(f.name)}
        onEditor={linked ? () => openInEditor(f.name, firstLine(f.name)) : undefined}
        onViewed={viewing === null ? () => markViewed(f.name, !viewed.has(f.name)) : undefined}
      />
      <OfferHint name="diff-lines" when={viewing === null && !!review && !claudeDown && !viewed.has(f.name)} />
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
          onLineNumberClick: linked
            ? (l) => l.annotationSide === "additions" && openInEditor(f.name, l.lineNumber)
            : undefined,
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

  const openThread = (thread: Promise<{ id: number }>, focus?: boolean) =>
    thread.then(
      (t) => setAsked((a) => ({ id: t.id, n: (a?.n ?? 0) + 1, focus })),
      (e) => setError(String(e)),
    );
  const ask = (kind: string, item: string, focus?: boolean) => openThread(invoke<{ id: number }>("ask", { id: pr.id, kind, item }), focus);
  // The PR's own Thread always exists and comes first.
  const askPr = () => openThread(invoke<{ id: number }[]>("threads", { id: pr.id }).then(([t]) => t), true);
  const askLines = (focus?: boolean) => {
    ask("range", range!, focus);
    hintDone("diff-lines");
    setRange(null);
  };

  const run = review?.run;
  const shown = viewing === null ? review : earlier?.review;
  const pickRun = (id: number) => setViewing(id === run?.id ? null : id);
  const lastRun = runs[runs.length - 1];
  const failedRun = run && lastRun && lastRun.id > run.id && lastRun.state !== "complete" ? lastRun.id : null;
  const needs = attention(queue, shown?.run);
  const busy = queued || running;
  const blocked = busy ? null : claudeDown;
  const downloadLog = (id: number) =>
    downloadRunLog(id, pr.repository.nameWithOwner, pr.number).then((path) => toast("Review log saved", { detail: path }), toastError);

  useCommands(() => {
    const it = (group: Command["group"], label: string, run: () => void, more?: More): Command => ({ group, label, run, ...more });
    const action = queued ? "Cancel queued review" : running ? "Stop review" : review ? "Re-run review" : "Generate review";
    return [
      ...(review === undefined ? [] : [it("Review", action, generate, { off: blocked })]),
      ...(viewing !== null ? [it("Review", "Back to latest", () => setViewing(null))] : []),
      ...(shown && !running ? [it("Review", "Download review log", () => downloadLog(shown.run.id))] : []),
      ...(review && !busy ? [it("Review", "Delete review…", () => setDeleting(true))] : []),
      ...runs
        .filter((r) => r.id !== (viewing ?? run?.id))
        .reverse()
        .map((r) =>
          it("Review history", `Review of ${runWhen(r)}`, () => pickRun(r.id), {
            id: String(r.id),
            detail: r.state === "complete" ? r.head_sha?.slice(0, 7) : r.state,
            words: "earlier version history",
            find: true,
          }),
        ),
      ...(review && viewing === null ? [it("This PR", "Ask about this PR", askPr, { words: "chat ai" })] : []),
      ...(range && review && viewing === null ? [it("This PR", `Ask AI about ${range}`, () => askLines(true))] : []),
      it("This PR", "Open on GitHub", () => openUrl(pr.url), { detail: `#${pr.number}` }),
      it("This PR", "Copy PR link", () => copyText(pr.url).then(() => toast("Link copied"), toastError)),
      it("This PR", "Open the repo on GitHub", () => openUrl(repoUrl(pr)), { detail: pr.repository.nameWithOwner }),
      ...(shownDiff ? [style === "split" ? it("This page", "Unified diff", () => pick("unified")) : it("This page", "Split diff", () => pick("split"))] : []),
      // With a Review its Files list offers them.
      ...(shown || viewing !== null ? [] : files).map((f) =>
        it("Files", f.name, () => document.querySelector(`[data-file="${CSS.escape(f.name)}"]`)?.scrollIntoView(), { words: "file", find: true }),
      ),
    ];
  });

  return (
    <div className="workspace">
      <header className="ws-head">
        <div className="titleline">
          <div className="title">
            <StackNav prId={pr.id} onOpen={onOpen} />
            <h2>
              {pr.title}{" "}
              <button className="linkbtn ghlink" onClick={() => openUrl(pr.url)} title="Open on GitHub">
                #{pr.number}
              </button>
            </h2>
          </div>
          <span className="actions">
            {review !== undefined && (
              <span className="split">
                <Tip text={running ? REVIEWING : [blocked, needs].filter(Boolean).join(" ")} side="bottom">
                  <button className={review || busy ? undefined : "primary"} onClick={() => !blocked && generate()} aria-disabled={!!blocked}>
                    {review && !busy && <Icon name="refresh" />}
                    {running && (
                      <span className="spin" aria-hidden>
                        <svg viewBox="0 0 16 16">
                          <circle cx="8" cy="8" r="6" />
                        </svg>
                      </span>
                    )}
                    {queued ? "Cancel" : running ? "Stop" : review ? "Re-run" : "Generate review"}
                    {needs && <span className="attn" />}
                  </button>
                </Tip>
                <ReviewMenu
                  model={choice}
                  onModel={busy ? undefined : setChoice}
                  runs={runs}
                  shown={viewing ?? run?.id}
                  onPick={pickRun}
                  onDownload={shown && !running ? () => downloadLog(shown.run.id) : undefined}
                  onDelete={review && !busy ? () => setDeleting(true) : undefined}
                />
              </span>
            )}
            {viewing === null && <ApproveButton prId={pr.id} />}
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
      <DeleteReview
        prId={pr.id}
        open={deleting}
        onClose={() => setDeleting(false)}
        onDeleted={() => {
          setReview(null);
          setViewing(null);
          setRuns([]);
        }}
      />
      {error && <p role="alert">{error}</p>}
      {claudeDown && (
        <p className="notice" role="status">
          {claudeDown}
        </p>
      )}
      {choice?.warning && !queued && !running && (
        <p className="muted" role="status">
          {choice.warning}
        </p>
      )}
      {busy && (
        <p className={running ? "sr-only" : "muted"} role="status">
          {running ? REVIEWING : "Queued: it starts when the reviews ahead of it finish."}
        </p>
      )}
      {viewing !== null && (
        <div className="latest-bar" role="status">
          <span>Earlier version · {shown ? runLabel(shown.run) : "loading…"} · read-only</span>
          <button onClick={() => setViewing(null)}>Back to latest</button>
        </div>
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
            <div className="askbar" role="dialog" aria-label="Ask AI about the selected lines">
              <button
                className="primary"
                onClick={() => askLines()}
              >
                Ask AI about <code>{range}</code>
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
            <div className="ws-scroll">
              <div className="ws-bar">
                <span>
                  {plural(diff.files.length, "file")} · <span className="add">+{diff.additions}</span>{" "}
                  <span className="del">−{diff.deletions}</span> · {plural(diff.changes.length, "change")} ·{" "}
                  {diff.files.filter((f) => viewed.has(f.path)).length} of {diff.files.length} viewed
                </span>
                {diff.stripped.length > 0 && (
                  <details className="stripped disc-box disc">
                    <summary>
                      Hidden files <span className="n">{diff.stripped.length}</span>
                    </summary>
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
            </div>
          )}
        </>
      )}
    </div>
  );
}
