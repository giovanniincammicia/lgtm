export type Cached<T> = { at: number; value: T };

const memory = new Map<string, Cached<unknown>>();

export const FRESH = { inbox: 60_000, issues: 5 * 60_000 };

export function recall<T>(key: string): Cached<T> | undefined {
  if (!memory.has(key)) {
    try {
      const saved = localStorage.getItem(`cache:${key}`);
      if (saved) memory.set(key, JSON.parse(saved));
    } catch {}
  }
  return memory.get(key) as Cached<T> | undefined;
}

export function remember<T>(key: string, value: T, now = Date.now()) {
  memory.set(key, { at: now, value });
  try {
    localStorage.setItem(`cache:${key}`, JSON.stringify({ at: now, value }));
  } catch {}
}

export function due(at: number | undefined, maxAge: number, now = Date.now()): boolean {
  return at === undefined || now - at >= maxAge;
}
