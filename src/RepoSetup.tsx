import { useCallback, useEffect, useState, type FormEvent, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Switch } from "@base-ui/react/switch";
import { Modal, Select, Toggle } from "./ui";
import { useCommands, type Command } from "./commands";

type PendingRepo = { repo: string; clone: string | null; tracked: boolean };
type Project = { id: number; name: string };
type Cost = { text: string; guard_link: boolean };

export function openSettings(category: string, newProject?: string[]) {
  window.dispatchEvent(new CustomEvent("lgtm-settings", { detail: { category, newProject } }));
}

/** `children` show once no repo waits for its setup. */
export function RepoSetupNotice({ refresh, onDone, children }: { refresh?: unknown; onDone?: () => void; children?: ReactNode }) {
  const [pending, setPending] = useState<PendingRepo[] | null>(null);
  const [open, setOpen] = useState<PendingRepo | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const load = useCallback(() => {
    invoke<PendingRepo[]>("pending_setups").then(setPending, (e) => setError(String(e)));
  }, []);
  useEffect(load, [load, refresh]);
  const repos = pending ?? [];
  const done = () => {
    setOpen((p) => (p && repos[repos.findIndex((r) => r.repo === p.repo) + 1]) ?? null);
    load();
    onDone?.();
  };
  const skip = (p: PendingRepo) =>
    invoke("skip_repo_setup", { name: p.repo }).then(done, (e) => setError(String(e)));
  const skipAll = async () => {
    setBusy(true);
    try {
      for (const p of repos) await invoke("skip_repo_setup", { name: p.repo });
    } catch (e) {
      setError(String(e));
    }
    setBusy(false);
    done();
  };

  useCommands(() =>
    repos.flatMap((p): Command[] => [
      { group: "This page", label: `Set up ${p.repo}`, words: "new repo", run: () => setOpen(p) },
      { group: "This page", label: `Skip setup of ${p.repo}`, words: "new repo", find: true, run: () => skip(p) },
    ]),
  );

  if (!pending && !error) return null;
  if (!repos.length && !error) return children;
  return (
    <div className="setup-notice" role="region" aria-label="New repos">
      {error && <p role="alert">{error}</p>}
      {repos.length > 0 && (
        <ul>
          <li>
            <span className="names" title={repos.map((p) => p.repo).join("\n")}>
              {repos.length === 1 ? "New repo found: " : `${repos.length} new repos found: `}
              <span className="repo">{repos.map((p) => p.repo).join(", ")}</span>
            </span>
            <button onClick={() => setOpen(repos[0])} disabled={busy}>
              Set up
            </button>
            <button className="ghost" onClick={skipAll} disabled={busy} title="Keep the defaults and don't ask again">
              {repos.length === 1 ? "Skip" : "Skip all"}
            </button>
          </li>
        </ul>
      )}
      <RepoSetupDialog repo={open} onClose={() => setOpen(null)} onDone={done} onSkip={() => open && skip(open)} />
    </div>
  );
}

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
        <p className="muted">New repo found. Which Project does it belong to? Its gh account and Issues Lanes come from the Project.</p>
        <div className="pills" role="group" aria-label="Project">
          {[...projects.map((p) => [String(p.id), p.name]), ["", "No Project"], ["new", "+ New Project"]].map(([v, label]) => (
            <button key={v} type="button" className="pill" aria-pressed={project === v} onClick={() => setProject(v)}>
              {label}
            </button>
          ))}
        </div>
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
              <Select id="setup-account" value={account} onPick={setAccount} options={accounts.map((a) => ({ value: a, label: a, icon: "person" }))} />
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
          <Option label="Link local clone" on={link} onChange={setLink}>
            <code>{repo.clone}</code>
          </Option>
        )}
        <Option label="Auto-review" on={autoReview} onChange={setAutoReview}>
          {cost && (
            <>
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
            </>
          )}
        </Option>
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

function Option({ label, on, onChange, children }: { label: string; on: boolean; onChange: (on: boolean) => void; children: ReactNode }) {
  return (
    <div className="setup-opt">
      <Switch.Root className="switch" checked={on} onCheckedChange={onChange} aria-label={label}>
        <Switch.Thumb className="thumb" />
      </Switch.Root>
      <div>
        <strong>{label}</strong>
        <p className="muted small">{children}</p>
      </div>
    </div>
  );
}
