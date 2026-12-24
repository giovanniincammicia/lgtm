import { useCallback, useEffect, useRef, useState, type CSSProperties } from "react";
import { invoke } from "@tauri-apps/api/core";
import { IssuePeek, openUrl, type Issue, type Peek } from "./Linked";
import { typing } from "./Inbox";
import { laneShown } from "./board";
import { openTriage } from "./CreateIssue";
import { copyText } from "./Post";
import { toast, toastError } from "./toast";
import { ago } from "./verdict";
import { useCommands, type Command } from "./commands";
import { Icon, ProjectSwitch, Resizer, Tip, TopRefresh } from "./ui";
import { due, FRESH, recall, remember } from "./cache";

type Project = { id: number; name: string; account: string; account_available: boolean };
export type TriageIssue = Omit<Issue, "state"> & { updatedAt: string };
export type TriageRepo = { name: string; clone: string | null; labels: string[] | null };
export type IssuesView = { repos: TriageRepo[]; lanes: { title: string; label: string | null; issues: TriageIssue[] }[] };

/** `start`: the Project to show, and the Issue whose peek to open. */
export function IssuesPage({ start }: { start?: { project: number; url: string } }) {
  const [projects, setProjects] = useState<Project[] | null>(() => recall<Project[]>("projects")?.value ?? null);
  const [project, setProject] = useState<number | null>(() => start?.project ?? recall<Project[]>("projects")?.value[0]?.id ?? null);
  const [view, setView] = useState<IssuesView | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [repo, setRepo] = useState<string | null>(null);
  const [now, setNow] = useState(Date.now());
  const inFlight = useRef<number | null>(null);

  useEffect(() => {
    invoke<Project[]>("projects").then(
      (p) => {
        setProjects(p);
        remember("projects", p);
        setProject((cur) => cur ?? p[0]?.id ?? null);
      },
      (e) => setError(String(e)),
    );
  }, []);

  const load = useCallback(
    () => {
      if (project === null || inFlight.current === project) return;
      inFlight.current = project;
      setLoading(true);
      const mine = () => inFlight.current === project;
      invoke<IssuesView>("issues", { project })
        .then(
          (v) => {
            if (!mine()) return;
            setView(v);
            remember(`issues:${project}`, v);
            setError(null);
          },
          (e) => mine() && setError(String(e)),
        )
        .finally(() => {
          if (!mine()) return;
          inFlight.current = null;
          setLoading(false);
        });
    },
    [project],
  );

  useEffect(() => {
    const loadIfDue = () => due(recall(`issues:${project}`)?.at, FRESH.issues) && load();
    setView(recall<IssuesView>(`issues:${project}`)?.value ?? null);
    setRepo(null);
    loadIfDue();
    const onFocus = loadIfDue;
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [load]);

  useEffect(() => {
    const tick = setInterval(() => setNow(Date.now()), 30000);
    return () => clearInterval(tick);
  }, []);

  const current = projects?.find((p) => p.id === project);
  const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();
  const allLanes = view?.lanes ?? [];
  // The colour follows the place in the whole list, so a Lane keeps it when picking a repo hides others.
  const scoped = allLanes.map((l, n) => ({
    ...l,
    color: `var(--lane-${(n % 5) + 1})`,
    issues: l.issues.filter((i) => repo === null || same(i.repository.nameWithOwner, repo)),
  }));
  const inScope = (view?.repos ?? []).filter((r) => repo === null || same(r.name, repo));
  const lanes = scoped.filter((l) => laneShown(l.label, inScope, l.issues.length));
  const countFor = (name: string) => allLanes.reduce((n, l) => n + l.issues.filter((i) => same(i.repository.nameWithOwner, name)).length, 0);
  const picked = repo === null ? undefined : view?.repos.find((r) => r.name === repo);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "r" || e.metaKey || e.ctrlKey || e.altKey || typing(e.target)) return;
      if (e.target instanceof HTMLElement && e.target.closest('[role="menu"], [role="dialog"]')) return;
      e.preventDefault();
      load();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [load]);

  const own = (name: string) => (repo !== null && same(repo, name)) || (view?.repos.length === 1 && same(view.repos[0].name, name));
  const side = !!view && view.repos.length > 1;
  const target = picked ?? (view?.repos.length === 1 ? view.repos[0] : undefined);

  useCommands(() => [
    ...(project !== null ? [{ group: "This page", label: "Refresh", keys: "r", run: load } satisfies Command] : []),
    ...inScope.flatMap((r): Command[] => {
      const off = r.clone ? null : "Link a clone first (Settings)";
      const more = { group: "This page", detail: r.name, off, find: !target } as const;
      return [
        { ...more, label: "Triage new", run: () => openTriage(r.name) },
        { ...more, label: "Copy triage command", words: "new", run: () => copyTriage(r.name) },
      ];
    }),
    ...(side && repo !== null ? [{ group: "Repos", label: "Show all repos", run: () => setRepo(null) } satisfies Command] : []),
    ...(side ? view.repos : [])
      .filter((r) => r.name !== repo)
      .map((r): Command => ({ group: "Repos", label: `Show only ${r.name}`, find: true, run: () => setRepo(r.name) })),
    ...(projects ?? [])
      .filter((p) => p.id !== project)
      .map((p): Command => ({ id: String(p.id), group: "Projects", label: `Switch to ${p.name}`, run: () => setProject(p.id) })),
  ]);

  return (
    <div className={side ? "inbox with-side" : "inbox"}>
      <ProjectSwitch value={project} onPick={setProject} options={(projects ?? []).map((p) => ({ value: p.id, label: p.name }))} />
      {side && <Resizer name="issues-side-w" edge="left" />}
      {side && (
        <nav className="side" aria-label="Repos">
          <button className="side-item" aria-current={repo === null ? "page" : undefined} onClick={() => setRepo(null)}>
            <span className="grow">All repos</span>
            <span className="count">{allLanes.reduce((n, l) => n + l.issues.length, 0)}</span>
          </button>
          {view.repos.map((r) => (
            <button key={r.name} className="side-item" aria-current={repo === r.name ? "page" : undefined} onClick={() => setRepo(r.name)} title={r.name}>
              <span className="grow">{r.name.split("/").pop()}</span>
              <span className="count">{countFor(r.name) || ""}</span>
            </button>
          ))}
        </nav>
      )}
      <section className="fill" aria-labelledby="issues-title">
        <header>
          <h2 id="issues-title">{picked ? picked.name : current ? `${current.name} Issues` : "Issues"}</h2>
          {target && <RepoAction r={target} />}
          {project !== null && <TopRefresh busy={loading} onClick={load} title="Refresh (r)" />}
        </header>
        {error && <p role="alert">{error}</p>}
        {projects?.length === 0 && <p className="muted">No Projects yet: create one in Settings.</p>}
        {view && view.repos.length === 0 && <p className="muted">This Project has no repos.</p>}
        {view && view.repos.length > 0 && allLanes.every((l) => !l.issues.length) && <p className="muted">No open Issues.</p>}
        {view && view.repos.length > 0 && (
          <>
            <div className="board issues-board" style={{ "--lanes": lanes.length } as CSSProperties}>
              {lanes.map((lane, n) => (
                <section key={lane.title} className="lane" style={{ "--lane": lane.color } as CSSProperties} aria-labelledby={`lane-${n}`}>
                  <h3 id={`lane-${n}`}>
                    {lane.title} <span className="muted">{lane.issues.length}</span>
                  </h3>
                  <ul>
                    {lane.issues.map((i) => {
                      const repo = i.repository.nameWithOwner;
                      return (
                        <IssueCard
                          key={i.url}
                          issue={i}
                          own={own(repo)}
                          laneLabel={lane.label}
                          triage={lane.label === null && !!view.repos.find((r) => same(r.name, repo))?.clone}
                          now={now}
                          open={i.url === start?.url}
                          load={() => invoke<Peek>("project_issue_peek", { project, repo, number: i.number })}
                        />
                      );
                    })}
                  </ul>
                </section>
              ))}
            </div>
          </>
        )}
      </section>
    </div>
  );
}

