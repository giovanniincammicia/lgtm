import { FormEvent, useCallback, useEffect, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getVersion } from "@tauri-apps/api/app";
import { ModelPicker, type ModelChoice } from "./RunPanel";
import { Doctor } from "./Doctor";
import { PromptsSection } from "./Prompts";
import { RepoSetupNotice } from "./RepoSetup";
import { Choice, Field, Icon, Modal, Resizer, Seg, Select, Toggle } from "./ui";
import { copyText } from "./Post";
import { toast } from "./toast";
import { useCommands, type Command } from "./commands";

type Account = { login: string; active: boolean; ok: boolean };
type Project = { id: number; name: string; account: string; account_available: boolean };
type Repo = {
  id: number;
  name: string;
  project: number | null;
  auto_review: boolean;
  first_seen: string;
  clone: string | null;
  cached: boolean;
};
type PickerRepo = { name: string; project: number | null };
type CloneProposal = { repo: string; path: string; tracked: boolean };

/** What each one holds, for the command bar. */
export const CATEGORIES = {
  Repositories: "Repos, Projects, clones, Auto-review, a Project's Lanes",
  Review: "Model, large diff, time limit, pause auto-review",
  AI: "Chat model, prompts",
  Integrations: "Editor, triage, Inbox refresh, updates, Lanes",
  Doctor: "Checks the tools lgtm needs",
  About: "Version, source code, licences",
};
type Category = keyof typeof CATEGORIES;

export function Settings({ start, newProject }: { start?: Category; newProject?: string[] }) {
  const [cat, setCat] = useState<Category>(start ?? "Repositories");
  return (
    <div className="settings">
      <Resizer name="settings-side-w" edge="left" />
      <nav className="side" aria-label="Settings categories">
        {(Object.keys(CATEGORIES) as Category[]).map((c) => (
          <button key={c} className="side-item" aria-current={c === cat ? "page" : undefined} onClick={() => setCat(c)}>
            {c}
          </button>
        ))}
      </nav>
      <div className="pane">
        {cat === "Repositories" ? (
          <Repositories newProject={newProject} />
        ) : cat === "Review" ? (
          <ReviewPane />
        ) : cat === "AI" ? (
          <AssistantPane />
        ) : cat === "Integrations" ? (
          <IntegrationsPane />
        ) : cat === "Doctor" ? (
          <Doctor />
        ) : (
          <AboutPane />
        )}
      </div>
    </div>
  );
}

function PaneHead({ title, sub, children }: { title: string; sub?: ReactNode; children?: ReactNode }) {
  return (
    <header className="pane-head">
      <div>
        <h1>{title}</h1>
        {sub && <p className="muted">{sub}</p>}
      </div>
      {children && <div className="row">{children}</div>}
    </header>
  );
}

const REPO = "https://github.com/giovanniincammicia/lgtm";

// Third-party names stay in the bundled files the Licences button opens, never in this copy.
function AboutPane() {
  const [version, setVersion] = useState("");
  const [note, setNote] = useState<NoteState>(null);
  useEffect(() => {
    getVersion().then(setVersion, () => {});
  }, []);
  const openSource = () => invoke("open_url", { url: REPO }).catch((e) => setNote(failed(e)));
  const openLicences = () => invoke("open_licences").then(() => setNote(null), (e) => setNote(failed(e)));
  useCommands(() => [
    { group: "This page", label: "Open on GitHub", detail: "Source code", run: openSource },
    { group: "This page", label: "Licences", run: openLicences },
  ]);
  return (
    <section>
      <PaneHead title="About" sub="Version, author and licences." />
      <div className="fields">
        <Field label="Version">
          <span className="mono">{version}</span>
        </Field>
        <Field label="Made by">Giovanni Incammicia</Field>
        <Field label="Source code" hint={REPO.replace("https://", "")}>
          <button onClick={openSource}>Open on GitHub</button>
        </Field>
        <Field label="Licence" hint="Apache-2.0" note={<Note note={note} />}>
          <button onClick={openLicences}>Licences</button>
        </Field>
      </div>
    </section>
  );
}

function ReviewPane() {
  return (
    <section>
      <PaneHead title="Review" sub="How Runs go and which Findings show." />
      <h2 className="sub">Runs</h2>
      <div className="fields">
        <ModelSetting
          label="Model"
          hint="What the Review button runs with unless another is picked there."
          load={() => invoke<ModelChoice>("review_model")}
          save={(c) => invoke("set_review_model", { model: c.model, effort: c.effort })}
        />
        <NumberSetting
          id="large-diff-lines"
          label="Large diff above"
          hint="Counted after stripping lockfiles, generated and vendored files. Above it, the agent gets the list of Changes without the diff and fetches each Change as it needs it."
          unit="lines"
          min={1}
          load={() => invoke<number>("large_diff_lines")}
          save={(n) => invoke("set_large_diff_lines", { lines: n })}
        />
        <NumberSetting
          id="run-timeout"
          label="Stop a review after"
          hint="A stuck Run is cut off and marked interrupted, so it never blocks the queue."
          unit="min"
          min={1}
          max={240}
          load={() => invoke<number>("run_timeout_minutes")}
          save={(n) => invoke("set_run_timeout_minutes", { minutes: n })}
        />
        <NumberSetting
          id="subscription-guard"
          label="Pause auto-review above"
          hint="Subscription logins only: share of the 5-hour window. Queued automatic reviews wait until it resets; reviews you start and chat always go through. API-key, Bedrock and Vertex logins never pause."
          unit="%"
          min={1}
          max={100}
          load={() => invoke<number>("subscription_guard")}
          save={(n) => invoke("set_subscription_guard", { percent: n })}
        />
      </div>
    </section>
  );
}

