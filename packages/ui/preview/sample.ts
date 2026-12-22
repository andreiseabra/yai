/** A made-up project, for the catalogue and the tests. Nothing is read or written. */
import { Editor, type EditorIO } from "../src/editor/controller.svelte";
import type { FsEntry, FsFile, FsListing } from "../src/protocol";

const entry = (path: string, dir = false): FsEntry => ({ name: path.slice(path.lastIndexOf("/") + 1), path, dir });
const listing = (...entries: FsEntry[]): FsListing => ({ entries, truncated: false });

const listings: Record<string, FsListing> = {
  "": listing(
    ...["docs", "public", "scripts", "src", "tests"].map((name) => entry(name, true)),
    ...[".gitignore", "Cargo.lock", "Cargo.toml", "index.html", "LICENSE", "package.json", "README.md", "vite.config.ts"].map(
      (name) => entry(name),
    ),
  ),
  docs: listing(entry("docs/guia.md")),
  public: listing(entry("public/logo.svg")),
  scripts: listing(entry("scripts/build.sh")),
  src: listing(...["src/main.rs", "src/app.ts", "src/App.svelte", "src/app.css"].map((path) => entry(path))),
  tests: listing(entry("tests/soma.py")),
};

const sources: Record<string, string> = {
  "src/main.rs": 'fn soma(a: u32, b: u32) -> u32 {\n    a + b\n}\n\nfn main() {\n    println!("{}", soma(1, 2));\n}\n',
  "src/app.ts": 'export const nome = "yai";\n',
};

const file = (path: string): FsFile => ({ path, text: sources[path] ?? "", version: path, line_ending: "lf", bom: false });

const io: EditorIO = {
  openFolder: async () => null,
  list: async (_, dir) => listings[dir] ?? listing(),
  read: async (_, path) => file(path),
  write: async () => ({ version: "sample" }),
  close: async () => {},
  search: async (_, query) => ({
    matches: Object.entries(sources).flatMap(([path, text]) =>
      text.split("\n").flatMap((line, at) => {
        const column = line.toLowerCase().indexOf(query.toLowerCase()) + 1;
        return query && column ? [{ path, line: at + 1, column, text: line }] : [];
      }),
    ),
    truncated: false,
  }),
};

export function sampleEditor(): Editor {
  const editor = new Editor(io);
  editor.show({ workspace: 1, name: "projeto" }, listings, ["src/main.rs", "src/app.ts"].map(file), ["src"]);
  return editor;
}
