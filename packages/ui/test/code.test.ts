import { highlightingFor, syntaxTree } from "@codemirror/language";
import { highlightTree } from "@lezer/highlight";
import { describe, expect, it } from "vitest";
import { Editor, type EditorIO } from "../src/editor/controller.svelte";
import { languageOf } from "../src/editor/languages";
import { createState, unitOf } from "../src/editor/state";
import { highlight } from "../src/editor/theme";
import themeSource from "../src/editor/theme.ts?raw";
import type { FsFile } from "../src/protocol";

const samples: Record<string, [string, string]> = {
  "a.rs": ["Rust", 'fn main() { let x = "a"; }'],
  "a.ts": ["TypeScript", "const x: number = 1;"],
  "a.js": ["JavaScript", "function f() { return 'a'; }"],
  "a.py": ["Python", "def f():\n    return 'a'"],
  "a.html": ["HTML", '<p class="a">x</p>'],
  "a.css": ["CSS", "a { color: red; }"],
  "a.json": ["JSON", '{"a": 1}'],
  "a.md": ["Markdown", "# Title\n\n*x*"],
  "a.yaml": ["YAML", "a: 'b'"],
  "a.toml": ["TOML", '[a]\nb = "c"'],
  "a.sh": ["Shell", 'if true; then echo "a"; fi'],
  "a.go": ["Go", "func main() { return }"],
  "A.java": ["Java", 'class A { String a = "b"; }'],
  "a.cpp": ["C/C++", "int main() { return 0; }"],
  "a.sql": ["SQL", "SELECT 'a' FROM b;"],
};

/** A disk in memory, refusing what the server would. */
function disk(files: Record<string, string>) {
  const versions = new Map<string, number>();
  const version = (path: string) => String(versions.get(path) ?? 0);
  const written: Record<string, string> = {};
  let picked = 0;
  const closed: number[] = [];
  /** Runs while the folder dialog is open. */
  const during: { pick?: () => void } = {};
  const io: EditorIO = {
    openFolder: async () => {
      during.pick?.();
      return { workspace: ++picked, name: "p" };
    },
    close: async (workspace) => void closed.push(workspace),
    list: async () => ({ entries: [], truncated: false }),
    read: async (_, path): Promise<FsFile> => {
      const text = files[path];
      if (text === undefined) throw { code: "not_found", message: "" };
      return { path, text, version: version(path), line_ending: "lf", bom: false };
    },
    write: async (_, { path, text, version: seen }) => {
      if (seen === null ? files[path] !== undefined : files[path] === undefined || seen !== version(path))
        throw { code: "conflict", message: "" };
      files[path] = written[path] = text;
      versions.set(path, Number(seen ?? 0) + 1);
      return { version: version(path) };
    },
    search: async () => ({ matches: [], truncated: false }),
  };
  const touch = (path: string, text: string) => {
    files[path] = text;
    versions.set(path, Number(version(path)) + 1);
  };
  return { io, written, touch, closed, during, files };
}

const type = (editor: Editor, text: string) => {
  const doc = editor.doc!;
  doc.state = doc.state.update({ changes: { from: doc.state.doc.length, insert: text } }).state;
};

async function opened(files: Record<string, string>) {
  const fake = disk(files);
  const editor = new Editor(fake.io);
  await editor.openFolder();
  return { editor, ...fake };
}

