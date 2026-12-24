import { useEffect, useRef } from "react";

export type Command = {
  /** Only when label and detail don't tell it apart from the others in its group. */
  id?: string;
  group: Group;
  label: string;
  detail?: string;
  keys?: string;
  /** Searched, not shown. */
  words?: string;
  /** Shown only once something is typed: a thing to look up. */
  find?: boolean;
  /** Shown only when a typed word starts a word of this: an action repeated on every card. */
  verb?: string;
  /** Why it can't be done now. */
  off?: string | null;
  run: () => void;
};

/** The fields a command can do without. */
export type More = Omit<Partial<Command>, "group" | "label" | "run">;

/** In the order they show with nothing typed; the first must be harmless, as Enter does it. The order also breaks ties, so actions come before long lists. */
const GROUPS = [
  "This page",
  "Review",
  "This PR",
  "Go to",
  "Projects",
  "Model for the next review",
  "Review history",
  "Sections",
  "Findings",
  "Files",
  "Threads",
  "Repos",
  "PRs",
  "Issues",
  "Finding actions",
  "File actions",
  "PR actions",
  "Issue actions",
] as const;
export type Group = (typeof GROUPS)[number];

const offers = new Set<{ current: () => Command[] }>();
const changed = () => window.dispatchEvent(new Event("lgtm-commands"));

/** Offers commands to the command bar while the component is on screen. `get` runs only when the bar is open. */
export function useCommands(get: () => Command[]) {
  const offer = useRef(get);
  useEffect(() => {
    offer.current = get;
    changed();
  });
  useEffect(() => {
    offers.add(offer);
    changed();
    return () => {
      offers.delete(offer);
      changed();
    };
  }, []);
}

export const keyOf = (c: Command) => `${c.group}\n${c.id ?? `${c.label}\n${c.detail ?? ""}`}`;

export function offered(): Command[] {
  const all = new Map<string, Command>();
  for (const o of offers) for (const c of o.current()) if (!all.has(keyOf(c))) all.set(keyOf(c), c);
  return [...all.values()];
}

const inWord = (c: string | undefined) => !!c && /[\p{L}\p{N}]/u.test(c);

/** 0 a whole word, 1 the start of one, 2 the middle, null not there. */
function find(text: string, word: string): number | null {
  let best: number | null = null;
  for (let i = text.indexOf(word); i >= 0; i = text.indexOf(word, i + 1)) {
    const starts = !inWord(word[0]) || !inWord(text[i - 1]);
    const how = !starts ? 2 : inWord(text[i + word.length]) ? 1 : 0;
    if (best === null || how < best) best = how;
  }
  return best;
}

function score(c: Command, words: string[]): number | null {
  const verb = c.verb?.toLowerCase();
  if (verb !== undefined && !words.some((w) => (find(verb, w) ?? 2) < 2)) return null;
  const label = c.label.toLowerCase();
  const more = `${c.detail ?? ""} ${c.words ?? ""}`.toLowerCase();
  let sum = 0;
  for (const w of words) {
    const inLabel = find(label, w);
    const inMore = inLabel === null ? find(more, w) : null;
    if (inLabel === null && inMore === null) return null;
    sum += inLabel ?? 3 + inMore!;
  }
  return sum;
}

const MOST = 20;

export type Hits = { group: Group; hits: Command[]; total: number };

/** Every typed word must match, in any order. The group with the best match comes first. */
export function search(commands: Command[], query: string): Hits[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const scored = commands.flatMap((c) => {
    const s = words.length ? score(c, words) : c.find || c.verb !== undefined ? null : 0;
    return s === null ? [] : [{ c, s }];
  });
  return GROUPS.map((group) => {
    const here = scored.filter((x) => x.c.group === group).sort((a, b) => a.s - b.s);
    return { group, best: here[0]?.s ?? Infinity, hits: here.slice(0, MOST).map((x) => x.c), total: here.length };
  })
    .filter((g) => g.total > 0)
    .sort((a, b) => a.best - b.best)
    .map(({ group, hits, total }) => ({ group, hits, total }));
}