function AssistantPane() {
  return (
    <section>
      <PaneHead title="AI" sub="Chat defaults and the prompts the agent gets." />
      <h2 className="sub">Chat</h2>
      <div className="fields">
        <ModelSetting
          label="New Threads use"
          hint="Each Thread can switch at any time."
          load={() => invoke<ModelChoice>("chat_default")}
          save={(c) => invoke("set_chat_default", { model: c.model, effort: c.effort })}
        />
      </div>
      <PromptsSection />
    </section>
  );
}

function IntegrationsPane() {
  return (
    <section>
      <PaneHead title="Integrations" sub="Your editor, triage sessions, the Issues board, the Inbox refresh and update checks." />
      <div className="fields">
        <EditorSetting />
        <TriageSetting />
        <AfterCreateSetting />
        <NumberSetting
          id="poll-minutes"
          label="Refresh Inbox every"
          hint="While the window is open."
          unit="min"
          min={1}
          max={60}
          load={() => invoke<{ poll_minutes: number }>("inbox").then((i) => i.poll_minutes)}
          save={(n) => invoke("set_poll_minutes", { minutes: n })}
        />
        <UpdatesSetting />
      </div>
      <h2 className="sub">Issues board</h2>
      <Lanes project={null} />
    </section>
  );
}

function Lanes({ project }: { project: number | null }) {
  const [lanes, setLanes] = useState<string[] | null | undefined>(undefined);
  const [note, setNote] = useState<NoteState>(null);
  const load = useCallback(() => {
    invoke<string[] | null>("lanes", { project }).then(setLanes, (e) => setNote(failed(e)));
  }, [project]);
  useEffect(load, [load]);
  const save = async (next: string[] | null) => {
    try {
      await invoke("set_lanes", { project, lanes: next });
      setLanes(next);
      setNote(saved);
    } catch (e) {
      setNote(failed(e));
      load();
    }
  };
  if (lanes === undefined) return note ? <Note note={note} /> : null;
  return (
    <div className="stack-s">
      <p className="muted small">
        Each Lane is one GitHub label. An Issue sits in the first Lane whose label it carries; Triage takes the rest.
        <Note note={note} />
      </p>
      {project !== null && (
        <Toggle
          label="Own Lanes for this Project"
          on={lanes !== null}
          onChange={(on) =>
            on ? invoke<string[]>("lanes", { project: null }).then((g) => save(g ?? []), (e) => setNote(failed(e))) : save(null)
          }
        />
      )}
      {lanes !== null && <LaneList project={project} lanes={lanes} onChange={save} />}
    </div>
  );
}

function LaneList({ project, lanes, onChange }: { project: number | null; lanes: string[]; onChange: (l: string[]) => void }) {
  const [label, setLabel] = useState("");
  const [known, setKnown] = useState<string[]>([]);
  useEffect(() => {
    invoke<string[]>("repo_labels", { project }).then(setKnown, () => setKnown([]));
  }, [project]);
  const offered = known.filter((k) => !lanes.some((l) => l.toLowerCase() === k.toLowerCase()));
  const move = (i: number, by: number) => {
    const l = [...lanes];
    [l[i], l[i + by]] = [l[i + by], l[i]];
    onChange(l);
  };
  const add = (e: FormEvent) => {
    e.preventDefault();
    if (!label.trim()) return;
    onChange([...lanes, label.trim()]);
    setLabel("");
  };
  return (
    <>
      <ul className="list">
        <li className="list-row">
          <span>Triage</span>
          <span className="muted small">Issues no other Lane claims</span>
        </li>
        {lanes.map((l, i) => (
          <li key={l} className="list-row">
            <code>{l}</code>
            <span className="grow" />
            <span className="lane-moves">
              <button className="icon" title="Move up" aria-label={`Move ${l} up`} disabled={i === 0} onClick={() => move(i, -1)}>
                ↑
              </button>
              <button className="icon" title="Move down" aria-label={`Move ${l} down`} disabled={i === lanes.length - 1} onClick={() => move(i, 1)}>
                ↓
              </button>
            </span>
            <button className="ghost" aria-label={`Remove ${l}`} onClick={() => onChange(lanes.filter((_, j) => j !== i))}>
              Remove
            </button>
          </li>
        ))}
      </ul>
      <form className="row" onSubmit={add}>
        <input aria-label="Label for a new Lane" placeholder="label" list="lane-labels" value={label} onChange={(e) => setLabel(e.target.value)} spellCheck={false} />
        <datalist id="lane-labels">
          {offered.map((l) => (
            <option key={l} value={l} />
          ))}
        </datalist>
        <button disabled={!label.trim()}>Add Lane</button>
      </form>
    </>
  );
}

