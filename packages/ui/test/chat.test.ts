import { render } from "svelte/server";
import { describe, expect, it } from "vitest";
import { visible } from "../src/approval";
import QuestionCard from "../src/components/QuestionCard.svelte";
import ToolCallCard from "../src/components/ToolCallCard.svelte";
import { repeatedClick } from "../src/submit";
import { apply, type Chat, emptyChat, fromHistory, LIMITS } from "../src/agent/state";
import type { AgentEvent, Message } from "../src/protocol";

const call = (id: string, name = "read_file", args: unknown = { path: "a" }) => ({ id, name, arguments: args });
const called = (id: string, name?: string, args?: unknown): AgentEvent => ({ type: "tool_call", call: call(id, name, args) });
const answered = (id: string, content = "ok", is_error = false): AgentEvent => ({
  type: "tool_result",
  result: { call_id: id, content, is_error },
});
const approval = (id: string, callId: string): AgentEvent => ({
  type: "approval_needed",
  request: { id, call: call(callId), summary: "s" },
});
const usage = { input: 1, output: 1, reasoning: 0, cached: 0, prompt_ms: 0, output_ms: 0 } as never;
const result = (text: string, truncated = false): AgentEvent => ({ type: "result", text, usage, truncated });

function run(...events: AgentEvent[]): Chat {
  const chat = emptyChat();
  chat.busy = true;
  for (const event of events) apply(chat, event);
  return chat;
}
const kinds = (chat: Chat) => chat.items.map((item) => item.kind);
const tools = (chat: Chat) => chat.items.flatMap((item) => (item.kind === "tool" ? [item] : []));

describe("streaming", () => {
  it("joins tokens, and starts a new message after a tool", () => {
    const chat = run(
      { type: "token", text: "Vou " },
      { type: "token", text: "ler." },
      called("1"),
      answered("1"),
      { type: "token", text: "Pronto." },
      result("Pronto."),
    );
    expect(kinds(chat)).toEqual(["agent", "tool", "agent"]);
    expect(chat.items[0]).toMatchObject({ text: "Vou ler." });
    expect(chat.busy).toBe(false);
  });

  it("shows an answer that was not streamed, once", () => {
    expect(kinds(run(result("oi")))).toEqual(["agent"]);
    expect(kinds(run({ type: "token", text: "oi" }, result("oi")))).toEqual(["agent"]);
    // The same words as an earlier message, after a tool.
    expect(kinds(run({ type: "token", text: "oi" }, called("1"), result("oi")))).toEqual(["agent", "tool", "agent"]);
  });

  it("keeps thinking apart from the answer and says when it was cut", () => {
    const chat = run({ type: "reasoning", text: "a" }, { type: "token", text: "b" }, result("b", true));
    expect(kinds(chat)).toEqual(["reasoning", "agent", "notice"]);
  });
});

describe("tools and approvals", () => {
  it("gives a result to the latest call with that id, as ids repeat", () => {
    const chat = run(called("1"), answered("1", "um"), called("1"), answered("1", "dois"));
    expect(tools(chat).map((t) => t.result?.content)).toEqual(["um", "dois"]);
  });

  it("queues approvals and drops one whose call ended", () => {
    const chat = run(called("a"), called("b"), approval("1", "a"), approval("2", "b"));
    expect(chat.approvals.map((a) => a.id)).toEqual(["1", "2"]);
    apply(chat, answered("a"));
    expect(chat.approvals.map((a) => a.id)).toEqual(["2"]);
  });

  it.each([
    ["a result", result("x")],
    ["an interruption", { type: "interrupted" } as AgentEvent],
    ["an error", { type: "error", message: "boom" } as AgentEvent],
  ])("forgets what waits and leaves no call running after %s", (_, last) => {
    const chat = run(called("a"), approval("1", "a"), last);
    expect(chat.approvals).toEqual([]);
    expect(chat.question).toBeNull();
    expect(chat.busy).toBe(false);
    expect(tools(chat)[0]?.past).toBe(true);
  });

  it("marks a refused call", () => {
    const chat = run(called("a"), { type: "permission_denied", call: call("a") }, answered("a", "no", true));
    expect(tools(chat)[0]?.denied).toBe(true);
  });

  it("shows disguising characters in an error", () => {
    const chat = run({ type: "error", message: "a\u202eb" });
    expect(chat.items[0]).toMatchObject({ text: "a\\u202eb" });
  });
});

