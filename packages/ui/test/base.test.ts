import { render } from "svelte/server";
import { describe, expect, it } from "vitest";
import Catalog from "../preview/Catalog.svelte";
import Button from "../src/components/Button.svelte";
import Checkbox from "../src/components/Checkbox.svelte";
import EmptyState from "../src/components/EmptyState.svelte";
import Field from "../src/components/Field.svelte";
import Spinner from "../src/components/Spinner.svelte";
import Toast from "../src/components/Toast.svelte";

const text = (html: string) => html.replace(/<!--[^>]*-->|<[^>]*>/g, "");

describe("base components", () => {
  const html = render(Catalog).body;

  it("shows every component in the catalogue", () => {
    for (const name of [
      "Button", "Input", "Textarea", "Select", "Checkbox", "Radio", "Switch", "Slider",
      "Tabs", "Tooltip", "Popover", "Menu", "Dialog", "Toast", "Badge", "Avatar",
      "Spinner", "Progress", "Skeleton", "EmptyState", "Kbd",
    ]) {
      expect(text(html), name).toContain(name);
    }
    // The titles alone would satisfy the check above: look for the markup too.
    // Portalled content is not rendered here; its trigger is.
    const bare = html.replace(/<h2[\s\S]*?<\/h2>/g, "");
    for (const mark of [
      'class="button', 'class="input', "<textarea", 'class="checkbox', 'class="radio',
      'class="switch', 'class="slider', 'class="tabs-list', 'class="meter', 'class="toast',
      'class="badge', 'class="avatar', 'class="spinner', 'class="skeleton', 'class="empty',
      'class="kbd', "Passe o mouse", "Detalhes", "Abrir diálogo", "Opções",
    ]) {
      expect(bare, mark).toContain(mark);
    }
  });

  it("keeps a toast's live region in place, empty or not", () => {
    expect(render(Toast, { props: { message: "" } }).body).toContain('role="status"');
    const failed = render(Toast, { props: { message: "Falhou", tone: "danger" } }).body;
    const alert = failed.slice(failed.indexOf('role="alert"'));
    expect(text(alert)).toContain("Falhou");
  });

  it("gives each control its role", () => {
    for (const role of ["checkbox", "switch", "radiogroup", "slider", "tablist", "progressbar", "status"]) {
      expect(html, role).toContain(`role="${role}"`);
    }
  });

  it("draws the check mark with an icon, not a font glyph", () => {
    const body = render(Checkbox, { props: { label: "x", checked: true } }).body;
    expect(body).toContain("<svg");
    expect(body).not.toContain("✓");
  });

  it("does not submit a form by accident", () => {
    expect(render(Button).body).toContain('type="button"');
  });

  it("ties a field to its label and its error", () => {
    const body = render(Field, { props: { label: "Nome", error: "Obrigatório" } }).body;
    const id = /<input[^>]* id="([^"]+)"/.exec(body)?.[1];
    expect(body).toContain(`for="${id}"`);
    expect(body).toContain('aria-invalid="true"');
    expect(body).toContain(`aria-describedby="${id}-error"`);
    expect(body).toContain(`id="${id}-error"`);
  });

  it("puts what a spinner waits for inside its live region", () => {
    const body = render(Spinner, { props: { label: "Carregando" } }).body;
    expect(body).toContain('role="status"');
    expect(text(body)).toContain("Carregando");
  });

  it("leaves out an empty state's missing parts", () => {
    expect(render(EmptyState, { props: { title: "Nada aqui" } }).body).not.toContain("<p");
  });
});
