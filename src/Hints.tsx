import { useEffect, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { openSettings } from "./RepoSetup";

type HintName = "inbox" | "issues" | "review" | "chat";

// Read once per page load, however many hints mount; "Show hints again" clears it.
let dismissed: Promise<Set<string>> | null = null;
const load = () => (dismissed ??= invoke<string[]>("dismissed_hints").then((h) => new Set(h), () => new Set(HINT_NAMES)));
const HINT_NAMES: HintName[] = ["inbox", "issues", "review", "chat"];

/** A one-time hint for a place in the app; "Got it" hides it for good. */
export function Hint({ name, children }: { name: HintName; children: ReactNode }) {
  const [shown, setShown] = useState(false);
  useEffect(() => {
    let live = true;
    load().then((d) => live && setShown(!d.has(name)));
    return () => {
      live = false;
    };
  }, [name]);
  if (!shown) return null;
  const gotIt = () => {
    setShown(false);
    load().then((d) => d.add(name));
    invoke("dismiss_hint", { name }).catch(() => {});
  };
  return (
    <div className="setup-notice hint" role="note">
      <ul>
        <li>
          {/* Decorative: role="note" and the text already say what this is. */}
          <svg className="hint-icon" viewBox="0 0 16 16" width="16" height="16" aria-hidden="true" focusable="false">
            <circle cx="8" cy="8" r="6.5" fill="none" stroke="currentColor" strokeWidth="1.5" />
            <path d="M8 7.25v4" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
            <circle cx="8" cy="4.9" r="0.9" fill="currentColor" />
          </svg>
          <span className="grow">{children}</span>
          <button className="ghost" onClick={gotIt}>
            Got it
          </button>
        </li>
      </ul>
    </div>
  );
}

/**
 * The one-time Inbox notice once two or more repos exist and none is in a Project. Create a
 * Project opens the new-Project dialog with those repos ticked; either button ends it for good.
 */
export function FirstProjectNotice({ refresh }: { refresh?: unknown }) {
  const [repos, setRepos] = useState<string[]>([]);
  useEffect(() => {
    invoke<string[]>("first_project_notice").then(setRepos, () => setRepos([]));
  }, [refresh]);
  if (repos.length < 2) return null;
  const dismiss = () => {
    setRepos([]);
    invoke("dismiss_first_project_notice").catch(() => {});
  };
  return (
    <div className="setup-notice" role="region" aria-label="First Project">
      <ul>
        <li>
          <span className="grow">Group repos into a Project to choose their account and Lanes.</span>
          <button
            className="primary"
            onClick={() => {
              dismiss();
              openSettings("Repositories", repos);
            }}
          >
            Create a Project
          </button>
          <button className="ghost" onClick={dismiss}>
            Not now
          </button>
        </li>
      </ul>
    </div>
  );
}

const PLACES: [string, ReactNode][] = [
  ["Inbox", "Your open PRs on every gh account, by Project, in three lanes: To review, Mine, and Waiting on others."],
  [
    "Review",
    "Open a PR and generate its Review, or turn on Auto-review for its repo. lgtm reads the PR in a worktree of its own, never your branches. The Review explains the PR a Section at a time, with a one-line note on each Change; the diff sits behind a toggle.",
  ],
  ["Findings", "Problems and improvements the Review points out, beside it. Ignore them, edit them, or post them to GitHub: nothing is posted until you click Post in the preview."],
  ["Chat", "Ask about the PR, a Finding, a Section, a Change or selected lines. A reply can propose changes to the Review; they take effect only when you Apply them."],
  ["Issues", "Each Project's Issues on a board of Lanes, one per label. New Issues wait in Triage. A Finding can become an Issue."],
  ["Settings", "Repos and Projects, Auto-review, models, prompts, and Doctor for when a tool stops working."],
];

/** The "How lgtm works" page: shown right after setup, and behind the ? in the top bar. */
export function HowItWorks({ onDone, doneLabel = "Go to the Inbox" }: { onDone: () => void; doneLabel?: string }) {
  const [reset, setReset] = useState<string | null>(null);
  const showAgain = () =>
    invoke("reset_hints").then(
      () => {
        dismissed = null;
        setReset("Hints will show again.");
      },
      (e) => setReset(String(e)),
    );
  return (
    <div className="setup how">
      <h1>How lgtm works</h1>
      <p className="muted">This page is always one click away: the ? in the top bar.</p>
      <dl>
        {PLACES.map(([term, text]) => (
          <div key={term}>
            <dt>{term}</dt>
            <dd>{text}</dd>
          </div>
        ))}
      </dl>
      <footer className="row end">
        {reset && (
          <span className="muted small grow" role="status">
            {reset}
          </span>
        )}
        <button className="ghost" onClick={showAgain}>
          Show hints again
        </button>
        <button className="primary" onClick={onDone}>
          {doneLabel}
        </button>
      </footer>
    </div>
  );
}
