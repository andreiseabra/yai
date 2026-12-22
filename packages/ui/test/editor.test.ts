import { render } from "svelte/server";
import { describe, expect, it } from "vitest";
import Editor from "../preview/EditorPanel.svelte";
import { fileIcon, folderIcon } from "../src/fileIcon";

const files = import.meta.glob("../icons/files/*.svg", { query: "?url" });
const exists = (icon: string) => `../icons/files/${icon}.svg` in files;

describe("file icons", () => {
  it("chooses by the whole name before the extension", () => {
    expect(fileIcon("package.json")).toBe("nodejs");
    expect(fileIcon("data.json")).toBe("json");
    expect(fileIcon("vite.config.ts")).toBe("vite");
    expect(fileIcon("main.rs")).toBe("rust");
    expect(fileIcon("Cargo.toml")).toBe("cargo");
    expect(fileIcon("LICENSE-MIT")).toBe("certificate");
    expect(fileIcon("README.md")).toBe("readme");
    expect(fileIcon(".gitignore")).toBe("git");
    expect(fileIcon("unknown.zzz")).toBe("file");
  });

  it("is not fooled by odd names", () => {
    expect(fileIcon("constructor")).toBe("file");
    expect(fileIcon("__proto__")).toBe("file");
    expect(fileIcon("sh")).toBe("file");
    expect(folderIcon("constructor", false)).toBe("folder");
  });

  it("gives known folders their own icon, open and closed", () => {
    expect(folderIcon("src", false)).toBe("folder_src");
    expect(folderIcon("node_modules", true)).toBe("folder_node_open");
    expect(folderIcon("anything", true)).toBe("folder_open");
  });

  it("has a file for every icon it can name", () => {
    const names = ["a.rs", "a.ts", "a.js", "a.json", "a.html", "a.css", "a.svelte", "a.md",
      "README.md", "a.toml", "a.yaml", ".gitignore", "package.json", "vite.config.js", "a.py",
      "a.sh", "a.png", "a.svg", "a.lock", "LICENSE", "Cargo.lock", "x"];
    for (const name of names) expect(exists(fileIcon(name)), name).toBe(true);
    for (const name of ["src", "public", "dist", "node_modules", "scripts", "docs", "tests", "x"]) {
      for (const open of [true, false]) expect(exists(folderIcon(name, open)), name).toBe(true);
    }
  });
});

describe("editor tab", () => {
  const body = render(Editor).body;

  it("has the explorer, the tabs, the bottom panel and the status bar", () => {
    for (const part of ["Explorador", "Terminal", "Problemas", 'class="tabbar', 'class="statusbar', 'class="code-editor"']) {
      expect(body, part).toContain(part);
    }
  });

  it("disables what does not exist yet", () => {
    expect(body).toMatch(/aria-label="Novo arquivo \(em breve\)"[^>]*disabled|disabled[^>]*aria-label="Novo arquivo \(em breve\)"/);
  });
});
