import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type Notice = { version: string; release_page: string | null };

// One check per launch, however often the Inbox mounts; Later hides it until the next launch.
let check: Promise<Notice | null> | null = null;
let later = false;

/**
 * The Inbox notice for a newer release: Update installs it and restarts, Later hides it. A
 * `.deb` or `.rpm` install links to the release page instead. Nothing shows when the
 * "Check for updates" setting is off or the check fails.
 */
export function UpdateNotice() {
  const [notice, setNotice] = useState<Notice | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    check ??= invoke<Notice | null>("update_notice").catch(() => null);
    check.then((n) => !later && setNotice(n));
  }, []);
  if (!notice) return null;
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
  return (
    <div className="setup-notice" role="region" aria-label="Update">
      {error && <p role="alert">{error}</p>}
      <ul>
        <li>
          <span className="grow">lgtm {notice.version} is out.</span>
          {notice.release_page ? (
            <button className="primary" onClick={() => invoke("open_url", { url: notice.release_page }).catch((e) => setError(String(e)))}>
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