describe("ten languages and more", () => {
  for (const [path, [name, code]] of Object.entries(samples)) {
    it(`highlights, edits and saves ${name}`, async () => {
      expect(languageOf(path)?.name).toBe(name);
      const state = createState(path, code, "pt-BR");
      let marked = 0;
      highlightTree(syntaxTree(state), highlight, () => (marked += 1));
      expect(marked, "highlighted spans").toBeGreaterThan(0);

      const { editor, written } = await opened({ [path]: code });
      await editor.openFile(path);
      type(editor, "\n");
      expect(editor.dirty).toBe(true);
      expect(await editor.save()).toBe(true);
      expect(written[path]).toBe(`${code}\n`);
      expect(editor.dirty).toBe(false);
    });
  }

  it("leaves unknown files as plain text", () => {
    expect(languageOf("a/b.unknown")).toBeUndefined();
    expect(languageOf("constructor")).toBeUndefined();
    expect(highlightingFor(createState("x", "y", "en"), [])).toBeNull();
  });

  it("keeps the indentation of the file", () => {
    expect(unitOf("a.ts", "a {\n\tb\n}")).toBe("\t");
    expect(unitOf("a.ts", "a {\n    b\n}")).toBe("    ");
    expect(unitOf("a.ts", "")).toBe("  ");
    expect(unitOf("a.rs", "")).toBe("    ");
    expect(unitOf("a.go", "")).toBe("\t");
  });

  it("takes every color and size of its theme from the tokens", () => {
    expect(themeSource).not.toMatch(/#[0-9a-f]{3,8}\b|rgba?\(|oklch\(|hsl\(|\d(px|rem|em)\b/i);
  });
});

describe("nothing unsaved is lost in silence", () => {
  it("asks before closing a changed file", async () => {
    const { editor, written } = await opened({ a: "1" });
    await editor.openFile("a");
    type(editor, "2");
    editor.close("a");
    expect(editor.pending).toEqual({ kind: "close", path: "a" });
    editor.dismiss();
    expect(editor.docs).toHaveLength(1);
    editor.close("a");
    await editor.keep();
    expect(written.a).toBe("12");
    expect(editor.docs).toHaveLength(0);
  });

  it("asks before opening another folder", async () => {
    const { editor } = await opened({ a: "1" });
    await editor.openFile("a");
    type(editor, "2");
    await editor.openFolder();
    expect(editor.pending).toEqual({ kind: "folder" });
    expect(editor.folder?.workspace).toBe(1);
    await editor.discard();
    expect(editor.folder?.workspace).toBe(2);
    expect(editor.dirty).toBe(false);
  });

  it("asks when the file changed on disk, and overwrites or reloads only then", async () => {
    const { editor, touch, written } = await opened({ a: "1", b: "1" });
    for (const [path, answer] of [["a", "keep"], ["b", "discard"]] as const) {
      await editor.openFile(path);
      type(editor, "mine");
      touch(path, "theirs");
      expect(await editor.save()).toBe(false);
      expect(editor.pending).toEqual({ kind: "conflict", path });
      expect(written[path]).toBeUndefined();
      await editor[answer]();
    }
    expect(written.a).toBe("1mine");
    expect(written.b).toBeUndefined();
    expect(editor.doc?.state.doc.toString()).toBe("theirs");
    expect(editor.dirty).toBe(false);
  });

  it("keeps what was typed while saving as unsaved", async () => {
    const { editor, written } = await opened({ a: "1" });
    await editor.openFile("a");
    type(editor, "2");
    const saving = editor.save();
    type(editor, "3");
    await saving;
    expect(written.a).toBe("12");
    expect(editor.dirty).toBe(true);
  });

  it("refreshes clean files and leaves changed ones alone", async () => {
    const { editor, touch } = await opened({ a: "1", b: "1" });
    await editor.openFile("a");
    type(editor, "mine");
    await editor.openFile("b");
    touch("a", "theirs");
    touch("b", "theirs");
    await editor.refresh();
    expect(editor.docs.map((doc) => doc.state.doc.toString())).toEqual(["1mine", "theirs"]);
  });

  it("says why a file did not open", async () => {
    const { editor } = await opened({});
    await editor.openFile("gone");
    expect(editor.error).toEqual({ code: "not_found", path: "gone" });
  });
});

describe("what the review found", () => {
  it("lists a folder called like something every object has", async () => {
    const { editor, io } = await opened({});
    for (const dir of ["constructor", "__proto__", "toString"]) {
      expect(editor.children(dir)).toEqual([]);
      expect(editor.truncated(dir)).toBe(false);
      io.list = async () => ({ entries: [{ name: "x", path: `${dir}/x`, dir: false }], truncated: true });
      await editor.toggle(dir, true);
      expect(editor.children(dir)).toHaveLength(1);
      expect(editor.truncated(dir)).toBe(true);
    }
  });

  it("saves again a file that was removed, when told to", async () => {
    const { editor, files, written } = await opened({ a: "1" });
    await editor.openFile("a");
    type(editor, "2");
    delete files.a;
    expect(await editor.save()).toBe(false);
    expect(editor.pending).toEqual({ kind: "conflict", path: "a" });
    await editor.keep();
    expect(written.a).toBe("12");
    expect(editor.dirty).toBe(false);
  });

  it("keeps the version it had when overwriting fails", async () => {
    const { editor, io, touch } = await opened({ a: "1" });
    await editor.openFile("a");
    type(editor, "2");
    touch("a", "theirs");
    await editor.save();
    io.write = async () => {
      throw { code: "read_only", message: "" };
    };
    await editor.keep();
    expect(editor.doc?.info.version).toBe("0");
    expect(editor.dirty).toBe(true);
  });

  it("asks again about what was typed while the folder dialog was open", async () => {
    const { editor, during, closed, written } = await opened({ a: "1" });
    await editor.openFile("a");
    during.pick = () => type(editor, "2");
    await editor.openFolder();
    expect(editor.pending?.kind).toBe("folder");
    expect(editor.folder?.workspace).toBe(1);
    expect(editor.docs).toHaveLength(1);
    await editor.keep();
    expect(written.a).toBe("12");
    expect(editor.folder?.workspace).toBe(2);
    expect(closed).toEqual([1]);
  });

  it("closes the folder that is not going to be used", async () => {
    const { editor, during, closed } = await opened({ a: "1" });
    await editor.openFile("a");
    during.pick = () => type(editor, "2");
    await editor.openFolder();
    editor.dismiss();
    expect(closed).toEqual([2]);
    expect(editor.folder?.workspace).toBe(1);
  });
});
