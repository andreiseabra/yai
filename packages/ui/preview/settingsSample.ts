// Sample data to look at the settings screen: `?ajustes`.
import { Extensions, type ExtensionsIO } from "../src/extensions/controller.svelte";
import { Models, type ModelsIO } from "../src/models/controller.svelte";
import type { AuditEntry, ExtOverview, ModelInfo, ModelsOverview, SkillStaged } from "../src/protocol";

const model = (id: string, name: string, size: number, more: Partial<ModelInfo> = {}): ModelInfo => ({
  id,
  name,
  base_model: id,
  license: "Apache-2.0",
  license_checked: "2026-12-21",
  repo: `unsloth/${id}-GGUF`,
  revision: "e87f176479d0855a907a41277aca2f8ee7a09523",
  files: [`${id}-Q4_K_M.gguf`],
  download_bytes: size,
  disk_bytes: null,
  installed: false,
  memory_gb: 7,
  context: 16384,
  tiers: [],
  recommended: false,
  ...more,
});

const overview: ModelsOverview = {
  profile: "P1",
  current: "Qwen3.5-9B",
  task: null,
  calibration: null,
  error: null,
  download: { id: "Qwen3.6-27B", received: 7e9, total: 19403677888, running: false, cancelled: true, error: null },
  models: [
    model("Qwen3.5-9B", "Tucano", 5680522464, {
      installed: true,
      disk_bytes: 5680522464,
      recommended: true,
      tiers: ["standard", "deep"],
    }),
    model("Qwen3.5-4B", "Beija-flor", 3143656608, { installed: true, disk_bytes: 3143656608, tiers: ["fast"] }),
    model("Qwen3.6-27B", "Harpia", 19403677888),
  ],
};

const entry: AuditEntry = {
  id: 7,
  at: "2026-12-22 21:10",
  session: "s1",
  workspace: "/projeto",
  mode: "manual",
  tool: "write_file",
  subject: "src/soma.rs",
  allowed: true,
  rule: "the user allowed it",
  flagged: false,
  outcome: "ok",
  undoable: true,
};

export function sampleModels(): Models {
  const same = () => Promise.resolve(overview);
  const io: ModelsIO = {
    overview: same,
    pull: same,
    cancel: same,
    use: same,
    bench: same,
    audit: () => Promise.resolve([{ ...entry, id: 6, tool: "shell", subject: "cargo test", flagged: true, outcome: "denied", undoable: false }, entry]),
    undo: () => Promise.resolve({ files: ["src/soma.rs"] }),
  };
  return new Models(io);
}

const extensionsOverview: ExtOverview = {
  problems: [],
  skills: [
    { name: "testes", description: "Escreve testes antes do código.", origin: "builtin" },
    { name: "notas-de-versao", description: "Escreve as notas de uma versão.", origin: "user" },
  ],
  agents: [
    { name: "revisor", description: "Revisão independente.", origin: "builtin", tools: ["read_file", "grep"], instructions: "Revise o que mudou." },
  ],
  mcp: [
    { name: "exemplo", origin: "project", command: "python3", args: ["mcp/exemplo/server.py"], url: null, env: [], headers: [], status: "waiting", accept: "a1" },
    { name: "docs", origin: "user", command: null, args: [], url: "https://example.com/mcp", env: [], headers: ["Authorization"], status: "active", accept: null },
  ],
  hooks: [{ origin: "project", event: "post_tool", tools: "edit_file", command: "cargo fmt", status: "waiting", accept: "h1" }],
};

const staged: SkillStaged = {
  stage: 1,
  problems: [],
  skills: [
    {
      name: "ola",
      description: "Diz olá.",
      allowed_tools: "Bash(echo:*)",
      replaces_builtin: false,
      files: [
        { path: "SKILL.md", size: 74, script: false, content: "---\nname: ola\ndescription: Diz olá.\n---\nRode scripts/ola.sh\n" },
        { path: "scripts/ola.sh", size: 9, script: true, content: "echo olá\n" },
      ],
    },
  ],
};

export function sampleExtensions(): Extensions {
  const done = () => Promise.resolve({});
  const io: ExtensionsIO = {
    overview: () => Promise.resolve(extensionsOverview),
    pick: () => Promise.resolve(staged),
    install: () => Promise.resolve({ names: ["ola"] }),
    discard: done,
    removeSkill: done,
    removeServer: done,
    accept: done,
  };
  return new Extensions(io);
}
