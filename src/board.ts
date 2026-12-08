// The Inbox board's lanes and both boards' keyboard moves, kept pure so they can be tested without a DOM.

export type Status =
  | "needs_my_review"
  | "mine_changes_requested"
  | "mine_ready_to_merge"
  | "mine_waiting"
  | "mine_drafts"
  | "reviewed_by_me"
  | "other_involvement";

/** Lanes left to right; each takes the PRs of its status groups, in this order. */
export const LANES: { title: string; statuses: Status[] }[] = [
  { title: "To review", statuses: ["needs_my_review"] },
  {
    title: "Mine",
    statuses: ["mine_changes_requested", "mine_ready_to_merge", "mine_waiting", "mine_drafts"],
  },
  { title: "Waiting on others", statuses: ["reviewed_by_me", "other_involvement"] },
];

/** The Mine lane's sub-state, shown as a chip on its cards. */
export const CHIPS: Partial<Record<Status, string>> = {
  mine_changes_requested: "Changes requested",
  mine_ready_to_merge: "Ready to merge",
  mine_waiting: "Waiting",
  mine_drafts: "Draft",
};

export const laneOf = (s: Status): number => LANES.findIndex((l) => l.statuses.includes(s));

/**
 * The card focused after a j/k (within a lane) or h/l (to the next non-empty lane) press.
 * `lanes` holds card ids in display order. Nothing focused, or a vanished card: the first card.
 */
export function step(lanes: string[][], at: string | null, key: "j" | "k" | "h" | "l"): string | null {
  const lane = lanes.findIndex((l) => at !== null && l.includes(at));
  if (lane < 0) return lanes.find((l) => l.length)?.[0] ?? null;
  const row = lanes[lane].indexOf(at!);
  if (key === "j" || key === "k") {
    const ids = lanes[lane];
    return ids[Math.min(ids.length - 1, Math.max(0, row + (key === "j" ? 1 : -1)))];
  }
  const by = key === "l" ? 1 : -1;
  for (let i = lane + by; i >= 0 && i < lanes.length; i += by)
    if (lanes[i].length) return lanes[i][Math.min(row, lanes[i].length - 1)];
  return at;
}
