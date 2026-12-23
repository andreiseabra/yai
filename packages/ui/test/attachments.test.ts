import { describe, expect, it } from "vitest";
import { render } from "svelte/server";
import { Agent, type AgentIO, type Picked } from "../src/agent/controller.svelte";
import Conversation from "../src/components/Conversation.svelte";

const picked: Picked = { files: [{ id: "f1", name: "a.txt", size: 1 }], rejected: [{ name: "b", reason: "binary" }] };

function fake(more: Partial<AgentIO> = {}) {
  const gone: string[] = [];
  const agent = new Agent({
    start: async () => "s1",
    resume: async () => [],
    watch: async () => {},
    send: async () => {},
    sessions: async () => [],
    context: async () => ({ window: 1, limit: 1, system: 0, conversation: 0, tool_results: 0 }),
    attach: async () => picked,
    detach: async (id: string) => void gone.push(id),
    ...more,
  } as Partial<AgentIO> as AgentIO);
  return { agent, gone };
}
const other = { id: "s2", workspace: "", mode: "manual" as const, language: "pt-BR" as const, created_at_ms: 0, pinned: false };

describe("pending attachments", () => {
  const cleared = (agent: Agent, gone: string[]) => {
    expect(agent.attachments).toEqual([]);
    expect(agent.rejected).toEqual([]);
    expect(gone).toEqual(["f1"]);
  };

  it("are dropped when another session is shown", async () => {
    const { agent, gone } = fake();
    await agent.attach();
    await agent.open(other);
    cleared(agent, gone);
  });

  it("are dropped for a new session", async () => {
    const { agent, gone } = fake();
    await agent.attach();
    agent.newSession();
    cleared(agent, gone);
  });

  it("are dropped when the folder changes, not while it stays", async () => {
    const { agent, gone } = fake();
    agent.inFolder(1);
    await agent.attach();
    agent.inFolder(1);
    expect(agent.attachments).toHaveLength(1);
    agent.inFolder(2);
    cleared(agent, gone);
  });

  it("are dropped when a folder is chosen where there was none", async () => {
    const { agent, gone } = fake();
    agent.inFolder(undefined);
    await agent.attach();
    agent.inFolder(2);
    cleared(agent, gone);
  });

  it("chosen in a dialog that closes after a switch are let go", async () => {
    let close!: (value: Picked) => void;
    const { agent, gone } = fake({ attach: () => new Promise((ok) => (close = ok)) });
    const asking = agent.attach();
    agent.newSession();
    close(picked);
    await asking;
    cleared(agent, gone);
  });

  it("the other side no longer knows do not come back", async () => {
    const { agent, gone } = fake({ send: async () => Promise.reject({ code: "unknown_attachment", message: "x" }) });
    await agent.attach();
    await agent.send("veja", null);
    expect(agent.attachments).toEqual([]);
    expect(gone).toEqual(["f1"]);
    expect(agent.draft).toBe("veja");
  });

  it("too large come back, to remove some", async () => {
    const { agent, gone } = fake({ send: async () => Promise.reject({ code: "attachments_too_large", message: "x" }) });
    await agent.attach();
    await agent.send("veja", null);
    expect(agent.attachments).toHaveLength(1);
    expect(gone).toEqual([]);
  });

  it("errors are said in the user's language", () => {
    const items = ["unknown_attachment", "attachments_too_large"].map((code, id) => ({ id, kind: "notice" as const, notice: "error" as const, code, text: "raw" }));
    for (const lang of ["pt-BR", "en"] as const) {
      expect(render(Conversation, { props: { items, lang } }).body).not.toContain("raw");
    }
  });
});
