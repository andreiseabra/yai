<!-- Open editor files. -->
<script lang="ts">
  import { tick } from "svelte";
  import { fileIcon } from "../fileIcon";
  import { type Lang, messages } from "../i18n";
  import FileIcon from "./FileIcon.svelte";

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
  let bar = $state<HTMLElement>();

  // The open file is never left scrolled out of sight.
  $effect(() => {
    void current;
    bar?.querySelector("[aria-current]")?.scrollIntoView({ block: "nearest", inline: "nearest" });
  });

  /** Closing by keyboard leaves the focus on the file now open, not nowhere. */
  async function close(id: string) {
    onclose?.(id);
    await tick();
    bar?.querySelector<HTMLElement>(".tabbar-name[aria-current]")?.focus();
  }
</script>

<nav class="tabbar" aria-label={t.openFiles} bind:this={bar}>
  {#each tabs as tab (tab.id)}
    <span class={["tabbar-item", tab.id === current && "tabbar-current"]}>
      <button
        class="tabbar-name"
        type="button"
        aria-current={tab.id === current ? "true" : undefined}
        onclick={() => onselect?.(tab.id)}
      >
        <FileIcon name={fileIcon(tab.name)} />{tab.name}
        {#if tab.unsaved}<span aria-hidden="true">●</span><span class="sr-only">{t.unsaved}</span>{/if}
      </button>
      <button
        class="button button-ghost"
        type="button"
        aria-label={t.closeFile.replace("{name}", () => tab.name)}
        onclick={() => close(tab.id)}>✕</button
      >
    </span>
  {/each}
</nav>
