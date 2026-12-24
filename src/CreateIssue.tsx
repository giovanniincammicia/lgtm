import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { copyText } from "./Post";
import { toastWhile } from "./toast";
import { useCommands, type Command } from "./commands";

type IssueDraft = { id: number; finding: number; account: string; repo: string; title: string; body: string };

export type IssueBadge = { number: number; id: string; url: string };
export type CreatedIssue = { issue: IssueBadge; triage: { Ok: Launch } | { Err: string } | null };

export type Launch = { via: "desktop" | "terminal" | "orca" | "copy"; command: string };

/** Rejects when nothing opened, so the command left to run stays on screen as long as an error. */
export async function launched(what: string, l: Launch): Promise<string> {
  if (l.via === "desktop") return `${what} opened in the desktop app.`;
  if (l.via === "orca") return `${what} opened in Orca.`;
  if (l.via === "terminal") return `${what} opened in a terminal.`;
  throw await copyText(l.command).then(
    () => `${what} couldn't open here. Command copied: paste it in a terminal.`,
    () => `${what} couldn't open here. Run: ${l.command}`,
  );
}

export const openTriage = (repo: string, issue?: number) =>
  toastWhile("Opening triage…", invoke<Launch>("triage", { repo, issue }).then((l) => launched("Triage", l)));

/** Every edit is saved locally as made; Create sends only the stored draft, by its id. */
export function CreateIssueButton({
  finding,
  command,
  onCreated,
}: {
  finding: number;
  command: (verb: string, run: () => void) => Command;
  onCreated: (created: CreatedIssue) => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [draft, setDraft] = useState<IssueDraft | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);
  const saved = useRef<Promise<unknown>>(Promise.resolve());

  useEffect(() => {
    if (draft) dialog.current?.showModal();
  }, [draft !== null]);

  const open = () => {
    setError(null);
    invoke<IssueDraft>("issue_draft", { finding }).then(setDraft, (e) => setError(String(e)));
  };
  const close = () => {
    dialog.current?.close();
    setDraft(null);
  };
  const change = (d: IssueDraft) => {
    setDraft(d);
    saved.current = invoke("save_issue_draft", { draft: d.id, title: d.title, body: d.body }).catch((e) => setError(String(e)));
  };
  const create = async () => {
    if (!draft) return;
    setCreating(true);
    setError(null);
    await saved.current;
    invoke<CreatedIssue>("create_issue", { draft: draft.id })
      .then((created) => {
        close();
        onCreated(created);
      }, (e) => setError(String(e)))
      .finally(() => setCreating(false));
  };

  useCommands(() => [command("Create issue", open)]);

  const noTitle = draft != null && draft.title.trim() === "";
  return (
    <>
      <button onClick={open}>Create issue</button>
      {error && !draft && <span role="alert">{error}</span>}
      {draft && (
        <dialog ref={dialog} className="post" aria-label="Create issue" onClose={() => setDraft(null)}>
          <h3>Create an Issue in {draft.repo}</h3>
          <input aria-label="Issue title" value={draft.title} onChange={(e) => change({ ...draft, title: e.target.value })} />
          <textarea
            aria-label="Issue body"
            rows={8}
            value={draft.body}
            onChange={(e) => change({ ...draft, body: e.target.value })}
          />
          <p className="muted">GitHub receives the title and body above exactly as written.</p>
          {error && (
            <p role="alert" className="post-error">
              {error}
            </p>
          )}
          <div className="factions">
            <button className="primary" disabled={creating || noTitle} onClick={create}>
              {creating ? "Creating…" : `Create as ${draft.account}`}
            </button>
            <button onClick={close}>Close</button>
            {noTitle && <span className="muted">Write a title.</span>}
          </div>
        </dialog>
      )}
    </>
  );
}
