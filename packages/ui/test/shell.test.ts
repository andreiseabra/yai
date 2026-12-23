import { render } from "svelte/server";
import { describe, expect, it } from "vitest";
import { Agent, type AgentIO } from "../src/agent/controller.svelte";
import { fromHistory } from "../src/agent/state";
import ActivityPanel from "../src/components/ActivityPanel.svelte";
import Composer from "../src/components/Composer.svelte";
import Sidebar from "../src/components/Sidebar.svelte";
import { matches } from "../src/search";

const io = (more: Partial<AgentIO> = {}) => {
  const sent: unknown[][] = [];
  const agent = new Agent({
    start: async () => "s1",
    watch: async () => {},
    send: async (...a) => void sent.push(a),
    sessions: async () => [],
    attach: async () => ({ files: [{ id: "f1", name: "a.txt", size: 12 }], rejected: [{ name: "b.bin", reason: "binary" }] }),
    detach: async () => {},
    ...more,
  } as Partial<AgentIO> as AgentIO);
  return { agent, sent };
};

describe("attachments", () => {
  it("sends their ids, names them in the message and clears them", async () => {
    const { agent, sent } = io();
    await agent.attach();
    expect(agent.rejected).toEqual([{ name: "b.bin", reason: "binary" }]);
    await agent.send("veja", null);
    expect(sent).toEqual([["s1", "veja", ["f1"]]]);
    expect(agent.attachments).toEqual([]);
    expect(agent.rejected).toEqual([]);
    expect(agent.chat.items.at(-1)).toMatchObject({ kind: "user", text: "veja", files: ["a.txt"] });
  });

  it("keeps them when the message does not go", async () => {
    const { agent } = io({ send: async () => Promise.reject({ code: "busy", message: "x" }) });
    await agent.attach();
    await agent.send("veja", null);
    expect(agent.attachments.map((file) => file.id)).toEqual(["f1"]);
  });

  it("removes one, telling the other side", async () => {
    const gone: string[] = [];
    const { agent } = io({ detach: async (id) => void gone.push(id) });
    await agent.attach();
    await agent.detach("f1");
    expect(agent.attachments).toEqual([]);
    expect(gone).toEqual(["f1"]);
  });
});

describe("history", () => {
  it("names what was attached to a message", () => {
    const message = { role: "user" as const, content: "veja", attachments: ["a.txt"] };
    expect(fromHistory([message]).items[0]).toMatchObject({ text: "veja", files: ["a.txt"] });
  });
});

describe("composer", () => {
  it("of a started session is one row with no folder", () => {
    const html = render(Composer, { props: { compact: true } }).body;
    expect(html).toContain("composer-compact");
    expect(html).not.toContain("Nenhuma pasta");
    expect(render(Composer, { props: {} }).body).toContain("Nenhuma pasta");
  });

  it("shows each attachment with a way to remove it, and why one was refused", () => {
    const html = render(Composer, {
      props: { attachments: [{ id: "f", name: "a.txt", size: 2048 }], rejected: [{ name: "b.bin", reason: "binary" }] },
    }).body;
    expect(html).toContain('aria-label="Remover a.txt"');
    expect(html).toContain("b.bin");
    expect(html).toContain("binário");
  });
});

describe("sidebar", () => {
  it("makes a folder a button that says it is open", () => {
    const html = render(Sidebar, { props: { recent: [{ id: "a", label: "x", workspace: "/p/teste2" }] } }).body;
    expect(html).toMatch(/<button[^>]*class="nav-folder"[^>]*aria-expanded="true"/);
  });

  it("collapsed, holds only the button that brings it back", () => {
    const html = render(Sidebar, { props: { collapsed: true, oncollapse: () => {} } }).body;
    expect(html.match(/<button/g)).toHaveLength(1);
    expect(html).toContain('aria-label="Mostrar barra lateral"');
  });
});

describe("search", () => {
  it("finds by title or folder, whatever the accents and case", () => {
    expect(matches("alvares", ["Pedro Álvares", "teste2"])).toBe(true);
    expect(matches("TESTE", ["Pedro", "teste2"])).toBe(true);
    expect(matches("xyz", ["Pedro", "teste2"])).toBe(false);
  });
});

describe("activity", () => {
  it("omits what is empty", () => {
    const activity = { folder: null, branch: null, instructions: [], memory: [], connectors: [], outputs: [] };
    const html = render(ActivityPanel, { props: { activity, todos: [] } }).body;
    expect(html).toContain("Local");
    for (const absent of ["Instruções", "Memória", "Conectores", "Saídas", "Tarefas", "Contexto"]) expect(html).not.toContain(absent);
  });

  it("shows what there is", () => {
    const activity = {
      folder: { name: "yai", path: "/p/yai" },
      branch: "main",
      instructions: ["CLAUDE.md"],
      memory: ["MEMORY.md"],
      connectors: [{ name: "figma", state: "waiting" }],
      outputs: ["src/a.rs"],
    };
    const html = render(ActivityPanel, { props: { activity, todos: [], context: { used: 50, total: 100 } } }).body;
    for (const shown of ["yai", "/p/yai", "main", "CLAUDE.md", "MEMORY.md", "figma", "src/a.rs", "50%"]) expect(html).toContain(shown);
  });
});
