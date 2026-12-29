import { useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { markSeen, seen } from "./seen";
import { Logo, Modal } from "./ui";

/** Replace both for a release worth a popup; leave them alone for one that is not. */
const VERSION = "0.1.3";
const NEWS: [string, ReactNode][] = [
  ["A new look", "lgtm has its own logo."],
  [
    "A simpler interface",
    "Navigation is now a slim bar on the left, and the review page has fewer buttons. An open Finding shows its actions and explanation first.",
  ],
  [
    "Do almost anything from the keyboard",
    <>
      Press <kbd>Ctrl/⌘ K</kbd> on any page to find a PR, an Issue or a file, or to run an action.
    </>,
  ],
  ["Approve and get notified", "Approve a PR from its review page. If lgtm is in the background, your system tells you when a Review ends."],
];

export const skipWhatsNew = () => markSeen(VERSION);

export function WhatsNew() {
  const [open, setOpen] = useState(() => !seen(VERSION));
  const [error, setError] = useState<string | null>(null);
  const gotIt = useRef<HTMLButtonElement>(null);
  const close = () => {
    markSeen(VERSION);
    setOpen(false);
  };
  const all = () =>
    invoke("open_url", { url: `https://github.com/giovanniincammicia/lgtm/releases/tag/v${VERSION}` }).catch((e) => setError(String(e)));
  return (
    <Modal
      open={open}
      onClose={close}
      error={error}
      focus={gotIt}
      title={
        <span className="row">
          <Logo /> What's new in lgtm {VERSION}
        </span>
      }
    >
      {NEWS.map(([title, text]) => (
        <section key={title}>
          <h3>{title}</h3>
          <p>{text}</p>
        </section>
      ))}
      <footer className="row end">
        <button className="ghost" onClick={all}>
          All changes
        </button>
        <button ref={gotIt} className="primary" onClick={close}>
          Got it
        </button>
      </footer>
    </Modal>
  );
}
