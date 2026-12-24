import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { matches, PrCard, StackLines, type Pr } from "./PrRow";
import { ago, startsRun } from "./verdict";
import { CHIPS, LANES, stackLines, step, type Status } from "./board";
import { ProjectSwitch, TopRefresh } from "./ui";
import { due, FRESH, recall, remember } from "./cache";
import { RepoSetupNotice } from "./RepoSetup";
import { UpdateNotice } from "./Update";
import { FirstProjectNotice, Hint } from "./Hints";
import { useClaudeDown } from "./Doctor";

type Row = {
  depth: number;
  id: string;
  ghost: { number: number; url: string } | null;
};
type Group = { status: Status; prs: Pr[]; rows: Row[] };
type InboxProject = {
  id: number | null;
  name: string;
  needs_review: number;
  groups: Group[];
};
type Inbox = {
  polled_at: string | null;
  projects: InboxProject[];
  selected: number | null;
  poll_minutes: number;
  poll_error: string | null;
};


export const INBOX_KEYS: [string, string][] = [
  ["j  k", "Next / previous card in a lane"],
  ["h  l", "Lane to the left / right"],
  ["Enter", "Open the PR"],
  ["v", "Review, cancel or stop"],
  ["o", "Open on GitHub"],
  ["r", "Refresh"],
  ["/", "Filter"],
  ["[  ]", "Previous / next Project"],
  ["Ctrl/⌘  K", "Find a PR"],
  ["F6", "Go to the messages in the corner"],
  ["Esc", "Close"],
];

export function typing(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLElement &&
    (target.isContentEditable ||
      /^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName))
  );
}

