import { useContext, useEffect, useRef, useState, type FormEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { FindingCard, SEVERITY, SevChip, type Finding, type Review } from "./Tour";
import { CommentPreview, PostButton, copyMarkdown } from "./Post";
import { CreateIssueButton, launched } from "./CreateIssue";
import { AskContext, ChatPane } from "./Chat";

// A function, not a constant: Tour and Findings import each other, so SEVERITY isn't set at load.
const severityOptions = () =>
  Object.entries(SEVERITY).map(([value, label]) => (
    <option key={value} value={value}>
      {label}
    </option>
  ));

const CATEGORIES = [
  "correctness",
  "security",
  "breaking_change",
  "error_handling",
  "data_integrity",
  "performance",
  "tests",
  "maintainability",
];

const words = (s: string) => s.replace(/_/g, " ");

type Filter = {
  kind: string;
  severity: string;
  category: string;
  /** "page" follows the tour's page; "all" or a Section id pins it. */
  section: string;
  /** "any" lists open Findings with Ignored/Resolved collapsed below. */
  state: "any" | "open" | "ignored";
};

const NO_FILTER: Filter = { kind: "", severity: "", category: "", section: "page", state: "any" };

/**
 * The right pane: Findings ⇄ Chat. Findings lists the current page's (all on the Overview)
 * and collapses Ignored/Resolved ones.
 */
export function FindingsPane({
  prId,
  review,
  page,
  mustOnly = 0,
  onChanged,
  readOnly = false,
}: {
  prId: string;
  review: Review;
  page: string;
  /** Bumped to filter the list to open must-fix Findings ("and N more" on the Overview). */
  mustOnly?: number;
  onChanged: () => void;
  /** An earlier Run: Findings show without actions. */
  readOnly?: boolean;
}) {
  const [tab, setTab] = useState<"findings" | "chat">("findings");
  const { asked } = useContext(AskContext);
  // An Ask anywhere in the workspace opens its Thread here.
  useEffect(() => {
    if (asked) setTab("chat");
  }, [asked]);
  const [filtering, setFiltering] = useState(false);
  const [filter, setFilter] = useState<Filter>(NO_FILTER);
  const [adding, setAdding] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!mustOnly) return;
    setTab("findings");
    setFiltering(true);
    setFilter({ ...NO_FILTER, severity: "must_fix", section: "all", state: "open" });
  }, [mustOnly]);

  // Which posted threads are resolved on GitHub, read live (others resolve them there).
  const [ghResolved, setGhResolved] = useState<Set<string>>(new Set());
  const anyPosted = review.findings.some((f) => f.posted);
  useEffect(() => {
    if (readOnly || !anyPosted) return;
    const load = () => invoke<string[]>("resolved_on_github", { id: prId }).then((ids) => setGhResolved(new Set(ids)), () => {});
    load();
    window.addEventListener("focus", load);
    return () => window.removeEventListener("focus", load);
  }, [prId, readOnly, anyPosted]);

  // j/k move focus between the Findings on screen.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey || (e.key !== "j" && e.key !== "k")) return;
      if ((e.target as HTMLElement).closest?.("input, textarea, select, [contenteditable]")) return;
      const cards = [...(list.current?.querySelectorAll<HTMLElement>(".ffold > summary") ?? [])].filter((c) => c.offsetParent !== null);
      if (cards.length === 0) return;
      const at = cards.indexOf(document.activeElement as HTMLElement);
      const next = at < 0 ? 0 : Math.max(0, Math.min(cards.length - 1, at + (e.key === "j" ? 1 : -1)));
      cards[next].focus();
      cards[next].scrollIntoView({ block: "nearest" });
      e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const act = (p: Promise<unknown>) => p.then(onChanged, (e) => setError(String(e)));
  const section = filter.section === "page" ? page : filter.section;
  const pool = review.findings.filter(
    (f) =>
      (section === "overview" || section === "all" || f.section === section) &&
      (!filter.kind || f.kind === filter.kind) &&
      (!filter.severity || f.severity === filter.severity) &&
      (!filter.category || f.category === filter.category),
  );
  const live = pool.filter((f) => f.state === "open" && !f.resolved);
  const resolved = pool.filter((f) => f.state === "open" && f.resolved);
  const ignored = pool.filter((f) => f.state === "ignored");
  const sectionTitle = review.sections.find((s) => s.id === section)?.title;

  // Title only until clicked: the summary carries what to scan for, the card the rest.
  const card = (f: Finding) => (
    <details key={f.id} className={`ffold ${f.kind}`}>
      <summary>
        <SevChip f={f} />
        <span className="ftitle">{f.title}</span>
        {f.posted && (
          <span className="tag posted" title={`Posted on ${f.posted.commit.slice(0, 7)}`}>
            {f.posted.id && ghResolved.has(f.posted.id) ? "✓ On GitHub · resolved" : "✓ On GitHub"}
          </span>
        )}
        {f.resolved && <span className="tag">fixed</span>}
      </summary>
      {readOnly ? <FindingCard f={f} noHead /> : <PaneCard prId={prId} f={f} act={act} />}
    </details>
  );
  const set = (k: keyof Filter) => (e: { target: { value: string } }) => setFilter({ ...filter, [k]: e.target.value });

  return (
    <aside className="fpane" aria-label="Findings and chat">
      <div className="tabs" role="tablist">
        <button role="tab" aria-selected={tab === "findings"} onClick={() => setTab("findings")}>
          Findings
        </button>
        <button role="tab" aria-selected={tab === "chat"} onClick={() => setTab("chat")}>
          Chat
        </button>
        <span className="grow" />
        {tab === "findings" && (
          <button aria-pressed={filtering} onClick={() => setFiltering(!filtering)}>
            Filter
          </button>
        )}
      </div>
      {tab === "chat" ? (
        <ChatPane prId={prId} asked={asked} onReviewChanged={onChanged} />
      ) : (
        <div className="fscroll" ref={list}>
          {error && <p role="alert">{error}</p>}
          {filtering && (
            <div className="filters">
              <select aria-label="Kind" value={filter.kind} onChange={set("kind")}>
                <option value="">kind: any</option>
                <option value="problem">problem</option>
                <option value="improvement">improvement</option>
              </select>
              <select aria-label="Severity" value={filter.severity} onChange={set("severity")}>
                <option value="">severity: any</option>
                {severityOptions()}
              </select>
              <select aria-label="Category" value={filter.category} onChange={set("category")}>
                <option value="">category: any</option>
                {CATEGORIES.map((c) => (
                  <option key={c} value={c}>
                    {words(c)}
                  </option>
                ))}
              </select>
              <select aria-label="Section" value={filter.section} onChange={set("section")}>
                <option value="page">Section: this page</option>
                <option value="all">Section: all</option>
                {review.sections.map((s) => (
                  <option key={s.id} value={s.id}>
                    {s.title}
                  </option>
                ))}
              </select>
              <select aria-label="Finding state" value={filter.state} onChange={set("state")}>
                <option value="any">state: any</option>
                <option value="open">Open</option>
                <option value="ignored">Ignored</option>
              </select>
              {filter !== NO_FILTER && (
                <button className="linkbtn" onClick={() => setFilter(NO_FILTER)}>
                  Clear
                </button>
              )}
            </div>
          )}
          <div className="fbar muted">
            <span className="ell">{sectionTitle ?? "All findings"}</span>
            <span className="grow" />
            {!readOnly && <PostButton prId={prId} label="Post all to GitHub…" onPosted={onChanged} />}
          </div>
          {filter.state !== "ignored" && live.map(card)}
          {filter.state !== "ignored" && live.length === 0 && <p className="muted pad">No open Findings here.</p>}
          {filter.state === "any" && resolved.length > 0 && (
            <details>
              <summary>Resolved ({resolved.length})</summary>
              {resolved.map(card)}
            </details>
          )}
          {filter.state !== "open" && ignored.length > 0 && (
            <details open={filter.state === "ignored"}>
              <summary>Ignored ({ignored.length})</summary>
              {ignored.map(card)}
            </details>
          )}
          {readOnly ? null : adding ? (
            <ManualForm
              prId={prId}
              review={review}
              section={section}
              onDone={() => {
                setAdding(false);
                onChanged();
              }}
              onCancel={() => setAdding(false)}
            />
          ) : (
            <button className="add-finding" onClick={() => setAdding(true)}>
              + Add finding
            </button>
          )}
        </div>
      )}
    </aside>
  );
}

