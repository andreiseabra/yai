/** The app over made-up sessions, folders, models and answers: `?demo`. Nothing is asked of
 * any server; the Markdown tree is fixed, since parsing it is the Rust side's work. */
import { createRawSnippet } from "svelte";
import { Agent, type AgentIO } from "../src/agent/controller.svelte";
import { Editor, type EditorIO } from "../src/editor/controller.svelte";
import type { Block } from "../src/markdown";
import { Models, type ModelsIO } from "../src/models/controller.svelte";
import type { AgentEvent, ModelsOverview, Session } from "../src/protocol";
import { sampleModels } from "./settingsSample";

const text = (value: string) => ({ type: "text" as const, text: value });
const bold = (value: string) => ({ type: "strong" as const, inline: [text(value)] });
const item = (name: string, value: string): Block[] => [{ type: "paragraph", inline: [bold(`${name}:`), text(` ${value}`)] }];
const blocks: Block[] = [
  { type: "paragraph", inline: [text("Pedro Álvares Cabral foi um navegador português do século XV.")] },
  { type: "heading", level: 2, inline: [text("Principais fatos")] },
  { type: "list", ordered: false, start: null, items: [item("Nascimento", "Belmonte, por volta de 1467"), item("Morte", "1520, em Santarém")] },
  { type: "quote", blocks: [{ type: "paragraph", inline: [{ type: "emphasis", inline: [text("Terra à vista.")] }] }] },
  { type: "table", header: [[text("Ano")], [text("Fato")]], rows: [[[text("1500")], [text("Chegada ao Brasil")]]] },
  { type: "code", lang: "rust", text: 'fn main() {\n    println!("1500");\n}' },
  { type: "paragraph", inline: [text("Fonte: "), { type: "link", url: "https://example.com/cabral", inline: [text("biografia")] }] },
];

const session = (id: string, title: string, workspace: string, pinned = false) => ({
  id,
  title,
  workspace,
  pinned,
  mode: "manual" as const,
  language: "pt-BR" as const,
  created_at_ms: 0,
});

function sampleAgent(): Agent {
  let sessions = [
    session("a", "Pesquisa na rede", "/sample/Projeto", true),
    session("b", "VPS adequada", "", true),
    session("c", "me diga quem foi Pedro Álvares Cabral", "/sample/teste2"),
    session("d", "faça", "/sample/teste2"),
    session("e", "Teste de implementação", ""),
    { ...session("f", "", ""), title: undefined },
  ];
  let on: (event: AgentEvent) => void = () => {};
  const change = (id: string, more: Partial<Session & { pinned: boolean }>) =>
    (sessions = sessions.map((one) => (one.id === id ? ({ ...one, ...more } as (typeof sessions)[number]) : one)));
  const drop = async (id: string) => (sessions = sessions.filter((one) => one.id !== id));
  const nothing = async () => {};
  const io: AgentIO = {
    sessions: async () => sessions,
    start: async () => "e",
    resume: async () => [
      { role: "user", content: "me diga quem foi Pedro Álvares Cabral" },
      { role: "assistant", content: "Pedro Álvares Cabral foi um navegador português." },
    ],
    watch: async (_, events) => void (on = events),
    // The first message is left thinking; any with "responda" is answered.
    attach: async () => ({
      files: [
        { id: "f1", name: "notas.md", size: 2150 },
        { id: "f2", name: "relatorio-trimestral.csv", size: 48_300 },
      ],
      rejected: [{ name: "foto.png", reason: "binary" }],
    }),
    detach: nothing,
    activity: async (id) => {
      const workspace = id === null ? "/sample/teste2" : (sessions.find((one) => one.id === id)?.workspace ?? "");
      return {
        folder: workspace ? { name: workspace.split("/").at(-1)!, path: workspace } : null,
        branch: workspace ? "main" : null,
        instructions: workspace ? ["CLAUDE.md"] : [],
        memory: workspace ? [".yai/memory/MEMORY.md"] : [],
        connectors: [
          { name: "figma", state: "connected" },
          { name: "banco", state: "waiting" },
        ],
        outputs: workspace ? ["docs/resumo.md", "src/main.rs"] : [],
      };
    },
    send: async (_, message) => {
      if (message.includes("tarefas")) {
        const items = [{ content: "Ler os arquivos", status: "completed" }, { content: "Escrever o resumo", status: "in_progress" }];
        on({ type: "tool_call", call: { id: "t", name: "todo_write", arguments: { items } } } as AgentEvent);
      }
      if (message.includes("passos")) {
        const html = "<!doctype html>\n" + "<p class=\"a\">Pedro Álvares Cabral</p>\n".repeat(179);
        const read = { id: "r", name: "read_file", arguments: { path: "notas.md" } };
        const write = { id: "w", name: "write_file", arguments: { path: "pedro-alvares-cabral.html", content: html } };
        on({ type: "tool_call", call: read });
        on({ type: "tool_result", result: { call_id: "r", content: "ok", is_error: false } });
        on({ type: "tool_call", call: write });
        on({ type: "approval_needed", request: { id: "1", call: write, summary: "write_file", allow_always_pattern: "Edit(./pedro-alvares-cabral.html)" } });
      }
      if (message.includes("gerando")) on({ type: "tool_preparing", index: 0, name: "write_file", target: "index.html", chars: 3400 } as AgentEvent);
      if (message.includes("erro")) on({ type: "error", message: "stopped after 30 steps without an answer", code: "step_limit" } as AgentEvent);
      if (message.includes("longo")) on({ type: "result", text: "linha longa\n\n".repeat(60), truncated: false, usage: {} } as AgentEvent);
      if (message.includes("responda")) on({ type: "result", text: "## Principais fatos", truncated: false, usage: {} } as AgentEvent);
    },
    interrupt: async () => on({ type: "interrupted" }),
    approve: nothing,
    answer: nothing,
    mode: nothing,
    context: async () => ({ window: 16384, limit: 14000, system: 1200, conversation: 2000, tool_results: 0 }),
    suggest: async () => ({ suggestion: null, tab_enter: false }),
    cancelSuggestion: nothing,
    rename: async (id, title) => change(id, { title }),
    remove: drop,
    pin: async (id, pinned) => change(id, { pinned }),
    archive: drop,
    fork: async (id) => {
      const from = sessions.find((one) => one.id === id)!;
      const copy = { ...from, id: `${id}-fork`, pinned: false };
      sessions = [copy, ...sessions];
      return copy;
    },
  };
  const agent = new Agent(io);
  void agent.refresh();
  return agent;
}

