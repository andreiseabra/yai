/** What ties a terminal on screen to the user's shell behind it. */
import { notify } from "../notices.svelte";

export type TerminalEvent = { type: "output"; data: Uint8Array } | { type: "exit"; code: number };

export interface TerminalLink {
  write(data: string): void;
  resize(cols: number, rows: number): void;
  /** `bytes` of output are on screen: the shell may send more. */
  ack(bytes: number): void;
  close(): void;
}

/** Where shells come from. A refusal is thrown as an `ApiError`. */
export interface TerminalIO {
  open(workspace: number, cols: number, rows: number, on: (event: TerminalEvent) => void): Promise<TerminalLink>;
}

/** The part of xterm.js this needs. */
export interface Screen {
  readonly cols: number;
  readonly rows: number;
  write(data: string | Uint8Array, drawn?: () => void): void;
  onData(listener: (data: string) => void): unknown;
  onResize(listener: (size: { cols: number; rows: number }) => void): unknown;
}

export const ACK_EVERY = 32 * 1024;

/** Opens a shell of `workspace` on `screen`. Returns how to close it. */
export function connect(
  screen: Screen,
  io: TerminalIO,
  workspace: number,
  words: { exited(code: number): string; failed(code: string): string },
): () => void {
  let link: TerminalLink | undefined;
  let typed = "";
  let drawn = 0;
  let over = false;
  let closed = false;
  const asked = { cols: screen.cols, rows: screen.rows };

  screen.onData((data) => {
    if (over) return;
    if (link) link.write(data);
    else typed += data;
  });
  screen.onResize(({ cols, rows }) => link?.resize(cols, rows));

  io.open(workspace, asked.cols, asked.rows, (event) => {
    if (closed) return;
    if (event.type === "exit") {
      over = true;
      screen.write(`\r\n${words.exited(event.code)}\r\n`);
      return;
    }
    const size = event.data.length;
    screen.write(event.data, () => {
      drawn += size;
      if (drawn >= ACK_EVERY && link) {
        link.ack(drawn);
        drawn = 0;
      }
    });
  }).then(
    (opened) => {
      if (closed) return opened.close();
      link = opened;
      if (screen.cols !== asked.cols || screen.rows !== asked.rows) link.resize(screen.cols, screen.rows);
      if (typed) link.write(typed);
      typed = "";
    },
    (error) => {
      over = true;
      const code = (error as { code?: unknown } | null)?.code;
      const known = typeof code === "string" ? code : "unavailable";
      if (!closed) notify({ code: known, message: words.failed(known) });
    },
  );

  return () => {
    closed = true;
    link?.close();
    link = undefined;
  };
}
