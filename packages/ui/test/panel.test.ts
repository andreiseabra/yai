import { render } from "svelte/server";
import { describe, expect, it } from "vitest";
import Home from "../preview/Home.svelte";
import RightPanel from "../src/components/RightPanel.svelte";
import { closeTab, emptyPanel, openTab } from "../src/panel";

const text = (html: string) => html.replace(/<!--[^>]*-->|<[^>]*>/g, "");

describe("panel tabs", () => {
  it("opens several of a kind, each its own, and shows the newest", () => {
    const two = openTab(openTab(emptyPanel(), "browser"), "browser");
    expect(two.tabs.map((tab) => tab.kind)).toEqual(["browser", "browser"]);
    expect(new Set(two.tabs.map((tab) => tab.id)).size).toBe(2);
    expect(two.current).toBe(two.tabs[1]?.id);
  });

  it("moves to the neighbour when the open tab closes, and keeps it otherwise", () => {
    const three = openTab(openTab(openTab(emptyPanel(), "editor"), "browser"), "terminal");
    const [a, b, c] = three.tabs.map((tab) => tab.id) as [string, string, string];
    expect(closeTab(three, c).current).toBe(b);
    expect(closeTab(three, a).current).toBe(c);
    expect(closeTab(closeTab(closeTab(three, a), b), c).current).toBeUndefined();
  });

  it("never reuses the id of a closed tab", () => {
    const one = openTab(emptyPanel(), "editor");
    const again = openTab(closeTab(one, one.current ?? ""), "editor");
    expect(again.current).not.toBe(one.current);
  });
});

describe("right panel", () => {
  it("offers what can be opened while it has no tab", () => {
    const body = text(render(RightPanel, { props: { panel: emptyPanel() } }).body);
    for (const name of ["Editor", "Navegador", "Terminal"]) expect(body).toContain(name);
  });

  it("keeps every tab's content alive and shows only the current one", () => {
    const panel = openTab(openTab(emptyPanel(), "editor"), "terminal");
    const body = render(RightPanel, { props: { panel } }).body;
    expect(body.match(/class="panel-content"/g)).toHaveLength(2);
    expect(body.match(/class="panel-content"[^>]* hidden/g)).toHaveLength(1);
  });

  it("tells two tabs of a kind apart, and names its own tab list", () => {
    const panel = openTab(openTab(emptyPanel(), "terminal"), "terminal");
    const body = render(RightPanel, { props: { panel } }).body;
    expect(body).toContain('aria-label="Fechar Terminal 2"');
    expect(body).toContain('aria-label="Abas do painel"');
    expect(body).not.toContain("Arquivos abertos");
  });

  it("starts closed: the screen is the chat", () => {
    const body = render(Home).body;
    expect(body).toContain('aria-label="Painel direito"');
    expect(body).not.toContain('class="right-panel');
  });
});
