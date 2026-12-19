import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type Verdict = "COMMENT" | "APPROVE" | "REQUEST_CHANGES";

type DraftComment = {
  finding: number;
  title: string;
  path: string;
  side: "LEFT" | "RIGHT" | null;
  start_line: number | null;
  line: number | null;
  text: string;
  ticked: boolean;
};

type PostDraft = {
  id: number;
  account: string;
  commit: string;
  own_pr: boolean;
  verdict: Verdict;
  body: string;
  comments: DraftComment[];
  head_moved: boolean;
  new_commits: number | null;
  pending_review: string | null;
};

const VERDICTS: [Verdict, string][] = [
  ["COMMENT", "Comment"],
  ["APPROVE", "Approve"],
  ["REQUEST_CHANGES", "Request changes"],
];

const lines = (c: DraftComment) =>
  c.line == null
    ? `${c.path} (file)`
    : `${c.path}:${c.start_line != null ? `${c.start_line}–` : ""}${c.line}${c.side === "LEFT" ? " (old)" : ""}`;

/** Every edit is saved locally as made; Post sends only the stored draft, by its id. */
export function PostButton({
  prId,
  onPosted,
  onRerun,
  label = "Post to GitHub…",
}: {
  prId: string;
  onPosted: () => void;
  onRerun?: () => void;
  label?: string;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [draft, setDraft] = useState<PostDraft | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [posting, setPosting] = useState(false);
  const saved = useRef<Promise<unknown>>(Promise.resolve());

  useEffect(() => {
    if (draft) dialog.current?.showModal();
  }, [draft !== null]);

  const open = () => {
    setError(null);
    invoke<PostDraft>("post_draft", { id: prId }).then(setDraft, (e) => setError(String(e)));
  };
  const close = () => {
    dialog.current?.close();
    setDraft(null);
  };

  const change = (d: PostDraft) => {
    setDraft(d);
    const edit = { verdict: d.verdict, body: d.body, comments: d.comments.map((c) => [c.finding, c.text, c.ticked]) };
    saved.current = invoke("save_post_draft", { draft: d.id, edit }).catch((e) => setError(String(e)));
  };
  const comment = (i: number, c: Partial<DraftComment>) =>
    draft && change({ ...draft, comments: draft.comments.map((x, j) => (j === i ? { ...x, ...c } : x)) });

  const post = async () => {
    if (!draft) return;
    setPosting(true);
    setError(null);
    await saved.current;
    invoke<string>("post_review", { draft: draft.id })
      .then(() => {
        close();
        onPosted();
      }, (e) => {
        setError(String(e));
        // A failed post may have left a pending review: the reloaded draft reports it.
        invoke<PostDraft>("post_draft", { id: prId }).then(setDraft, () => {});
      })
      .finally(() => setPosting(false));
  };
  const deletePending = () => {
    if (!draft) return;
    setPosting(true);
    setError(null);
    invoke("delete_pending_review", { draft: draft.id })
      .then(() => setDraft({ ...draft, pending_review: null }), (e) => setError(String(e)))
      .finally(() => setPosting(false));
  };

  const ticked = draft?.comments.filter((c) => c.ticked) ?? [];
  const needsBody = draft != null && draft.verdict !== "APPROVE" && draft.body.trim() === "" && ticked.length === 0;
  return (
    <>
      <button onClick={open}>{label}</button>
      {error && !draft && <span role="alert">{error}</span>}
      {draft && (
        <dialog ref={dialog} className="post" aria-label="Post to GitHub" onClose={() => setDraft(null)}>
          <h3>Post a review</h3>
          {draft.head_moved && (
            <div className="post-warn" role="status">
              <p>
                {draft.new_commits != null
                  ? `${draft.new_commits} new commit${draft.new_commits === 1 ? "" : "s"} since this review.`
                  : "The PR's head moved since this review."}{" "}
                Posting goes against the reviewed commit <code>{draft.commit.slice(0, 7)}</code>.
              </p>
              {onRerun && (
                <button
                  onClick={() => {
                    close();
                    onRerun();
                  }}
                >
                  Cancel and re-run
                </button>
              )}
            </div>
          )}
          <fieldset className="verdict">
            <legend>Verdict</legend>
            {VERDICTS.map(([v, label]) => (
              <label key={v}>
                <input
                  type="radio"
                  name="verdict"
                  checked={draft.verdict === v}
                  disabled={draft.own_pr && v !== "COMMENT"}
                  onChange={() => change({ ...draft, verdict: v })}
                />{" "}
                {label}
              </label>
            ))}
            {draft.own_pr && <span className="muted">Your own PR: comment only.</span>}
          </fieldset>
          <textarea
            aria-label="Review body"
            placeholder="Optional summary (the comments below are posted as they are)"
            rows={3}
            value={draft.body}
            onChange={(e) => change({ ...draft, body: e.target.value })}
          />
          <h4>
            Comments <span className="muted">({ticked.length} of {draft.comments.length})</span>
          </h4>
          {draft.comments.length === 0 && <p className="muted">No open Findings left to post.</p>}
          <ul className="post-list">
            {draft.comments.map((c, i) => (
              <li key={c.finding}>
                <label>
                  <input type="checkbox" checked={c.ticked} onChange={(e) => comment(i, { ticked: e.target.checked })} />{" "}
                  <code>{lines(c)}</code> {c.title}
                </label>
                {c.ticked && (
                  <textarea
                    aria-label={`Comment on ${lines(c)}`}
                    rows={3}
                    value={c.text}
                    onChange={(e) => comment(i, { text: e.target.value })}
                  />
                )}
              </li>
            ))}
          </ul>
          <p className="muted">
            GitHub receives: {VERDICTS.find(([v]) => v === draft.verdict)?.[1]}, the body above, and {ticked.length}{" "}
            comment{ticked.length === 1 ? "" : "s"} (inline or on a whole file) exactly as written, on commit <code>{draft.commit.slice(0, 7)}</code>.
          </p>
          {error && (
            <p role="alert" className="post-error">
              {error}
            </p>
          )}
          {draft.pending_review && (
            <div className="post-warn" role="status">
              <p>An earlier post from this app left a pending review on GitHub. Delete it to post again.</p>
              <button disabled={posting} onClick={deletePending}>
                Delete pending review
              </button>
            </div>
          )}
          <div className="factions">
            <button className="primary" disabled={posting || needsBody} onClick={post}>
              {posting ? "Posting…" : `Post as ${draft.account}`}
            </button>
            <button onClick={close}>Close</button>
            {needsBody && <span className="muted">Write a body or tick a comment to comment or request changes.</span>}
          </div>
        </dialog>
      )}
    </>
  );
}

type CommentDraft = { id: number; account: string; commit: string; body: string; findings: number[] };

/** Call from the click handler; the hidden-textarea copy covers webviews without the async clipboard. */
export async function copyText(text: string) {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    const t = document.createElement("textarea");
    t.value = text;
    document.body.appendChild(t);
    t.select();
    const ok = document.execCommand("copy");
    t.remove();
    if (!ok) throw new Error("The clipboard refused the copy.");
  }
}

