import { describe, expect, it } from "vitest";
import { notices } from "../src/notices.svelte";
import { Agent, type AgentIO } from "../src/agent/controller.svelte";
import type { AgentEvent, Session } from "../src/protocol";

function fake(over: Partial<AgentIO> = {}) {
  const log: unknown[][] = [];
  let emit: (event: AgentEvent) => void = () => {};
  const session: Session = { id: "s1", workspace: "/home/x/projeto", mode: "full_access", language: "pt-BR", created_at_ms: 0, pinned: false };
  const note = async (...what: unknown[]) => void log.push(what);
  const io: AgentIO = {
    sessions: async () => [session],
    start: async (...a) => (log.push(["start", ...a]), "s1"),
    resume: async (...a) => (log.push(["resume", ...a]), [{ role: "user", content: "antes" }]),
    watch: async (id, on) => {
      log.push(["watch", id]);
      emit = on;
    },
    send: (...a) => note("send", ...a),
    interrupt: (...a) => note("interrupt", ...a),
    attach: async () => ({ files: [], rejected: [] }),
    detach: async () => {},
    activity: async () => ({ folder: null, branch: null, instructions: [], memory: [], connectors: [], outputs: [] }),
    approve: (...a) => note("approve", ...a),
    answer: (...a) => note("answer", ...a),
    mode: (...a) => note("mode", ...a),
    suggest: async () => ({ suggestion: null, tab_enter: false }),
    cancelSuggestion: async () => {},
    rename: async () => {},
    remove: async () => {},
    pin: async () => {},
    archive: async () => {},
    fork: async (id) => ({ id: `${id}-fork`, workspace: "", mode: "manual", language: "pt-BR", created_at_ms: 0, pinned: false }),
    context: async () => ({ system: 1, conversation: 2, tool_results: 3, limit: 0, window: 100 }),
    ...over,
  };
  return { agent: new Agent(io), log, emit: (event: AgentEvent) => emit(event), session };
}
const tick = () => new Promise((ok) => setTimeout(ok));
const request = { id: "1", call: { id: "c", name: "run_command", arguments: { command: "ls" } }, summary: "s" };

