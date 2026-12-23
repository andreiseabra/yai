import { render } from "svelte/server";
import { describe, expect, it, vi } from "vitest";
import { emptyChat, push, working } from "../src/agent/state";
import Composer from "../src/components/Composer.svelte";
import Markdown from "../src/components/Markdown.svelte";
import Sidebar from "../src/components/Sidebar.svelte";
import Titlebar from "../src/components/Titlebar.svelte";
import { Editor, type EditorIO } from "../src/editor/controller.svelte";
import { modes } from "../src/modes";
import { grouped } from "../src/sessions";

const plain = (html: string) => html.replace(/<!--[^>]*-->|<[^>]*>/g, "");

describe("sessions by folder", () => {
  const entry = (id: string, workspace?: string) => ({ id, label: id, workspace });

  it("nests them under their folder, in the order they come, and leaves the rest alone", () => {
    const groups = grouped([entry("a", "/x/Projeto"), entry("b"), entry("c", "C:\\y\\outro"), entry("d", "/x/Projeto"), entry("e", "")]);
    expect(groups.map((g) => [g.name, g.entries.map((e) => e.id)])).toEqual([
      ["Projeto", ["a", "d"]],
      ["", ["b"]],
      ["outro", ["c"]],
      ["", ["e"]],
    ]);
  });

  it("gives each row its own options button, and names the folder", () => {
    const html = render(Sidebar, { props: { recent: [entry("Teste", "/x/Projeto")], onaction: () => {} } }).body;
    expect(html).toContain('aria-label="Opções de Teste"');
    expect(plain(html)).toContain("Projeto");
  });

  it("has no options in the title of a new session", () => {
    expect(render(Titlebar, { props: { title: "Nova sessão", onaction: () => {} } }).body).not.toContain("Opções da sessão");
    const started = render(Titlebar, { props: { title: "a", session: entry("a"), onaction: () => {} } }).body;
    expect(started).toContain("Opções da sessão");
  });
});

describe("permission modes", () => {
  it("each says what it does, in both languages", () => {
    for (const lang of ["pt-BR", "en"] as const) for (const mode of modes(lang)) expect(mode.hint).toBeTruthy();
  });
});

describe("the composer", () => {
  it("offers voice while empty and send once something is written", () => {
    const empty = render(Composer, { props: { text: "  " } }).body;
    expect(empty).toContain("Conversa por voz");
    expect(empty).not.toContain('aria-label="Enviar"');
    const written = render(Composer, { props: { text: "oi", onsend: () => {} } }).body;
    expect(written).toContain('aria-label="Enviar"');
    // Voice stays, to the left of the microphone.
    const order = ["Conversa por voz", "Ditar", 'aria-label="Enviar"'].map((label) => written.indexOf(label));
    expect(order).toEqual([...order].sort((a, b) => a - b));
    expect(order[0]).toBeGreaterThan(-1);
  });
});

describe("waiting for the answer", () => {
  it("shows while nothing of it is on screen", () => {
    const chat = emptyChat();
    chat.busy = true;
    expect(working(chat)).toBe("thinking");
    push(chat, { kind: "user", text: "oi" });
    push(chat, { kind: "reasoning", text: "hm" });
    expect(working(chat)).toBe("thinking");
    push(chat, { kind: "tool", call: { id: "1", name: "shell", arguments: {} } });
    expect(working(chat)).toBeNull();
    push(chat, { kind: "agent", text: "olá" });
    expect(working(chat)).toBe("writing");
    chat.busy = false;
    expect(working(chat)).toBeNull();
  });
});

describe("markdown", () => {
  it("draws the tree as elements, with the model's strings as text and no address to follow", () => {
    const html = render(Markdown, {
      props: {
        text: "raw",
        initial: [
          { type: "heading", level: 2, inline: [{ type: "text", text: "<img src=x>" }] },
          { type: "paragraph", inline: [{ type: "link", url: "javascript:alert(1)", inline: [{ type: "strong", inline: [{ type: "text", text: "aqui" }] }] }] },
        ],
      },
    }).body;
    expect(html).toContain("<h3");
    expect(html).toContain("&lt;img src=x>");
    expect(html).toContain("<strong>");
    expect(plain(html)).toContain("(javascript:alert(1))");
    expect(html).not.toMatch(/<a[\s>]|<img|href=/);
  });

  it("shows the text as it is until there is a tree", () => {
    expect(plain(render(Markdown, { props: { text: "## oi" } }).body)).toContain("## oi");
  });
});

describe("leaving the folder", () => {
  const io = (clear: () => Promise<void>) =>
    ({ clear, close: vi.fn(async () => {}), list: async () => ({ entries: [], truncated: false }) }) as unknown as EditorIO;

  it("closes it, and asks first when a change would be lost", async () => {
    const clear = vi.fn(async () => {});
    const editor = new Editor(io(clear));
    editor.show({ workspace: 1, name: "a" }, {}, [{ path: "f", text: "x", version: "1", line_ending: "lf", bom: false }], []);
    const doc = editor.doc!;
    doc.state = doc.state.update({ changes: { from: 0, insert: "y" } }).state;
    // `dirty` is read from the state the screen keeps.
    vi.spyOn(doc, "dirty", "get").mockReturnValue(true);
    await editor.clearFolder();
    expect(editor.pending).toEqual({ kind: "folder", pick: "none" });
    expect(clear).not.toHaveBeenCalled();
    await editor.discard();
    expect(clear).toHaveBeenCalledOnce();
    expect(editor.folder).toBeNull();
  });
});
