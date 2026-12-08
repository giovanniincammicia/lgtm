import { createContext, useCallback, useEffect, useRef, useState, type FormEvent, type KeyboardEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Md } from "./Markdown";
import { ModelPicker, type ModelChoice } from "./RunPanel";
import { Hint } from "./Hints";
import { useClaudeDown } from "./Doctor";

type Tokens = { input_tokens: number; output_tokens: number; cache_creation_input_tokens: number; cache_read_input_tokens: number };
type Thread = {
  id: number;
  kind: string;
  item: string | null;
  model: string;
  model_id: string | null;
  effort: string | null;
  tokens: Tokens | null;
  cost_estimate_usd: number | null;
  started: boolean;
  running: boolean;
  label: string;
  run: number | null;
  earlier: boolean;
  resolved: boolean;
  new_commits: number;
};
type Message = { id: number; role: "user" | "assistant" | "tool" | "note"; text: string; input: unknown };
type Proposal = {
  id: number;
  kind: "finding_edit" | "finding" | "ignore";
  finding: number | null;
  payload: Record<string, unknown>;
  outcome: "pending" | "applied" | "discarded";
  posted: boolean;
};

const KIND: Record<string, string> = { finding: "Finding", section: "Section", change: "Change", range: "Lines" };
const label = (t: Thread) => (t.kind === "pr" ? "This PR" : `${KIND[t.kind] ?? t.kind} · ${t.label}`);

/** The thread an Ask opened; `n` changes on every Ask so asking the same item again refocuses it. */
export type Asked = { id: number; n: number };

/**
 * Ask on an item of the shown Review: `ask(kind, item)` opens its Thread in the Chat tab.
 * `ask` is absent on a read-only (earlier) version.
 */
export const AskContext = createContext<{ ask?: (kind: string, item: string) => void; asked: Asked | null }>({ asked: null });

function spend(t: Thread) {
  if (!t.tokens) return null;
  const k = t.tokens;
  const total = k.input_tokens + k.output_tokens + k.cache_creation_input_tokens + k.cache_read_input_tokens;
  const tokens = total >= 1000 ? `${(total / 1000).toFixed(1)}k` : String(total);
  return `${tokens} tokens · ≈ $${(t.cost_estimate_usd ?? 0).toFixed(2)} est.`;
}

