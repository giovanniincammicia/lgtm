import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { recall } from "./cache";
import { CommandBar } from "./CommandBar";
import { useCommands, type Command } from "./commands";
import { INBOX_KEYS, InboxPage, pickProject, type Inbox } from "./Inbox";
import { IssuesPage, type IssuesView } from "./Issues";
import { openSettings } from "./RepoSetup";
import { CATEGORIES, Settings } from "./Settings";
import { GhBlock, Setup } from "./Setup";
import { HintLine, HowItWorks } from "./Hints";
import { Workspace, type OpenPr } from "./Workspace";
import { REVIEW_KEYS } from "./Tour";
import { toast, toastError } from "./toast";
import { skipWhatsNew, WhatsNew } from "./WhatsNew";
import { Icon, KeysHelp, Logo, Tip, TopSlot, TopTools } from "./ui";

const gate: Promise<"setup" | "blocked" | "app"> = invoke<boolean>("first_launch")
  .catch(() => false)
  .then((first) =>
    first ? "setup" : invoke<{ blocks: boolean }[]>("gh_checks").then((c) => (c.some((x) => x.blocks) ? "blocked" : "app"), () => "app" as const),
  );

type ReviewEnd = { pr: OpenPr; outcome: "done" | "incomplete" | "failed" };

type Page = "inbox" | "issues" | "settings" | "how";

export function App() {
  const [page, setPage] = useState<Page>("inbox");
  const [open, setOpen] = useState<OpenPr | null>(null);
  const [slot, setSlot] = useState<HTMLElement | null>(null);
  const [tools, setTools] = useState<HTMLElement | null>(null);
  // `n` remounts Settings when a link asks again.
  const [settingsAt, setSettingsAt] = useState<{ category?: string; newProject?: string[]; n: number }>({ n: 0 });
  // `n` remounts the page, so an Issue opens also when the page is already on screen.
  const [issueAt, setIssueAt] = useState<{ project: number; url: string; n: number } | null>(null);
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

  const openId = useRef<string>(undefined);
  openId.current = open?.id;
  useEffect(() => {
    const name = ({ pr }: ReviewEnd) => `${pr.repository.nameWithOwner} #${pr.number}`;
    const off = listen<ReviewEnd[]>("reviews-ended", ({ payload: ends }) => {
      const failed = ends.some((e) => e.outcome !== "done");
      if (ends.length > 1)
        return toast(`${ends.length} Reviews ended`, { detail: ends.map((e) => `${name(e)}: ${e.outcome}`).join("\n"), error: failed });
      const [{ pr, outcome }] = ends;
      toast(`Review ${outcome}: ${name(ends[0])}`, {
        detail: pr.title,
        action: openId.current === pr.id ? undefined : { label: "Open", run: () => setOpen(pr) },
        error: failed,
      });
    });
    return () => {
      off.then((f) => f());
    };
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

  const show = (p: Page) => {
    setOpen(null);
    setPage(p);
    setSettingsAt((s) => ({ ...s, newProject: undefined }));
    setIssueAt((i) => i && { ...i, url: "" });
  };

  useCommands(() => {
    const projects = recall<Inbox>("inbox")?.value.projects ?? [];
    const go = (label: string, p: Page): Command[] => (page === p && !open ? [] : [{ group: "Go to", label, run: () => show(p) }]);
    return [
      ...go("Inbox", "inbox"),
      ...go("Issues", "issues"),
      ...Object.entries(CATEGORIES).map(
        ([c, what]): Command => ({ group: "Go to", label: `Settings: ${c}`, detail: what, run: () => openSettings(c) }),
      ),
      ...go("How lgtm works", "how"),
      { group: "Go to", label: "New Project", words: "create settings", find: true, run: () => openSettings("Repositories", []) },
      // The Inbox and Issues pages offer their own.
      ...(open || page === "settings" || page === "how" ? projects : []).map(
        (p): Command => ({
          id: String(p.id),
          group: "Projects",
          label: `Switch to ${p.name}`,
          detail: "Inbox",
          run: () => {
            pickProject(p.id).catch(toastError);
            show("inbox");
          },
        }),
      ),
      ...projects.flatMap((p) =>
        p.groups
          .flatMap((g) => g.prs)
          .filter((pr) => pr.id !== open?.id)
          .map(
            (pr): Command => ({
              id: pr.id,
              group: "PRs",
              label: `#${pr.number} ${pr.title}`,
              detail: `${pr.repository.nameWithOwner} · ${p.name}`,
              words: `open pr ${pr.author?.login ?? ""}`,
              find: true,
              run: () => setOpen(pr),
            }),
          ),
      ),
      ...projects.flatMap((p) =>
        (recall<IssuesView>(`issues:${p.id}`)?.value.lanes ?? []).flatMap((l) =>
          l.issues.map(
            (i): Command => ({
              id: i.url,
              group: "Issues",
              label: `#${i.number} ${i.title}`,
              detail: `${i.repository.nameWithOwner} · ${l.title}`,
              words: `open issue ${p.name}`,
              find: true,
              run: () => {
                show("issues");
                setIssueAt((at) => ({ project: p.id!, url: i.url, n: (at?.n ?? 0) + 1 }));
              },
            }),
          ),
        ),
      ),
    ];
  });

  if (shown !== "app")
    return (
      <>
        <nav className="topbar">
          <h1>
            <Logo />
            lgtm
          </h1>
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
                  skipWhatsNew();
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

  const tab = (p: Page, icon: Parameters<typeof Icon>[0]["name"], label: string) => (
    <Tip text={label} side="right">
      <button
        className="navitem"
        aria-label={label}
        aria-current={page === p && !open ? "page" : undefined}
        onClick={() => show(p)}
      >
        <Icon name={icon} />
      </button>
    </Tip>
  );

  return (
    <TopSlot.Provider value={slot}>
      <TopTools.Provider value={tools}>
        <div className="shell">
          <nav className="sidenav" aria-label="App">
            {tab("inbox", "inbox", "Inbox")}
            {tab("issues", "issues", "Issues")}
            {tab("settings", "settings", "Settings")}
            {tab("how", "help", "How lgtm works")}
          </nav>
          <div className="shell-main">
            <header className="topbar">
              <h1>
                <Logo />
                lgtm
              </h1>
              <div ref={setSlot} className="topbar-slot" />
              <HintLine />
              <div ref={setTools} className="topbar-tools" />
              {open ? <KeysHelp key="review" keys={REVIEW_KEYS} hotkey /> : page === "inbox" && <KeysHelp key="inbox" keys={INBOX_KEYS} />}
            </header>
            <main className="full">
              {open ? (
                <Workspace key={open.id} pr={open} onOpen={setOpen} />
              ) : page === "inbox" ? (
                <InboxPage onOpen={setOpen} />
              ) : page === "issues" ? (
                <IssuesPage key={issueAt?.n} start={issueAt ?? undefined} />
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
          </div>
        </div>
        <CommandBar />
        <WhatsNew />
      </TopTools.Provider>
    </TopSlot.Provider>
  );
}
