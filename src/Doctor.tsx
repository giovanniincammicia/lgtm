import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Icon } from "./ui";
import { useCommands } from "./commands";

/** `blocks` is set only on a failed gh, the one failure that stops lgtm. */
export type Check = { name: string; ok: boolean; detail: string; fix: string | null; blocks: boolean };

export function useChecks(command: "doctor" | "gh_checks") {
  const [checks, setChecks] = useState<Check[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const run = useCallback(() => {
    setChecks(null);
    setError(null);
    invoke<Check[]>(command).then(setChecks, (e) => setError(String(e)));
  }, [command]);
  useEffect(run, [run]);
  return { checks, error, run };
}

// One answer shared by every page for a minute, so a fixed claude shows without a restart.
let claudeAsked: { at: number; down: Promise<Check | null> } | null = null;

export function useClaudeDown(): string | null {
  const [down, setDown] = useState<Check | null>(null);
  useEffect(() => {
    if (!claudeAsked || Date.now() - claudeAsked.at > 60_000) {
      const down = invoke<Check[]>("claude_checks").then((cs) => cs.find((c) => !c.ok) ?? null, () => null);
      claudeAsked = { at: Date.now(), down };
    }
    let live = true;
    claudeAsked.down.then((d) => live && setDown(d));
    return () => {
      live = false;
    };
  }, []);
  return down && `Reviews and chat are unavailable (${down.name}: ${down.detail}).${down.fix ? ` ${down.fix}` : ""}`;
}

export function CheckList({ checks }: { checks: Check[] }) {
  return (
    <ul className="checks">
      {checks.map((c) => (
        <li key={c.name} className={c.ok ? "ok" : c.blocks ? "fail" : "warn"}>
          <strong>{c.name}</strong>
          <span className="check-status">
            {c.ok ? <Icon name="check" /> : c.blocks ? "needs a fix" : "warning"}
            {c.ok && <span className="sr-only">ok</span>}
          </span>
          <div>{c.detail}</div>
          {c.fix && <p className="fix">Fix: {c.fix}</p>}
        </li>
      ))}
    </ul>
  );
}

export function Doctor() {
  const { checks, error, run } = useChecks("doctor");
  const problems = checks?.filter((c) => !c.ok).length ?? 0;
  useCommands(() => (checks === null && !error ? [] : [{ group: "This page", label: "Check again", run }]));

  return (
    <section aria-labelledby="doctor-title">
      <header className="pane-head">
        <div>
          <h1 id="doctor-title">Doctor</h1>
          <p className="muted">Checks the tools lgtm needs.</p>
        </div>
        <button onClick={run} disabled={checks === null && !error}>
          Check again
        </button>
      </header>
      {error && <p role="alert">{error}</p>}
      {checks === null && !error && <p>Checking…</p>}
      {checks && (
        <>
          <p>{problems === 0 ? "Everything is set up." : `${problems} to fix.`}</p>
          <CheckList checks={checks} />
        </>
      )}
    </section>
  );
}
