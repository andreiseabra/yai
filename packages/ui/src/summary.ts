/** A call, told to a person: what it acts on, how big, and every argument decoded. */
import { visible } from "./approval";
import type { ToolCall } from "./protocol";

export type Summary = {
  /** The file, pattern or address it acts on. */
  target?: string;
  /** Of a shell call: all of it. */
  command?: string;
  /** The arguments the title does not already show. */
  parts: { key: string; text: string }[];
  /** Of a file written. */
  lines?: number;
  bytes?: number;
  /** Of an edit. */
  removed?: number;
  added?: number;
};

const count = (text: string) => (text === "" ? 0 : text.split("\n").length - (text.endsWith("\n") ? 1 : 0));
const plain = (text: string) => visible(text.replace(/\r\n/g, "\n"));

export function describeCall({ name, arguments: args }: ToolCall): Summary {
  if (typeof args !== "object" || args === null || Array.isArray(args))
    return { parts: [{ key: "", text: plain(JSON.stringify(args, null, 2) ?? "") }] };
  const given = args as Record<string, unknown>;
  const text = (key: string) => (typeof given[key] === "string" ? (given[key] as string) : undefined);
  const titled = ["path", "pattern", "url", "name", "description"].find((key) => text(key) !== undefined);
  const summary: Summary = { parts: [] };
  const used = new Set<string>();
  if (text("command") !== undefined && (name === "run_command" || Object.keys(given).length === 1)) {
    summary.command = visible(text("command")!);
    used.add("command");
  } else if (titled) {
    summary.target = visible(text(titled)!);
    // Only the file tools' title is sure to say all of it.
    if (titled === "path") used.add("path");
  }
  const content = text("content");
  if (name === "write_file" && content !== undefined) {
    summary.lines = count(content);
    summary.bytes = new TextEncoder().encode(content).length;
  }
  if (name === "edit_file") {
    summary.removed = count(text("old_string") ?? "");
    summary.added = count(text("new_string") ?? "");
  }
  summary.parts = Object.entries(given)
    .filter(([key]) => !used.has(key))
    .map(([key, value]) => ({
      key: visible(key),
      text: typeof value === "string" ? plain(value) : visible(JSON.stringify(value, null, 2) ?? ""),
    }));
  return summary;
}
