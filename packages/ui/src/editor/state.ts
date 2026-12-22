/** A file's editor state: text, history, language and keys. */
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { bracketMatching, indentOnInput, indentUnit, syntaxHighlighting } from "@codemirror/language";
import { highlightSelectionMatches, search, searchKeymap } from "@codemirror/search";
import { EditorState, type Extension } from "@codemirror/state";
import {
  drawSelection,
  dropCursor,
  EditorView,
  highlightActiveLine,
  highlightActiveLineGutter,
  highlightSpecialChars,
  keymap,
  lineNumbers,
} from "@codemirror/view";
import { visible } from "../approval";
import type { Lang } from "../i18n";
import { languageOf } from "./languages";
import { highlight, theme } from "./theme";

/** The words of the search box inside a file. */
const PT_BR = {
  Find: "Buscar",
  Replace: "Substituir",
  next: "próximo",
  previous: "anterior",
  all: "todos",
  "match case": "maiúsculas e minúsculas",
  regexp: "regex",
  "by word": "palavra inteira",
  replace: "substituir",
  "replace all": "substituir tudo",
  close: "fechar",
  "Go to line": "Ir para a linha",
  go: "ir",
  "current match": "ocorrência atual",
  "replaced $ matches": "$ ocorrências substituídas",
  "replaced match on line $": "substituído na linha $",
  "on line": "na linha",
};

/** A tab where the file uses tabs, else its first indentation, else by language. */
export function unitOf(path: string, text: string): string {
  const found = /^(\t| {2,8})(?=\S)/m.exec(text)?.[1];
  if (found) return found;
  return /\.(rs|py|java|c|h|cpp|hpp)$/i.test(path) ? "    " : /\.go$/i.test(path) ? "\t" : "  ";
}

export function createState(path: string, text: string, lang: Lang): EditorState {
  const language = languageOf(path);
  const unit = unitOf(path, text);
  const extensions: Extension[] = [
    lineNumbers(),
    highlightActiveLineGutter(),
    highlightSpecialChars(),
    history(),
    drawSelection(),
    dropCursor(),
    EditorState.allowMultipleSelections.of(true),
    indentUnit.of(unit),
    EditorState.tabSize.of(4),
    indentOnInput(),
    syntaxHighlighting(highlight),
    bracketMatching(),
    highlightActiveLine(),
    highlightSelectionMatches(),
    search(),
    keymap.of([...searchKeymap, ...historyKeymap, ...defaultKeymap, indentWithTab]),
    theme,
    EditorView.contentAttributes.of({ "aria-label": visible(path.slice(path.lastIndexOf("/") + 1)) }),
    lang === "pt-BR" ? EditorState.phrases.of(PT_BR) : [],
    language ? language.support() : [],
  ];
  return EditorState.create({ doc: text, extensions });
}
