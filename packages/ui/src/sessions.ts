/** How the sidebar lists sessions: under the folder each one belongs to. */
import type { PermissionMode } from "./protocol";

export type Entry = {
  id: string;
  label: string;
  /** The session's own title, as kept; `label` may stand in for none. */
  title?: string;
  /** The folder's full path; absent or empty for a chat without one. */
  workspace?: string;
  pinned?: boolean;
  mode?: PermissionMode;
};

export type SessionAction =
  | { kind: "rename" }
  | { kind: "pin" }
  | { kind: "archive" }
  | { kind: "fork" }
  | { kind: "delete" }
  | { kind: "mode"; mode: PermissionMode };

export type Group = { path: string; name: string; entries: Entry[] };

/** The last part of a path of any of the three systems. */
export const baseName = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? "";

/** Folders in the order their first session comes; sessions without one stay on their own. */
export function grouped(entries: Entry[]): Group[] {
  const groups: Group[] = [];
  for (const entry of entries) {
    const path = entry.workspace ?? "";
    const found = path ? groups.find((group) => group.path === path) : undefined;
    if (found) found.entries.push(entry);
    else groups.push({ path, name: baseName(path), entries: [entry] });
  }
  return groups;
}
