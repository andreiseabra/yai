/** Which language a file name is, for highlighting and the status bar. */
import { cpp } from "@codemirror/lang-cpp";
import { css } from "@codemirror/lang-css";
import { go } from "@codemirror/lang-go";
import { html } from "@codemirror/lang-html";
import { java } from "@codemirror/lang-java";
import { javascript } from "@codemirror/lang-javascript";
import { json } from "@codemirror/lang-json";
import { markdown } from "@codemirror/lang-markdown";
import { python } from "@codemirror/lang-python";
import { rust } from "@codemirror/lang-rust";
import { sql } from "@codemirror/lang-sql";
import { yaml } from "@codemirror/lang-yaml";
import { StreamLanguage } from "@codemirror/language";
import { shell } from "@codemirror/legacy-modes/mode/shell";
import { toml } from "@codemirror/legacy-modes/mode/toml";
import type { Extension } from "@codemirror/state";

export type Language = { name: string; support: () => Extension };

const of = (name: string, support: () => Extension): Language => ({ name, support });

const RUST = of("Rust", rust);
const JS = of("JavaScript", () => javascript({ jsx: true }));
const TS = of("TypeScript", () => javascript({ typescript: true }));
const TSX = of("TypeScript JSX", () => javascript({ typescript: true, jsx: true }));
const PYTHON = of("Python", python);
const HTML = of("HTML", html);
const CSS = of("CSS", css);
const JSON_ = of("JSON", json);
const MARKDOWN = of("Markdown", markdown);
const YAML = of("YAML", yaml);
const TOML = of("TOML", () => StreamLanguage.define(toml));
const SHELL = of("Shell", () => StreamLanguage.define(shell));
const GO = of("Go", go);
const JAVA = of("Java", java);
const CPP = of("C/C++", cpp);
const SQL = of("SQL", () => sql());

const EXTENSIONS = new Map<string, Language>(
  (
    [
      [RUST, "rs"],
      [JS, "js mjs cjs jsx"],
      [TS, "ts mts cts"],
      [TSX, "tsx"],
      [PYTHON, "py pyi"],
      [HTML, "html htm svelte vue"],
      [CSS, "css"],
      [JSON_, "json"],
      [MARKDOWN, "md markdown"],
      [YAML, "yaml yml"],
      [TOML, "toml"],
      [SHELL, "sh bash zsh"],
      [GO, "go"],
      [JAVA, "java"],
      [CPP, "c h cc cpp cxx hpp"],
      [SQL, "sql"],
    ] as const
  ).flatMap(([language, names]) => names.split(" ").map((name) => [name, language] as const)),
);

export function languageOf(path: string): Language | undefined {
  const name = path.slice(path.lastIndexOf("/") + 1).toLowerCase();
  if (name === "cargo.lock") return TOML;
  const dot = name.lastIndexOf(".");
  return dot < 0 ? undefined : EXTENSIONS.get(name.slice(dot + 1));
}