export const copyMarkdown = (prId: string, finding?: number) =>
  invoke<string>("review_markdown", { id: prId, finding: finding ?? null })
    .then(copyText)
    .then(
      () => null,
      (e) => String(e),
    );

export function CopyMarkdownButton({ prId }: { prId: string }) {
  const [note, setNote] = useState<string | null>(null);
  return (
    <>
      <button onClick={() => copyMarkdown(prId).then((e) => setNote(e ?? "Copied."))}>Copy Markdown</button>
      {note && <span role="status">{note}</span>}
    </>
  );
}

/** Every edit is saved locally as made; Post sends only the stored draft, by its id. */
export function CommentPreview({
  prId,
  finding,
  onClose,
  onPosted,
}: {
  prId: string;
  finding?: number;
  onClose: () => void;
  onPosted: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [draft, setDraft] = useState<CommentDraft | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [posting, setPosting] = useState(false);
  const saved = useRef<Promise<unknown>>(Promise.resolve());

  useEffect(() => {
    invoke<CommentDraft>("comment_draft", { id: prId, finding: finding ?? null }).then(setDraft, (e) => setError(String(e)));
  }, [prId, finding]);
  useEffect(() => {
    dialog.current?.showModal();
  }, []);

  const edit = (body: string) => {
    if (!draft) return;
    setDraft({ ...draft, body });
    saved.current = invoke("save_comment_draft", { draft: draft.id, body }).catch((e) => setError(String(e)));
  };
  const post = async () => {
    if (!draft) return;
    setPosting(true);
    setError(null);
    await saved.current;
    invoke<string>("post_comment", { draft: draft.id })
      .then(() => {
        dialog.current?.close();
        onPosted();
      }, (e) => setError(String(e)))
      .finally(() => setPosting(false));
  };

  const n = draft?.findings.length ?? 0;
  return (
    <dialog ref={dialog} className="post" aria-label="Post as comment" onClose={onClose}>
      <h3>Post as one PR comment</h3>
      {draft && (
        <>
          <textarea aria-label="Comment" rows={16} value={draft.body} onChange={(e) => edit(e.target.value)} />
          <p className="muted">
            GitHub receives this text exactly, as one comment on the PR's conversation. {n} Finding{n === 1 ? "" : "s"}{" "}
            {n === 1 ? "gets" : "get"} the Posted badge; links point at commit <code>{draft.commit.slice(0, 7)}</code>.
          </p>
        </>
      )}
      {error && (
        <p role="alert" className="post-error">
          {error}
        </p>
      )}
      <div className="factions">
        {draft && (
          <button className="primary" disabled={posting || draft.body.trim() === ""} onClick={post}>
            {posting ? "Posting…" : `Post as ${draft.account}`}
          </button>
        )}
        <button onClick={() => dialog.current?.close()}>Close</button>
      </div>
    </dialog>
  );
}

export function CommentButton({ prId, onPosted }: { prId: string; onPosted: () => void }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button onClick={() => setOpen(true)}>Post as comment…</button>
      {open && <CommentPreview prId={prId} onClose={() => setOpen(false)} onPosted={onPosted} />}
    </>
  );
}

