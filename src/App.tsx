import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { InboxPage } from "./Inbox";
import { IssuesPage } from "./Issues";
import { Settings } from "./Settings";
import { GhBlock, Setup } from "./Setup";
import { HowItWorks } from "./Hints";
import { Workspace, type OpenPr } from "./Workspace";
import { TopSlot } from "./ui";

const gate: Promise<"setup" | "blocked" | "app"> = invoke<boolean>("first_launch")
  .catch(() => false)
  .then((first) =>
    first ? "setup" : invoke<{ blocks: boolean }[]>("gh_checks").then((c) => (c.some((x) => x.blocks) ? "blocked" : "app"), () => "app" as const),
  );

type Page = "inbox" | "issues" | "settings" | "how";

export function App() {
  const [page, setPage] = useState<Page>("inbox");
  const [open, setOpen] = useState<OpenPr | null>(null);
  const [slot, setSlot] = useState<HTMLElement | null>(null);
  // `n` remounts Settings when a link asks again.
  const [settingsAt, setSettingsAt] = useState<{ category?: string; newProject?: string[]; n: number }>({ n: 0 });
  const [shown, setShown] = useState<"wait" | "setup" | "blocked" | "app">("wait");
  const [help, setHelp] = useState(false);

  useEffect(() => {
    gate.then(setShown);
  }, []);

  useEffect(() => {
    const go = (e: Event) => {
      setOpen(null);
      const { category, newProject } = (e as CustomEvent<{ category: string; newProject?: string[] }>).detail;
      setSettingsAt((s) => ({ category, newProject, n: s.n + 1 }));
      setPage("settings");
    };
    window.addEventListener("lgtm-settings", go);
    return () => window.removeEventListener("lgtm-settings", go);
  }, []);

  // Asked in the page: the webview may not show a native confirm.
  const quitDialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const off = listen("confirm-quit", () => {
      if (!quitDialog.current?.open) quitDialog.current?.showModal();
    });
    return () => {
      off.then((f) => f());
    };
  }, []);

  if (shown !== "app")
    return (
      <>
        <nav className="topbar">
          <h1>lgtm</h1>
          <div className="topbar-slot" />
          <button title="How lgtm works" aria-label="How lgtm works" aria-current={help ? "page" : undefined} onClick={() => setHelp(true)}>
            ?
          </button>
        </nav>
        <main className="full">
          {help && <HowItWorks onDone={() => setHelp(false)} doneLabel={shown === "blocked" ? "Back to gh" : "Back to setup"} />}
          {/* Hidden, not unmounted, so setup keeps what was typed while the ? page is open. */}
          <div hidden={help}>
            {shown === "setup" && (
              <Setup
                onDone={() => {
                  setPage("how");
                  setShown("app");
                }}
              />
            )}
            {shown === "blocked" && <GhBlock onDone={() => setShown("app")} />}
          </div>
        </main>
      </>
    );

  const tab = (p: Page, label: string, title?: string) => (
    <button
      title={title}
      aria-label={title}
      aria-current={page === p && !open ? "page" : undefined}
      onClick={() => {
        setOpen(null);
        setPage(p);
        setSettingsAt((s) => ({ ...s, newProject: undefined }));
      }}
    >
      {label}
    </button>
  );

  return (
    <TopSlot.Provider value={slot}>
      <nav className="topbar">
        <h1>lgtm</h1>
        <div ref={setSlot} className="topbar-slot" />
        {tab("inbox", "Inbox")}
        {tab("issues", "Issues")}
        {tab("settings", "Settings")}
        {tab("how", "?", "How lgtm works")}
      </nav>
      <main className="full">
        {open ? (
          <Workspace key={open.id} pr={open} onBack={() => setOpen(null)} onOpen={setOpen} />
        ) : page === "inbox" ? (
          <InboxPage onOpen={setOpen} />
        ) : page === "issues" ? (
          <IssuesPage />
        ) : page === "how" ? (
          <HowItWorks onDone={() => setPage("inbox")} />
        ) : (
          <Settings key={settingsAt.n} start={settingsAt.category as Parameters<typeof Settings>[0]["start"]} newProject={settingsAt.newProject} />
        )}
        <dialog ref={quitDialog} className="post" aria-label="Quit while busy">
          <p>A review or a chat reply is in progress. Quit anyway? A running review is marked interrupted.</p>
          <div className="factions">
            <button className="primary" onClick={() => invoke("quit")}>
              Quit
            </button>
            <button autoFocus onClick={() => quitDialog.current?.close()}>
              Keep working
            </button>
          </div>
        </dialog>
      </main>
    </TopSlot.Provider>
  );
}
