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

type LabelledRepo = { labels: string[] | null };

/** A Lane whose label none of the repos in scope has stays hidden; a repo with unknown labels keeps every Lane. */
export function laneShown(label: string | null, repos: LabelledRepo[], issues: number): boolean {
  if (label === null || issues > 0) return true;
  const want = label.toLowerCase();
  return repos.some((r) => r.labels === null || r.labels.some((l) => l.toLowerCase() === want));
}
