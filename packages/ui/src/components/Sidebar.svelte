<script lang="ts" module>
  export type Entry = { id: string; label: string; icon?: string; nested?: boolean };
</script>

<script lang="ts">
  import { type Lang, messages, unavailable } from "../i18n";
  import Icon from "./Icon.svelte";
  import IconButton from "./IconButton.svelte";

  let {
    pinned = [],
    recent = [],
    current,
    lang = "pt-BR",
    soon = false,
    onnew,
    onselect,
    locked = false,
  }: {
    pinned?: Entry[];
    recent?: Entry[];
    /** The open session's id; without one the user is in a new session. */
    current?: string;
    lang?: Lang;
    soon?: boolean;
    onnew?: () => void;
    onselect?: (id: string) => void;
    /** Changing sessions would stop the turn running. */
    locked?: boolean;
  } = $props();
  const t = $derived(messages[lang]);
  const name = $derived((label: string) => (soon ? unavailable(lang, label) : label));
</script>

<aside class="sidebar">
  <div class="sidebar-head">
    <span class="brand">Yai</span>
    <div class="titlebar-group">
      <IconButton label={name(t.search)} disabled={soon} icon="search" />
      <IconButton label={name(t.collapseSidebar)} disabled={soon} icon="panel-left" />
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
      {#each entries as entry (entry.id)}
        <button
          class={["nav-item", entry.nested && "nav-item-nested"]}
          type="button"
          aria-current={entry.id === current ? "true" : undefined}
          disabled={locked && entry.id !== current}
          onclick={() => onselect?.(entry.id)}
        >
          {#if entry.icon}<Icon name={entry.icon} />{/if}<span>{entry.label}</span>
        </button>
      {/each}
    </div>
  {/each}
</aside>
