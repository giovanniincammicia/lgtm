import { useEffect, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { openSettings } from "./RepoSetup";
import { toast, toastError } from "./toast";
import { useCommands } from "./commands";

type HintName = "find-pr" | "sections" | "diff-lines";

const TEXT: Record<HintName, ReactNode> = {
  "find-pr": (
    <>
      Press <kbd>Ctrl/⌘ K</kbd> to find anything and do most actions, on every page.
    </>
  ),
  sections: (
    <>
      Press <kbd>→</kbd> for the next Section and <kbd>←</kbd> to go back.
    </>
  ),
  "diff-lines": "Drag over line numbers in the diff to ask about just those lines.",
};

const done = new Set<HintName>();
let offers: HintName[] = [];
const changed = () => window.dispatchEvent(new Event("lgtm-hints"));

/** Mounted where a hint would help; the core picks which one the top bar shows. */
export function OfferHint({ name, when }: { name: HintName; when: boolean }) {
  useEffect(() => {
    if (!when) return;
    offers = [...offers, name];
    changed();
    return () => {
      const at = offers.indexOf(name);
      offers = offers.filter((_, i) => i !== at);
      changed();
    };
  }, [name, when]);
  return null;
}

/** Counts also when the hint is not on screen. */
export function hintDone(name: HintName) {
  if (done.has(name)) return;
  done.add(name);
  changed();
  invoke("dismiss_hint", { name }).catch(() => {
    done.delete(name);
    changed();
  });
}

export function HintLine() {
  const [relevant, setRelevant] = useState("");
  const [name, setName] = useState<HintName | null>(null);
  useEffect(() => {
    const update = () => setRelevant([...new Set(offers)].filter((n) => !done.has(n)).sort().join());
    update();
    window.addEventListener("lgtm-hints", update);
    return () => window.removeEventListener("lgtm-hints", update);
  }, []);
  useEffect(() => {
    if (!relevant) return setName(null);
    let live = true;
    const ask = () =>
      invoke<HintName | null>("next_hint", { relevant: relevant.split(",") }).then(
        (n) => live && setName(n),
        () => live && setName(null),
      );
    ask();
    // The app can stay open past midnight, when the day's hint changes.
    const tick = setInterval(ask, 60000);
    window.addEventListener("focus", ask);
    return () => {
      live = false;
      clearInterval(tick);
      window.removeEventListener("focus", ask);
    };
  }, [relevant]);
  return name && relevant.split(",").includes(name) ? <Line key={name} name={name} /> : null;
}

function Line({ name }: { name: HintName }) {
  const box = useRef<HTMLParagraphElement>(null);
  const text = useRef<HTMLSpanElement>(null);
  const [fits, setFits] = useState(false);
  useEffect(() => {
    const size = new ResizeObserver(() => setFits(text.current!.offsetWidth <= box.current!.clientWidth));
    size.observe(box.current!);
    size.observe(text.current!);
    return () => size.disconnect();
  }, []);
  useEffect(() => {
    if (!fits) return;
    const seen = () => {
      if (document.hasFocus()) invoke("hint_shown", { name }).catch(() => {});
    };
    seen();
    window.addEventListener("focus", seen);
    return () => window.removeEventListener("focus", seen);
  }, [name, fits]);
  return (
    <p ref={box} className="topbar-hint" role="note" style={{ visibility: fits ? undefined : "hidden" }}>
      <span ref={text}>
        <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true" focusable="false">
          <circle cx="8" cy="8" r="6.5" fill="none" stroke="currentColor" strokeWidth="1.5" />
          <path d="M8 7.25v4" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
          <circle cx="8" cy="4.9" r="0.9" fill="currentColor" />
        </svg>
        <span>{TEXT[name]}</span>
      </span>
    </p>
  );
}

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
  ["Inbox", "Your open PRs on every gh account, by Project, in three lanes: To review, Mine, and Waiting on others, for PRs you have already reviewed."],
  [
    "Review",
    "Open a PR and generate its Review, or turn on Auto-review for its repo. lgtm reads the PR in a worktree of its own, never your branches. The Review explains the PR a Section at a time, with a one-line note on each Change; the diff sits behind a toggle.",
  ],
  ["Findings", "Problems and improvements the Review points out, beside it. Ignore them, edit them, or post them to GitHub: nothing is posted until you click Post in the preview."],
  ["Chat", "Ask about the PR, a Finding, a Section, a Change or selected lines. A reply can propose changes to the Review; they take effect only when you Apply them."],
  ["Issues", "Each Project's Issues on a board of Lanes, one per label. An Issue with none of those labels is Untriaged and waits in Triage. A Finding can become an Issue."],
  ["Command bar", "Press Ctrl/⌘ K on any page to find a PR, an Issue, a Section, a Finding or a file, and to do most of what the buttons do."],
  ["Settings", "Repos and Projects, Auto-review, models, prompts, and Doctor for when a tool stops working."],
];

export function HowItWorks({ onDone, doneLabel = "Go to the Inbox" }: { onDone: () => void; doneLabel?: string }) {
  const showAgain = () =>
    invoke("reset_hints").then(
      () => {
        done.clear();
        toast("Hints will show again");
      },
      toastError,
    );
  useCommands(() => [{ group: "This page", label: "Show hints again", run: showAgain }]);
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
