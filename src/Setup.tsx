import { useEffect, useState, type FormEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { CheckList, useChecks } from "./Doctor";

type PendingRepo = { repo: string; clone: string | null; tracked: boolean };
type Cost = { text: string; guard_link: boolean };

/** The Doctor's checks with what they mean for the app: only a failed gh blocks. */
function useTools(command: "doctor" | "gh_checks") {
  const { checks, error, run } = useChecks(command);
  const blocked = !!checks?.some((c) => c.blocks);
  const claudeDown = !!checks?.some((c) => !c.ok && c.name.startsWith("claude"));
  return { blocked: checks === null || blocked, view: (
    <section className="setup-part" aria-labelledby={`tools-${command}`}>
      <header>
        <h2 id={`tools-${command}`}>Tools</h2>
        <button onClick={run} disabled={checks === null && !error}>
          Check again
        </button>
      </header>
      {checks === null && !error && <p className="muted">Checking gh, claude and git…</p>}
      {error && <p role="alert">{error}</p>}
      {checks && (
        <>
          {blocked ? (
            <p className="setup-says fail">lgtm reads your PRs through gh, so it can't start until gh works. Fix it, then Check again.</p>
          ) : claudeDown ? (
            <p className="setup-says warn">You can start now. Reviews and chat stay unavailable until claude is ready.</p>
          ) : (
            <p className="setup-says ok">Everything lgtm needs is ready.</p>
          )}
          {/* The Repos folders have their own part of setup. */}
          <CheckList checks={checks.filter((c) => c.name !== "Repos folders")} />
        </>
      )}
    </section>
  ) };
}

/**
 * The first-launch setup page: Tools (only a failed gh blocks), the Repos folders, and which
 * repos found in them get Auto-review. It never comes back; Settings keeps every choice.
 */
export function Setup({ onDone }: { onDone: () => void }) {
  const tools = useTools("doctor");
  const [folders, setFolders] = useState([""]);
  // The folders the found list was made from; null until a search.
  const [searched, setSearched] = useState<string[] | null>(null);
  const [found, setFound] = useState<PendingRepo[]>([]);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [cost, setCost] = useState<Cost | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    invoke<Cost>("auto_review_cost").then(setCost, () => setCost(null));
  }, []);

  const given = folders.map((f) => f.trim()).filter(Boolean);
  const stale = searched === null || given.join("\n") !== searched.join("\n");

  // Saves the folders and lists the clones found in them; returns what was found.
  const search = async () => {
    setError(null);
    await invoke("set_repos_folders", { roots: given });
    const pending = given.length ? (await invoke<PendingRepo[]>("pending_setups")).filter((p) => p.clone) : [];
    setSearched(given);
    setFound(pending);
    setPicked((s) => new Set([...s].filter((r) => pending.some((p) => p.repo === r))));
    return pending;
  };

  const find = (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    search().catch((e) => setError(String(e))).finally(() => setBusy(false));
  };

  // Every repo found is added with its clone linked and no Project; only ticked ones get Auto-review.
  const finish = async () => {
    setBusy(true);
    setError(null);
    try {
      const repos = stale ? await search() : found;
      for (const p of repos) await invoke("set_up_repo", { name: p.repo, project: null, clone: p.clone, autoReview: picked.has(p.repo) });
      await invoke("finish_setup");
      onDone();
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  };

  const set = (i: number, v: string) => setFolders(folders.map((f, j) => (j === i ? v : f)));
  const all = found.length > 0 && picked.size === found.length;
  const tick = (repo: string) =>
    setPicked((s) => {
      const n = new Set(s);
      if (!n.delete(repo)) n.add(repo);
      return n;
    });

  return (
    <div className="setup">
      <h1>Set up lgtm</h1>
      <p className="muted">Only Tools has to pass. Everything here can be changed later in Settings.</p>

      {tools.view}

      <section className="setup-part" aria-labelledby="setup-folders">
        <header>
          <h2 id="setup-folders">Repos folders</h2>
          <span className="muted small">optional</span>
        </header>
        <p className="muted">
          Where your clones live. lgtm looks three levels deep for clones of GitHub repos and reviews from them. Without one, it keeps its own copy of
          each repo.
        </p>
        <form className="stack-s" onSubmit={find}>
          {folders.map((f, i) => (
            <div key={i} className="row">
              <input
                className="mono"
                aria-label={`Repos folder ${i + 1}`}
                placeholder="/home/you/code"
                value={f}
                onChange={(e) => set(i, e.target.value)}
                spellCheck={false}
                autoFocus={i > 0 && i === folders.length - 1}
              />
              {folders.length > 1 && (
                <button type="button" className="ghost" onClick={() => setFolders(folders.filter((_, j) => j !== i))}>
                  Remove
                </button>
              )}
            </div>
          ))}
          <div className="row">
            <button type="button" className="ghost" onClick={() => setFolders([...folders, ""])}>
              Add another folder
            </button>
            <span className="grow" />
            <button disabled={busy || !given.length || !stale}>Find repos</button>
          </div>
        </form>
      </section>

      {searched?.length ? (
        <section className="setup-part" aria-labelledby="setup-auto">
          <header>
            <h2 id="setup-auto">Auto-review</h2>
            <span className="muted small">optional, off unless ticked</span>
          </header>
          {found.length === 0 ? (
            <p className="muted">No clones of GitHub repos found in {searched.length > 1 ? "these folders" : "this folder"}.</p>
          ) : (
            <>
              <p className="muted">Ticked repos get a review as soon as a PR appears that needs your review or is yours.</p>
              <ul className="setup-repos">
                <li>
                  <label className="row">
                    <input type="checkbox" checked={all} onChange={() => setPicked(all ? new Set() : new Set(found.map((p) => p.repo)))} />
                    <span>Select all {found.length}</span>
                  </label>
                </li>
                {found.map((p) => (
                  <li key={p.repo}>
                    <label className="row">
                      <input type="checkbox" checked={picked.has(p.repo)} onChange={() => tick(p.repo)} />
                      <span className="repo">{p.repo}</span>
                      <code className="muted small">{p.clone}</code>
                    </label>
                  </li>
                ))}
              </ul>
              {cost && <p className="muted small">{cost.text}{cost.guard_link && " You can change that limit in Settings → Review."}</p>}
            </>
          )}
        </section>
      ) : null}

      {error && <p role="alert">{error}</p>}
      <footer className="row end">
        <button className="primary" disabled={busy || tools.blocked} onClick={finish}>
          Start using lgtm
        </button>
      </footer>
    </div>
  );
}

/** Shown at a later launch when gh fails: the app waits until it works again. */
export function GhBlock({ onDone }: { onDone: () => void }) {
  const tools = useTools("gh_checks");
  return (
    <div className="setup">
      <h1>gh needs a fix</h1>
      {tools.view}
      <footer className="row end">
        <button className="primary" disabled={tools.blocked} onClick={onDone}>
          Continue
        </button>
      </footer>
    </div>
  );
}
