/** The tabs of the right panel, like a browser's. */
export type Kind = "editor" | "browser" | "terminal";

export type Panel = { tabs: { id: string; kind: Kind }[]; current?: string; opened: number };

export function emptyPanel(): Panel {
  return { tabs: [], opened: 0 };
}

export function openTab(panel: Panel, kind: Kind): Panel {
  // Counting every tab ever opened keeps a new one apart from a closed one.
  const id = `${kind}-${panel.opened + 1}`;
  return { tabs: [...panel.tabs, { id, kind }], current: id, opened: panel.opened + 1 };
}

export function closeTab(panel: Panel, id: string): Panel {
  const at = panel.tabs.findIndex((tab) => tab.id === id);
  const tabs = panel.tabs.filter((tab) => tab.id !== id);
  const current =
    panel.current === id ? tabs[Math.min(at, tabs.length - 1)]?.id : panel.current;
  return { ...panel, tabs, current };
}
