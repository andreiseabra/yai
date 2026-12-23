import { invoke } from "@tauri-apps/api/core";
import type { ExtensionsIO } from "../../../packages/ui/src/extensions/controller.svelte";

/** Skills, agents, MCP servers and hooks, through the Rust side. It names no path. */
export const extensions: ExtensionsIO = {
  overview: (workspace) => invoke("ext_overview", { workspace }),
  pick: (zip) => invoke("skill_pick", { zip }),
  install: (stage, unseen) => invoke("skill_install", { stage, unseen }),
  discard: (stage) => invoke("skill_discard", { stage }),
  removeSkill: (name) => invoke("skill_remove", { name }),
  removeServer: (name) => invoke("mcp_remove", { name }),
  accept: (workspace, id) => invoke("ext_accept", { workspace, id }),
};
