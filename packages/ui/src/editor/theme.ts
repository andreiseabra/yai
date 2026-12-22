/** The editor's look, from the design tokens only. */
import { HighlightStyle } from "@codemirror/language";
import { EditorView } from "@codemirror/view";
import { tags } from "@lezer/highlight";

const border = "var(--border-width) solid var(--color-border-subtle)";

export const theme = EditorView.theme({
  "&": { height: "100%", color: "var(--color-text-default)", backgroundColor: "var(--color-bg-base)" },
  "&.cm-focused": { outline: "none" },
  ".cm-scroller": {
    fontFamily: "var(--font-family-mono)",
    fontSize: "var(--font-size-sm)",
    lineHeight: "var(--font-line-sm)",
  },
  ".cm-content": { caretColor: "var(--color-text-default)" },
  ".cm-cursor, .cm-dropCursor": { borderLeftColor: "var(--color-text-default)" },
  "&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground": {
    backgroundColor: "color-mix(in srgb, var(--color-accent-default) 30%, transparent)",
  },
  ".cm-gutters": {
    color: "var(--color-text-subtle)",
    backgroundColor: "var(--color-bg-base)",
    border: "none",
  },
  ".cm-activeLine": { backgroundColor: "color-mix(in srgb, var(--color-bg-hover) 50%, transparent)" },
  ".cm-activeLineGutter": { backgroundColor: "var(--color-bg-hover)" },
  ".cm-matchingBracket, &.cm-focused .cm-matchingBracket": {
    backgroundColor: "var(--color-bg-hover)",
    outline: "var(--border-width) solid var(--color-border-strong)",
  },
  ".cm-selectionMatch": { backgroundColor: "var(--color-bg-hover)" },
  ".cm-searchMatch": { outline: "var(--border-width) solid var(--color-accent-text)", backgroundColor: "transparent" },
  ".cm-searchMatch-selected": {
    backgroundColor: "color-mix(in srgb, var(--color-accent-default) 30%, transparent)",
  },
  ".cm-panels": { color: "var(--color-text-default)", backgroundColor: "var(--color-bg-surface)" },
  ".cm-panels-bottom": { borderTop: border },
  ".cm-panels-top": { borderBottom: border },
  ".cm-textfield": {
    color: "var(--color-text-default)",
    backgroundColor: "var(--color-bg-base)",
    border,
    borderRadius: "var(--radius-sm)",
    fontSize: "var(--font-size-sm)",
  },
  ".cm-button": {
    color: "var(--color-text-default)",
    backgroundImage: "none",
    backgroundColor: "var(--color-bg-raised)",
    border,
    borderRadius: "var(--radius-sm)",
    fontSize: "var(--font-size-sm)",
  },
});

const accent = "var(--color-accent-text)";
const bold = "var(--font-weight-semibold)";

export const highlight = HighlightStyle.define([
  { tag: [tags.keyword, tags.bool, tags.null, tags.atom, tags.number, tags.tagName], color: accent },
  { tag: [tags.string, tags.special(tags.string), tags.regexp, tags.inserted], color: "var(--color-status-success)" },
  { tag: [tags.comment, tags.meta], color: "var(--color-text-subtle)", fontStyle: "italic" },
  { tag: [tags.punctuation, tags.operator], color: "var(--color-text-muted)" },
  { tag: [tags.typeName, tags.className, tags.function(tags.variableName), tags.propertyName, tags.attributeName], fontWeight: bold },
  { tag: tags.heading, color: accent, fontWeight: bold },
  { tag: tags.strong, fontWeight: bold },
  { tag: tags.emphasis, fontStyle: "italic" },
  { tag: [tags.link, tags.url], textDecoration: "underline" },
  { tag: [tags.invalid, tags.deleted], color: "var(--color-status-danger)" },
]);
