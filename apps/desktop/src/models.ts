import { invoke } from "@tauri-apps/api/core";
import type { ModelsIO } from "../../../packages/ui/src/models/controller.svelte";

/** Models and audit, through the Rust side. */
export const models: ModelsIO = {
  overview: () => invoke("models_overview"),
  pull: (id) => invoke("models_pull", { id }),
  cancel: () => invoke("models_cancel"),
  installRuntime: () => invoke("runtime_install"),
  use: (id) => invoke("models_use", { id }),
  bench: (id) => invoke("models_bench", { id }),
  audit: (query) => invoke("audit_list", { query }),
  undo: (id) => invoke("audit_undo", { id }),
};
