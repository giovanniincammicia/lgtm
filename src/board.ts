export type Status =
  | "needs_my_review"
  | "mine_changes_requested"
  | "mine_ready_to_merge"
  | "mine_waiting"
  | "mine_drafts"
  | "reviewed_by_me"
  | "other_involvement";

export const LANES: { title: string; statuses: Status[] }[] = [
  { title: "To review", statuses: ["needs_my_review"] },
  {
    title: "Mine",
    statuses: ["mine_changes_requested", "mine_ready_to_merge", "mine_waiting", "mine_drafts"],
  },
  { title: "Waiting on others", statuses: ["reviewed_by_me", "other_involvement"] },
];

export const CHIPS: Partial<Record<Status, string>> = {
  mine_changes_requested: "Changes requested",
  mine_ready_to_merge: "Ready to merge",
  mine_waiting: "Waiting",
  mine_drafts: "Draft",
};

export const laneOf = (s: Status): number => LANES.findIndex((l) => l.statuses.includes(s));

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

type LabelledRepo = { labels: string[] | null };

/** A Lane whose label none of the repos in scope has stays hidden; a repo with unknown labels keeps every Lane. */
export function laneShown(label: string | null, repos: LabelledRepo[], issues: number): boolean {
  if (label === null || issues > 0) return true;
  const want = label.toLowerCase();
  return repos.some((r) => r.labels === null || r.labels.some((l) => l.toLowerCase() === want));
}
