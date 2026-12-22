<script lang="ts" module>
  export type Entry = { id: string; label: string; icon?: string; nested?: boolean };
</script>

<script lang="ts">
  import { type Lang, messages } from "../i18n";
  import Icon from "./Icon.svelte";
  import IconButton from "./IconButton.svelte";

  let {
    pinned = [],
    recent = [],
    lang = "pt-BR",
  }: { pinned?: Entry[]; recent?: Entry[]; lang?: Lang } = $props();
  const t = $derived(messages[lang]);
</script>

<aside class="sidebar">
  <div class="sidebar-head">
    <span class="brand">Yai</span>
    <div class="titlebar-group">
      <IconButton label={t.search} icon="search" />
      <IconButton label={t.collapseSidebar} icon="panel-left" />
    </div>
  </div>
  <button class="nav-item nav-item-primary" type="button">
    <Icon name="square-pen" /><span>{t.newSession}</span>
  </button>
  {#each [[t.pinned, pinned], [t.recent, recent]] as const as [label, entries] (label)}
    <div class="nav-section">
      <h2 class="nav-label">{label}</h2>
      {#each entries as entry (entry.id)}
        <button class={["nav-item", entry.nested && "nav-item-nested"]} type="button">
          {#if entry.icon}<Icon name={entry.icon} />{/if}<span>{entry.label}</span>
        </button>
      {/each}
    </div>
  {/each}
</aside>
