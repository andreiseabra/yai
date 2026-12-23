<script lang="ts">
  import { ContextMenu, DropdownMenu } from "bits-ui";
  import { tick } from "svelte";
  import { recall, remember } from "../remember";
  import { type Lang, messages, unavailable } from "../i18n";
  import { type Entry, grouped, type SessionAction } from "../sessions";
  import Icon from "./Icon.svelte";
  import IconButton from "./IconButton.svelte";
  import SessionItems from "./SessionItems.svelte";

  let {
    pinned = [],
    recent = [],
    current,
    lang = "pt-BR",
    soon = false,
    onnew,
    onselect,
    onaction,
    locked = false,
    busy = false,
    onsearch,
    collapsed = false,
    oncollapse,
  }: {
    onsearch?: () => void;
    /** Only the button that brings the list back. */
    collapsed?: boolean;
    oncollapse?: () => void;
    pinned?: Entry[];
    recent?: Entry[];
    /** The open session's id; without one the user is in a new session. */
    current?: string;
    lang?: Lang;
    soon?: boolean;
    onnew?: () => void;
    onselect?: (id: string) => void;
    /** Without it the rows have no menu. */
    onaction?: (entry: Entry, action: SessionAction) => void;
    /** Changing sessions would stop the turn running. */
    locked?: boolean;
    /** The open session has a turn going. */
    busy?: boolean;
  } = $props();
  const t = $derived(messages[lang]);
  const name = $derived((label: string) => (soon ? unavailable(lang, label) : label));

  const KEY = "yai.folders.closed";
  let closed = $state.raw<string[]>(recall(KEY, []));
  function toggle(path: string) {
    closed = closed.includes(path) ? closed.filter((other) => other !== path) : [...closed, path];
    remember(KEY, closed);
  }

  let root = $state<HTMLElement>();
  /** The button that had the focus goes away: the one in its place takes it. */
  async function collapse() {
    oncollapse?.();
    await tick();
    root?.querySelector<HTMLElement>(".sidebar-toggle")?.focus();
  }
</script>

{#snippet row(entry: Entry, nested: boolean)}
  <button
    class={["nav-item", nested && "nav-item-nested"]}
    type="button"
    aria-current={entry.id === current ? "true" : undefined}
    disabled={locked && entry.id !== current}
    onclick={() => onselect?.(entry.id)}
  >
    <span>{entry.label}</span>
  </button>
{/snippet}

<aside class={["sidebar", collapsed && "sidebar-collapsed"]} bind:this={root}>
{#if collapsed}
  <span class="sidebar-toggle-slot">
    <button class="icon-button sidebar-toggle" type="button" aria-label={t.expandSidebar} title={t.expandSidebar} onclick={collapse}>
      <Icon name="panel-left" />
    </button>
  </span>
{:else}
  <div class="sidebar-head">
    <span class="brand">Yai</span>
    <div class="titlebar-group">
      <IconButton label={onsearch ? t.search : name(t.search)} disabled={soon && !onsearch} icon="search" onclick={onsearch} />
      <button
        class="icon-button sidebar-toggle"
        type="button"
        aria-label={oncollapse ? t.collapseSidebar : name(t.collapseSidebar)}
        title={oncollapse ? t.collapseSidebar : name(t.collapseSidebar)}
        disabled={soon && !oncollapse}
        onclick={collapse}
      >
        <Icon name="panel-left" />
      </button>
    </div>
  </div>
  <button
    class="nav-item nav-item-new"
    type="button"
    disabled={onnew ? locked : soon}
    title={soon && !onnew ? name(t.newSession) : undefined}
    onclick={onnew}
    aria-current={current === undefined ? "true" : undefined}
  >
    <Icon name="square-pen" /><span>{t.newSession}</span>
  </button>
  {#each [[t.pinned, pinned], [t.recent, recent]] as const as [label, entries] (label)}
    <div class="nav-section">
      <h2 class="nav-label">{label}</h2>
      {#each grouped(entries) as group (group.path || group.entries[0]!.id)}
        {#if group.path}
          <h3>
            <button
              class="nav-folder"
              type="button"
              title={group.path}
              aria-expanded={!closed.includes(group.path)}
              onclick={() => toggle(group.path)}
            >
              <Icon name={closed.includes(group.path) ? "folder" : "folder-open"} /><span>{group.name}</span>
            </button>
          </h3>
        {/if}
        {#each closed.includes(group.path) ? [] : group.entries as entry (entry.id)}
          {#if onaction}
            <ContextMenu.Root>
              <ContextMenu.Trigger class="nav-row">
                {@render row(entry, !!group.path)}
                <DropdownMenu.Root>
                  <DropdownMenu.Trigger class="icon-button nav-more" aria-label={t.sessionOptionsOf.replace("{name}", () => entry.label)}>
                    <Icon name="ellipsis" />
                  </DropdownMenu.Trigger>
                  <SessionItems kind="dropdown" {entry} {lang} {locked} running={busy && entry.id === current} onaction={(action) => onaction(entry, action)} />
                </DropdownMenu.Root>
              </ContextMenu.Trigger>
              <SessionItems kind="context" {entry} {lang} {locked} running={busy && entry.id === current} onaction={(action) => onaction(entry, action)} />
            </ContextMenu.Root>
          {:else}
            {@render row(entry, !!group.path)}
          {/if}
        {/each}
      {/each}
    </div>
  {/each}
{/if}
</aside>
