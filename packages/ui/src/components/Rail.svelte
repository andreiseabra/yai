<script lang="ts">
  import logo from "../../../../assets/brand/yai-logo-mono.svg?raw";
  import { type Lang, messages } from "../i18n";
  import IconButton from "./IconButton.svelte";

  export type Area = "agent" | "design" | "images" | "threeD" | "settings";

  let {
    current = "agent",
    lang = "pt-BR",
    onselect,
  }: { current?: Area; lang?: Lang; onselect?: (area: Area) => void } = $props();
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
      label={t[area]}
      {icon}
      size="lg"
      current={current === area}
      onclick={() => onselect?.(area)}
    />
  {/each}
</nav>
