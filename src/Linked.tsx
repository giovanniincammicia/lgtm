import { useEffect, useRef, useState, type ReactNode } from "react";
import { Popover } from "@base-ui/react/popover";
import { invoke } from "@tauri-apps/api/core";
import type { OpenPr } from "./Workspace";
import { Tip } from "./ui";
import { useCommands, type Command } from "./commands";

type StackLink = { number: number; url: string; pr: OpenPr | null };
type StackLine = { parent: StackLink | null; children: StackLink[] };
type Label = { name: string; color: string };
export type Issue = { number: number; title: string; state: string; url: string; repository: { nameWithOwner: string }; labels: { nodes: Label[] } };
export type Peek ={ number: number; title: string; state: string; url: string; labels: Label[]; assignees: string[]; body: string; more: boolean };

export const openUrl = (url: string) => invoke("open_url", { url }).catch(() => {});
/** On the PR's own host, so GitHub Enterprise links stay on it. */
export const repoUrl = (pr: { url: string; repository: { nameWithOwner: string } }) =>
  `${new URL(pr.url).origin}/${pr.repository.nameWithOwner}`;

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

  useCommands(() => {
    const to = (what: string, l: StackLink, keys?: string): Command => ({
      id: l.url,
      group: "This PR",
      label: `Go to stack ${what} #${l.number}`,
      detail: l.pr ? l.pr.title : "Not in your Inbox: opens on GitHub",
      keys,
      run: () => go(l),
    });
    return [...(line?.parent ? [to("parent", line.parent, "⇧K")] : []), ...(line?.children ?? []).map((l, i) => to("child", l, i ? undefined : "⇧J"))];
  });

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

/** `card`: the trigger is a card's title, cut at two lines with the full title in a tooltip, instead of a chip. */
export function IssuePeek({
  issue,
  chip,
  card,
  startOpen = false,
  refText,
  load,
  children,
}: {
  issue: Omit<Issue, "state"> & { state?: string };
  chip: string;
  card?: boolean;
  startOpen?: boolean;
  refText: string;
  load: () => Promise<Peek>;
  children?: ReactNode;
}) {
  const [peek, setPeek] = useState<Peek | null | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);

  const [open, setOpen] = useState(startOpen);
  const trigger = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!open || peek !== undefined) return;
    setPeek(null);
    load().then(setPeek, (e) => setError(String(e)));
  }, [open]);
  useEffect(() => {
    if (startOpen) trigger.current?.scrollIntoView({ block: "center", inline: "nearest" });
  }, []);
  // An Issue on a card is already in the bar, among every Project's Issues.
  useCommands(() =>
    card ? [] : [{ id: issue.url, group: "This PR", label: `Linked Issue ${refText}`, detail: issue.title, run: () => setOpen(true) }],
  );

  return (
    <Popover.Root open={open} onOpenChange={setOpen}>
      {card ? (
        <Tip text={chip}>
          <Popover.Trigger ref={trigger} className="pr-title linkbtn" aria-label={chip}>
            <span>{chip}</span>
          </Popover.Trigger>
        </Tip>
      ) : (
        <Popover.Trigger ref={trigger} className="issue-chip">{chip}</Popover.Trigger>
      )}
      <Popover.Portal>
        <Popover.Positioner className="menu-pos" align="start" sideOffset={4}>
          <Popover.Popup className="issue-peek" aria-label={`Issue ${refText}`}>
            <strong>{issue.title}</strong> <span className="muted">{refText}</span>
            <div className="peek-meta">
              {issue.state && (
                <span className={issue.state === "OPEN" ? "state-open" : "state-closed"}>{issue.state === "OPEN" ? "Open" : "Closed"}</span>
              )}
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
            <div className="peek-foot">
              {children}
              <button className="linkbtn" onClick={() => openUrl(issue.url)}>
                Open on GitHub
              </button>
            </div>
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}
