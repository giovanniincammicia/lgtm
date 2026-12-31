import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { remember } from "./cache";
import { keyOf, offered, search, type Command } from "./commands";
import { hintDone, OfferHint } from "./Hints";

const OTHER_DIALOG = "dialog[open]:not(.cmdbar), .dialog, .palette-bg";

export function CommandBar() {
  const [open, setOpen] = useState(false);
  useEffect(() => {
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key.toLowerCase() !== "k" || !(e.metaKey || e.ctrlKey) || e.altKey || e.shiftKey) return;
      e.preventDefault();
      e.stopPropagation();
      if (e.repeat || document.querySelector(OTHER_DIALOG)) return;
      const bar = document.querySelector<HTMLDialogElement>("dialog.cmdbar");
      if (bar) return bar.close();
      setOpen(true);
      hintDone("find-pr");
    };
    // Capture: some controls keep their keys to themselves.
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);
  return (
    <>
      <OfferHint name="find-pr" when />
      {open && <Bar onClose={() => setOpen(false)} />}
    </>
  );
}

function Bar({ onClose }: { onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [query, setQuery] = useState("");
  const [active, setActive] = useState<string | null>(null);
  const [, update] = useState(0);

  useEffect(() => {
    if (!dialog.current!.open) dialog.current!.showModal();
    const again = () => update((n) => n + 1);
    window.addEventListener("lgtm-commands", again);
    // The app's own copy, not GitHub: away from the Inbox the cache may be behind.
    invoke("inbox").then((i) => {
      remember("inbox", i);
      again();
    }, () => {});
    return () => window.removeEventListener("lgtm-commands", again);
  }, []);

  const groups = search(offered(), query);
  const flat = groups.flatMap((g) => g.hits);
  // Nothing is picked before a word or an arrow, so Enter on a bar just opened does nothing.
  const at = Math.max(query.trim() ? 0 : -1, flat.findIndex((c) => keyOf(c) === active));
  const go = (i: number) => {
    const next = Math.max(0, Math.min(flat.length - 1, i));
    if (!flat[next]) return;
    setActive(keyOf(flat[next]));
    const row = document.getElementById(`cmd-${next}`);
    (next === 0 ? row?.parentElement : row)?.scrollIntoView({ block: "nearest" });
  };
  // Closed first, so focus is back in the page before the command moves it.
  const pick = (c: Command | undefined) => {
    if (!c || c.off) return;
    dialog.current!.close();
    onClose();
    c.run();
  };
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.nativeEvent.isComposing) return;
    if (e.key === "Escape") dialog.current!.close();
    else if (e.key === "ArrowDown") go(at + 1);
    else if (e.key === "ArrowUp") go(at - 1);
    else if (e.key === "Enter") pick(flat[at]);
    else return;
    e.preventDefault();
  };

  let n = -1;
  return (
    <dialog
      ref={dialog}
      className="palette cmdbar"
      aria-label="Command bar"
      onClose={onClose}
      onClick={(e) => e.target === e.currentTarget && dialog.current!.close()}
      onKeyDown={(e) => e.ctrlKey || e.metaKey || e.stopPropagation()}
    >
      <input
        type="text"
        role="combobox"
        aria-expanded={flat.length > 0}
        aria-controls="cmd-list"
        aria-autocomplete="list"
        aria-activedescendant={flat[at] ? `cmd-${at}` : undefined}
        aria-label="Type an action, a page, a PR or an Issue"
        placeholder="Type an action, a page, a PR or an Issue"
        spellCheck={false}
        autoComplete="off"
        value={query}
        onChange={(e) => {
          setQuery(e.target.value);
          setActive(null);
          document.getElementById("cmd-list")?.scrollTo({ top: 0 });
        }}
        onKeyDown={onKeyDown}
      />
      {/* preventDefault: a press on the list must not take the focus from the input. */}
      <div id="cmd-list" role="listbox" aria-label="Commands" onMouseDown={(e) => e.preventDefault()}>
        {groups.map((g, i) => (
          <div key={g.group} role="group" aria-labelledby={`cmd-group-${i}`}>
            <div id={`cmd-group-${i}`} className="cmd-group">
              {g.group}
              {g.total > g.hits.length && ` · first ${g.hits.length} of ${g.total}`}
            </div>
            {g.hits.map((c) => {
              const row = ++n;
              return (
                <div
                  key={keyOf(c)}
                  id={`cmd-${row}`}
                  role="option"
                  aria-selected={row === at}
                  aria-disabled={!!c.off || undefined}
                  className="cmd"
                  title={c.label}
                  onMouseMove={() => row !== at && setActive(keyOf(c))}
                  onClick={() => pick(c)}
                >
                  <span className="ell">{c.label}</span>
                  {c.detail && <span className="muted ell">{c.detail}</span>}
                  {c.keys && <kbd>{c.keys}</kbd>}
                  {c.off && <span className="muted cmd-off">{c.off}</span>}
                </div>
              );
            })}
          </div>
        ))}
      </div>
      <p className={flat.length ? "sr-only" : "muted cmd-none"} role="status">
        {flat.length ? "" : "Nothing matches."}
      </p>
    </dialog>
  );
}