function Note({ note }: { note: NoteState }) {
  if (!note) return null;
  return note.ok ? (
    <span role="status"> {note.text}</span>
  ) : (
    <span role="alert" className="error">
      {" "}
      {note.text}
    </span>
  );
}
type NoteState = { ok: boolean; text: string } | null;
const saved = { ok: true, text: "Saved." };
const failed = (e: unknown) => ({ ok: false, text: String(e) });

function NumberSetting(props: {
  id: string;
  label: string;
  hint: string;
  unit: string;
  min: number;
  max?: number;
  load: () => Promise<number>;
  save: (n: number) => Promise<unknown>;
}) {
  const [value, setValue] = useState("");
  const [stored, setStored] = useState("");
  const [note, setNote] = useState<NoteState>(null);
  useEffect(() => {
    props.load().then(
      (n) => {
        setValue(String(n));
        setStored(String(n));
      },
      (e) => setNote(failed(e)),
    );
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once, on open
  }, []);
  const save = () => {
    if (value === stored) return;
    props.save(Number(value)).then(() => {
      setStored(value);
      setNote(saved);
    }, (e) => setNote(failed(e)));
  };
  return (
    <Field
      label={props.label}
      htmlFor={props.id}
      hint={props.hint}
      note={<Note note={note} />}
    >
      <form
        className="row"
        onSubmit={(e) => {
          e.preventDefault();
          save();
        }}
      >
        <input
          id={props.id}
          type="number"
          className="narrow"
          min={props.min}
          max={props.max}
          value={value}
          onChange={(e) => setValue(e.target.value)}
          onBlur={save}
        />
        <span className="muted small">{props.unit}</span>
      </form>
    </Field>
  );
}

function ModelSetting(props: {
  label: string;
  hint: string;
  load: () => Promise<ModelChoice>;
  save: (c: ModelChoice) => Promise<unknown>;
}) {
  const [choice, setChoice] = useState<ModelChoice | null>(null);
  const [note, setNote] = useState<NoteState>(null);
  useEffect(() => {
    props.load().then(
      (c) => {
        setChoice(c);
        if (c.warning) setNote({ ok: true, text: c.warning });
      },
      (e) => setNote(failed(e)),
    );
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once, on open
  }, []);
  const pick = (c: ModelChoice) => {
    setChoice(c);
    props.save(c).then(() => setNote(saved), (e) => setNote(failed(e)));
  };
  return (
    <Field
      label={props.label}
      hint={props.hint}
      note={<Note note={note} />}
    >
      <ModelPicker value={choice} onChange={pick} label={props.label} />
    </Field>
  );
}

const TRIAGE_TARGETS: Parameters<typeof Select>[0]["options"] = [
  { value: "desktop", label: "Claude desktop app", icon: "desktop", about: "New session in the app, in the repo's linked clone." },
  { value: "orca", label: "Orca", icon: "orca", about: "The linked clone must be one of its workspaces." },
  { value: "terminal", label: "Terminal", icon: "terminal", about: "New session in a terminal window, in the linked clone." },
];

const turn = (name: string, on: boolean, change: (on: boolean) => void): Command => ({
  group: "This page",
  label: `Turn ${on ? "off" : "on"} ${name}`,
  run: () => change(!on),
});

function TriageSetting() {
  const [target, setTarget] = useState("desktop");
  const [note, setNote] = useState<NoteState>(null);
  useEffect(() => {
    invoke<string>("triage_target").then(setTarget, (e) => setNote(failed(e)));
  }, []);
  const change = (t: string) => {
    setTarget(t);
    invoke("set_triage_target", { target: t }).then(() => setNote(saved), (e) => setNote(failed(e)));
  };
  useCommands(() =>
    TRIAGE_TARGETS.filter((o) => o.value !== target).map((o) => ({ group: "This page", label: `Open triage in ${o.label}`, run: () => change(o.value) })),
  );
  return (
    <Field
      label="Open triage in"
      htmlFor="triage-target"
      hint="If the app can't be reached, triage opens in the terminal."
      note={<Note note={note} />}
    >
      <Select
        id="triage-target"
        value={target}
        onPick={change}
        options={TRIAGE_TARGETS}
      />
    </Field>
  );
}

// Off, the app makes no update request at all.
function UpdatesSetting() {
  const [on, setOn] = useState<boolean | null>(null);
  const [note, setNote] = useState<NoteState>(null);
  useEffect(() => {
    invoke<boolean>("check_updates").then(setOn, (e) => setNote(failed(e)));
  }, []);
  const change = (next: boolean) => {
    setOn(next);
    invoke("set_check_updates", { on: next }).then(() => setNote(saved), (e) => setNote(failed(e)));
  };
  useCommands(() => (on === null ? [] : [turn("Check for updates", on, change)]));
  return (
    <Field label="Check for updates" hint="At launch. A newer version shows in the Inbox; nothing installs until you pick Update." note={<Note note={note} />}>
      {on !== null && <Toggle label={on ? "On" : "Off"} name="Check for updates" on={on} onChange={change} />}
    </Field>
  );
}

