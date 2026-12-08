import { useEffect, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { OpenPr } from "./Workspace";

type StackLink = { number: number; url: string; pr: OpenPr | null };
type StackLine = { parent: StackLink | null; children: StackLink[] };
type Label = { name: string; color: string };
export type Issue = { number: number; title: string; state: string; url: string; repository: { nameWithOwner: string }; labels: { nodes: Label[] } };
export type Peek ={ number: number; title: string; state: string; url: string; labels: Label[]; assignees: string[]; body: string; more: boolean };

export const openUrl = (url: string) => invoke("open_url", { url }).catch(() => {});
/** The repo page on the PR's own host, so GitHub Enterprise links stay on it. */
export const repoUrl = (pr: { url: string; repository: { nameWithOwner: string } }) =>
  `${new URL(pr.url).origin}/${pr.repository.nameWithOwner}`;

/** "↑ #n / ↓ #m" above the title; Shift+K to the parent, Shift+J to the first child. */
export function StackNav({ prId, onOpen }: { prId: string; onOpen: (pr: OpenPr) => void }) {
  const [line, setLine] = useState<StackLine | null>(null);
  useEffect(() => {
    let live = true;
    setLine(null);
    invoke<StackLine>("pr_stack", { id: prId }).then(
      (l) => live && setLine(l),
      () => live && setLine(null),
    );
    return () => {
      live = false;
    };
  }, [prId]);

  // A PR outside the Inbox has no workspace here: it opens on GitHub.
  const go = (l: StackLink) => (l.pr ? onOpen(l.pr) : openUrl(l.url));
  const goRef = useRef({ line, go });
  goRef.current = { line, go };
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement | null;
      if (!e.shiftKey || e.metaKey || e.ctrlKey || e.altKey || t?.closest("input, textarea, [contenteditable]")) return;
      const { line, go } = goRef.current;
      const to = e.key === "K" ? line?.parent : e.key === "J" ? line?.children[0] : undefined;
      if (to) {
        e.preventDefault();
        go(to);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  if (!line || (!line.parent && line.children.length === 0)) return null;
  const item = (l: StackLink) => (
    <button
      key={l.url}
      className={l.pr ? "linkbtn" : "linkbtn ghost"}
      title={l.pr ? l.pr.title : "Not in your Inbox: opens on GitHub"}
      onClick={() => go(l)}
    >
      #{l.number}
    </button>
  );
  return (
    <nav className="stack-line muted" aria-label="Stack">
      {line.parent && (
        <span>
          ↑ {item(line.parent)} <kbd>⇧K</kbd>
        </span>
      )}
      {line.children.length > 0 && (
        <span>
          ↓ {line.children.map(item)} <kbd>⇧J</kbd>
        </span>
      )}
    </nav>
  );
}

/** "Closes #n · title" chips for the Issues the PR is meant to close, each with a peek. */
export function IssueChips({ prId, repo }: { prId: string; repo: string }) {
  const [issues, setIssues] = useState<Issue[]>([]);
  useEffect(() => {
    let live = true;
    setIssues([]);
    invoke<Issue[]>("linked_issues", { id: prId }).then(
      (i) => live && setIssues(i),
      () => live && setIssues([]),
    );
    return () => {
      live = false;
    };
  }, [prId]);
  return (
    <>
      {issues.map((i) => (
        <IssueChip key={i.url} prId={prId} issue={i} own={i.repository.nameWithOwner.toLowerCase() === repo.toLowerCase()} />
      ))}
    </>
  );
}

function IssueChip({ prId, issue, own }: { prId: string; issue: Issue; own: boolean }) {
  const repo = issue.repository.nameWithOwner;
  const ref_ = own ? `#${issue.number}` : `${repo}#${issue.number}`;
  return (
    <IssuePeek
      issue={issue}
      chip={`Closes ${ref_} · ${issue.title}`}
      refText={ref_}
      load={() => invoke<Peek>("issue_peek", { id: prId, repo, number: issue.number })}
    />
  );
}

/**
 * A chip that opens the Issue peek; `load` fetches the body on first open. `children` add
 * actions next to "Open on GitHub".
 */
export function IssuePeek({
  issue,
  chip,
  refText,
  load,
  children,
}: {
  issue: Issue;
  chip: string;
  refText: string;
  load: () => Promise<Peek>;
  children?: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  // undefined until the peek first opens: the body is fetched only then.
  const [peek, setPeek] = useState<Peek | null | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);
  const ref = useRef<HTMLSpanElement>(null);

  const toggle = () => {
    setOpen((o) => !o);
    if (peek === undefined) {
      setPeek(null);
      load().then(setPeek, (e) => setError(String(e)));
    }
  };

  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent | KeyboardEvent) => {
      if (e instanceof KeyboardEvent ? e.key === "Escape" : !ref.current?.contains(e.target as Node)) setOpen(false);
    };
    window.addEventListener("mousedown", close);
    window.addEventListener("keydown", close);
    return () => {
      window.removeEventListener("mousedown", close);
      window.removeEventListener("keydown", close);
    };
  }, [open]);

  return (
    <span className="issue" ref={ref}>
      <button className="issue-chip" aria-expanded={open} onClick={toggle}>
        {chip}
      </button>
      {open && (
        <div className="issue-peek" role="dialog" aria-label={`Issue ${refText}`}>
          <strong>{issue.title}</strong> <span className="muted">{refText}</span>
          <div className="peek-meta">
            <span className={issue.state === "OPEN" ? "state-open" : "state-closed"}>
              {issue.state === "OPEN" ? "Open" : "Closed"}
            </span>
            {issue.labels.nodes.map((l) => (
              <span key={l.name} className="label">
                <span className="swatch" style={{ background: `#${l.color}` }} />
                {l.name}
              </span>
            ))}
            {peek && <span className="muted">{peek.assignees.length ? peek.assignees.join(", ") : "No assignee"}</span>}
          </div>
          {error ? (
            <p role="alert">{error}</p>
          ) : peek ? (
            peek.body.trim() && <p className="peek-body">{peek.body + (peek.more ? "\n…" : "")}</p>
          ) : (
            <p className="muted" role="status">
              Loading…
            </p>
          )}
          <button className="linkbtn" onClick={() => openUrl(issue.url)}>
            Open on GitHub
          </button>
          {children}
        </div>
      )}
    </span>
  );
}
