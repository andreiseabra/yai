<script lang="ts">
  import logo from "../../../../assets/brand/yai-logo-mono.svg?raw";
  import { type Lang, messages, unavailable } from "../i18n";
  import IconButton from "./IconButton.svelte";

  export type Area = "agent" | "design" | "images" | "threeD" | "settings";

  let {
    current = "agent",
    lang = "pt-BR",
    onselect,
    soon = false,
  }: { current?: Area; lang?: Lang; onselect?: (area: Area) => void; soon?: boolean } = $props();
  const t = $derived(messages[lang]);
  const areas: [Area, string][] = [
    ["design", "palette"],
    ["images", "image"],
    ["threeD", "box"],
    ["settings", "settings"],
  ];
</script>

<nav class="rail" aria-label={t.areas}>
  <IconButton label={t.agent} current={current === "agent"} onclick={() => onselect?.("agent")}>
    <span class="logo" aria-hidden="true">{@html logo}</span>
  </IconButton>
  {#each areas as [area, icon] (area)}
    <IconButton
      label={soon ? unavailable(lang, t[area]) : t[area]}
      disabled={soon}
      {icon}
      size="lg"
      current={current === area}
      onclick={() => onselect?.(area)}
    />
  {/each}
</nav>
