import { afterEach, describe, expect, it, vi } from "vitest";
import { Agent, type AgentIO } from "../src/agent/controller.svelte";
import { apply, emptyChat, working } from "../src/agent/state";
import type { AgentEvent } from "../src/protocol";
import { holdable, notices, notify } from "../src/notices.svelte";
import { problem } from "../src/problems";
import { describeCall } from "../src/summary";

const write = { id: "c", name: "write_file", arguments: { path: "a.html", content: "<p>\n\"oi\"\n</p>\n" } };

afterEach(() => (notices.list = []));

describe("what will run", () => {
  it("counts the lines and bytes of the file, not of the JSON", () => {
    const summary = describeCall(write);
    expect(summary.lines).toBe(3);
    expect(summary.bytes).toBe(14);
    expect(summary.parts).toEqual([{ key: "content", text: '<p>\n"oi"\n</p>\n' }]);
  });

  it("keeps the whole command and every other argument", () => {
    const summary = describeCall({ id: "c", name: "run_command", arguments: { command: "ls\npwd", unsandboxed: true } });
    expect(summary.command).toBe("ls\npwd");
    expect(summary.parts).toEqual([{ key: "unsandboxed", text: "true" }]);
  });

  it("shows invisible characters", () => {
    expect(describeCall({ id: "c", name: "x", arguments: { "a\u202e": "b\u200b\r\nc" } }).parts).toEqual([
      { key: "a\\u202e", text: "b\\u200b\nc" },
    ]);
  });

  it("is still counted right when the card holds less", () => {
    const chat = emptyChat();
    apply(chat, { type: "tool_call", call: { ...write, arguments: { path: "a", content: "x\n".repeat(30_000) } } });
    expect(chat.items[0]).toMatchObject({ lines: 30_000, call: { arguments: { path: "a" } } });
  });
});

describe("errors", () => {
  it("are explained in the user's language, from the code or the message", () => {
    expect(problem("pt-BR", { code: "busy" }).text).toContain("turno");
    expect(problem("pt-BR", { message: "stopped after 30 steps without an answer" }).text).toContain("30");
    expect(problem("en", { message: "weird" })).toMatchObject({ detail: "weird" });
  });

  it("close by themselves unless the user is on them", () => {
    vi.useFakeTimers();
    const close = vi.fn();
    const timer = holdable(close, 5000);
    timer.hold("hover");
    vi.advanceTimersByTime(6000);
    timer.hold("focus");
    timer.release("hover");
    vi.advanceTimersByTime(6000);
    expect(close).not.toHaveBeenCalled();
    timer.release("focus");
    vi.advanceTimersByTime(5000);
    expect(close).toHaveBeenCalledOnce();
    vi.useRealTimers();
  });

  it("are not said twice over", () => {
    notify({ code: "busy" });
    notify({ code: "busy" });
    expect(notices.list).toHaveLength(1);
  });

  it("of a turn go to the box, not the conversation", () => {
    const chat = emptyChat();
    apply(chat, { type: "error", message: "boom", code: "" });
    expect(chat.items).toEqual([]);
  });
});

describe("a message sent during a turn", () => {
  it("waits apart until the server takes it", () => {
    const chat = emptyChat();
    chat.queued.push({ id: chat.next++, text: "e mais", files: ["a.txt"] });
    apply(chat, { type: "token", text: "a" });
    apply(chat, { type: "user_message", text: "e mais" });
    expect(chat.queued).toEqual([]);
    expect(chat.items.map((item) => item.kind)).toEqual(["agent", "user"]);
    expect(chat.busy).toBe(true);
  });

  it("is not doubled when the server echoes one already on screen", () => {
    const chat = emptyChat();
    chat.items.push({ id: chat.next++, kind: "user", text: "oi", echo: true });
    apply(chat, { type: "user_message", text: "oi" });
    expect(chat.items).toHaveLength(1);
  });
});

describe("what the agent is doing", () => {
  it("says so between tools, and leaves a running tool to its own line", () => {
    const chat = emptyChat();
    chat.busy = true;
    expect(working(chat)).toBe("thinking");
    apply(chat, { type: "token", text: "a" });
    expect(working(chat)).toBe("writing");
    apply(chat, { type: "tool_call", call: write });
    expect(working(chat)).toBeNull();
    apply(chat, { type: "tool_result", result: { call_id: "c", content: "ok", is_error: false } });
    expect(working(chat)).toBe("thinking");
  });
});