describe("questions, tasks and numbers", () => {
  const request = { question_id: "q", questions: [] };
  it("holds the question until answered, and is busy again then", () => {
    const chat = emptyChat();
    apply(chat, { type: "question_requested", request });
    expect(chat.question).toEqual(request);
    apply(chat, { type: "question_answered", question_id: "q", answers: {} });
    expect(chat.question).toBeNull();
    expect(chat.busy).toBe(true);
  });

  it("drops a cancelled question", () => {
    const chat = run({ type: "question_requested", request }, { type: "question_cancelled", question_id: "q" });
    expect(chat.question).toBeNull();
  });

  it("takes the task list from the latest todo_write and ignores a bad one", () => {
    const items = [
      { content: "um", status: "completed" },
      { content: "dois", status: "in_progress" },
      { content: "três", status: "pending" },
    ];
    const chat = run(called("1", "todo_write", { items }), called("2", "todo_write", { items: "no" }));
    expect(chat.todos).toEqual([
      { text: "um", status: "done" },
      { text: "dois", status: "running" },
      { text: "três", status: "pending" },
    ]);
  });

  it("reads context and speed", () => {
    const chat = run({ type: "progress", context_tokens: 900, tokens_per_second: 21 });
    expect([chat.used, chat.speed]).toEqual([900, 21]);
  });
});

describe("bounds", () => {
  it("keeps the latest items and cuts long texts and outputs", () => {
    const chat = emptyChat();
    for (let i = 0; i < LIMITS.items + 10; i++) apply(chat, called(String(i)));
    expect(chat.items.length).toBe(LIMITS.items);
    expect(chat.hidden).toBe(true);

    const long = run(
      { type: "token", text: "a".repeat(LIMITS.text) },
      { type: "token", text: "bbbb" },
      { type: "token", text: "cccc" },
      called("1", "write_file", { path: "x", content: "y".repeat(LIMITS.output * 2) }),
      answered("1", "z".repeat(LIMITS.output * 2)),
    );
    expect((long.items[0] as { text: string }).text.length).toBe(LIMITS.text + 1);
    const tool = tools(long)[0];
    expect(tool?.result?.content.length).toBe(LIMITS.output + 1);
    expect(JSON.stringify(tool?.call.arguments).length).toBeLessThan(LIMITS.output + 200);
  });

  it("never cuts what an approval shows", () => {
    const args = { command: "x".repeat(LIMITS.output * 2) };
    const chat = run({ type: "approval_needed", request: { id: "1", call: call("a", "run_command", args), summary: "s" } });
    expect(chat.approvals[0]?.call.arguments).toEqual(args);
  });
});

describe("a session picked up", () => {
  it("rebuilds messages, calls and tasks", () => {
    const history: Message[] = [
      { role: "system", content: "" },
      { role: "user", content: "faça" },
      { role: "assistant", content: "vou", tool_calls: [call("1", "todo_write", { items: [{ content: "um", status: "pending" }] })] },
      { role: "tool", content: "[ ] um", tool_call_id: "1" },
      { role: "assistant", content: "" },
    ];
    const chat = fromHistory(history);
    expect(kinds(chat)).toEqual(["notice", "user", "agent", "tool"]);
    expect(tools(chat)[0]).toMatchObject({ past: true, result: { content: "[ ] um" } });
    expect(chat.todos).toHaveLength(1);
    expect(chat.busy).toBe(false);
  });
});

describe("what can disguise text", () => {
  it("escapes format and ignorable characters by code point and keeps lines and tabs", () => {
    expect(visible("a\n\tb")).toBe("a\n\tb");
    expect(visible("\u00ad\u200b\u202e\ufe0f\u3164\r\u0007")).toBe("\\u00ad\\u200b\\u202e\\ufe0f\\u3164\\u000d\\u0007");
    expect(visible("x\u{e0041}y")).toBe("x\\u{e0041}y");
    expect(visible("é 日 🙂")).toBe("é 日 🙂");
  });

  it("escapes a tool's output and diff, and a question", () => {
    const props = { call: call("1"), result: { call_id: "1", content: "a\u202eb\r\n", is_error: false } };
    expect(render(ToolCallCard, { props }).body).toContain("a\\u202eb\n");
    const diff = "@@ -1 +1 @@\n-a\n+b\u200bc\n";
    const changed = { ...props, result: { ...props.result, diff } };
    expect(render(ToolCallCard, { props: changed }).body).toContain("b\\u200bc");
    const questions = [
      { id: "q", header: "h", question: "ok\u202e?", options: [{ label: "s\u200bim", description: "d\u2066" }, { label: "no" }] },
    ] as never;
    const body = render(QuestionCard, { props: { questions } }).body;
    expect(body).not.toMatch(/[\u202e\u200b\u2066]/);
  });
});

describe("a double click", () => {
  it("answers only once", () => {
    expect([0, 1, 2, 3].map((detail) => repeatedClick({ detail }))).toEqual([false, false, true, true]);
  });
});
