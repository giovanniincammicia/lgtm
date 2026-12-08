import { useCallback, useEffect, useState, type FormEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Modal, Toggle } from "./ui";

type PendingRepo = { repo: string; clone: string | null; tracked: boolean };
type Project = { id: number; name: string };
type Cost = { text: string; guard_link: boolean };

/** Opens Settings at a category; the App listens. `newProject` opens the new-Project dialog with those repos ticked. */
export function openSettings(category: string, newProject?: string[]) {
  window.dispatchEvent(new CustomEvent("lgtm-settings", { detail: { category, newProject } }));
}

/**
 * The inline Repo setup notice: every newly found repo, each with Set up and Skip. Shown at the
 * top of the Inbox and in Settings → Repositories. `refresh` changing reloads the list;
 * `onDone` runs after a repo is set up or skipped.
 */
export function RepoSetupNotice({ refresh, onDone }: { refresh?: unknown; onDone?: () => void }) {
  const [pending, setPending] = useState<PendingRepo[]>([]);
  const [open, setOpen] = useState<PendingRepo | null>(null);
  const [error, setError] = useState<string | null>(null);
  const load = useCallback(() => {
    invoke<PendingRepo[]>("pending_setups").then(setPending, (e) => setError(String(e)));
  }, []);
  useEffect(load, [load, refresh]);
  const done = () => {
    setOpen(null);
    load();
    onDone?.();
  };
  const skip = (p: PendingRepo) =>
    invoke("skip_repo_setup", { name: p.repo }).then(done, (e) => setError(String(e)));

  if (!pending.length && !error) return null;
  return (
    <div className="setup-notice" role="region" aria-label="New repos">
      {error && <p role="alert">{error}</p>}
      <ul>
        {pending.map((p) => (
          <li key={p.repo}>
            <span className="grow">
              New repo found: <span className="repo">{p.repo}</span>
            </span>
            <button className="primary" onClick={() => setOpen(p)}>
              Set up
            </button>
            <button className="ghost" onClick={() => skip(p)} title="Keep the defaults and don't ask again">
              Skip
            </button>
          </li>
        ))}
      </ul>
      <RepoSetupDialog repo={open} onClose={() => setOpen(null)} onDone={done} onSkip={() => open && skip(open)} />
    </div>
  );
}

// Project (pick one, create one, or none), the clone found, and auto-review with what it costs.
function RepoSetupDialog({ repo, onClose, onDone, onSkip }: { repo: PendingRepo | null; onClose: () => void; onDone: () => void; onSkip: () => void }) {
  const [projects, setProjects] = useState<Project[]>([]);
  const [project, setProject] = useState<string>("");
  const [name, setName] = useState("");
  const [accounts, setAccounts] = useState<string[] | null>(null);
  const [account, setAccount] = useState("");
  const [ownLanes, setOwnLanes] = useState(false);
  const [link, setLink] = useState(true);
  const [autoReview, setAutoReview] = useState(false);
  const [cost, setCost] = useState<Cost | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!repo) return;
    setProject("");
    setName("");
    setOwnLanes(false);
    setLink(true);
    setAutoReview(false);
    setError(null);
    setAccounts(null);
    invoke<Project[]>("projects").then(setProjects, (e) => setError(String(e)));
    invoke<Cost>("auto_review_cost").then(setCost, () => setCost(null));
  }, [repo]);

  // Only accounts that can reach the repo may own a Project created for it.
  const creating = project === "new";
  useEffect(() => {
    if (!repo || !creating || accounts) return;
    invoke<string[]>("repo_accounts", { name: repo.repo }).then((a) => {
      setAccounts(a);
      setAccount(a[0] ?? "");
    }, (e) => setError(String(e)));
  }, [repo, creating, accounts]);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (!repo) return;
    setBusy(true);
    setError(null);
    try {
      let id = project === "" ? null : Number(project);
      if (creating) {
        id = await invoke<number>("create_project", { name, account });
        if (ownLanes) await invoke("set_lanes", { project: id, lanes: await invoke<string[]>("lanes", { project: null }) });
        // A failed setup after this point retries into the Project just made.
        setProjects((ps) => [...ps, { id: id!, name }]);
        setProject(String(id));
      }
      await invoke("set_up_repo", { name: repo.repo, project: id, clone: repo.clone && link ? repo.clone : null, autoReview });
      onDone();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal open={!!repo} onClose={onClose} error={error} title={repo ? `Set up ${repo.repo}` : ""}>
      <form className="stack-s" onSubmit={submit}>
        <label htmlFor="setup-project" className="field-label">
          Project
        </label>
        <select id="setup-project" value={project} onChange={(e) => setProject(e.target.value)}>
          <option value="">No Project</option>
          {projects.map((p) => (
            <option key={p.id} value={p.id}>
              {p.name}
            </option>
          ))}
          <option value="new">New Project…</option>
        </select>
        <p className="muted small">Its gh account and Issues board Lanes come from the Project.</p>
        {creating && (
          <>
            <label htmlFor="setup-name" className="field-label">
              Name
            </label>
            <input id="setup-name" value={name} onChange={(e) => setName(e.target.value)} />
            <label htmlFor="setup-account" className="field-label">
              gh account
            </label>
            {accounts === null ? (
              <p className="muted small">Checking which accounts can reach {repo?.repo}…</p>
            ) : accounts.length ? (
              <select id="setup-account" value={account} onChange={(e) => setAccount(e.target.value)}>
                {accounts.map((a) => (
                  <option key={a}>{a}</option>
                ))}
              </select>
            ) : (
              <p className="muted small">No gh account can reach {repo?.repo}.</p>
            )}
            <Toggle label="Own Lanes for this Project" on={ownLanes} onChange={setOwnLanes} />
            <p className="muted small">
              {ownLanes ? "Starts as a copy of the global Lanes; edit them in Settings → Repositories." : "Uses the global Lanes."}
            </p>
          </>
        )}
        {repo?.clone && (
          <label className="row">
            <input type="checkbox" checked={link} onChange={(e) => setLink(e.target.checked)} />
            <span>
              Link the local clone <code>{repo.clone}</code>
            </span>
          </label>
        )}
        <Toggle label="Auto-review" title="Review new PRs that need my review or are mine as they appear" on={autoReview} onChange={setAutoReview} />
        {cost && (
          <p className="muted small">
            {cost.text}{" "}
            {cost.guard_link && (
              <button
                type="button"
                className="linkbtn link"
                onClick={() => {
                  onClose();
                  openSettings("Review");
                }}
              >
                Change the guard
              </button>
            )}
          </p>
        )}
        <footer className="row end">
          <button type="button" className="ghost" onClick={onSkip} disabled={busy}>
            Skip
          </button>
          <button className="primary" disabled={busy || (creating && (!name.trim() || !account))}>
            Set up
          </button>
        </footer>
      </form>
    </Modal>
  );
}