function AfterCreateSetting() {
  const [on, setOn] = useState<boolean | null>(null);
  const [note, setNote] = useState<NoteState>(null);
  useEffect(() => {
    invoke<string>("after_create_issue").then((then) => setOn(then === "triage"), (e) => setNote(failed(e)));
  }, []);
  const change = (next: boolean) => {
    setOn(next);
    invoke("set_after_create_issue", { then: next ? "triage" : "nothing" }).then(() => setNote(saved), (e) => setNote(failed(e)));
  };
  useCommands(() => (on === null ? [] : [turn("Open triage after creating an Issue", on, change)]));
  return (
    <Field
      label="Open triage after creating an Issue"
      hint="From a Finding. When off, the Issue badge offers Triage while the Issue is untriaged."
      note={<Note note={note} />}
    >
      {on !== null && <Toggle label={on ? "On" : "Off"} name="Open triage after creating an Issue" on={on} onChange={change} />}
    </Field>
  );
}

function EditorSetting() {
  const [command, setCommand] = useState("");
  const [stored, setStored] = useState("");
  const [note, setNote] = useState<NoteState>(null);
  useEffect(() => {
    invoke<string | null>("editor_command").then((c) => {
      setCommand(c ?? "");
      setStored(c ?? "");
    }, (e) => setNote(failed(e)));
  }, []);
  const save = (e?: FormEvent) => {
    e?.preventDefault();
    if (command === stored) return;
    invoke("set_editor_command", { command }).then(() => {
      setStored(command);
      setNote(saved);
    }, (e) => setNote(failed(e)));
  };
  return (
    <Field
      label="Open in editor with"
      htmlFor="editor-command"
      hint="{file} becomes the file's full path in the repo's linked clone, {line} the line. Run without a shell, so {file} needs no quoting; wrap a program path that has spaces in double quotes."
      note={<Note note={note} />}
    >
      <form onSubmit={save}>
        <input
          id="editor-command"
          className="mono wide"
          value={command}
          onChange={(e) => setCommand(e.target.value)}
          onBlur={() => save()}
          placeholder="editor --goto {file}:{line}"
          spellCheck={false}
        />
      </form>
    </Field>
  );
}

type Act = <T = void>(cmd: string, args?: Record<string, unknown>) => Promise<T>;
type Dialog =
  | { kind: "add"; tab: "folder" | "scan" }
  | { kind: "roots" }
  | { kind: "new-project"; tick?: string[] }
  | { kind: "delete"; project: Project }
  | { kind: "pick"; project: Project }
  | { kind: "lanes"; project: Project }
  | { kind: "link"; repo: Repo };