export function InboxPage({ onOpen }: { onOpen?: (pr: Pr) => void }) {
  const [inbox, setInbox] = useState<Inbox | null>(() => recall<Inbox>("inbox")?.value ?? null);
  const [selected, setSelected] = useState<number | null | undefined>(
    () => recall<Inbox>("inbox")?.value.selected,
  );
  const [polling, setPolling] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [now, setNow] = useState(Date.now());
  const [filter, setFilter] = useState("");
  const [focused, setFocused] = useState<string | null>(null);
  const [palette, setPalette] = useState(false);
  const inFlight = useRef(false);
  const filterBox = useRef<HTMLInputElement>(null);
  const claudeDown = useClaudeDown();

  const show = useCallback((i: Inbox) => {
    setInbox(i);
    remember("inbox", i);
    setSelected((s) => (s === undefined ? i.selected : s));
  }, []);

  const refresh = useCallback(() => {
    if (inFlight.current) return;
    inFlight.current = true;
    setPolling(true);
    invoke<Inbox>("poll_inbox")
      .then(
        (i) => {
          show(i);
          setError(i.poll_error);
        },
        (e) => setError(String(e)),
      )
      .finally(() => {
        inFlight.current = false;
        setPolling(false);
      });
  }, [show]);

  const reload = useCallback(() => {
    invoke<Inbox>("inbox").then(show, (e) => setError(String(e)));
  }, [show]);

  const onReview = useCallback(
    (pr: Pr, now = false) => {
      const r = pr.review;
      if (claudeDown && startsRun(r, now)) return setError(claudeDown);
      // queue_review on a queued PR makes its Run manual, so it skips the subscription guard.
      const call = now
        ? invoke("queue_review", { id: pr.id, model: null, effort: null })
        : r?.state === "queued"
          ? invoke("cancel_run", { run: r.run })
          : r?.state === "running"
            ? invoke("stop_run", { run: r.run })
            : invoke("queue_review", { id: pr.id, model: null, effort: null });
      call.then(reload, (e) => setError(String(e)));
    },
    [reload, claudeDown],
  );

  useEffect(() => {
    const off = listen("runs-changed", reload);
    return () => {
      off.then((f) => f());
    };
  }, [reload]);

  const refreshIfDue = useCallback(
    (i: Inbox | null) => {
      if (due(i?.polled_at ? Date.parse(i.polled_at) : undefined, FRESH.inbox)) refresh();
    },
    [refresh],
  );

  useEffect(() => {
    invoke<Inbox>("inbox").then(
      (i) => {
        show(i);
        refreshIfDue(i);
      },
      (e) => {
        setError(String(e));
        refresh();
      },
    );
  }, [show, refresh, refreshIfDue]);

  const pollMinutes = inbox?.poll_minutes ?? 2;
  useEffect(() => {
    const poll = setInterval(refresh, pollMinutes * 60000);
    const tick = setInterval(() => setNow(Date.now()), 30000);
    const onFocus = () => refreshIfDue(recall<Inbox>("inbox")?.value ?? null);
    window.addEventListener("focus", onFocus);
    return () => {
      clearInterval(poll);
      clearInterval(tick);
      window.removeEventListener("focus", onFocus);
    };
  }, [refresh, refreshIfDue, pollMinutes]);

  const select = useCallback((id: number | null) => {
    setSelected(id);
    setFilter("");
    invoke("select_project", { project: id }).catch((e) => setError(String(e)));
  }, []);

  const current =
    inbox?.projects.find((p) => p.id === selected) ?? inbox?.projects[0];
  const groups = (current?.groups ?? [])
    .map((g) => {
      const prs = g.prs.filter((pr) => matches(pr, filter));
      const rows = g.rows.filter((r) =>
        r.ghost ? !filter.trim() : prs.some((pr) => pr.id === r.id),
      );
      return { ...g, prs, rows };
    })
    .filter((g) => g.prs.length > 0);
  const lanes = LANES.map((l) => ({
    title: l.title,
    groups: l.statuses.flatMap((s) => groups.filter((g) => g.status === s)),
  }));
  const ids = lanes.map((l) => l.groups.flatMap((g) => g.prs.map((pr) => pr.id)));
  const stackedOn: Record<string, number> = {};
  for (const g of current?.groups ?? []) {
    const path: number[] = [];
    for (const row of g.rows) {
      path[row.depth] = row.ghost?.number ?? g.prs.find((p) => p.id === row.id)!.number;
      if (row.depth) stackedOn[row.id] = path[row.depth - 1];
    }
  }
  const focusedPr =
    groups.flatMap((g) => g.prs).find((pr) => pr.id === focused) ?? null;

  useEffect(() => {
    if (focused)
      document
        .querySelector(`[data-pr="${CSS.escape(focused)}"]`)
        ?.scrollIntoView({ block: "nearest" });
  }, [focused, selected]);

  const openOnGithub = useCallback(
    (pr: Pr) =>
      invoke("open_on_github", { pr: pr.id }).catch((e) => setError(String(e))),
    [],
  );

  const keys = useRef({
    ids,
    focusedPr,
    inbox,
    current,
    refresh,
    select,
    onOpen,
    onReview,
    openOnGithub,
    palette,
  });
  keys.current = {
    ids,
    focusedPr,
    inbox,
    current,
    refresh,
    select,
    onOpen,
    onReview,
    openOnGithub,
    palette,
  };
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const k = keys.current;
      if (e.key === "k" && (e.metaKey || e.ctrlKey) && !e.altKey) {
        e.preventDefault();
        setPalette((p) => !p);
        return;
      }
      if (k.palette || e.metaKey || e.ctrlKey || e.altKey || typing(e.target))
        return;
      const el = e.target instanceof HTMLElement ? e.target : null;
      if (el?.closest('[role="menu"], [role="dialog"]')) return;
      if (e.key === "Enter" && el?.closest("button")) return;
      const move = (key: "j" | "k" | "h" | "l") => {
        const next = step(k.ids, k.focusedPr?.id ?? null, key);
        if (next) setFocused(next);
      };
      const projects = k.inbox?.projects ?? [];
      const switchProject = (by: number) => {
        const i = projects.findIndex((p) => p.id === k.current?.id);
        const next = projects[(i + by + projects.length) % projects.length];
        if (next) k.select(next.id);
      };
      const pr = k.focusedPr;
      const actions: Record<string, () => void> = {
        j: () => move("j"),
        k: () => move("k"),
        h: () => move("h"),
        l: () => move("l"),
        Enter: () => pr && k.onOpen?.(pr),
        v: () => pr && k.onReview?.(pr),
        o: () => pr && k.openOnGithub(pr),
        r: k.refresh,
        "/": () => filterBox.current?.focus(),
        "[": () => switchProject(-1),
        "]": () => switchProject(1),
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

  const jump = (project: number | null, pr: Pr) => {
    setPalette(false);
    if (project !== current?.id) select(project);
    setFilter("");
    setFocused(pr.id);
  };

  return (
    <div className="inbox">
      <ProjectSwitch
        title="Switch Project ( [ and ] )"
        value={current?.id ?? null}
        onPick={select}
        options={(inbox?.projects ?? []).map((p) => ({ value: p.id, label: p.name, count: p.needs_review }))}
      />
      <section aria-label={current?.name ?? "Inbox"}>
        <UpdateNotice />
        <RepoSetupNotice refresh={inbox?.polled_at} onDone={reload} />
        <FirstProjectNotice refresh={inbox?.polled_at} />
        <Hint name="inbox">
          Your open PRs on every gh account. To review needs you, Mine are yours, Waiting on others you have already reviewed. Open one to see
          its Review.
        </Hint>
        <TopRefresh busy={polling} onClick={refresh} title={`Refresh (r) · ${inbox?.polled_at ? `updated ${ago(inbox.polled_at, now)}` : "not polled yet"}`} />
        {!current && (
          <header>
            <h2>Inbox</h2>
          </header>
        )}
        <input
          ref={filterBox}
          type="search"
          className="filter"
          placeholder="Filter by title, repo, author or #number   ( / )"
          aria-label="Filter PRs in this Project"
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              setFilter("");
              e.currentTarget.blur();
            } else if (e.key === "Enter" || e.key === "ArrowDown") {
              e.preventDefault();
              const first = step(ids, null, "j");
              if (first) setFocused(first);
              e.currentTarget.blur();
            }
          }}
        />
        {error && <p role="alert">{error}</p>}
        {current && groups.length === 0 && (
          <p className="muted">
            {filter.trim() ? "No PRs match the filter." : "No open PRs here."}
          </p>
        )}
        {groups.length > 0 && (
          <div className="board">
            {lanes.map((lane, i) => (
              <section key={lane.title} className="lane" aria-labelledby={`lane-${i}`}>
                <h3 id={`lane-${i}`}>
                  {lane.title} <span className="muted">{ids[i].length}</span>
                </h3>
                <ul>
                  {lane.groups.flatMap((g) => {
                    const lines = stackLines(g.rows.map((r) => r.depth));
                    return g.rows.map((row, n) => {
                      if (row.ghost) {
                        const { number, url } = row.ghost;
                        const open = () =>
                          invoke("open_url", { url }).catch((e) =>
                            setError(String(e)),
                          );
                        return (
                          <li
                            key={row.id}
                            className={lines[n].joined ? "ghost child" : "ghost"}
                            style={{ marginLeft: `calc(${row.depth} * var(--s4))` }}
                          >
                            <StackLines depth={row.depth} past={lines[n].past} />
                            <button
                              className="linkbtn"
                              title="Not in your Inbox: open on GitHub"
                              onClick={open}
                            >
                              #{number} on GitHub
                            </button>
                          </li>
                        );
                      }
                      const pr = g.prs.find((p) => p.id === row.id)!;
                      return (
                        <PrCard
                          key={pr.id}
                          pr={pr}
                          chip={CHIPS[g.status]}
                          depth={row.depth}
                          lines={lines[n]}
                          stackedOn={stackedOn[row.id]}
                          now={now}
                          focused={pr.id === focusedPr?.id}
                          onReview={onReview}
                          claudeDown={claudeDown}
                          onDeleted={reload}
                          onOpen={onOpen}
                        />
                      );
                    });
                  })}
                </ul>
              </section>
            ))}
          </div>
        )}
      </section>
      {palette && inbox && (
        <Palette
          inbox={inbox}
          onPick={jump}
          onClose={() => setPalette(false)}
        />
      )}
    </div>
  );
}

