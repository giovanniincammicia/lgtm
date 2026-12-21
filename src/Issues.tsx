import { useCallback, useEffect, useRef, useState, type CSSProperties } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Popover } from "@base-ui/react/popover";
import { IssuePeek, openUrl, type Issue, type Peek } from "./Linked";
import { typing } from "./Inbox";
import { ago } from "./verdict";
import { laneShown, step } from "./board";
import { launched, type Launch } from "./CreateIssue";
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
  const [now, setNow] = useState(Date.now());
  const [focused, setFocused] = useState<string | null>(null);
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
            setNow(Date.now());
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
  const keys = useRef({ ids, focused, load });
  keys.current = { ids, focused, load };

  useEffect(() => {
    if (focused) document.querySelector(`[data-issue="${CSS.escape(focused)}"]`)?.scrollIntoView({ block: "nearest" });
  }, [focused]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey || typing(e.target)) return;
      const el = e.target instanceof HTMLElement ? e.target : null;
      if (el?.closest('[role="menu"], [role="dialog"]')) return;
      if (e.key === "Enter" && el?.closest("button")) return;
      const k = keys.current;
      const card = k.focused ? document.querySelector(`[data-issue="${CSS.escape(k.focused)}"]`) : null;
      const move = (key: "j" | "k" | "h" | "l") => {
        const next = step(k.ids, k.ids.some((l) => l.includes(k.focused!)) ? k.focused : null, key);
        if (next) setFocused(next);
      };
      const actions: Record<string, () => void> = {
        j: () => move("j"),
        k: () => move("k"),
        h: () => move("h"),
        l: () => move("l"),
        Enter: () => card?.querySelector<HTMLButtonElement>(".issue-chip")?.click(),
        o: () => k.focused && openUrl(k.focused),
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
        {side && repo === null && <p className="muted">Pick a repo on the left to triage its new Issues.</p>}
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
                          now={now}
                          focused={i.url === focused}
                          onFocus={() => setFocused(i.url)}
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

function openTriage(repo: string, issue: number | undefined, note: (s: string) => void) {
  note("Opening…");
  invoke<Launch>("triage", { repo, issue }).then(
    (l) => launched(l).then((s) => note(`Triage ${s}`)),
    (e) => note(String(e)),
  );
}

function copyTriage(repo: string, issue: number | undefined, note: (s: string) => void) {
  invoke<string>("triage_command", { repo, issue })
    .then((c) => navigator.clipboard.writeText(c))
    .then(
      () => note("Command copied."),
      (e) => note(String(e)),
    );
}

function IssueCard({
  issue,
  refText,
  triage,
  now,
  focused,
  onFocus,
  load,
}: {
  issue: TriageIssue;
  refText: string;
  triage: boolean;
  now: number;
  focused: boolean;
  onFocus: () => void;
  load: () => Promise<Peek>;
}) {
  const card = useRef<HTMLLIElement>(null);
  const [hover, setHover] = useState(false);
  const [within, setWithin] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  const repo = issue.repository.nameWithOwner;
  const labels = issue.labels.nodes;
  return (
    <li
      ref={card}
      className={focused ? "card focused" : "card"}
      data-issue={issue.url}
      aria-current={focused || undefined}
      onClick={onFocus}
      onMouseEnter={() => setHover(true)}
      onMouseLeave={() => setHover(false)}
      onFocus={() => setWithin(true)}
      onBlur={() => setWithin(false)}
    >
      <IssuePeek issue={{ ...issue, state: "OPEN" }} chip={issue.title} refText={refText} load={load} />
      <span className="muted small card-meta">{refText}</span>
      <span className="card-foot">
        {note && (
          <span className="muted small" role="status">
            {note}
          </span>
        )}
        <span className="grow" />
        <More label={`Actions for ${refText}`}>
          {triage && (
            <>
              <Item onClick={() => openTriage(repo, issue.number, setNote)}>Triage</Item>
              <Item onClick={() => copyTriage(repo, issue.number, setNote)}>Copy triage command</Item>
              <Sep />
            </>
          )}
          <Item onClick={() => openUrl(issue.url)}>Open on GitHub</Item>
        </More>
      </span>
      <Popover.Root open={hover || within || focused}>
        <Popover.Portal>
          <Popover.Positioner className="details-pos" anchor={card} side="right" align="start" sideOffset={8}>
            <Popover.Popup className="details" initialFocus={false} finalFocus={false}>
              <dl>
                <dt>Issue</dt>
                <dd>{refText}</dd>
                <dt>Labels</dt>
                <dd>{labels.length ? labels.map((l) => l.name).join(", ") : "none"}</dd>
                <dt>Updated</dt>
                <dd>{ago(issue.updatedAt, now)}</dd>
              </dl>
              <p className="muted small">
                <kbd>Enter</kbd> peek · <kbd>o</kbd> GitHub
              </p>
            </Popover.Popup>
          </Popover.Positioner>
        </Popover.Portal>
      </Popover.Root>
    </li>
  );
}

function TriageButton({ repo }: { repo: string }) {
  const [note, setNote] = useState<string | null>(null);
  const open = () => openTriage(repo, undefined, setNote);
  const copy = () => copyTriage(repo, undefined, setNote);
  return (
    <span className="row">
      <button onClick={open} title="Triage new" aria-label="Triage new">
        <Icon name="plus" />
      </button>
      <button onClick={copy}>Copy command</button>
      {note && <span className="muted" role="status">{note}</span>}
    </span>
  );
}
