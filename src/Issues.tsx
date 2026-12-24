import { useCallback, useEffect, useRef, useState, type CSSProperties } from "react";
import { invoke } from "@tauri-apps/api/core";
import { IssuePeek, openUrl, type Issue, type Peek } from "./Linked";
import { typing } from "./Inbox";
import { laneShown, step } from "./board";
import { openTriage } from "./CreateIssue";
import { copyText } from "./Post";
import { toast, toastError } from "./toast";
import { Icon, Item, More, ProjectSwitch, Resizer, Sep, TopRefresh } from "./ui";
import { due, FRESH, recall, remember } from "./cache";
import { Hint } from "./Hints";

type Project = { id: number; name: string; account: string; account_available: boolean };
export type TriageIssue = Omit<Issue, "state"> & { updatedAt: string };
export type TriageRepo = { name: string; clone: string | null; labels: string[] | null };
type IssuesView = { repos: TriageRepo[]; lanes: { title: string; label: string | null; issues: TriageIssue[] }[] };

export function IssuesPage() {
  const [projects, setProjects] = useState<Project[] | null>(() => recall<Project[]>("projects")?.value ?? null);
  const [project, setProject] = useState<number | null>(() => recall<Project[]>("projects")?.value[0]?.id ?? null);
  const [view, setView] = useState<IssuesView | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [repo, setRepo] = useState<string | null>(null);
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

  const current = projects?.find((p) => p.id === project);
  const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();
  const allLanes = view?.lanes ?? [];
  const scoped = repo === null ? allLanes : allLanes.map((l) => ({ ...l, issues: l.issues.filter((i) => same(i.repository.nameWithOwner, repo)) }));
  const inScope = (view?.repos ?? []).filter((r) => repo === null || same(r.name, repo));
  const lanes = scoped.filter((l) => laneShown(l.label, inScope, l.issues.length));
  const countFor = (name: string) => allLanes.reduce((n, l) => n + l.issues.filter((i) => same(i.repository.nameWithOwner, name)).length, 0);
  const picked = repo === null ? undefined : view?.repos.find((r) => r.name === repo);
  const ids = lanes.map((l) => l.issues.map((i) => i.url));
  const keys = useRef({ ids, load });
  keys.current = { ids, load };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey || typing(e.target)) return;
      const el = e.target instanceof HTMLElement ? e.target : null;
      if (el?.closest('[role="menu"], [role="dialog"]')) return;
      const k = keys.current;
      const at = el?.closest<HTMLElement>("[data-issue]")?.dataset.issue ?? null;
      const move = (key: "j" | "k" | "h" | "l") => {
        const next = step(k.ids, at, key);
        // focusVisible: without it WebKit draws no ring when the last focus came from a click.
        if (next) document.querySelector<HTMLElement>(`[data-issue="${CSS.escape(next)}"] .issue-chip`)?.focus({ focusVisible: true } as FocusOptions);
      };
      const actions: Record<string, () => void> = {
        j: () => move("j"),
        k: () => move("k"),
        h: () => move("h"),
        l: () => move("l"),
        o: () => at && openUrl(at),
        r: () => k.load(),
      };
      const action = actions[e.key];
      if (action) {
        e.preventDefault();
        action();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const own = (name: string) => (repo !== null && same(repo, name)) || (view?.repos.length === 1 && same(view.repos[0].name, name));
  const side = !!view && view.repos.length > 1;
  const target = picked ?? (view?.repos.length === 1 ? view.repos[0] : undefined);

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
        <Hint name="issues">
          Each Project's open Issues, in Lanes by label. An Issue with none of the Lanes' labels is Untriaged and waits in Triage.
        </Hint>
        {projects?.length === 0 && <p className="muted">No Projects yet: create one in Settings.</p>}
        {view && view.repos.length === 0 && <p className="muted">This Project has no repos.</p>}
        {view && view.repos.length > 0 && allLanes.every((l) => !l.issues.length) && <p className="muted">No open Issues.</p>}
        {view && view.repos.length > 0 && (
          <>
            <div className="board" style={{ "--lanes": lanes.length } as CSSProperties}>
              {lanes.map((lane, n) => (
                <section key={lane.title} className="lane" aria-labelledby={`lane-${n}`}>
                  <h3 id={`lane-${n}`}>
                    {lane.title} <span className="muted">{lane.issues.length}</span>
                  </h3>
                  <ul>
                    {lane.issues.map((i) => {
                      const repo = i.repository.nameWithOwner;
                      const r = view.repos.find((x) => x.name.toLowerCase() === repo.toLowerCase());
                      return (
                        <IssueCard
                          key={i.url}
                          issue={i}
                          refText={own(repo) ? `#${i.number}` : `${repo}#${i.number}`}
                          triage={n === 0 && !!r?.clone}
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
  refText,
  triage,
  load,
}: {
  issue: TriageIssue;
  refText: string;
  triage: boolean;
  load: () => Promise<Peek>;
}) {
  const repo = issue.repository.nameWithOwner;
  return (
    <li className="card" data-issue={issue.url}>
      <IssuePeek issue={{ ...issue, state: "OPEN" }} chip={issue.title} refText={refText} load={load} />
      <span className="muted small card-meta">{refText}</span>
      <span className="card-foot">
        <span className="grow" />
        <More label={`Actions for ${refText}`}>
          {triage && (
            <>
              <Item onClick={() => openTriage(repo, issue.number)}>Triage</Item>
              <Item onClick={() => copyTriage(repo, issue.number)}>Copy triage command</Item>
              <Sep />
            </>
          )}
          <Item onClick={() => openUrl(issue.url)}>Open on GitHub</Item>
        </More>
      </span>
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
