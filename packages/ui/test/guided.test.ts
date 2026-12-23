import { render } from "svelte/server";
import { describe, expect, it } from "vitest";
import Home from "../preview/Home.svelte";
import { Agent, type AgentIO, type Guess } from "../src/agent/controller.svelte";
import { apply, emptyChat, explained } from "../src/agent/state";
import type { AgentEvent, QuestionRequest } from "../src/protocol";
import { emptyAnswer, filled, nextOpen } from "../src/question";
import { sendsSuggestion } from "../src/submit";

const tick = () => new Promise((ok) => setTimeout(ok));
const done = { type: "result", text: "Feito.", truncated: false } as Extract<AgentEvent, { type: "result" }>;
const asked: QuestionRequest = {
  question_id: "q",
  questions: [{ id: "a", header: "H", question: "Qual?\u202e", kind: "choice", multi_select: false, allow_other: true, options: [{ label: "Um" }, { label: "Dois" }] }],
};

function fake(guess: () => Promise<Guess> = async () => ({ suggestion: "Adicione testes", tab_enter: false })) {
  let emit: (event: AgentEvent) => void = () => {};
  const calls = { suggest: 0, cancel: 0, send: [] as string[] };
  const io: AgentIO = {
    sessions: async () => [],
    start: async () => "s1",
    resume: async () => [],
    watch: async (_id, on) => void (emit = on),
    send: async (_id, text) => void calls.send.push(text),
    attach: async () => ({ files: [], rejected: [] }),
    detach: async () => {},
    activity: async () => ({ folder: null, branch: null, instructions: [], memory: [], connectors: [], outputs: [] }),
    interrupt: async () => {},
    approve: async () => {},
    answer: async () => {},
    mode: async () => {},
    context: async () => ({ system: 0, conversation: 0, tool_results: 0, limit: 0, window: 1 }),
    suggest: async () => (calls.suggest++, guess()),
    cancelSuggestion: async () => void calls.cancel++,
    rename: async () => {},
    remove: async () => {},
    pin: async () => {},
    archive: async () => {},
    fork: async (id) => ({ id: `${id}-fork`, workspace: "", mode: "manual", language: "pt-BR", created_at_ms: 0, pinned: false }),
  };
  return { agent: new Agent(io), calls, emit: (event: AgentEvent) => emit(event) };
}

async function finished(f: ReturnType<typeof fake>, event: AgentEvent = done) {
  await f.agent.send("oi", null);
  f.emit(event);
  await tick();
}

describe("the next prompt", () => {
  it("is offered after a turn, as text only, and never sent", async () => {
    const f = fake(async () => ({ suggestion: "leia \u202eisso", tab_enter: false }));
    await finished(f);
    expect(f.agent.suggestion).toBe("leia \\u202eisso");
    expect(f.calls.send).toEqual(["oi"]);
    expect(f.agent.draft).toBe("");
  });

  it("is not asked for after an interrupted, failed or cut turn, or with text in the box", async () => {
    for (const event of [{ type: "interrupted" }, { type: "error", message: "x" }, { ...done, truncated: true }]) {
      const f = fake();
      await finished(f, event as AgentEvent);
      expect(f.calls.suggest).toBe(0);
    }
    const f = fake();
    await f.agent.send("oi", null);
    f.agent.draft = "meu";
    f.emit(done);
    expect(f.calls.suggest).toBe(0);
  });

  it("is cancelled when the user types, and a late one is dropped", async () => {
    let answer!: (guess: Guess) => void;
    const f = fake(() => new Promise((ok) => (answer = ok)));
    await finished(f);
    f.agent.draft = "a";
    expect(f.calls.cancel).toBe(1);
    f.agent.draft = "";
    answer({ suggestion: "tarde", tab_enter: false });
    await tick();
    expect(f.agent.suggestion).toBe("");
  });

  it("is cancelled by a key press and by a new message", async () => {
    const f = fake(() => new Promise(() => {}));
    await finished(f);
    f.agent.stopGuessing();
    f.agent.stopGuessing();
    expect(f.calls.cancel).toBe(1);
    f.emit(done);
    await tick();
    await f.agent.send("outra", null);
    expect(f.calls.cancel).toBe(2);
  });

  it("goes away when typed over, sent over, or another conversation is opened", async () => {
    for (const leave of [(a: Agent) => void (a.draft = "x"), (a: Agent) => a.newSession(), (a: Agent) => void a.send("y", null)]) {
      const f = fake();
      await finished(f);
      leave(f.agent);
      await tick();
      expect(f.agent.suggestion).toBe("");
    }
  });

  it("takes Enter alone only when configured", async () => {
    const f = fake(async () => ({ suggestion: "vai", tab_enter: true }));
    await finished(f);
    expect(f.agent.tabEnter).toBe(true);
  });

  it("failing is just no suggestion", async () => {
    const f = fake(() => Promise.reject(new Error("x")));
    await finished(f);
    expect(f.agent.suggestion).toBe("");
    expect(f.agent.chat.items.map((i) => i.kind)).toEqual(["user", "agent"]);
  });

  it("Enter on an empty box sends it only with tab_enter, unmodified, once read", () => {
    const enter = (over = {}) => ({ key: "Enter", keyCode: 13, ...over }) as KeyboardEvent;
    expect(sendsSuggestion(enter(), "", "x", false, 9999)).toBe(false);
    expect(sendsSuggestion(enter(), "", "x", true, 9999)).toBe(true);
    expect(sendsSuggestion(enter(), "", "x", true, 100)).toBe(false);
    expect(sendsSuggestion(enter({ repeat: true }), "", "x", true, 9999)).toBe(false);
    expect(sendsSuggestion(enter({ ctrlKey: true }), "", "x", true, 9999)).toBe(false);
    expect(sendsSuggestion(enter(), "a", "x", true, 9999)).toBe(false);
    expect(sendsSuggestion(enter(), "", "", true, 9999)).toBe(false);
  });
});

