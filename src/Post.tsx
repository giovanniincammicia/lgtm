import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useCommands } from "./commands";
import { Md } from "./Markdown";
import { SevChip, type Finding } from "./Tour";
import { Icon } from "./ui";

type Verdict = "COMMENT" | "APPROVE" | "REQUEST_CHANGES";

type DraftComment = {
  finding: number;
  title: string;
  severity: Finding["severity"];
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
  c.line == null ? " (whole file)" : `:${c.start_line != null ? `${c.start_line}–` : ""}${c.line}${c.side === "LEFT" ? " (old)" : ""}`;

function CommentRow({ c, onChange }: { c: DraftComment; onChange: (c: Partial<DraftComment>) => void }) {
  const [open, setOpen] = useState(false);
  /** The text before this edit, for Cancel; null when not editing. */
  const [before, setBefore] = useState<string | null>(null);
  const pencil = useRef<HTMLButtonElement>(null);
  const cut = c.path.lastIndexOf("/") + 1;
  const heading = `**${c.title}**\n\n`;
  const stop = () => {
    setBefore(null);
    pencil.current?.focus();
  };
  const cancel = () => {
    if (before != null) onChange({ text: before });
    stop();
  };
  return (
    <div role="listitem">
      <div className={c.ticked ? "post-row" : "post-row off"}>
        <input type="checkbox" aria-label={`Post: ${c.title}`} checked={c.ticked} onChange={(e) => onChange({ ticked: e.target.checked })} />
        <button
          className="post-title"
          aria-expanded={open}
          onClick={() => {
            setOpen(!open);
            setBefore(null);
          }}
        >
          <span className="post-what">
            <span className="ftitle">{c.title}</span>
            <code title={c.path}>
              <span>{c.path.slice(0, cut)}</span>
              <b>
                {c.path.slice(cut)}
                {lines(c)}
              </b>
            </code>
          </span>
          <SevChip f={c} />
        </button>
        <button
          ref={pencil}
          className="post-icon"
          aria-label={`Edit comment: ${c.title}`}
          title="Edit comment"
          onClick={() => {
            setOpen(true);
            setBefore(before ?? c.text);
          }}
        >
          <Icon name="pencil" />
        </button>
      </div>
      {open && (
        <div className="post-text">
          {before == null ? (
            <Md text={c.text.startsWith(heading) ? c.text.slice(heading.length) : c.text} />
          ) : (
            <>
              <textarea
                autoFocus
                aria-label={`Comment: ${c.title}`}
                rows={Math.min(14, c.text.split("\n").length + 2)}
                value={c.text}
                onChange={(e) => onChange({ text: e.target.value })}
                onKeyDown={(e) => {
                  if (e.key !== "Escape") return;
                  // Else Escape also closes the dialog.
                  e.preventDefault();
                  e.stopPropagation();
                  cancel();
                }}
              />
              <div className="factions">
                <button onClick={cancel}>Cancel</button>
                <button onClick={stop}>Done</button>
              </div>
            </>
          )}
        </div>
      )}
    </div>
  );
}

/** Every edit is saved locally as made; Post sends only the stored draft, by its id. */
export function PostButton({
  prId,
  onReveal,
  onPosted,
  onRerun,
}: {
  prId: string;
  /** Shows the pane the button and its dialog are in. */
  onReveal: () => void;
  onPosted: () => void;
  onRerun?: () => void;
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
    const edit = { verdict: d.verdict, comments: d.comments.map((c) => [c.finding, c.text, c.ticked]) };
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

  useCommands(() => [
    {
      group: "This PR",
      label: "Post all to GitHub…",
      words: "findings review request changes",
      run: () => {
        onReveal();
        open();
      },
    },
  ]);

  const ticked = draft?.comments.filter((c) => c.ticked) ?? [];
  const count = `${ticked.length} comment${ticked.length === 1 ? "" : "s"}`;
  const blocked =
    draft && draft.verdict !== "APPROVE" && ticked.length === 0
      ? "Tick a comment to post."
      : ticked.some((c) => c.text.trim() === "")
        ? "A ticked comment is empty: write it or untick it."
        : null;
  const action = {
    COMMENT: `Post ${count}`,
    APPROVE: ticked.length ? `Approve with ${count}` : "Approve",
    REQUEST_CHANGES: `Request changes with ${count}`,
  };
  return (
    <>
      <button onClick={open}>Post all to GitHub…</button>
      {error && !draft && <span role="alert">{error}</span>}
      {draft && (
        <dialog ref={dialog} className="post post-review" aria-label="Post to GitHub" onClose={() => setDraft(null)}>
          <header>
            <h3>Post a review</h3>
            <button className="post-icon" aria-label="Close" title="Close" onClick={close}>
              <Icon name="x" />
            </button>
          </header>
          <div className="post-body">
            {draft.head_moved && (
              <div className="post-warn" role="status">
                <p>
                  {draft.new_commits != null
                    ? `${draft.new_commits} new commit${draft.new_commits === 1 ? "" : "s"} since this review.`
                    : "The PR's head moved since this review."}{" "}
                  Posting goes against the reviewed commit.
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
            <div className="row">
              <div className="seg-tabs" role="radiogroup" aria-label="Verdict">
                {VERDICTS.map(([v, label]) => (
                  <label key={v}>
                    <input
                      type="radio"
                      name="verdict"
                      className="sr-only"
                      checked={draft.verdict === v}
                      disabled={draft.own_pr && v !== "COMMENT"}
                      onChange={() => change({ ...draft, verdict: v })}
                    />
                    {label}
                  </label>
                ))}
              </div>
              {draft.own_pr && <span className="muted">Your own PR: comment only.</span>}
            </div>
            <h4>
              Comments <span className="muted">{ticked.length} of {draft.comments.length}</span>
            </h4>
            {draft.comments.length === 0 ? (
              <p className="muted">No open Findings left to post.</p>
            ) : (
              <div role="list" className="post-list disc-box">
                {draft.comments.map((c, i) => (
                  <CommentRow key={c.finding} c={c} onChange={(x) => comment(i, x)} />
                ))}
              </div>
            )}
          </div>
          <footer>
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
            <div className="post-send">
              <span className="muted" role="status">
                {blocked ?? (
                  <>
                    As {draft.account}, on commit <code>{draft.commit.slice(0, 7)}</code>
                  </>
                )}
              </span>
              <button className="primary" disabled={posting || blocked != null} onClick={post}>
                {posting ? "Posting…" : action[draft.verdict]}
              </button>
            </div>
          </footer>
        </dialog>
      )}
    </>
  );
}

type CommentDraft = { id: number; account: string; commit: string; body: string };

/** Call from the click handler; the hidden-textarea copy covers webviews without the async clipboard. */
export async function copyText(text: string) {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    const focused = document.activeElement as HTMLElement | null;
    const t = document.createElement("textarea");
    t.value = text;
    // Beside the focused button: a popover or dialog loses its focus handling when focus leaves it.
    (focused?.parentElement ?? document.body).appendChild(t);
    t.select();
    const ok = document.execCommand("copy");
    t.remove();
    focused?.focus();
    if (!ok) throw new Error("The clipboard refused the copy.");
  }
}

/** Every edit is saved locally as made; Post sends only the stored draft, by its id. */
export function CommentPreview({
  prId,
  finding,
  onClose,
  onPosted,
}: {
  prId: string;
  finding: number;
  onClose: () => void;
  onPosted: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [draft, setDraft] = useState<CommentDraft | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [posting, setPosting] = useState(false);
  const saved = useRef<Promise<unknown>>(Promise.resolve());

  useEffect(() => {
    invoke<CommentDraft>("comment_draft", { id: prId, finding }).then(setDraft, (e) => setError(String(e)));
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

  return (
    <dialog ref={dialog} className="post" aria-label="Post as comment" onClose={onClose}>
      <h3>Post as one PR comment</h3>
      {draft && (
        <>
          <textarea aria-label="Comment" rows={16} value={draft.body} onChange={(e) => edit(e.target.value)} />
          <p className="muted">
            GitHub receives this text exactly, as one comment on the PR's conversation. The Finding gets the Posted badge;
            links point at commit <code>{draft.commit.slice(0, 7)}</code>.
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

  useCommands(() => (done || !account ? [] : [{ group: "This PR", label: "Approve", run: () => setAsking(true) }]));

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
      <button onClick={() => setAsking(true)}>Approve</button>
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
