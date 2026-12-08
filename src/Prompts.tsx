import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Seg } from "./ui";

type Name = "review" | "chat" | "triage_issue" | "triage_queue";
// Prefilled into your own session through a link: no guard, no PR preview, under 5,000 characters.
const LAUNCH: Name[] = ["triage_issue", "triage_queue"];
type Prompt = { name: Name; template: string; edited: boolean; default_changed: boolean };
type InboxPr = { id: string; number: number; title: string; repository: { nameWithOwner: string } };
type Inbox = { projects: { groups: { prs: InboxPr[] }[] }[] };

const SHARED: [string, string][] = [
  ["repo", "owner/name of the PR's repo"],
  ["pr_number", "The PR number"],
  ["pr_title", "The PR title (untrusted)"],
  ["head_sha", "The SHA the worktree is checked out at"],
  ["repo_guidance", "CLAUDE.md, REVIEW.md and AGENTS.md from the base branch (untrusted)"],
];

// The variables each prompt gets; a prompt may use any of them, or none.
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

// Edit the review, chat and triage prompts. Only an edited prompt is saved, as a file under
// prompts/ in the config folder; Reset deletes it.
export function PromptsSection() {
  const [name, setName] = useState<Name>("review");
  return (
    <section aria-labelledby="prompts-title">
      <h2 id="prompts-title" className="sub">
        Prompts
      </h2>
      <Seg
        label="Prompt"
        value={name}
        onChange={setName}
        tabs={[
          ["review", "Review", <PromptEditor name="review" />],
          ["chat", "Chat", <PromptEditor name="chat" />],
          ["triage_issue", "Triage an Issue", <PromptEditor name="triage_issue" />],
          ["triage_queue", "Triage new", <PromptEditor name="triage_queue" />],
        ]}
      />
    </section>
  );
}

function PromptEditor({ name }: { name: Name }) {
  const [prompt, setPrompt] = useState<Prompt | null>(null);
  const [text, setText] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [prs, setPrs] = useState<InboxPr[]>([]);
  const [pr, setPr] = useState("");
  const [preview, setPreview] = useState<string | null>(null);

  const load = useCallback(() => {
    invoke<Prompt>("prompt", { name }).then((p) => {
      setPrompt(p);
      setText(p.template);
    }, (e) => setError(String(e)));
  }, [name]);
  useEffect(load, [load]);
  useEffect(() => {
    invoke<Inbox>("inbox").then((i) => {
      const all = i.projects.flatMap((p) => p.groups.flatMap((g) => g.prs));
      setPrs(all);
      setPr((cur) => cur || all[0]?.id || "");
    }, () => setPrs([]));
  }, []);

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
  const runPreview = () => {
    setError(null);
    setPreview("Rendering against the PR…");
    invoke<string>("preview_prompt", { name, template: text, id: pr }).then(setPreview, (e) => {
      setPreview(null);
      setError(String(e));
    });
  };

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
        <textarea
          aria-label={`${name} prompt`}
          aria-describedby={error ? "prompt-error" : undefined}
          aria-invalid={error ? true : undefined}
          value={text}
          onChange={(e) => setText(e.target.value)}
          spellCheck={false}
          rows={24}
        />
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
      {!launch && <h3>Preview</h3>}
      {launch ? null : prs.length === 0 ? (
        <p className="muted">No PRs in the Inbox to preview against.</p>
      ) : (
        <div className="row">
          <select aria-label="PR to preview against" value={pr} onChange={(e) => setPr(e.target.value)}>
            {prs.map((p) => (
              <option key={p.id} value={p.id}>
                {p.repository.nameWithOwner}#{p.number} {p.title}
              </option>
            ))}
          </select>
          <button type="button" onClick={runPreview} disabled={!pr}>
            Preview
          </button>
        </div>
      )}
      {preview !== null && <pre className="prompt-preview">{preview}</pre>}
    </>
  );
}
