import { render } from "svelte/server";
import { describe, expect, it } from "vitest";
import Home from "../preview/Home.svelte";
import ContextDetails from "../src/components/ContextDetails.svelte";
import Composer from "../src/components/Composer.svelte";
import Sidebar from "../src/components/Sidebar.svelte";
import { messages } from "../src/i18n";
import { percent } from "../src/context";
import { submission } from "../src/submit";

const key = (over: Partial<KeyboardEvent> = {}) =>
  ({ key: "Enter", shiftKey: false, isComposing: false, ...over }) as KeyboardEvent;

describe("submission", () => {
  it("sends the text on Enter", () => {
    expect(submission(key(), " oi ")).toBe("oi");
  });

  it("never sends an empty box", () => {
    expect(submission(key(), "  \n ")).toBeNull();
  });

  it("ignores the Enter WebKit sends after a composition", () => {
    expect(submission(key({ keyCode: 229 }), "oi")).toBeNull();
  });

  it("leaves new lines and input method composition alone", () => {
    expect(submission(key({ shiftKey: true }), "oi")).toBeNull();
    expect(submission(key({ isComposing: true }), "oi")).toBeNull();
    expect(submission(key({ key: "a" }), "oi")).toBeNull();
  });
});

describe("messages", () => {
  it("has the same keys in both languages", () => {
    expect(Object.keys(messages.en).sort()).toEqual(Object.keys(messages["pt-BR"]).sort());
  });
});

describe("shell", () => {
  const html = render(Home).body;

  it("names every icon-only button", () => {
    const buttons = [...html.matchAll(/<button[^>]*class="icon-button[^>]*>/g)];
    expect(buttons.length).toBeGreaterThan(10);
    for (const [tag] of buttons) expect(tag).toContain("aria-label=");
  });

  it("marks the current area and speaks the context use", () => {
    expect(html.match(/aria-current="page"/g)).toHaveLength(1);
    expect(html).toContain('aria-label="Contexto: 25% usado"');
  });

  it("accepts two sessions with the same title", () => {
    const entries = [
      { id: "a", label: "Nova sessão" },
      { id: "b", label: "Nova sessão" },
    ];
    expect(() => render(Sidebar, { props: { recent: entries } })).not.toThrow();
  });

  it("draws no empty button without a model or a mode", () => {
    expect(render(Composer).body).not.toMatch(/class="select[^"]*"[^>]*>(\s|<!--[^>]*-->)*<\/button>/);
    expect(render(Composer).body.match(/class="select"/g)).toHaveLength(1);
  });

  it("details the context window in numbers", () => {
    const body = render(ContextDetails, { props: { used: 8192, total: 32768 } }).body;
    const text = body.replace(/<!--[^>]*-->|<[^>]*>/g, "");
    expect(text).toContain("Janela de contexto");
    expect(text).toContain("8.192 de 32.768 tokens");
    expect(text).toContain("25%");
    expect(body).toContain('role="progressbar"');
    expect(body).toContain('aria-valuenow="25"');
  });

  it("never reports more than a full or an unknown window", () => {
    expect(percent(40000, 32768)).toBe(100);
    expect(percent(0, 0)).toBe(0);
  });

  it("highlights only the session the user is in", () => {
    const recent = [{ id: "a", label: "Teste" }];
    const marked = (body: string) =>
      [...body.matchAll(/<button[^>]*aria-current="true"[^>]*>(.*?)<\/button>/gs)].map((m) =>
        m[1].replace(/<[^>]*>/g, "").trim(),
      );
    expect(marked(render(Sidebar, { props: { recent } }).body)).toEqual(["Nova sessão"]);
    expect(marked(render(Sidebar, { props: { recent, current: "a" } }).body)).toEqual(["Teste"]);
  });

  it("draws no system window buttons", () => {
    expect(html).not.toContain("window-dot");
  });

  it("speaks English when asked", () => {
    const en = render(Composer, { props: { lang: "en" } }).body;
    expect(en).toContain("Describe a task or ask a question");
  });
});