function Palette({
  inbox,
  onPick,
  onClose,
}: {
  inbox: Inbox;
  onPick: (project: number | null, pr: Pr) => void;
  onClose: () => void;
}) {
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const all = inbox.projects.flatMap((p) =>
    p.groups.flatMap((g) => g.prs.map((pr) => ({ project: p, pr }))),
  );
  const hits = all.filter((h) => matches(h.pr, query)).slice(0, 50);
  const at = Math.min(index, Math.max(0, hits.length - 1));

  return (
    <div className="palette-bg" onClick={onClose}>
      <div
        className="palette jump"
        role="dialog"
        aria-label="Jump to a PR"
        onClick={(e) => e.stopPropagation()}
      >
        <input
          autoFocus
          type="search"
          placeholder="Jump to a PR: title, repo, author or #number"
          aria-label="Jump to a PR"
          value={query}
          onChange={(e) => {
            setQuery(e.target.value);
            setIndex(0);
          }}
          onKeyDown={(e) => {
            if (e.key === "Escape") onClose();
            else if (e.key === "ArrowDown")
              setIndex(Math.min(at + 1, hits.length - 1));
            else if (e.key === "ArrowUp") setIndex(Math.max(at - 1, 0));
            else if (e.key === "Enter" && hits[at])
              onPick(hits[at].project.id, hits[at].pr);
            else return;
            e.preventDefault();
          }}
        />
        <ul role="listbox">
          {hits.map((h, i) => (
            <li
              key={h.pr.id}
              role="option"
              aria-selected={i === at}
              onMouseEnter={() => setIndex(i)}
              onClick={() => onPick(h.project.id, h.pr)}
            >
              <span className="ell">{h.pr.title}</span>
              <span className="muted">#{h.pr.number}</span>
              <span className="muted mono ell">{h.pr.repository.nameWithOwner}</span>
              <span className="muted ell">{h.project.name}</span>
            </li>
          ))}
          {hits.length === 0 && <li className="muted none">No PRs match.</li>}
        </ul>
      </div>
    </div>
  );
}
