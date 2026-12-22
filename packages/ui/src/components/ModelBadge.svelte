<!-- `name` is the display name; the real id belongs to the details screen. -->
<script lang="ts">
  import { type Lang, messages } from "../i18n";

  let { name, speed, lang = "pt-BR" }: { name: string; speed?: number; lang?: Lang } = $props();
  const format = $derived(new Intl.NumberFormat(lang, { maximumFractionDigits: 1 }));
</script>

<span class="badge badge-neutral">
  {name}{#if speed !== undefined}
    · {messages[lang].speed.replace("{value}", format.format(speed))}{/if}
</span>