function RepoAction({ r }: { r: TriageRepo }) {
  if (!r.clone) return <span className="muted">Link a clone first (Settings)</span>;
  return <TriageButton repo={r.name} />;
}

const copyTriage = (repo: string, issue?: number) =>
  invoke<string>("triage_command", { repo, issue }).then(copyText).then(() => toast("Command copied"), toastError);

function IssueCard({
  issue,
  own,
  laneLabel,
  triage,
  now,
  open,
  load,
}: {
  issue: TriageIssue;
  own: boolean;
  laneLabel: string | null;
  triage: boolean;
  now: number;
  open: boolean;
  load: () => Promise<Peek>;
}) {
  const repo = issue.repository.nameWithOwner;
  const labels = issue.labels.nodes.filter((l) => l.name.toLowerCase() !== laneLabel?.toLowerCase());
  const rest = labels.slice(2).map((l) => l.name).join(", ");
  const command = (verb: string, run: () => void): Command => ({
    id: `${verb} ${issue.url}`,
    group: "Issue actions",
    label: `${verb} · #${issue.number} ${issue.title}`,
    detail: own ? undefined : repo,
    verb,
    run,
  });
  useCommands(() => [
    ...(triage
      ? [command("Triage", () => openTriage(repo, issue.number)), command("Copy triage command", () => copyTriage(repo, issue.number))]
      : []),
    command("Open on GitHub", () => openUrl(issue.url)),
  ]);
  return (
    <li className="card">
      <IssuePeek startOpen={open} issue={issue} chip={issue.title} card refText={own ? `#${issue.number}` : `${repo}#${issue.number}`} load={load}>
        {triage && <button onClick={() => copyTriage(repo, issue.number)}>Copy triage command</button>}
      </IssuePeek>
      <span className="muted small card-meta">
        <button className="linkbtn prnum" onClick={() => openUrl(issue.url)} title="Open on GitHub">
          #{issue.number}
        </button>
        {!own && (
          <>
            ·<span className="repo" title={repo}>{repo.split("/").pop()}</span>
          </>
        )}
        ·<span>{ago(issue.updatedAt, now)}</span>
      </span>
      {(labels.length > 0 || triage) && (
        <span className="card-foot">
          <span className="card-labels">
            {labels.slice(0, 2).map((l) => (
              <span key={l.name} className="chip" title={l.name}>
                <span className="swatch" style={{ background: `#${l.color}` }} />
                <span className="ell">{l.name}</span>
              </span>
            ))}
            {rest && (
              <Tip text={rest}>
                <span className="chip" role="img" aria-label={rest} tabIndex={0}>
                  +{labels.length - 2}
                </span>
              </Tip>
            )}
          </span>
          {triage && <button onClick={() => openTriage(repo, issue.number)}>Triage</button>}
        </span>
      )}
    </li>
  );
}

function TriageButton({ repo }: { repo: string }) {
  return (
    <span className="row">
      <button onClick={() => openTriage(repo)} title="Triage new" aria-label="Triage new">
        <Icon name="plus" />
      </button>
      <button onClick={() => copyTriage(repo)}>Copy command</button>
    </span>
  );
}