/** The Chat tab: the PR's Threads (PR Thread first) and the open one's conversation. */
export function ChatPane({ prId, asked, onReviewChanged }: { prId: string; asked: Asked | null; onReviewChanged?: () => void }) {
  const [threads, setThreads] = useState<Thread[] | null>(null);
  const [open, setOpen] = useState<number | null>(asked?.id ?? null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(
    () =>
      invoke<Thread[]>("threads", { id: prId }).then(
        (ts) => {
          setThreads(ts);
          setError(null);
          setOpen((o) => (o !== null && ts.some((t) => t.id === o) ? o : (ts[0]?.id ?? null)));
        },
        (e) => setError(String(e)),
      ),
    [prId],
  );
  useEffect(() => {
    load();
  }, [load]);
  useEffect(() => {
    if (!asked) return;
    setOpen(asked.id);
    load();
  }, [asked, load]);

  if (error) return <p className="muted pad chat-pad">{error}</p>;
  if (!threads) return null;
  const thread = threads.find((t) => t.id === open);
  const tab = (t: Thread) => (
    <button key={t.id} role="tab" aria-selected={t.id === open} onClick={() => setOpen(t.id)} title={label(t)}>
      <span className="ell">{label(t)}</span>
      {t.resolved && <span className="tag">Resolved</span>}
    </button>
  );
  const earlier = threads.filter((t) => t.earlier);
  return (
    <div className="chat">
      <Hint name="chat">
        Each Thread is about this PR or one item in it. A reply can propose changes to the Review; nothing changes until you Apply.
      </Hint>
      {threads.length > 1 && (
        <div className="chat-threads" role="tablist" aria-label="Threads">
          {threads.filter((t) => !t.earlier).map(tab)}
          {earlier.length > 0 && <span className="muted chat-earlier">Earlier version</span>}
          {earlier.map(tab)}
        </div>
      )}
      {thread && <ThreadView key={thread.id} thread={thread} onChanged={load} onReviewChanged={onReviewChanged} />}
    </div>
  );
}

function ThreadView({
  thread,
  onChanged,
  onReviewChanged,
}: {
  thread: Thread;
  onChanged: () => void;
  onReviewChanged?: () => void;
}) {
  const [messages, setMessages] = useState<Message[]>([]);
  const [proposals, setProposals] = useState<Proposal[]>([]);
  const [draft, setDraft] = useState("");
  const [running, setRunning] = useState(thread.running);
  const [error, setError] = useState<string | null>(null);
  const claudeDown = useClaudeDown();
  const end = useRef<HTMLDivElement>(null);

  useEffect(() => {
    invoke<Message[]>("messages", { thread: thread.id }).then(setMessages, (e) => setError(String(e)));
    const off = listen<[number, Message]>("chat-message", ({ payload: [id, m] }) => {
      if (id === thread.id) setMessages((ms) => (ms.some((x) => x.id === m.id) ? ms : [...ms, m]));
    });
    return () => {
      off.then((f) => f());
    };
  }, [thread.id]);
  const loadProposals = useCallback(
    () => invoke<Proposal[]>("proposals", { thread: thread.id }).then(setProposals, (e) => setError(String(e))),
    [thread.id],
  );
  useEffect(() => {
    loadProposals();
  }, [loadProposals]);
  useEffect(() => end.current?.scrollIntoView({ block: "nearest" }), [messages, proposals]);
  const decide = (cmd: "apply_proposal" | "discard_proposal", id: number) =>
    invoke(cmd, { proposal: id }).then(
      () => {
        loadProposals();
        if (cmd === "apply_proposal") onReviewChanged?.();
      },
      (e) => setError(String(e)),
    );

  const send = (e?: FormEvent) => {
    e?.preventDefault();
    const text = draft.trim();
    if (!text || running) return;
    setDraft("");
    setRunning(true);
    setError(null);
    invoke("send_message", { thread: thread.id, text })
      .catch((e) => setError(String(e)))
      .finally(() => {
        setRunning(false);
        loadProposals();
        onChanged();
      });
  };
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Enter" && !e.shiftKey) send(e as unknown as FormEvent);
  };

  return (
    <div className="chat-thread">
      <ThreadHeader thread={thread} onChanged={onChanged} />
      <div className="chat-log" aria-live="polite">
        {messages.length === 0 && <p className="muted">
            Ask anything about {thread.kind === "pr" ? "this PR" : "this item"}. Replies can read the code and the Review, and suggest
            changes to the Review that you Apply or Discard.
          </p>}
        {messages.map((m) => (
          <MessageView key={m.id} m={m} />
        ))}
        {proposals.map((p) => (
          <ProposalCard key={p.id} p={p} decide={decide} />
        ))}
        {running && <p className="muted chat-wait">Replying…</p>}
        <div ref={end} />
      </div>
      {error && <p role="alert">{error}</p>}
      {claudeDown && <p className="notice">{claudeDown}</p>}
      <form className="chat-compose" onSubmit={send}>
        <textarea
          aria-label="Message"
          rows={3}
          value={draft}
          placeholder={thread.kind === "pr" ? "Ask about this PR" : `Ask about ${thread.label}`}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={onKey}
        />
        {running ? (
          <button type="button" onClick={() => invoke("stop_turn", { thread: thread.id }).catch((e) => setError(String(e)))}>
            Stop
          </button>
        ) : (
          <button type="submit" disabled={!draft.trim() || !!claudeDown}>
            Send
          </button>
        )}
      </form>
    </div>
  );
}

function MessageView({ m }: { m: Message }) {
  switch (m.role) {
    case "user":
      return <div className="chat-msg chat-user">{m.text}</div>;
    case "assistant":
      return <Md className="chat-msg chat-assistant" text={m.text} />;
    case "tool": {
      const args = m.input && typeof m.input === "object" ? JSON.stringify(m.input) : "";
      return (
        <div className="chat-tool" title={args}>
          <span className="muted">Tool</span> <code>{m.text.replace(/^mcp__chat__/, "")}</code>{" "}
          <span className="muted chat-args">{args === "{}" ? "" : args}</span>
        </div>
      );
    }
    default:
      return <p className="muted chat-note">{m.text}</p>;
  }
}

