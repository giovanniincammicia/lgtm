import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type IssueDraft = { id: number; finding: number; account: string; repo: string; title: string; body: string };

export type IssueBadge = { number: number; id: string; url: string };
/** A created Issue, and Triage opened on it or why it could not open; null when the setting says do nothing. */
export type CreatedIssue = { issue: IssueBadge; triage: { Ok: Launch } | { Err: string } | null };

/** How Triage opened; with "copy" nothing could open on this system and the user runs `command`. */
export type Launch = { via: "desktop" | "terminal" | "copy"; command: string };

/** Where a Triage launch opened, as a phrase. With "copy" the command goes on the clipboard. */
export function launched(l: Launch): Promise<string> {
  if (l.via === "desktop") return Promise.resolve("opened in the desktop app.");
  if (l.via === "terminal") return Promise.resolve("opened in a terminal.");
  return navigator.clipboard.writeText(l.command).then(
    () => "couldn't open here. Command copied: paste it in a terminal.",
    () => `couldn't open here. Run: ${l.command}`,
  );
}

/**
 * "Create issue": the preview of a Finding's stored Issue draft. Every change is saved
 * locally as it is made; Create sends only the stored draft, by its id.
 */
export function CreateIssueButton({ finding, onCreated }: { finding: number; onCreated: (created: CreatedIssue) => void }) {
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
