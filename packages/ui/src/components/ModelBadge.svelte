<!-- `name` is the display name; the real id belongs to the details screen. -->
<script lang="ts">
  import { type Lang, messages } from "../i18n";

  let {
    name,
    speed,
    lang = "pt-BR",
    onclick,
  }: {
    name: string;
    speed?: number;
    lang?: Lang;
    /** Opens the choice of model. */
    onclick?: () => void;
  } = $props();
  const format = $derived(new Intl.NumberFormat(lang, { maximumFractionDigits: 1 }));
</script>

<svelte:element
  this={onclick ? "button" : "span"}
  class="badge badge-neutral"
  type={onclick ? "button" : undefined}
  title={onclick ? messages[lang].models : undefined}
  role={onclick ? "button" : undefined}
  {onclick}
>
  {name}{#if speed !== undefined}
    · {messages[lang].speed.replace("{value}", format.format(speed))}{/if}
</svelte:element>