const FIELD: Record<string, string> = { proposed_code: "proposed code" };

function value(v: unknown) {
  if (v === null) return "none";
  if (typeof v === "object") return JSON.stringify(v);
  return String(v).replace(/_/g, " ");
}

/** A change the Thread suggested to the Review: nothing happens until Apply. */
function ProposalCard({ p, decide }: { p: Proposal; decide: (cmd: "apply_proposal" | "discard_proposal", id: number) => void }) {
  const title =
    p.kind === "finding" ? "Add a Finding" : p.kind === "ignore" ? `Ignore Finding f${p.finding}` : `Edit Finding f${p.finding}`;
  const fields = Object.entries(p.payload).filter(([k]) => p.kind !== "finding" || ["title", "why", "proposed_code"].includes(k));
  return (
    <div className={`chat-proposal ${p.outcome}${p.posted && p.outcome === "pending" ? " posted" : ""}`}>
      <strong>{title}</strong>
      <dl>
        {fields.map(([k, v]) => (
          <div key={k}>
            <dt>{FIELD[k] ?? k}</dt>
            <dd>{k === "proposed_code" ? <pre>{String(v)}</pre> : value(v)}</dd>
          </div>
        ))}
      </dl>
      {p.outcome !== "pending" ? (
        <p className="muted">{p.outcome === "applied" ? "Applied" : "Discarded"}</p>
      ) : (
        <div className="chat-proposal-actions">
          {p.posted ? (
            <button disabled title="The Finding is Posted, so it no longer changes.">
              Already posted
            </button>
          ) : (
            <button onClick={() => decide("apply_proposal", p.id)}>Apply</button>
          )}
          <button onClick={() => decide("discard_proposal", p.id)}>Discard</button>
        </div>
      )}
    </div>
  );
}

/** The exact model, effort and spend; between replies a picker changes the model (the conversation carries on). */
function ThreadHeader({ thread, onChanged }: { thread: Thread; onChanged: () => void }) {
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const choose = (c: ModelChoice) =>
    invoke("set_thread_model", { thread: thread.id, model: c.model, effort: c.effort }).then(onChanged, (e) => setError(String(e)));
  const copyCommand = () =>
    invoke<string>("thread_terminal_command", { thread: thread.id })
      .then((cmd) => navigator.clipboard.writeText(cmd))
      .then(
        () => {
          setCopied(true);
          setTimeout(() => setCopied(false), 1500);
        },
        (e) => setError(String(e)),
      );
  const remove = () => {
    if (!confirming) return setConfirming(true);
    invoke("delete_thread", { thread: thread.id }).then(onChanged, (e) => setError(String(e)));
  };
  const commits = thread.new_commits;

  return (
    <div className="chat-head">
      <strong>{label(thread)}</strong>
      {thread.resolved && <span className="tag">Resolved</span>}
      {thread.earlier && <span className="tag">Earlier version</span>}
      {thread.running ? (
        <span className="muted">
          {thread.model_id ?? thread.model}
          {thread.effort ? ` · ${thread.effort}` : ""}
        </span>
      ) : (
        <>
          <ModelPicker value={{ model: thread.model, effort: thread.effort, warning: null }} onChange={choose} label="Thread model and effort" />
          {thread.model_id && <span className="muted">{thread.model_id}</span>}
        </>
      )}
      {commits > 0 && (
        <span className="chat-stale" title="New commits were pushed since this Thread started. It still works; Claude is told the worktree moved.">
          Stale · {commits} new commit{commits === 1 ? "" : "s"}
        </span>
      )}
      {spend(thread) && <span className="muted chat-spend">{spend(thread)}</span>}
      <span className="chat-actions">
        {thread.started && (
          <button type="button" className="linkbtn" onClick={copyCommand} title="Continue this Thread in your terminal, on its own branch">
            {copied ? "Copied" : "Copy terminal command"}
          </button>
        )}
        {(thread.started || thread.kind !== "pr") && (
          <button
            type="button"
            className="linkbtn"
            disabled={thread.running}
            onClick={remove}
            onBlur={() => setConfirming(false)}
            title="Applied Proposals stay applied"
          >
            {confirming ? "Delete this Thread?" : "Delete"}
          </button>
        )}
      </span>
      {error && <span role="alert">{error}</span>}
    </div>
  );
}