/** A card in the pane, with the actions that exist so far. */
function PaneCard({ prId, f, act }: { prId: string; f: Finding; act: (p: Promise<unknown>) => void }) {
  const [editing, setEditing] = useState(false);
  const [commenting, setCommenting] = useState(false);
  // How Triage opened on the Issue just created from this card, or why it could not.
  const [triage, setTriage] = useState<string | null>(null);
  const menu = useRef<HTMLDetailsElement>(null);
  const { ask } = useContext(AskContext);
  const item = (label: string, run: () => void) => (
    <button
      className="linkbtn"
      onClick={() => {
        menu.current?.removeAttribute("open");
        run();
      }}
    >
      {label}
    </button>
  );
  if (editing)
    return (
      <EditForm
        f={f}
        onSave={(edit) => act(invoke("edit_finding", { finding: f.id, edit }).then(() => setEditing(false)))}
        onCancel={() => setEditing(false)}
      />
    );
  const ignore = () => act(invoke(f.state === "ignored" ? "reopen_finding" : "ignore_finding", { finding: f.id }));
  return (
    <FindingCard f={f} noHead>
      <div className="factions">
        {!f.issue && (
          <CreateIssueButton
            finding={f.id}
            onCreated={({ issue, triage: t }) => {
              if (!t) setTriage(null);
              else if ("Ok" in t) launched(t.Ok).then((s) => setTriage(`Triage on #${issue.number} ${s}`));
              else setTriage(`Triage did not open: ${t.Err}`);
              act(Promise.resolve());
            }}
          />
        )}
        {ask && <button onClick={() => ask("finding", String(f.id))}>Ask</button>}
        <button onClick={ignore}>{f.state === "ignored" ? "Reopen" : "Ignore"}</button>
        <details className="rowmenu" ref={menu}>
          <summary aria-label="More actions">⋯</summary>
          <div className="menu">
            {!f.posted && item("Post as comment…", () => setCommenting(true))}
            {item("Copy Markdown", () => act(copyMarkdown(prId, f.id).then((e) => e && Promise.reject(e))))}
            {item("Edit", () => setEditing(true))}
            {f.posted && item("Remove badge", () => act(invoke("remove_posted_badge", { finding: f.id })))}
          </div>
        </details>
        {triage && (
          <span className="muted" role="status">
            {triage}
          </span>
        )}
      </div>
      {commenting && (
        <CommentPreview prId={prId} finding={f.id} onClose={() => setCommenting(false)} onPosted={() => act(Promise.resolve())} />
      )}
    </FindingCard>
  );
}

