/** What the screen keeps between visits. Storage may be absent or refused: then nothing is kept. */
export function recall<T>(key: string, fallback: T): T {
  try {
    const kept = globalThis.localStorage?.getItem(key);
    return kept ? (JSON.parse(kept) as T) : fallback;
  } catch {
    return fallback;
  }
}

export function remember(key: string, value: unknown): void {
  try {
    globalThis.localStorage?.setItem(key, JSON.stringify(value));
  } catch {
    // Only a preference.
  }
}
