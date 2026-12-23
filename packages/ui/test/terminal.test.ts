import { describe, expect, it } from "vitest";
import { notices } from "../src/notices.svelte";
import { clipboardAction, osOf } from "../src/terminal/keys";
import { ACK_EVERY, connect, type TerminalEvent, type TerminalIO } from "../src/terminal/session";
import { terminalTheme } from "../src/terminal/theme";

const key = (k: string, mods: Partial<Record<"ctrlKey" | "shiftKey" | "metaKey" | "altKey", boolean>> = {}) => ({
  type: "keydown",
  key: k,
  ctrlKey: false,
  shiftKey: false,
  metaKey: false,
  altKey: false,
  ...mods,
});

describe("copy and paste keys", () => {
  it("leaves them to the system's menu on macOS, and Ctrl+C interrupts", () => {
    expect(clipboardAction(key("c", { metaKey: true }), "mac", true)).toBeNull();
    expect(clipboardAction(key("c", { ctrlKey: true }), "mac", true)).toBeNull();
  });
  it("copies the selection with Ctrl+C on Windows, and interrupts without one", () => {
    expect(clipboardAction(key("c", { ctrlKey: true }), "windows", true)).toBe("copy");
    expect(clipboardAction(key("c", { ctrlKey: true }), "windows", false)).toBeNull();
    expect(clipboardAction(key("v", { ctrlKey: true }), "windows", false)).toBe("paste");
  });
  it("uses Ctrl+Shift on Linux", () => {
    expect(clipboardAction(key("C", { ctrlKey: true, shiftKey: true }), "linux", true)).toBe("copy");
    expect(clipboardAction(key("V", { ctrlKey: true, shiftKey: true }), "linux", false)).toBe("paste");
    expect(clipboardAction(key("c", { ctrlKey: true }), "linux", true)).toBeNull();
    expect(clipboardAction(key("v", { ctrlKey: true }), "linux", false)).toBeNull();
  });
  it("tells the systems apart", () => {
    expect(osOf("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)")).toBe("mac");
    expect(osOf("Mozilla/5.0 (Windows NT 10.0; Win64; x64)")).toBe("windows");
    expect(osOf("Mozilla/5.0 (X11; Linux x86_64)")).toBe("linux");
  });
});

function fake() {
  const log: string[] = [];
  const drawn: (() => void)[] = [];
  let type = (_: string) => {};
  let resize = (_: { cols: number; rows: number }) => {};
  let emit = (_: TerminalEvent) => {};
  let opened = () => {};
  let refused = (_: unknown) => {};
  const screen = {
    cols: 80,
    rows: 24,
    write(data: string | Uint8Array, done?: () => void) {
      log.push(`draw ${typeof data === "string" ? data : data.length}`);
      if (done) drawn.push(done);
    },
    onData: (listener: (data: string) => void) => (type = listener),
    onResize: (listener: (size: { cols: number; rows: number }) => void) => (resize = listener),
  };
  const io: TerminalIO = {
    open(workspace, cols, rows, on) {
      log.push(`open ${workspace} ${cols}x${rows}`);
      emit = on;
      return new Promise((resolve, reject) => {
        refused = reject;
        opened = () =>
          resolve({
            write: (data) => log.push(`write ${data}`),
            resize: (c, r) => log.push(`resize ${c}x${r}`),
            ack: (bytes) => log.push(`ack ${bytes}`),
            close: () => log.push("close"),
          });
      });
    },
  };
  const words = { exited: (code: number) => `exit ${code}`, failed: (code: string) => `failed ${code}` };
  const close = connect(screen, io, 7, words);
  return {
    log,
    drawn,
    close,
    type: (data: string) => type(data),
    resize: (cols: number, rows: number) => {
      Object.assign(screen, { cols, rows });
      resize({ cols, rows });
    },
    emit: (event: TerminalEvent) => emit(event),
    opened: async () => {
      opened();
      await Promise.resolve();
    },
    refused: async (error: unknown) => {
      refused(error);
      await Promise.resolve();
      await Promise.resolve();
    },
  };
}

describe("a terminal's connection", () => {
  it("keeps what is typed and the size until it is open", async () => {
    const t = fake();
    t.type("ls\r");
    t.resize(100, 30);
    await t.opened();
    t.type("x");
    expect(t.log).toEqual(["open 7 80x24", "resize 100x30", "write ls\r", "write x"]);
  });
  it("acknowledges output only once drawn, in batches", async () => {
    const t = fake();
    await t.opened();
    t.emit({ type: "output", data: new Uint8Array(ACK_EVERY) });
    expect(t.log.some((line) => line.startsWith("ack"))).toBe(false);
    t.drawn[0]?.();
    expect(t.log.at(-1)).toBe(`ack ${ACK_EVERY}`);
  });
  it("says how the shell ended and takes no more typing", async () => {
    const t = fake();
    await t.opened();
    t.emit({ type: "exit", code: 3 });
    t.type("x");
    expect(t.log.at(-1)).toBe("draw \r\nexit 3\r\n");
  });
  it("says why it did not open", async () => {
    const t = fake();
    await t.refused({ code: "too_many_terminals", message: "m" });
    expect(notices.list).toContainEqual(expect.objectContaining({ code: "too_many_terminals" }));
  });
  it("closes what opens after the tab is gone", async () => {
    const t = fake();
    t.close();
    await t.opened();
    expect(t.log.at(-1)).toBe("close");
  });
});

describe("the colours", () => {
  it("come from the tokens alone", () => {
    const theme = terminalTheme((name) => name);
    expect(theme.background).toBe("--color-bg-surface");
    expect(theme.foreground).toBe("--color-text-default");
    for (const value of Object.values(theme)) expect(value).toMatch(/^--color-/);
  });
});