type Edit = { kind: string; severity: string | null; title: string; why: string };

/** Kind, severity, title and why: the parts of a Finding the user writes. */
function TextFields({ v, set }: { v: Edit; set: (v: Edit) => void }) {
  return (
    <>
      <div className="frow">
        <select
          aria-label="Kind"
          value={v.kind}
          onChange={(e) =>
            set({ ...v, kind: e.target.value, severity: e.target.value === "problem" ? (v.severity ?? "should_fix") : null })
          }
        >
          <option value="problem">Problem</option>
          <option value="improvement">Improvement</option>
        </select>
        {v.kind === "problem" && (
          <select aria-label="Severity" value={v.severity ?? "should_fix"} onChange={(e) => set({ ...v, severity: e.target.value })}>
            {severityOptions()}
          </select>
        )}
      </div>
      <input aria-label="Title" placeholder="Title" required value={v.title} onChange={(e) => set({ ...v, title: e.target.value })} />
      <textarea
        aria-label="Why"
        placeholder="Why it matters"
        required
        rows={4}
        value={v.why}
        onChange={(e) => set({ ...v, why: e.target.value })}
      />
    </>
  );
}

function EditForm({ f, onSave, onCancel }: { f: Finding; onSave: (e: Edit) => void; onCancel: () => void }) {
  const [v, setV] = useState<Edit>({ kind: f.kind, severity: f.severity, title: f.title, why: f.why });
  const submit = (e: FormEvent) => {
    e.preventDefault();
    onSave(v);
  };
  return (
    <form className="fcard fform" onSubmit={submit} aria-label="Edit finding">
      <TextFields v={v} set={setV} />
      <div className="factions">
        <button className="primary">Save</button>
        <button type="button" onClick={onCancel}>
          Cancel
        </button>
      </div>
    </form>
  );
}