describe("a conversation", () => {
  it("starts, watches and only then sends", async () => {
    const { agent, log } = fake();
    agent.draft = "oi";
    await agent.send("oi", { workspace: 3, name: "projeto" });
    expect(log.map((l) => l[0])).toEqual(["start", "watch", "send"]);
    expect(log[0]).toEqual(["start", 3, "manual"]);
    expect(agent.chat.busy).toBe(true);
    expect(agent.folder).toBe("projeto");
    // A second send while busy goes too; this server did not queue it.
    await agent.send("outra", null);
    expect(log.map((l) => l[0]).slice(3)).toEqual(["send"]);
    expect(agent.draft).toBe("");
  });

  it("gives the text back when it could not be sent", async () => {
    const { agent } = fake({ send: async () => Promise.reject({ code: "unavailable", message: "x" }) });
    await agent.send("oi", null);
    expect(agent.draft).toBe("oi");
    expect(agent.chat.busy).toBe(false);
    expect(agent.chat.items).toEqual([]);
    expect(notices.list).toContainEqual(expect.objectContaining({ code: "unavailable" }));
  });

  it("keeps a message sent during a turn as queued", async () => {
    let calls = 0;
    const { agent, emit } = fake({ send: async () => (calls++ ? { queued: true } : undefined) });
    await agent.send("oi", null);
    await agent.send("e mais", null);
    expect(agent.chat.queued.map((one) => one.text)).toEqual(["e mais"]);
    emit({ type: "user_message", text: "e mais" });
    expect(agent.chat.queued).toEqual([]);
    expect(agent.chat.items.at(-1)).toMatchObject({ kind: "user", text: "e mais" });
  });

  it("answers each approval once", async () => {
    const { agent, log, emit } = fake();
    await agent.send("oi", null);
    emit({ type: "approval_needed", request });
    const first = agent.decide("1", { decision: "allow_once" });
    await agent.decide("1", { decision: "allow_once" });
    await first;
    expect(log.filter((l) => l[0] === "approve")).toHaveLength(1);
    expect(agent.chat.approvals).toEqual([]);
  });

  it("keeps the card when the answer did not reach the server", async () => {
    const { agent, emit } = fake({ approve: async () => Promise.reject({ code: "unavailable", message: "x" }) });
    await agent.send("oi", null);
    emit({ type: "approval_needed", request });
    await agent.decide("1", { decision: "allow_once" });
    expect(agent.chat.approvals).toHaveLength(1);
  });

  it("asks for the window when a turn ends", async () => {
    const { agent, emit } = fake();
    await agent.send("oi", null);
    emit({ type: "interrupted" });
    await Promise.resolve();
    await Promise.resolve();
    expect([agent.chat.used, agent.window]).toEqual([6, 100]);
  });

  it("picks a session up in manual mode and ignores the one left behind", async () => {
    const { agent, log, emit, session } = fake();
    await agent.send("oi", null);
    emit({ type: "interrupted" });
    await agent.setMode("auto");
    await agent.open({ ...session, id: "s2" });
    expect(log).toContainEqual(["resume", "s2", "manual"]);
    expect(agent.mode).toBe("manual");
    expect(agent.folder).toBe("projeto");
    expect(agent.current).toBe("s2");
  });

  it("does not switch in the middle of a turn", async () => {
    const { agent, log, session } = fake();
    await agent.send("oi", null);
    await agent.open(session);
    agent.newSession();
    expect(agent.current).toBe("s1");
    expect(log.some((l) => l[0] === "resume")).toBe(false);
  });

  it("drops events of a conversation no longer on screen", async () => {
    let first: ((event: AgentEvent) => void) | undefined;
    const { agent } = fake({ watch: async (_, on) => void (first ??= on) });
    await agent.send("oi", null);
    first?.({ type: "interrupted" });
    agent.newSession();
    first?.({ type: "token", text: "velho" });
    expect(agent.chat.items).toEqual([]);
  });

  it("watches again before sending to a session, as its stream may have ended", async () => {
    const { agent, log, emit } = fake();
    await agent.send("oi", null);
    emit({ type: "interrupted" });
    log.length = 0;
    await agent.send("de novo", null);
    expect(log.map((l) => l[0])).toEqual(["watch", "send"]);
  });

  it("holds the mode while a session opens", async () => {
    let started = (_: string) => {};
    const { agent, log } = fake({ start: () => new Promise((ok) => (started = ok)) });
    const sending = agent.send("oi", { workspace: 1, name: "p" });
    await agent.setMode("full_access");
    expect(agent.mode).toBe("manual");
    started("s1");
    await sending;
    expect(log.some((l) => l[0] === "mode")).toBe(false);
  });

  it("sends mode changes one at a time and goes back to the last one accepted", async () => {
    const calls: { mode: string; ok: () => void; no: () => void }[] = [];
    const { agent } = fake({
      mode: (_, mode) =>
        new Promise((ok, no) => calls.push({ mode, ok: () => ok(), no: () => no({ code: "failed", message: "x" }) })),
    });
    await agent.send("oi", null);
    const first = agent.setMode("auto");
    const second = agent.setMode("plan");
    await tick();
    expect(calls.map((c) => c.mode)).toEqual(["auto"]);
    calls[0]?.ok();
    await first;
    await tick();
    calls[1]?.no();
    await second;
    expect(agent.mode).toBe("auto");
  });

  it("does not restore a mode into another conversation", async () => {
    let refuse = () => {};
    const { agent, emit } = fake({ mode: () => new Promise((_, no) => (refuse = () => no(new Error("x")))) });
    await agent.send("oi", null);
    emit({ type: "interrupted" });
    const change = agent.setMode("auto");
    await tick();
    agent.newSession();
    await agent.setMode("plan");
    refuse();
    await change;
    expect(agent.mode).toBe("plan");
    expect(agent.chat.items).toEqual([]);
  });
});

describe("what is done to a session", () => {
  it("leaves for a new session when the one on screen is deleted or archived", async () => {
    const { agent, session } = fake();
    await agent.open(session);
    await agent.remove("other");
    expect(agent.current).toBe("s1");
    await agent.archive("s1");
    expect(agent.current).toBeUndefined();
  });

  it("opens another session before changing its mode, so it shows", async () => {
    const { agent, log, session } = fake();
    await agent.refresh();
    await agent.setSessionMode(session.id, "plan");
    expect(log.map((l) => l[0])).toEqual(["resume", "watch", "mode"]);
    expect(agent.mode).toBe("plan");
  });

  it("opens the copy a fork makes", async () => {
    const { agent, log, session } = fake();
    await agent.open(session);
    await agent.fork("s1");
    expect(agent.current).toBe("s1-fork");
    expect(log.filter((l) => l[0] === "resume").at(-1)).toEqual(["resume", "s1-fork", "manual"]);
  });
});

describe("a long list of sessions", () => {
  it("keeps every pinned one and caps only the rest", async () => {
    const all = Array.from({ length: 130 }, (_, at): Session => ({ id: `${at}`, workspace: "", mode: "manual", language: "pt-BR", created_at_ms: 0, pinned: at >= 125 }));
    const { agent } = fake({ sessions: async () => all });
    await agent.refresh();
    expect(agent.sessions.filter((s) => s.pinned)).toHaveLength(5);
    expect(agent.sessions.filter((s) => !s.pinned).map((s) => s.id)).toEqual(all.slice(0, 100).map((s) => s.id));
  });
});