function Repositories({ newProject }: { newProject?: string[] }) {
  const [accounts, setAccounts] = useState<Account[] | null>(null);
  const [projects, setProjects] = useState<Project[]>([]);
  const [repos, setRepos] = useState<Repo[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [dialog, setDialog] = useState<Dialog | null>(newProject ? { kind: "new-project", tick: newProject } : null);
  const [renaming, setRenaming] = useState<number | null>(null);

  const load = useCallback(() => {
    Promise.all([invoke<Account[]>("accounts"), invoke<Project[]>("projects"), invoke<Repo[]>("repos")]).then(
      ([a, p, r]) => {
        setAccounts(a);
        setProjects(p);
        setRepos(r);
        setError(null);
      },
      (e) => setError(String(e)),
    );
  }, []);
  useEffect(load, [load]);

  // Runs a change, then reloads; a refused change shows its reason and rejects, so a dialog stays open.
  const act: Act = <T,>(cmd: string, args?: Record<string, unknown>) =>
    invoke<T>(cmd, args).then(
      (r) => {
        load();
        return r;
      },
      (e) => {
        setError(String(e));
        throw e;
      },
    );
  const close = () => setDialog(null);
  const open = (d: Dialog) => {
    setError(null);
    setDialog(d);
  };
  const clearCache = () =>
    act("clear_cache").then(() => toast("Cache clones removed"), () => {});

  const groups: { project: Project | null; repos: Repo[] }[] = [
    ...projects.map((p) => ({ project: p, repos: repos.filter((r) => r.project === p.id) })),
    { project: null, repos: repos.filter((r) => r.project === null) },
  ].filter((g) => g.project || g.repos.length);

  useCommands(() => [
    { group: "This page", label: "Add repo", run: () => open({ kind: "add", tab: "folder" }) },
    { group: "This page", label: "Clear cache clones", run: clearCache },
    ...projects.flatMap((p): Command[] => {
      const it = (label: string, run: () => void, off?: string | null): Command => ({ id: `${label} ${p.id}`, group: "This page", label, detail: p.name, off, run });
      const signedOut = p.account_available ? null : `gh is no longer logged in to ${p.account}. Run gh auth login, then reload.`;
      return [
        it("Add from GitHub", () => open({ kind: "pick", project: p }), signedOut),
        ...(signedOut ? [it("Reload accounts", load)] : []),
        it("Issues board Lanes", () => open({ kind: "lanes", project: p })),
        it("Rename", () => setRenaming(p.id)),
        it("Delete project", () => open({ kind: "delete", project: p })),
      ];
    }),
  ]);

  return (
    <section>
      <PaneHead title="Repositories" />
      <div className="row" style={{ marginBottom: "var(--s4)" }}>
        <button className="primary" onClick={() => open({ kind: "add", tab: "folder" })}>
          <Icon name="plus" /> Add repo
        </button>
        <button onClick={() => open({ kind: "new-project" })} disabled={!accounts?.length}>
          New Project
        </button>
      </div>
      {error && <p role="alert">{error}</p>}
      <RepoSetupNotice refresh={repos} onDone={load} />
      {accounts === null && !error && <p className="muted">Reading accounts from gh…</p>}
      {accounts?.length === 0 && (
        <p>
          gh is not logged in to any GitHub account. Run <code>gh auth login</code>, then{" "}
          <button className="linkbtn" onClick={load}>
            reload accounts
          </button>
          .
        </p>
      )}
      <div className="stack">
        {groups.map(({ project: p, repos: rs }) => (
          <section key={p?.id ?? "none"}>
            <header className="group-head">
              {p && renaming === p.id ? (
                <input
                  className="rename"
                  aria-label="Project name"
                  defaultValue={p.name}
                  autoFocus
                  onKeyDown={(e) => {
                    if (e.key === "Escape") e.currentTarget.value = p.name;
                    if (e.key === "Enter" || e.key === "Escape") e.currentTarget.blur();
                  }}
                  onBlur={(e) => {
                    const name = e.currentTarget.value.trim();
                    setRenaming(null);
                    if (name && name !== p.name) act("rename_project", { id: p.id, name }).catch(() => {});
                  }}
                />
              ) : (
                <h2>
                  {p ? (
                    <button className="name" title="Rename" onClick={() => setRenaming(p.id)}>
                      {p.name}
                    </button>
                  ) : (
                    "No Project"
                  )}
                </h2>
              )}
              {p && (
                <Choice
                  label="Change account"
                  className={p.account_available ? "chip" : "chip warn"}
                  trigger={
                    <>
                      {p.account}
                      {!p.account_available && " · signed out"} <span aria-hidden>▾</span>
                    </>
                  }
                  value={p.account}
                  options={[
                    ...(accounts?.some((a) => a.login === p.account) ? [] : [{ value: p.account, label: `${p.account} (signed out)`, disabled: true }]),
                    ...(accounts ?? []).map((a) => ({ value: a.login, label: a.login })),
                  ]}
                  onPick={(account) => act("set_project_account", { id: p.id, account }).catch(() => {})}
                />
              )}
              {p && !p.account_available && (
                <button className="linkbtn" title={`gh is no longer logged in to ${p.account}. Run gh auth login, then reload.`} onClick={load}>
                  Reload accounts
                </button>
              )}
              <span className="grow" />
              {p && (
                <>
                  <span className="hover-acts">
                    <button className="icon" aria-label="Issues board Lanes" title="Issues board Lanes" onClick={() => open({ kind: "lanes", project: p })}>
                      <Icon name="lanes" />
                    </button>
                    <button className="icon danger-ink" aria-label="Delete project" title="Delete project" onClick={() => open({ kind: "delete", project: p })}>
                      <Icon name="trash" />
                    </button>
                  </span>
                  <button className="ghost" onClick={() => open({ kind: "pick", project: p })} disabled={!p.account_available}>
                    <Icon name="github" /> Add from GitHub
                  </button>
                </>
              )}
            </header>
            <ul className="list">
              {rs.map((r) => (
                <RepoRow key={r.id} repo={r} projects={projects} act={act} onLink={() => open({ kind: "link", repo: r })} />
              ))}
              {!rs.length && <li className="list-row muted">No repos yet.</li>}
            </ul>
          </section>
        ))}
      </div>
      <h2 className="sub">Cache clones</h2>
      <div className="row">
        <p className="muted grow">Copies the app made for repos with no linked clone. They are made again on the next review.</p>
        <button onClick={clearCache}>Clear cache clones</button>
      </div>

      <AddRepoDialog
        open={dialog?.kind === "add"}
        tab={dialog?.kind === "add" ? dialog.tab : "folder"}
        onTab={(tab) => setDialog({ kind: "add", tab })}
        onRoots={() => open({ kind: "roots" })}
        onClose={close}
        onAdded={(name) => {
          toast(`Added ${name}`);
          load();
        }}
      />
      <ScanRootsDialog open={dialog?.kind === "roots"} onClose={close} onSaved={() => setDialog({ kind: "add", tab: "scan" })} />
      <NewProjectDialog
        open={dialog?.kind === "new-project"}
        error={error}
        accounts={accounts ?? []}
        ungrouped={repos.filter((r) => r.project === null).map((r) => r.name)}
        tick={dialog?.kind === "new-project" ? dialog.tick : undefined}
        act={act}
        onClose={close}
      />
      <TextDialog
        error={error}
        open={dialog?.kind === "link"}
        title={dialog?.kind === "link" ? `Clone folder for ${dialog.repo.name}` : ""}
        label="Folder"
        mono
        placeholder="/path/to/a/clone"
        hint="Its GitHub remote must be this repo."
        initial={dialog?.kind === "link" ? (dialog.repo.clone ?? "") : ""}
        submit="Link"
        onSubmit={(path) => dialog?.kind === "link" && act("link_clone", { name: dialog.repo.name, path }).then(close)}
        onClose={close}
      />
      <Modal open={dialog?.kind === "delete"} onClose={close} error={error} title={dialog?.kind === "delete" ? `Delete ${dialog.project.name}?` : ""}>
        <p className="muted">Its repos move to No Project. Their Reviews are kept.</p>
        <footer className="row end">
          <button className="ghost" onClick={close}>
            Keep
          </button>
          <button
            className="danger"
            onClick={() => dialog?.kind === "delete" && act("delete_project", { id: dialog.project.id }).then(close, () => {})}
          >
            Delete project
          </button>
        </footer>
      </Modal>
      <Modal open={dialog?.kind === "lanes"} onClose={close} title={dialog?.kind === "lanes" ? `${dialog.project.name} Lanes` : ""}>
        {dialog?.kind === "lanes" && <Lanes project={dialog.project.id} />}
        <footer className="row end">
          <button onClick={close}>Done</button>
        </footer>
      </Modal>
      <Modal open={dialog?.kind === "pick"} onClose={close} error={error} title={dialog?.kind === "pick" ? `Add repos to ${dialog.project.name}` : ""}>
        {dialog?.kind === "pick" && <RepoPicker project={dialog.project} projects={projects} act={act} />}
        <footer className="row end">
          <button onClick={close}>Done</button>
        </footer>
      </Modal>
    </section>
  );
}

function RepoRow({ repo: r, projects, act, onLink }: { repo: Repo; projects: Project[]; act: Act; onLink: () => void }) {
  const quiet = (p: Promise<void>) => p.catch(() => {});
  const copyPath = () => quiet(copyText(r.clone!));
  const move = (project: number | null) => quiet(act("move_repo", { name: r.name, project }));
  const untrack = () => quiet(act("untrack_repo", { name: r.name }));
  const autoReview = (on: boolean) => quiet(act("set_repo_auto_review", { name: r.name, on }));
  const cloneLabel = r.clone ? "Change clone folder" : "Link a local clone";
  const places = [...projects.map((p) => ({ value: p.id as number | null, label: p.name })), { value: null, label: "No Project" }];
  useCommands(() => {
    const it = (label: string, run: () => void): Command => ({ group: "Repos", label, detail: r.name, find: true, run });
    return [
      it(`Turn ${r.auto_review ? "off" : "on"} Auto-review`, () => autoReview(!r.auto_review)),
      ...(r.clone ? [it("Copy path", copyPath)] : []),
      it(cloneLabel, onLink),
      ...places.filter((p) => p.value !== r.project).map((p) => ({ ...it(`Move to ${p.label}`, () => move(p.value)), id: `${r.name} ${p.value}` })),
      it("Untrack", untrack),
    ];
  });
  return (
    <li className="list-row">
      <span className="repo" title={r.name}>
        {r.name}
      </span>
      {r.clone ? (
        <span className="clone" title={r.clone}>
          <i className="cdot ok" />
          Linked clone
        </span>
      ) : r.cached ? (
        <span className="clone muted" title="Cache clone in the app's cache folder">
          <i className="cdot" />
          Cache
        </span>
      ) : (
        <span className="clone muted" title="A cache clone is made on first review">
          <i className="cdot hollow" />
          Not cloned
        </span>
      )}
      <span className="grow" />
      <span className="hover-acts">
        {r.clone && (
          <button className="icon" aria-label="Copy path" title="Copy path" onClick={copyPath}>
            <Icon name="copy" />
          </button>
        )}
        <button className="icon" aria-label={cloneLabel} title={cloneLabel} onClick={onLink}>
          <Icon name="folder" />
        </button>
        <Choice
          label="Move to project"
          className="icon"
          trigger={<Icon name="move" />}
          value={r.project}
          options={places}
          onPick={move}
        />
        <button
          className="icon danger-ink"
          aria-label="Untrack"
          title="Untrack: leaves its Project and the Inbox. Reviews are kept; add it again any time."
          onClick={untrack}
        >
          <Icon name="x" />
        </button>
      </span>
      <Toggle
        label="Auto-review"
        name={`Auto-review ${r.name}`}
        title="Review new PRs that need my review or are mine as they appear"
        on={r.auto_review}
        onChange={autoReview}
      />
    </li>
  );
}

function TextDialog(props: {
  open: boolean;
  error: string | null;
  title: string;
  label: string;
  initial: string;
  submit: string;
  mono?: boolean;
  placeholder?: string;
  hint?: string;
  onSubmit: (v: string) => unknown;
  onClose: () => void;
}) {
  const [value, setValue] = useState(props.initial);
  useEffect(() => {
    if (props.open) setValue(props.initial);
  }, [props.open, props.initial]);
  return (
    <Modal open={props.open} onClose={props.onClose} title={props.title} error={props.error}>
      <form
        className="stack-s"
        onSubmit={(e) => {
          e.preventDefault();
          if (value.trim()) Promise.resolve(props.onSubmit(value.trim())).catch(() => {});
        }}
      >
        <label htmlFor="text-dialog" className="field-label">
          {props.label}
        </label>
        <input
          id="text-dialog"
          className={props.mono ? "mono" : undefined}
          placeholder={props.placeholder}
          value={value}
          onChange={(e) => setValue(e.target.value)}
          spellCheck={false}
          autoFocus
        />
        {props.hint && <p className="muted small">{props.hint}</p>}
        <footer className="row end">
          <button type="button" className="ghost" onClick={props.onClose}>
            Cancel
          </button>
          <button className="primary" disabled={!value.trim()}>
            {props.submit}
          </button>
        </footer>
      </form>
    </Modal>
  );
}

function NewProjectDialog(props: {
  open: boolean;
  error: string | null;
  accounts: Account[];
  ungrouped: string[];
  tick?: string[];
  act: Act;
  onClose: () => void;
}) {
  const { open, error, accounts, ungrouped, tick, act, onClose } = props;
  const [name, setName] = useState("");
  const [account, setAccount] = useState("");
  const [picked, setPicked] = useState<Set<string>>(new Set());
  useEffect(() => {
    if (!open) return;
    setName("");
    setAccount((accounts.find((a) => a.active) ?? accounts[0])?.login ?? "");
    setPicked(new Set(tick));
  }, [open, accounts, tick]);
  const create = async (e: FormEvent) => {
    e.preventDefault();
    // act shows any refusal. A refused create keeps the dialog open; once the Project exists it
    // closes either way, so a retry can't create it twice.
    const id = await act<number>("create_project", { name, account }).catch(() => null);
    if (id === null) return;
    try {
      for (const repo of ungrouped.filter((r) => picked.has(r))) await act("move_repo", { name: repo, project: id });
    } catch {
    }
    onClose();
  };
  const flip = (repo: string) =>
    setPicked((s) => {
      const n = new Set(s);
      if (!n.delete(repo)) n.add(repo);
      return n;
    });
  return (
    <Modal open={open} onClose={onClose} title="New Project" error={error}>
      <form className="stack-s" onSubmit={create}>
        <label htmlFor="new-project-name" className="field-label">
          Name
        </label>
        <input id="new-project-name" value={name} onChange={(e) => setName(e.target.value)} autoFocus />
        <label htmlFor="new-project-account" className="field-label">
          gh account
        </label>
        <Select
          id="new-project-account"
          value={account}
          onPick={setAccount}
          options={accounts.map((a) => ({
            value: a.login,
            label: a.login,
            icon: a.ok ? "person" : "alert",
            about: !a.ok ? "gh couldn't confirm this login. Try later, or run gh auth login." : a.active ? "The active account in gh." : undefined,
          }))}
        />
        {ungrouped.length > 0 && (
          <div role="group" aria-labelledby="new-project-repos">
            <span id="new-project-repos" className="field-label">
              Repos to move in
            </span>
            <ul className="setup-repos">
              {ungrouped.map((r) => (
                <li key={r}>
                  <label className="row">
                    <input type="checkbox" checked={picked.has(r)} onChange={() => flip(r)} />
                    <span className="repo">{r}</span>
                  </label>
                </li>
              ))}
            </ul>
          </div>
        )}
        <footer className="row end">
          <button type="button" className="ghost" onClick={onClose}>
            Cancel
          </button>
          <button className="primary" disabled={!name.trim() || !account}>
            Create
          </button>
        </footer>
      </form>
    </Modal>
  );
}

function ScanRootsDialog({ open, onClose, onSaved }: { open: boolean; onClose: () => void; onSaved: () => void }) {
  const [roots, setRoots] = useState("");
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (!open) return;
    setError(null);
    invoke<string[]>("repos_folders").then((r) => setRoots(r.join("\n")), (e) => setError(String(e)));
  }, [open]);
  const save = (e: FormEvent) => {
    e.preventDefault();
    const list = roots.split("\n").map((r) => r.trim()).filter(Boolean);
    invoke("set_repos_folders", { roots: list }).then(onSaved, (e) => setError(String(e)));
  };
  return (
    <Modal open={open} onClose={onClose} title="Repos folders">
      <form className="stack-s" onSubmit={save}>
        <label htmlFor="repos-folders" className="field-label">
          One folder per line
        </label>
        <textarea id="repos-folders" className="mono" rows={4} value={roots} onChange={(e) => setRoots(e.target.value)} />
        <p className="muted small">Searched three levels deep for clones of GitHub repos.</p>
        {error && <p role="alert">{error}</p>}
        <footer className="row end">
          <button type="button" className="ghost" onClick={onClose}>
            Cancel
          </button>
          <button className="primary">Save and find clones</button>
        </footer>
      </form>
    </Modal>
  );
}