/** A manual Finding on a file of the Review's diff, whole or on a line range. */
function ManualForm({
  prId,
  review,
  section,
  onDone,
  onCancel,
}: {
  prId: string;
  review: Review;
  section: string;
  onDone: () => void;
  onCancel: () => void;
}) {
  const here = review.sections.find((s) => s.id === section);
  const all = [...review.sections.flatMap((s) => s.changes), ...review.unexplained].map((c) => c.file);
  const files = [...new Set([...(here?.changes.map((c) => c.file) ?? []), ...all])];
  const [v, setV] = useState<Edit>({ kind: "problem", severity: "should_fix", title: "", why: "" });
  const [file, setFile] = useState(files[0] ?? "");
  const [category, setCategory] = useState("correctness");
  const [side, setSide] = useState<"" | "new" | "old">("new");
  const [start, setStart] = useState("");
  const [end, setEnd] = useState("");
  const [error, setError] = useState<string | null>(null);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    const lines = side !== "" && start !== "";
    const finding = {
      ...v,
      category,
      anchor: {
        file,
        side: lines ? side : null,
        start_line: lines ? Number(start) : null,
        end_line: lines ? Number(end || start) : null,
      },
    };
    invoke<number>("add_finding", { id: prId, finding }).then(onDone, (e) => setError(String(e)));
  };

  return (
    <form className="fcard fform" onSubmit={submit} aria-label="Add finding">
      <select aria-label="File" value={file} onChange={(e) => setFile(e.target.value)}>
        {files.map((f) => (
          <option key={f}>{f}</option>
        ))}
      </select>
      <div className="frow">
        <select aria-label="Side" value={side} onChange={(e) => setSide(e.target.value as typeof side)}>
          <option value="">Whole file</option>
          <option value="new">New lines</option>
          <option value="old">Old lines</option>
        </select>
        {side !== "" && (
          <>
            <input aria-label="From line" type="number" min={1} className="narrow" value={start} onChange={(e) => setStart(e.target.value)} />
            <span>–</span>
            <input aria-label="To line" type="number" min={1} className="narrow" value={end} onChange={(e) => setEnd(e.target.value)} />
          </>
        )}
      </div>
      <TextFields v={v} set={setV} />
      <select aria-label="Category" value={category} onChange={(e) => setCategory(e.target.value)}>
        {CATEGORIES.map((c) => (
          <option key={c} value={c}>
            {words(c)}
          </option>
        ))}
      </select>
      {error && <p role="alert">{error}</p>}
      <div className="factions">
        <button className="primary">Add</button>
        <button type="button" onClick={onCancel}>
          Cancel
        </button>
      </div>
    </form>
  );
}
