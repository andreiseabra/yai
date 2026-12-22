<!-- Open editor files. -->
<script lang="ts">
  import { type Lang, messages } from "../i18n";

  let {
    tabs,
    current,
    lang = "pt-BR",
    onselect,
    onclose,
  }: {
    tabs: { id: string; name: string; unsaved?: boolean }[];
    current?: string;
    lang?: Lang;
    onselect?: (id: string) => void;
    onclose?: (id: string) => void;
  } = $props();
  const t = $derived(messages[lang]);
</script>

<nav class="tabbar" aria-label={t.openFiles}>
  {#each tabs as tab (tab.id)}
    <span class={["tabbar-item", tab.id === current && "tabbar-current"]}>
      <button
        class="tabbar-name"
        type="button"
        aria-current={tab.id === current ? "true" : undefined}
        onclick={() => onselect?.(tab.id)}
      >
        {tab.name}
        {#if tab.unsaved}<span aria-hidden="true">●</span><span class="sr-only">{t.unsaved}</span>{/if}
      </button>
      <button
        class="button button-ghost"
        type="button"
        aria-label={t.closeFile.replace("{name}", () => tab.name)}
        onclick={() => onclose?.(tab.id)}>✕</button
      >
    </span>
  {/each}
</nav>
