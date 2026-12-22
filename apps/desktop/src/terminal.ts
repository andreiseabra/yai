import { Channel, invoke } from "@tauri-apps/api/core";
import type { TerminalIO } from "../../../packages/ui/src/terminal/session";

/** The user's shell, through the Rust side: it holds the server's token. */
export const terminal: TerminalIO = {
  async open(workspace, cols, rows, on) {
    const events = new Channel<ArrayBuffer | { exit: number }>();
    events.onmessage = (message) =>
      on(
        message instanceof ArrayBuffer
          ? { type: "output", data: new Uint8Array(message) }
          : { type: "exit", code: message.exit },
      );
    const id = await invoke<number>("terminal_open", { workspace, cols, rows, events });
    // Fire and forget: a shell that ended takes nothing more.
    const tell = (command: string, args: Record<string, unknown>) =>
      void invoke(command, { terminal: id, ...args });
    return {
      write: (data) => tell("terminal_write", { data }),
      resize: (cols, rows) => tell("terminal_resize", { cols, rows }),
      ack: (bytes) => tell("terminal_ack", { bytes }),
      close: () => tell("terminal_close", {}),
    };
  },
};
