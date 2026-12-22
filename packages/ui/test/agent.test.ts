import { render } from "svelte/server";
import { describe, expect, it } from "vitest";
import { approvalChoice, command, isShortcut, visible } from "../src/approval";
import ApprovalCard from "../src/components/ApprovalCard.svelte";
import DiffView from "../src/components/DiffView.svelte";
import QuestionCard from "../src/components/QuestionCard.svelte";
import ToolCallCard from "../src/components/ToolCallCard.svelte";
import { parseDiff, sideBySide } from "../src/diff";
import { emptyAnswer, finalAnswer, pick, type Question } from "../src/question";
import { acceptsSuggestion } from "../src/submit";

const text = (html: string) => html.replace(/<!--[^>]*-->|<[^>]*>/g, "");
const key = (name: string, extra = {}) => ({ key: name, shiftKey: false, ...extra }) as KeyboardEvent;

const diff = `--- a/a.rs
+++ b/a.rs
@@ -1,3 +1,3 @@
 fn a() {
--- old
+++ new
 }
`;

describe("diff", () => {
  it("numbers each side and keeps lines that look like file headers", () => {
    expect(parseDiff(diff).slice(1)).toEqual([
      { kind: "context", old: 1, new: 1, text: "fn a() {" },
      { kind: "removed", old: 2, text: "-- old" },
      { kind: "added", new: 2, text: "++ new" },
      { kind: "context", old: 3, new: 3, text: "}" },
    ]);
  });

  it("pairs a removal with the addition that replaced it", () => {
    const pairs = sideBySide(parseDiff(diff));
    expect(pairs[2]).toMatchObject({ left: { text: "-- old" }, right: { text: "++ new" } });
    expect(pairs).toHaveLength(4);
  });

  it("marks added and removed lines with a sign, not only a colour", () => {
    const body = text(render(DiffView, { props: { diff } }).body);
    expect(body).toContain("+");
    expect(body).toContain("−");
  });
});

describe("approval", () => {
  const request = {
    id: "1",
    call: { id: "c", name: "shell", arguments: { command: "npm test" } },
    summary: "Rodar os testes",
  };

  it("shows exactly what would be allowed from now on", () => {
    const body = text(
      render(ApprovalCard, { props: { request: { ...request, allow_always_pattern: "npm test *" } } })
        .body,
    );
    expect(body).toContain("npm test");
    expect(body).toContain("não perguntar de novo: npm test *");
  });

  it("offers only a single approval when the rule cannot be shown", () => {
    const body = text(render(ApprovalCard, { props: { request } }).body);
    expect(body).not.toContain("não perguntar");
    expect(approvalChoice("2", undefined)).toBeNull();
    expect(approvalChoice("2", "npm test *")).toBe("always");
    expect(approvalChoice("1", undefined)).toBe("once");
    expect(approvalChoice("Escape", undefined)).toBe("deny");
  });

  it("never approves on Enter alone", () => {
    expect(approvalChoice("Enter", "npm test *")).toBeNull();
  });

  it("shows the whole arguments of a call that is not a command", () => {
    expect(command({ path: "a", content: "b" })).toContain('"content": "b"');
  });
});

describe("question card", () => {
  const question: Question = {
    id: "q1",
    header: "Jantar",
    question: "O que jantar?",
    kind: "choice",
    multi_select: false,
    options: [{ label: "Sopa" }, { label: "Bowl" }],
    allow_other: true,
  };

  it("picks one option, or toggles several", () => {
    expect(pick(emptyAnswer(), question, "Sopa").selected).toEqual(["Sopa"]);
    const many = { ...question, multi_select: true };
    const both = pick(pick(emptyAnswer(), many, "Sopa"), many, "Bowl");
    expect(both.selected).toEqual(["Sopa", "Bowl"]);
    expect(pick(both, many, "Sopa").selected).toEqual(["Bowl"]);
  });

  it("numbers the options and always offers another answer and skipping", () => {
    const body = render(QuestionCard, { props: { questions: [question] } }).body;
    expect(text(body)).toContain("O que jantar?");
    expect(text(body)).toMatch(/1\s*Sopa/);
    expect(body).toContain('aria-label="Outro"');
    expect(text(body)).toContain("Pular");
  });
});

describe("review findings", () => {
  it("ignores shortcuts held with a modifier or typed by an input method", () => {
    expect(isShortcut(key("1"))).toBe(true);
    for (const held of ["metaKey", "ctrlKey", "altKey", "isComposing"]) {
      expect(isShortcut(key("1", { [held]: true })), held).toBe(false);
    }
    expect(acceptsSuggestion(key("Tab", { ctrlKey: true }), "", "x")).toBe(false);
    expect(acceptsSuggestion(key("ArrowRight", { metaKey: true }), "", "x")).toBe(false);
  });

  it("shows characters that would disguise what runs", () => {
    expect(command({ command: "rm a\u202Egpj.\r\u200Bx" })).toBe("rm a\\u202egpj.\\u000d\\u200bx");
    expect(command({ command: "a\n\tb" })).toBe("a\n\tb");
  });

  it("says that a cut diff was cut", () => {
    const inside = parseDiff("@@ -1,9 +1,9 @@\n a\n… (+7)\n");
    expect(inside.at(-1)).toEqual({ kind: "hunk", text: "… (+7)" });
    expect(parseDiff("@@ -1 +1 @@\n a\n… (+2)").at(-1)?.text).toBe("… (+2)");
  });

  it("counts a question left empty as skipped", () => {
    expect(finalAnswer(undefined).skipped).toBe(true);
    expect(finalAnswer({ ...emptyAnswer(), other_text: "  " }).skipped).toBe(true);
    expect(finalAnswer({ ...emptyAnswer(), selected: ["Sopa"] }).skipped).toBe(false);
  });
});

describe("suggestion", () => {
  it("is accepted by Tab or the right arrow, into an empty box only", () => {
    expect(acceptsSuggestion(key("Tab"), "", "rodar testes")).toBe(true);
    expect(acceptsSuggestion(key("ArrowRight"), "", "rodar testes")).toBe(true);
    expect(acceptsSuggestion(key("Enter"), "", "rodar testes")).toBe(false);
    expect(acceptsSuggestion(key("Tab"), "oi", "rodar testes")).toBe(false);
    expect(acceptsSuggestion(key("Tab"), "", "")).toBe(false);
    expect(acceptsSuggestion(key("Tab", { shiftKey: true }), "", "x")).toBe(false);
  });
});

describe("tool call", () => {
  it("says how it ended without opening", () => {
    const call = { id: "c", name: "read_file", arguments: { path: "a" } };
    const body = render(ToolCallCard, {
      props: { call, result: { call_id: "c", content: "não existe", is_error: true } },
    }).body;
    expect(body.indexOf("Erro")).toBeLessThan(body.indexOf("</summary>"));
  });
});

describe("disguised names", () => {
  it("shows direction and control characters as escapes", () => {
    expect(visible("a\u202egpj.exe\u061c\u0085")).toBe("a\\u202egpj.exe\\u061c\\u0085");
  });
});
