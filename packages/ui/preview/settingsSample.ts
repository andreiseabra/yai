import { Onboarding } from "../src/onboarding/controller.svelte";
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
    fits: true,
  ...more,
});

const overview: ModelsOverview = {
  profile: "P1",
  machine: { cpu: "Apple M5", cores: 10, ram_bytes: 17179869184, gpus: ["Apple M5"], unified_memory: true },
  runtime: { installed: true, version: "b13368", download_bytes: 17629551 },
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
    installRuntime: same,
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

/** The first-run guide, on a machine without llama-server or any model yet. */
export function sampleOnboarding(): Onboarding {
  const fresh: ModelsOverview = {
    ...overview,
    current: null,
    download: null,
    runtime: { ...overview.runtime, installed: false },
    models: overview.models.map((one) => ({ ...one, installed: false, disk_bytes: null })),
  };
  const answer = () => Promise.resolve(fresh);
  const models = new Models({
    overview: answer,
    pull: answer,
    installRuntime: answer,
    cancel: answer,
    use: answer,
    bench: answer,
    audit: () => Promise.resolve([]),
    undo: () => Promise.resolve({ files: [] }),
  });
  const done = () => Promise.resolve();
  return new Onboarding({ done: () => Promise.resolve(false), finish: done, setLanguage: done }, models);
}
