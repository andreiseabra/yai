/** Copy and paste in a terminal, where Ctrl+C has another meaning. */
export type Os = "mac" | "windows" | "linux";

export function osOf(userAgent: string): Os {
  if (userAgent.includes("Mac")) return "mac";
  return userAgent.includes("Windows") ? "windows" : "linux";
}

type Key = Pick<KeyboardEvent, "type" | "key" | "ctrlKey" | "shiftKey" | "metaKey" | "altKey">;

/** `null` lets the key through: on macOS the system's Edit menu does both. */
export function clipboardAction(event: Key, os: Os, selected: boolean): "copy" | "paste" | null {
  if (os === "mac" || event.type !== "keydown" || !event.ctrlKey || event.altKey || event.metaKey) return null;
  const key = event.key.toLowerCase();
  const windows = os === "windows";
  if (key === "c" && (event.shiftKey || (windows && selected))) return "copy";
  if (key === "v" && (event.shiftKey || windows)) return "paste";
  return null;
}