function AddRepoDialog(props: {
  open: boolean;
  tab: "folder" | "scan";
  onTab: (t: "folder" | "scan") => void;
  onRoots: () => void;
  onClose: () => void;
  onAdded: (name: string) => void;
}) {
  const [folder, setFolder] = useState("");
  const [proposals, setProposals] = useState<CloneProposal[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const scanning = props.open && props.tab === "scan";
  useEffect(() => {
    setError(null);
    if (!scanning) return;
    setProposals(null);
    invoke<CloneProposal[]>("clone_proposals").then(setProposals, (e) => setError(String(e)));
  }, [scanning]);
  useEffect(() => {
    if (props.open) setFolder("");
  }, [props.open]);

  const link = (p: CloneProposal) =>
    invoke("link_clone", { name: p.repo, path: p.path }).then(() => {
      setProposals((ps) => (ps ?? []).filter((q) => q.repo !== p.repo));
      props.onAdded(p.repo);
    }, (e) => setError(String(e)));
  const untracked = (proposals ?? []).filter((p) => !p.tracked);
  const addAll = async () => {
    for (const p of untracked) await link(p);
  };
  const addFolder = (e?: FormEvent) => {
    e?.preventDefault();
    setError(null);
    invoke<string>("add_local_repo", { path: folder.trim() }).then((name) => {
      props.onAdded(name);
      props.onClose();
    }, (e) => setError(String(e)));
  };

  return (
    <Modal open={props.open} onClose={props.onClose} title="Add repo">
      <Seg
        label="How to add"
        value={props.tab}
        onChange={props.onTab}
        tabs={[
          [
            "folder",
            "From a folder",
            <form className="stack-s" onSubmit={addFolder}>
              <label htmlFor="add-folder" className="field-label">
                Clone folder
              </label>
              <input
                id="add-folder"
                className="mono"
                placeholder="/path/to/a/clone"
                value={folder}
                onChange={(e) => setFolder(e.target.value)}
                spellCheck={false}
                autoFocus
              />
              <p className="muted small">The repo is read from the clone's GitHub remote and added with this clone linked.</p>
            </form>,
          ],
          [
            "scan",
            "Scan for clones",
            <div className="stack-s">
              <p className="muted small">
                Searched three levels deep under your{" "}
                <button className="linkbtn" onClick={props.onRoots}>
                  Repos folders
                </button>
                .
              </p>
              {proposals === null && !error && <p className="muted">Looking for clones…</p>}
              {proposals?.length === 0 && <p className="muted">No new clones found.</p>}
              {!!proposals?.length && (
                <ul className="list">
                  {proposals.map((p) => (
                    <li key={`${p.repo} ${p.path}`} className="list-row">
                      <span className="repo">{p.repo}</span>
                      <code className="muted">{p.path}</code>
                      <span className="grow" />
                      <button onClick={() => link(p)}>{p.tracked ? "Link" : "Add"}</button>
                    </li>
                  ))}
                </ul>
              )}
            </div>,
          ],
        ]}
      />
      {error && <p role="alert">{error}</p>}
      <footer className="row end">
        <button className="ghost" onClick={props.onClose}>
          Cancel
        </button>
        {props.tab === "folder" ? (
          <button className="primary" disabled={!folder.trim()} onClick={() => addFolder()}>
            Add
          </button>
        ) : (
          <button className="primary" disabled={!untracked.length} onClick={addAll}>
            Add all {untracked.length || ""}
          </button>
        )}
      </footer>
    </Modal>
  );
}

function RepoPicker({ project, projects, act }: { project: Project; projects: Project[]; act: Act }) {
  const [list, setList] = useState<PickerRepo[] | null>(null);
  const [query, setQuery] = useState("");
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(() => {
    setError(null);
    invoke<PickerRepo[]>("repo_picker", { project: project.id }).then(setList, (e) => setError(String(e)));
  }, [project.id]);
  useEffect(load, [load]);
  const add = (name: string) => act("add_repo", { project: project.id, name }).then(load);

  const q = query.trim().toLowerCase();
  const all = list ?? [];
  const shown = all.filter((r) => r.name.toLowerCase().includes(q));
  const typed = q.includes("/") && !all.some((r) => r.name.toLowerCase() === q);
  const projectName = (id: number) => projects.find((p) => p.id === id)?.name ?? "another project";

  return (
    <div className="stack-s">
      <form
        className="row"
        onSubmit={(e) => {
          e.preventDefault();
          if (typed) add(query.trim()).then(() => setQuery(""), () => {});
        }}
      >
        <input
          className="grow"
          aria-label={`Find or type owner/repo for ${project.name}`}
          placeholder="owner/repo"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          autoFocus
        />
        {typed && <button className="primary">Add {query.trim()}</button>}
      </form>
      {error && <p role="alert">{error}</p>}
      {list === null && !error && <p className="muted">Listing repos {project.account} can reach…</p>}
      <ul className="list picker">
        {shown.map((r) => {
          const elsewhere = r.project !== null && r.project !== project.id;
          return (
            <li key={r.name} className={elsewhere ? "list-row greyed" : "list-row"}>
              <span className="repo grow">{r.name}</span>
              {r.project === project.id && <span className="muted small">added</span>}
              {elsewhere && <span className="muted small">in {projectName(r.project!)}</span>}
              {r.project === null && <button onClick={() => add(r.name).catch(() => {})}>Add</button>}
            </li>
          );
        })}
      </ul>
    </div>
  );
}