describe("events of the new server", () => {
  it("shows the call being written, until it is whole", () => {
    const chat = emptyChat();
    chat.busy = true;
    apply(chat, { type: "tool_preparing", index: 0, name: "write_file", target: "a.html", chars: 2048 });
    expect(working(chat)).toBe("preparing");
    apply(chat, { type: "tool_call", call: write });
    expect(chat.preparing).toBeUndefined();
  });

  it("gives up what was queued when the server drops it", () => {
    const chat = emptyChat();
    chat.queued.push({ id: 1, text: "e mais" });
    apply(chat, { type: "queued_dropped", messages: ["e mais"] });
    expect(chat.queued).toEqual([]);
  });

  it("explains its codes", () => {
    for (const code of ["context_full", "step_limit", "repeating_call", "model_unreachable", "model_error", "invalid_tool_call", "output_too_long", "unanswered"])
      expect(problem("pt-BR", { code, message: "raw" }).detail, code).toBeUndefined();
  });
});

describe("dropped and discarded", () => {
  const session = () => {
    let emit: (event: AgentEvent) => void = () => {};
    let reply!: (value: unknown) => void;
    let sends = 0;
    const agent = new Agent({
      start: async () => "s",
      watch: async (_, on) => void (emit = on),
      send: () => (sends++ ? new Promise((ok) => (reply = ok)) : Promise.resolve()),
      sessions: async () => [],
      context: async () => ({ window: 1, limit: 1, system: 0, conversation: 0, tool_results: 0 }),
      suggest: async () => ({ suggestion: null, tab_enter: false }),
      cancelSuggestion: async () => {},
      attach: async () => ({ files: [{ id: "f", name: "a.txt", size: 1 }], rejected: [] }),
      detach: async () => {},
    } as Partial<AgentIO> as AgentIO);
    return { agent, emit: (event: AgentEvent) => emit(event), reply: (value: unknown) => reply(value) };
  };
  const texts = (agent: Agent) => agent.chat.items.map((item) => ("text" in item ? item.text : item.kind));
  const end = (text: string): AgentEvent => ({ type: "result", text, truncated: false, usage: {} as never });

  it("adds the dropped text to what is being typed, and says the files are gone", async () => {
    const { agent, emit, reply } = session();
    await agent.send("um", null);
    await agent.attach();
    const sent = agent.send("dois", null);
    reply({ queued: true });
    await sent;
    agent.draft = "três";
    emit({ type: "queued_dropped", messages: ["dois"] });
    expect(agent.draft).toBe("três\ndois");
    expect(agent.chat.queued).toEqual([]);
    expect(notices.list).toContainEqual(expect.objectContaining({ code: "queued_files_lost" }));
    expect(problem("pt-BR", { code: "queued_files_lost" }).detail).toBeUndefined();
  });

  it.each([
    ["result", end("B")],
    ["error", { type: "error", message: "x", code: "" } as AgentEvent],
    ["interrupted", { type: "interrupted" } as AgentEvent],
  ])("stays idle and in order when the new turn's %s comes before the reply", async (_, last) => {
    const { agent, emit, reply } = session();
    await agent.send("um", null);
    const sent = agent.send("dois", null);
    emit(end("A"));
    emit({ type: "token", text: "B" });
    emit(last);
    reply({ queued: false });
    await sent;
    expect(agent.chat.busy).toBe(false);
    expect(texts(agent).slice(0, 4)).toEqual(["um", "A", "dois", "B"]);
  });

  it("places the message after the old turn when that ends after the reply", async () => {
    const { agent, emit, reply } = session();
    await agent.send("um", null);
    const sent = agent.send("dois", null);
    reply({ queued: false });
    await sent;
    emit({ type: "token", text: "A" });
    emit(end("A"));
    expect(agent.chat.busy).toBe(true);
    emit({ type: "token", text: "B" });
    expect(texts(agent)).toEqual(["um", "A", "dois", "B"]);
  });

  it("takes back the answer the server discards", () => {
    const chat = emptyChat();
    chat.busy = true;
    apply(chat, { type: "token", text: "meio" });
    chat.preparing = { name: "write_file", chars: 1 };
    apply(chat, { type: "discarded" } as unknown as AgentEvent);
    expect(chat.items).toEqual([]);
    expect(chat.preparing).toBeUndefined();
    expect(chat.busy).toBe(true);
  });
});
