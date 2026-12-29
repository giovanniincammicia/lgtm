const KEY = "whats_new_seen";

/** Without storage it counts as seen: better no popup than one at every launch. */
export function seen(version: string): boolean {
  try {
    return localStorage.getItem(KEY) === version;
  } catch {
    return true;
  }
}

export function markSeen(version: string) {
  try {
    localStorage.setItem(KEY, version);
  } catch {}
}
