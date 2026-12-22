import { render } from "svelte/server";
import { describe, expect, it } from "vitest";
import StatusBar from "../src/components/StatusBar.svelte";
import TabBar from "../src/components/TabBar.svelte";
import TreeView from "../src/components/TreeView.svelte";
import SplitPane from "../src/components/SplitPane.svelte";
import { createRawSnippet } from "svelte";
import { clampShare } from "../src/split";

const text = (html: string) => html.replace(/<!--[^>]*-->|<[^>]*>/g, "");
const pane = createRawSnippet(() => ({ render: () => "<p>a</p>" }));

describe("structure", () => {
  it("nests a folder's files inside it and marks the open one", () => {
    const nodes = [{ id: "src", name: "src", children: [{ id: "src/a.rs", name: "a.rs" }] }];
    const body = render(TreeView, { props: { nodes, current: "src/a.rs", open: ["src"] } }).body;
    expect(body).toContain("<details");
    expect(body).toMatch(/aria-current="true"(?:(?!<\/button>)[\s\S])*a\.rs/);
  });

  it("names each close button after its file and says which is unsaved", () => {
    const tabs = [{ id: "1", name: "a.rs", unsaved: true }];
    const body = render(TabBar, { props: { tabs, current: "1" } }).body;
    expect(body).toContain('aria-label="Fechar a.rs"');
    expect(text(body)).toContain("não salvo");
  });

  it("lists the status items", () => {
    expect(text(render(StatusBar, { props: { items: ["Rust", "UTF-8"] } }).body)).toContain("UTF-8");
  });

  it("keeps both panes usable and reports the split", () => {
    expect(clampShare(1)).toBe(20);
    expect(clampShare(99)).toBe(80);
    expect(clampShare(Number.NaN)).toBe(50);
    const body = render(SplitPane, { props: { first: pane, second: pane, share: 30 } }).body;
    expect(body).toContain('role="separator"');
    expect(body).toContain('aria-valuenow="30"');
  });
});
