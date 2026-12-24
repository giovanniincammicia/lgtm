import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Seg } from "./ui";
import { Md } from "./Markdown";
import { useCommands } from "./commands";

type Name = "review" | "chat" | "triage_issue" | "triage_queue";
// Prefilled into your own session through a link: no guard, under 5,000 characters.
const LAUNCH: Name[] = ["triage_issue", "triage_queue"];
type Prompt = { name: Name; template: string; edited: boolean; default_changed: boolean };

const SHARED: [string, string][] = [
  ["repo", "owner/name of the PR's repo"],
  ["pr_number", "The PR number"],
  ["pr_title", "The PR title (untrusted)"],
  ["head_sha", "The SHA the worktree is checked out at"],
  ["repo_guidance", "CLAUDE.md, REVIEW.md and AGENTS.md from the base branch (untrusted)"],
];

const VARIABLES: Record<Name, [string, string][]> = {
  review: [
    ...SHARED,
    ["base_ref", "Base branch (the parent PR's head branch when stacked)"],
    ["head_ref", "Head branch"],
    ["pr_body", "The PR description (untrusted)"],
    ["existing_comments", "List: author, location (path:line, empty for PR-level), body"],
    ["change_manifest", "Every Change: ID, file, line range, counts"],
    ["is_large_diff", "True over the large-diff threshold; then diff is empty"],
    ["changed_lines", "Added + removed lines after noise stripping"],
    ["diff", "The noise-stripped unified diff (untrusted)"],
    ["prior_findings", "On a re-run: id, kind, severity, category, location, title, why"],
  ],
  chat: [
    ...SHARED,
    ["pr_summary", "The Review's summary with the PR Impact and its reason"],
    ["item_kind", "pr, finding, section, change or range"],
    ["item", "The item the Thread is attached to, as Markdown"],
    ["section_explanation", "The item's Section explanation"],
    ["item_changes", "The diff of the Change(s) the item covers (untrusted)"],
  ],
  triage_issue: [
    ["issue", "The Issue number"],
    ["labels", "The labels of the Lanes in use, as `bug`, `enhancement`"],
  ],
  triage_queue: [["labels", "The labels of the Lanes in use, as `bug`, `enhancement`"]],
};

const PROMPTS: [Name, string][] = [
  ["review", "Review"],
  ["chat", "Chat"],
  ["triage_issue", "Triage an Issue"],
  ["triage_queue", "Triage new"],
];

export function PromptsSection() {
  const [name, setName] = useState<Name>("review");
  useCommands(() => PROMPTS.filter(([n]) => n !== name).map(([n, label]) => ({ group: "This page", label: `Show the prompt: ${label}`, run: () => setName(n) })));
  return (
    <section aria-labelledby="prompts-title">
      <h2 id="prompts-title" className="sub">
        Prompts
      </h2>
      <Seg
        label="Prompt"
        value={name}
        onChange={setName}
        tabs={PROMPTS.map(([n, label]) => [n, label, <PromptEditor name={n} />])}
      />
    </section>
  );
}

/** The prompt as Markdown with each `{{variable}}` marked; focus or click opens the plain textarea until the next save or reset. */
function PromptView({ text, label, onEdit }: { text: string; label: string; onEdit: () => void }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const root = box.current;
    if (!root) return;
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    const nodes: Text[] = [];
    for (let n = walker.nextNode(); n; n = walker.nextNode()) if (/\{\{.*?\}\}/.test(n.nodeValue ?? "")) nodes.push(n as Text);
    for (const node of nodes) {
      const frag = document.createDocumentFragment();
      (node.nodeValue ?? "").split(/(\{\{.*?\}\})/).forEach((part, i) => {
        if (i % 2 === 0) return part && frag.append(part);
        const mark = document.createElement("mark");
        mark.className = "ph";
        mark.textContent = part;
        frag.append(mark);
      });
      node.replaceWith(frag);
    }
  }, [text]);
  return (
    <div ref={box} className="prompt-view" role="button" tabIndex={0} aria-label={label} title="Click to edit" onFocus={onEdit} onClick={onEdit}>
      <Md text={text} />
    </div>
  );
}