function demoEditor(): Editor {
  const folders = ["teste2", "Yai", "curiosidades", "teste", "Projeto"].map((name, at) => ({ id: name, name, path: `/sample/${name}`, workspace: at + 1 }));
  let current: string | undefined = "teste2";
  const open = async (id: string) => {
    current = id;
    const found = folders.find((folder) => folder.id === id)!;
    return { workspace: found.workspace, name: found.name };
  };
  const io: EditorIO = {
    openFolder: () => open("Projeto"),
    recent: async () => folders.map(({ id, name, path }) => ({ id, name, path, current: id === current })),
    select: open,
    clear: async () => (current = undefined),
    list: async () => ({ entries: [], truncated: false }),
    read: async () => Promise.reject({ code: "not_found" }),
    write: async () => ({ version: "sample" }),
    close: async () => {},
    search: async () => ({ matches: [], truncated: false }),
  };
  const editor = new Editor(io);
  editor.show({ workspace: 1, name: "teste2" }, {}, [], []);
  return editor;
}

/** The sample models, with a download that moves until it is cancelled. */
function demoModels(): Models {
  const base = sampleModels();
  let state: ModelsOverview | undefined;
  const all = async () => (state ??= { ...(await base.io.overview()), download: null });
  const io: ModelsIO = {
    ...base.io,
    overview: async () => {
      const now = await all();
      const download = now.download;
      if (download?.running)
        state = { ...now, download: { ...download, received: Math.min(download.total * 0.95, download.received + download.total / 50) } };
      return state!;
    },
    pull: async (id) => {
      const now = await all();
      const total = now.models.find((model) => model.id === id)!.download_bytes!;
      return (state = { ...now, download: { id, total, received: total * 0.3, running: true, cancelled: false, error: null } });
    },
    cancel: async () => (state = { ...(await all()), download: null }),
    use: async (id) => (state = { ...(await all()), current: id }),
  };
  return new Models(io);
}

export function demo() {
  return {
    live: true,
    status: createRawSnippet(() => ({
      render: () => '<span class="status-dot" role="status" title="Servidor pronto"><span class="status-mark status-success"></span><span class="sr-only">Servidor pronto</span></span>',
    })),
    ready: true,
    model: "Tucano",
    context: 16384,
    agent: sampleAgent(),
    editor: demoEditor(),
    models: demoModels(),
    markdown: async () => blocks,
  };
}
