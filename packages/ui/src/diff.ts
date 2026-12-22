/** Reads the unified diff the core sends, for the screen. The core computes it. */
export type Line = {
  kind: "hunk" | "context" | "added" | "removed";
  old?: number;
  new?: number;
  text: string;
};

export function parseDiff(diff: string): Line[] {
  const lines: Line[] = [];
  let old = 0;
  let next = 0;
  // Lines left in the hunk: inside one, "---" is a removed "--", not a file header.
  let oldLeft = 0;
  let newLeft = 0;
  for (const line of diff.split("\n")) {
    const hunk = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/.exec(line);
    // The core cuts long diffs and says how much is missing: never hide that.
    if (/^… \(\+\d+\)$/.test(line)) {
      lines.push({ kind: "hunk", text: line });
    } else if (hunk) {
      old = Number(hunk[1]);
      next = Number(hunk[3]);
      oldLeft = Number(hunk[2] ?? 1);
      newLeft = Number(hunk[4] ?? 1);
      lines.push({ kind: "hunk", text: line });
    } else if (line === "" || (oldLeft <= 0 && newLeft <= 0)) {
      // A context line starts with a space: an empty one is the end of the text.
      continue;
    } else if (line.startsWith("+")) {
      lines.push({ kind: "added", new: next++, text: line.slice(1) });
      newLeft--;
    } else if (line.startsWith("-")) {
      lines.push({ kind: "removed", old: old++, text: line.slice(1) });
      oldLeft--;
    } else if (!line.startsWith("\\")) {
      lines.push({ kind: "context", old: old++, new: next++, text: line.slice(1) });
      oldLeft--;
      newLeft--;
    }
  }
  return lines;
}

export type Pair = { left?: Line; right?: Line };

/** Rows for two columns: each removal beside the addition that took its place. */
export function sideBySide(lines: Line[]): Pair[] {
  const pairs: Pair[] = [];
  let waiting = 0;
  for (const line of lines) {
    if (line.kind === "removed") {
      pairs.push({ left: line });
      waiting++;
    } else if (line.kind === "added") {
      const open = waiting > 0 ? pairs[pairs.length - waiting] : undefined;
      if (open) {
        open.right = line;
        waiting--;
      } else {
        pairs.push({ right: line });
      }
    } else {
      waiting = 0;
      pairs.push({ left: line, right: line });
    }
  }
  return pairs;
}
