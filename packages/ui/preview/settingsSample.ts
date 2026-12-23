// Sample data to look at the settings screen: `?ajustes`.
import { Models, type ModelsIO } from "../src/models/controller.svelte";
import type { AuditEntry, ModelInfo, ModelsOverview } from "../src/protocol";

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
