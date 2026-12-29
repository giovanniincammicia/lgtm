import { createContext, useCallback, useEffect, useRef, useState, type FormEvent, type KeyboardEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Popover } from "@base-ui/react/popover";
import { Md } from "./Markdown";
import { ModelPicker, type ModelChoice } from "./RunPanel";
import { useClaudeDown } from "./Doctor";
import { Icon } from "./ui";
import { useCommands } from "./commands";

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
const SUBJECT: Record<string, string> = {
  pr: "this PR",
  finding: "this Finding",
  section: "this Section",
  change: "this Change",
  range: "these lines",
};
const label = (t: Thread) => (t.kind === "pr" ? "This PR" : `${KIND[t.kind] ?? t.kind} · ${t.label}`);

/** `n` changes on every Ask so asking the same item again refocuses it. `focus`: the message box takes the keyboard focus. */
export type Asked = { id: number; n: number; focus?: boolean };

export const AskContext = createContext<{ ask?: (kind: string, item: string, focus?: boolean) => void; asked: Asked | null }>({ asked: null });

function spend(t: Thread) {
  if (!t.tokens) return null;
  const k = t.tokens;
  const total = k.input_tokens + k.output_tokens + k.cache_creation_input_tokens + k.cache_read_input_tokens;
  const tokens = total >= 1000 ? `${(total / 1000).toFixed(1)}k` : String(total);
  return `${tokens} tokens · ≈ $${(t.cost_estimate_usd ?? 0).toFixed(2)} est.`;
}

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

  useCommands(() =>
    (threads ?? [])
      .filter((t) => t.id !== open)
      .map((t) => ({ id: String(t.id), group: "Threads", label: `Thread: ${label(t)}`, find: true, run: () => setOpen(t.id) })),
  );

  if (error) return <p className="muted pad chat-pad">{error}</p>;
  if (!threads) return null;
  const thread = threads.find((t) => t.id === open);
  return (
    <div className="chat">
      {thread && <ThreadHeader thread={thread} threads={threads} onPick={setOpen} onChanged={load} />}
      {thread && <ThreadView key={thread.id} thread={thread} asked={asked} onChanged={load} onReviewChanged={onReviewChanged} />}
    </div>
  );
}

function ThreadView({
  thread,
  asked,
  onChanged,
  onReviewChanged,
}: {
  thread: Thread;
  asked: Asked | null;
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
  const box = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    if (asked?.focus && asked.id === thread.id) box.current?.focus();
  }, [asked, thread.id]);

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
  useEffect(() => {
    end.current?.scrollIntoView({ block: "nearest" });
  }, [messages, proposals]);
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
  const stop = () => invoke("stop_turn", { thread: thread.id }).catch((e) => setError(String(e)));
  useCommands(() => (running ? [{ group: "This PR", label: "Stop the chat reply", run: stop }] : []));
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Enter" && !e.shiftKey) send(e as unknown as FormEvent);
  };

  return (
    <div className="chat-thread">
      <div className="chat-log" aria-live="polite">
        {messages.length === 0 && !running && (
          <div className="chat-empty">
            <h3>Ask about {SUBJECT[thread.kind] ?? "this item"}</h3>
            <p className="muted">Replies can read the code and the Review, and suggest changes that you Apply or Discard.</p>
          </div>
        )}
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
          ref={box}
          aria-label="Message"
          rows={3}
          value={draft}
          placeholder={thread.kind === "pr" ? "Ask about this PR" : `Ask about ${thread.label}`}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={onKey}
        />
        {running ? (
          <button type="button" onClick={stop}>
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

function ThreadHeader({
  thread,
  threads,
  onPick,
  onChanged,
}: {
  thread: Thread;
  threads: Thread[];
  onPick: (id: number) => void;
  onChanged: () => void;
}) {
  const [open, setOpen] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const toggle = (o: boolean) => {
    setOpen(o);
    setConfirming(false);
    setError(null);
  };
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
    setConfirming(!confirming);
    if (!confirming) return;
    invoke("delete_thread", { thread: thread.id }).then(
      () => {
        toggle(false);
        onChanged();
      },
      (e) => setError(String(e)),
    );
  };
  useCommands(() => [
    { group: "Threads", label: "Thread settings", words: "model delete", find: true, run: () => toggle(true) },
    ...(thread.started ? [{ group: "Threads" as const, label: "Copy terminal command", find: true, run: copyCommand }] : []),
  ]);
  const commits = thread.new_commits;
  const row = (t: Thread) => (
    <Popover.Close key={t.id} aria-current={t.id === thread.id || undefined} onClick={() => onPick(t.id)} title={label(t)}>
      <span className="menu-check">{t.id === thread.id && "✓"}</span>
      <span className="ell">{label(t)}</span>
      {t.resolved && <span className="tag">Fixed</span>}
    </Popover.Close>
  );
  const earlier = threads.filter((t) => t.earlier);

  return (
    <div className="chat-head">
      <strong className="ell" title={label(thread)}>
        {label(thread)}
      </strong>
      {thread.resolved && <span className="tag">Fixed</span>}
      {thread.earlier && <span className="tag">Earlier version</span>}
      <Popover.Root open={open} onOpenChange={toggle}>
        <Popover.Trigger className="icon-btn" aria-label="Thread settings" title="Thread settings">
          <Icon name="gear" />
        </Popover.Trigger>
        <Popover.Portal keepMounted>
          <Popover.Positioner className="menu-pos" align="end" sideOffset={4}>
            <Popover.Popup className="details stack-s chat-settings" aria-label="Thread settings">
              {threads.length > 1 && (
                <div className="chat-threads" role="group" aria-label="Threads">
                  {threads.filter((t) => !t.earlier).map(row)}
                  {earlier.length > 0 && <span className="muted">Earlier version</span>}
                  {earlier.map(row)}
                </div>
              )}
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
              {spend(thread) && <span className="muted">{spend(thread)}</span>}
              {commits > 0 && (
                <div>
                  <div className="stale">
                    Stale · {commits} new commit{commits === 1 ? "" : "s"}
                  </div>
                  <span className="muted">New commits were pushed since this Thread started. It still works; Claude is told the worktree moved.</span>
                </div>
              )}
              {thread.started && (
                <button type="button" onClick={copyCommand} title="Continue this Thread in your terminal, on its own branch">
                  {copied ? "Copied" : "Copy terminal command"}
                </button>
              )}
              {(thread.started || thread.kind !== "pr") && (
                <button
                  type="button"
                  className="danger"
                  disabled={thread.running}
                  onClick={remove}
                  onBlur={() => setConfirming(false)}
                  title="Applied Proposals stay applied"
                >
                  {confirming ? "Delete this Thread?" : "Delete"}
                </button>
              )}
              {error && <span role="alert">{error}</span>}
            </Popover.Popup>
          </Popover.Positioner>
        </Popover.Portal>
      </Popover.Root>
    </div>
  );
}