describe("questions", () => {
  it("goes to the next question still open, wrapping, then to the review", () => {
    const given = { ...emptyAnswer(), selected: ["a"] };
    const skipped = { ...emptyAnswer(), skipped: true };
    expect(nextOpen([], 0, 3)).toBe(1);
    expect(nextOpen([undefined, given], 0, 3)).toBe(2);
    expect(nextOpen([undefined, given, given], 2, 3)).toBe(0);
    expect(nextOpen([skipped, given, given], 2, 3)).toBe(3);
    // Emptied again, it is open again.
    expect(nextOpen([given, emptyAnswer()], 0, 2)).toBe(1);
    expect(filled({ ...emptyAnswer(), other_text: "  " })).toBe(false);
  });

  it("keeps what was asked and answered in the conversation, disguises shown", () => {
    const chat = emptyChat();
    apply(chat, { type: "question_requested", request: asked });
    apply(chat, { type: "question_answered", question_id: "q", answers: { a: { selected: ["Um"], other_text: "e mais", skipped: false } } });
    expect(chat.items).toMatchObject([{ kind: "answers", answers: [{ question: "Qual?\\u202e", answer: "Um, e mais" }] }]);
    apply(chat, { type: "question_answered", question_id: "q", answers: {} });
    expect(chat.items).toHaveLength(1);
  });

  it("answered from this window, it is kept all the same", async () => {
    const f = fake();
    await f.agent.send("oi", null);
    f.emit({ type: "question_requested", request: asked });
    await f.agent.answer([{ selected: [], other_text: null, skipped: true }]);
    f.emit({ type: "question_answered", question_id: "q", answers: {} });
    expect(f.agent.chat.items.at(-1)).toMatchObject({ kind: "answers", answers: [{ answer: null }] });
  });
});

describe("a session picked up while it waits on a question", () => {
  it("can be stopped, though nothing says it is running", async () => {
    const f = fake();
    await f.agent.send("oi", null);
    f.agent.chat.busy = false;
    f.emit({ type: "question_requested", request: asked });
    const { body } = render(Home, { props: { live: true, agent: f.agent } });
    expect(body.replace(/<!--.*?-->/g, "")).toMatch(/>\s*Interromper\s*</);
  });
});

describe("the ask_user card", () => {
  const call = (id: string): AgentEvent => ({ type: "tool_call", call: { id, name: "ask_user", arguments: {} } });
  const result = (id: string, is_error = false): AgentEvent => ({ type: "tool_result", result: { call_id: id, content: "ok", is_error } });
  const answered: AgentEvent = { type: "question_answered", question_id: "q", answers: {} };
  const shown = (events: AgentEvent[]) => {
    const chat = emptyChat();
    for (const event of events) apply(chat, event);
    const gone = explained(chat.items);
    return chat.items.filter((item) => item.kind === "tool" && !gone.has(item.id)).length;
  };

  it("is hidden only where the question and its answer stand in its place", () => {
    const asks = { type: "question_requested", request: asked } as AgentEvent;
    expect(shown([call("1"), asks, answered, result("1")])).toBe(0);
    // Skipped by the mode, nobody was asked: the card is all there is.
    expect(shown([call("1"), result("1")])).toBe(1);
    expect(shown([call("1"), result("1"), call("2"), asks, answered, result("2")])).toBe(1);
    expect(shown([call("1"), asks, answered, result("1", true)])).toBe(1);
    // While it runs, the question card says it.
    expect(shown([call("1"), asks])).toBe(0);
  });
});
