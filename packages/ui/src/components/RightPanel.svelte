<!-- The panel beside the chat. Tabs stay mounted, so switching loses nothing. -->
<script lang="ts">
  import { type Snippet, tick } from "svelte";
  import { type Lang, messages, unavailable } from "../i18n";
  import { pastLimit, SIZES } from "../layout";
  import { closeTab, type Kind, openTab, type Panel } from "../panel";
  import { clampShare } from "../split";
  import Icon from "./Icon.svelte";
  import Menu from "./Menu.svelte";
  import TabBar from "./TabBar.svelte";

  let {
    panel = $bindable(),
    share = $bindable(50),
    lang = "pt-BR",
    content,
    expanded = $bindable(false),
    soon = [],
  }: {
    panel: Panel;
    /** Width, in percent of the window. */
    share?: number;
    lang?: Lang;
    content?: Snippet<[Kind]>;
    /** Dragged over the chat. */
    expanded?: boolean;
    /** Kinds that do not work yet: offered disabled. */
    soon?: Kind[];
  } = $props();
  const t = $derived(messages[lang]);
  const kinds: Kind[] = ["editor", "browser", "terminal"];
  const icon = { editor: "code", browser: "globe", terminal: "terminal" };
  const name = $derived({ editor: t.editor, browser: t.browser, terminal: t.terminal });
  const offered = (kind: Kind) => (soon.includes(kind) ? unavailable(lang, name[kind]) : name[kind]);
  // A second tab of a kind is numbered, so each close button says which it closes.
  const tabs = $derived(
    panel.tabs.map((tab, at) => {
      const before = panel.tabs.slice(0, at).filter((other) => other.kind === tab.kind).length;
      const title = before ? `${name[tab.kind]} ${before + 1}` : name[tab.kind];
      return { id: tab.id, name: title, icon: icon[tab.kind] };
    }),
  );

  let root = $state<HTMLElement>();
  let width = $state(0);
  let view = $state(0);
  // What is on screen: the stylesheet limits the width more tightly than 20 to 80.
  const now = $derived(view && width ? (width / view) * 100 : clampShare(share));

  // The button that had the focus goes away: hand the focus to what replaced it.
  async function open(kind: string) {
    panel = openTab(panel, kind as Kind);
    await tick();
    root?.querySelector<HTMLElement>(".panel-tabs .tabbar-name[aria-current]")?.focus();
  }

  async function close(id: string) {
    panel = closeTab(panel, id);
    await tick();
    if (!panel.tabs.length) root?.querySelector<HTMLElement>(".panel-choices button")?.focus();
  }

  function drag(event: PointerEvent) {
    if (!(event.buttons & 1)) return;
    const asked = window.innerWidth - event.clientX;
    expanded = pastLimit(asked, window.innerWidth);
    if (!expanded) share = clampShare((asked / window.innerWidth) * 100);
  }

  function keydown(event: KeyboardEvent) {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    const wider = event.key === "ArrowLeft";
    // Covering: narrower brings the chat back. Already at the widest: wider covers it.
    if (expanded) {
      expanded = wider;
      return;
    }
    const next = clampShare(now + (wider ? 5 : -5));
    if (wider && pastLimit((next / 100) * view + SIZES.rail, view)) expanded = true;
    else share = next;
  }
</script>

<svelte:window bind:innerWidth={view} />

<aside
  class="right-panel"
  aria-label={t.rightPanel}
  style="--panel: {clampShare(share)}vw"
  bind:this={root}
  bind:offsetWidth={width}
>
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <div
    class="split-handle"
    role="separator"
    tabindex="0"
    aria-orientation="vertical"
    aria-label={t.resize}
    aria-valuemin="20"
    aria-valuemax="80"
    aria-valuenow={Math.round(now)}
    onkeydown={keydown}
    onpointerdown={(event) => {
      // No text selection while dragging, and the drag survives leaving the handle.
      event.preventDefault();
      event.currentTarget.setPointerCapture(event.pointerId);
    }}
    onpointermove={drag}
  ></div>
  <div class="panel-body">
    <div class="panel-tabs">
      <TabBar
        {tabs}
        label={t.panelTabs}
        current={panel.current}
        {lang}
        onselect={(id) => (panel = { ...panel, current: id })}
        onclose={close}
      />
      <Menu
        label={t.newTab}
        icon="plus"
        items={kinds.map((kind) => ({ value: kind, label: offered(kind), disabled: soon.includes(kind) }))}
        onselect={open}
      />
    </div>
    {#each panel.tabs as tab (tab.id)}
      <div class="panel-content" hidden={tab.id !== panel.current}>{@render content?.(tab.kind)}</div>
    {:else}
      <div class="panel-choices">
        {#each kinds as kind (kind)}
          <button
            class="button button-secondary"
            type="button"
            disabled={soon.includes(kind)}
            onclick={() => open(kind)}
          >
            <Icon name={icon[kind]} />{offered(kind)}
          </button>
        {/each}
      </div>
    {/each}
  </div>
</aside>
