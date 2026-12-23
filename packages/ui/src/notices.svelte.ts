/** What went wrong, for the box at the top of the screen. */
export type Notice = { id: number; code?: string; message?: string; subject?: string };

export const notices = $state<{ list: Notice[] }>({ list: [] });
let next = 1;

export function notify(problem: Omit<Notice, "id">): void {
  const same = (one: Notice) =>
    one.code === problem.code && one.message === problem.message && one.subject === problem.subject;
  if (notices.list.some(same)) return;
  // A burst must not cover the screen.
  notices.list = [...notices.list.slice(-3), { ...problem, id: next++ }];
}

/** Whatever was thrown: the server's `ApiError`, or anything else. */
export function fail(error: unknown): void {
  const { code, message } = (error ?? {}) as { code?: string; message?: string };
  notify({ code, message: message ?? String(error) });
}

export function dismiss(id: number): void {
  notices.list = notices.list.filter((one) => one.id !== id);
}

/** Calls `close` after `ms` with nobody on it; leaving starts the whole time again. */
export function holdable(close: () => void, ms: number) {
  const held = new Set<string>();
  let timer = setTimeout(close, ms);
  return {
    hold(by: string) {
      held.add(by);
      clearTimeout(timer);
    },
    release(by: string) {
      held.delete(by);
      clearTimeout(timer);
      if (!held.size) timer = setTimeout(close, ms);
    },
    stop: () => clearTimeout(timer),
  };
}