/** Hidden on my own PR and once the poll sees my approval; writes only from the confirm dialog. */
export function ApproveButton({ prId }: { prId: string }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [account, setAccount] = useState<string | null>(null);
  const [asking, setAsking] = useState(false);
  const [body, setBody] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const [done, setDone] = useState(false);

  useEffect(() => {
    invoke<string | null>("approve_account", { id: prId }).then(setAccount, () => setAccount(null));
  }, [prId]);
  useEffect(() => {
    if (asking) dialog.current?.showModal();
  }, [asking]);

  if (done) return <span className="muted">Approved</span>;
  if (!account) return null;
  const approve = () => {
    setSending(true);
    setError(null);
    invoke<string>("approve", { id: prId, body: body.trim() || null })
      .then(() => {
        dialog.current?.close();
        setDone(true);
      }, (e) => setError(String(e)))
      .finally(() => setSending(false));
  };
  return (
    <>
      <button onClick={() => setAsking(true)}>Approve…</button>
      {asking && (
        <dialog ref={dialog} className="post" aria-label="Approve this PR" onClose={() => setAsking(false)}>
          <h3>Approve this PR on GitHub?</h3>
          <textarea aria-label="Comment (optional)" placeholder="Comment (optional)" rows={4} value={body} onChange={(e) => setBody(e.target.value)} />
          <p className="muted">
            GitHub receives an approving review from {account} on the commit the Inbox last saw. The app cannot undo it.
          </p>
          {error && (
            <p role="alert" className="post-error">
              {error}
            </p>
          )}
          <div className="factions">
            <button className="primary" disabled={sending} onClick={approve}>
              {sending ? "Approving…" : `Approve as ${account}`}
            </button>
            <button autoFocus onClick={() => dialog.current?.close()}>
              Cancel
            </button>
          </div>
        </dialog>
      )}
    </>
  );
}
