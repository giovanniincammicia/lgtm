import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useCommands, type Command } from "./commands";

type Notice = { version: string; release_page: string | null };

// One check per launch, however often the Inbox mounts.
let check: Promise<Notice | null> | null = null;
let later = false;

export function UpdateNotice() {
  const [notice, setNotice] = useState<Notice | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    check ??= invoke<Notice | null>("update_notice").catch(() => null);
    check.then((n) => !later && setNotice(n));
  }, []);
  const openPage = () => invoke("open_url", { url: notice?.release_page }).catch((e) => setError(String(e)));
  useCommands(() => {
    if (!notice || busy) return [];
    const it = (label: string, run: () => void): Command => ({ group: "This page", label, detail: `lgtm ${notice.version}`, words: "update", run });
    return [notice.release_page ? it("Open release page", openPage) : it("Update", update), it("Later", dismiss)];
  });
  const dismiss = () => {
    later = true;
    setNotice(null);
  };
  const update = () => {
    setBusy(true);
    setError(null);
    invoke("install_update").catch((e) => {
      setBusy(false);
      setError(String(e));
    });
  };
  if (!notice) return null;
  return (
    <div className="setup-notice" role="region" aria-label="Update">
      {error && <p role="alert">{error}</p>}
      <ul>
        <li>
          <span className="grow">lgtm {notice.version} is out.</span>
          {notice.release_page ? (
            <button className="primary" onClick={openPage}>
              Open release page
            </button>
          ) : (
            <button className="primary" onClick={update} disabled={busy}>
              {busy ? "Updating…" : "Update"}
            </button>
          )}
          <button className="ghost" onClick={dismiss} disabled={busy}>
            Later
          </button>
        </li>
      </ul>
    </div>
  );
}
