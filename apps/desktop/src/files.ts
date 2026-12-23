import { invoke } from "@tauri-apps/api/core";
import type { EditorIO } from "../../../packages/ui/src/editor/controller.svelte";

/**
 * The files, through the Rust side: it holds the server's token, and the folder
 * is picked in its native dialog.
 */
export const files: EditorIO = {
  openFolder: () => invoke("open_folder"),
  recent: () => invoke("recent_workspaces"),
  select: (id) => invoke("workspace_select", { id }),
  clear: () => invoke("workspace_clear"),
  list: (workspace, dir) => invoke("fs_list", { request: { workspace, dir } }),
  read: (workspace, path) => invoke("fs_read", { request: { workspace, path } }),
  write: (workspace, file) => invoke("fs_write", { request: { workspace, ...file } }),
  close: (workspace) => invoke("fs_close", { request: { workspace } }),
  search: (workspace, query) => invoke("fs_search", { request: { workspace, query } }),
};