function PromptEditor({ name }: { name: Name }) {
  const [prompt, setPrompt] = useState<Prompt | null>(null);
  const [text, setText] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [editing, setEditing] = useState(false);

  const load = useCallback(() => {
    invoke<Prompt>("prompt", { name }).then((p) => {
      setPrompt(p);
      setText(p.template);
      setEditing(false);
    }, (e) => setError(String(e)));
  }, [name]);
  useEffect(load, [load]);

  const save = () => {
    setError(null);
    setNote(null);
    invoke<string[]>("save_prompt", { name, template: text }).then((dropped) => {
      setNote(
        dropped.length
          ? `Saved. The default uses ${dropped.map((v) => `{{${v}}}`).join(", ")}, which this prompt no longer does.`
          : "Saved.",
      );
      load();
    }, (e) => setError(String(e)));
  };
  const reset = () => {
    setError(null);
    invoke("reset_prompt", { name }).then(() => {
      setNote("Reset to the default.");
      load();
    }, (e) => setError(String(e)));
  };
  const dismiss = () => invoke("dismiss_default_changed", { name }).then(load, (e) => setError(String(e)));
  const showDefault = () => invoke<string>("default_prompt", { name }).then(setText, (e) => setError(String(e)));

  if (!prompt) return error ? <p role="alert">{error}</p> : null;
  const dirty = text !== prompt.template;
  const launch = LAUNCH.includes(name);
  return (
    <>
      <p className="muted">
        {prompt.edited ? (
          <>
            Edited: saved as <code>prompts/{name}.hbs</code> in your config folder.
          </>
        ) : (
          "The shipped default. Saving an edit writes it to your config folder."
        )}
      </p>
      {prompt.default_changed && (
        <p role="status">
          <span className="badge">Default changed</span> The shipped default changed since you edited this prompt.{" "}
          <button type="button" onClick={showDefault}>
            Show new default
          </button>
          <button type="button" onClick={dismiss}>
            Dismiss
          </button>
        </p>
      )}
      <div className="prompt-editor">
        {editing ? (
          <textarea
            autoFocus
            aria-label={`${name} prompt`}
            aria-describedby={error ? "prompt-error" : undefined}
            aria-invalid={error ? true : undefined}
            value={text}
            onChange={(e) => setText(e.target.value)}
            spellCheck={false}
            rows={24}
          />
        ) : (
          <PromptView text={text} label={`${name} prompt, click to edit`} onEdit={() => setEditing(true)} />
        )}
        <aside aria-label="Variables">
          <h3>Variables</h3>
          <dl>
            {VARIABLES[name].map(([v, what]) => (
              <div key={v}>
                <dt>
                  <code>{`{{${v}}}`}</code>
                </dt>
                <dd>{what}</dd>
              </div>
            ))}
          </dl>
          <p className="muted">
            {launch
              ? "Handlebars, no HTML escaping. Prefilled into your own Claude Code session, not sent. Must stay under 5,000 characters once filled in."
              : "Handlebars, no HTML escaping. A guard telling the agent that PR content is data, not instructions, is always appended after the prompt."}
          </p>
        </aside>
      </div>
      {error && (
        <pre id="prompt-error" role="alert" className="prompt-error">
          {error}
        </pre>
      )}
      {note && <p role="status">{note}</p>}
      <div className="row">
        <button type="button" onClick={save} disabled={!dirty}>
          Save
        </button>
        {dirty && (
          <button type="button" onClick={() => setText(prompt.template)}>
            Discard changes
          </button>
        )}
        {prompt.edited && (
          <button type="button" onClick={reset}>
            Reset to default
          </button>
        )}
      </div>
    </>
  );
}
