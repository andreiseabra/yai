<!-- The frame of the agent's browser (`16` §2.3). The page inside does not use our tokens.
  A button with no handler is disabled. -->
<script lang="ts">
  import type { Snippet } from "svelte";
  import { type Lang, messages } from "../i18n";
  import { isSendKey } from "../submit";

  let {
    url = "",
    size = $bindable("desktop"),
    log = [],
    lang = "pt-BR",
    onback,
    onforward,
    onreload,
    onnavigate,
    children,
  }: {
    url?: string;
    size?: "phone" | "tablet" | "desktop";
    log?: string[];
    lang?: Lang;
    onback?: () => void;
    onforward?: () => void;
    onreload?: () => void;
    onnavigate?: (url: string) => void;
    children?: Snippet;
  } = $props();
  const t = $derived(messages[lang]);
</script>

<section class="browser">
  <div class="row">
    <button class="button button-ghost" type="button" aria-label={t.back} disabled={!onback}
      onclick={onback}>←</button>
    <button class="button button-ghost" type="button" aria-label={t.forward} disabled={!onforward}
      onclick={onforward}>→</button>
    <button class="button button-ghost" type="button" aria-label={t.reload} disabled={!onreload}
      onclick={onreload}>↻</button>
    <input
      class="input grow"
      type="text"
      aria-label={t.address}
      value={url}
      readonly={!onnavigate}
      onkeydown={(event) => isSendKey(event) && onnavigate?.(event.currentTarget.value)}
    />
  </div>
  <div class="row" role="group" aria-label={t.viewport}>
    {#each ["phone", "tablet", "desktop"] as const as option (option)}
      <button class="button button-ghost" type="button" aria-pressed={size === option}
        onclick={() => (size = option)}>{t[option]}</button>
    {/each}
  </div>
  <div class="browser-view browser-{size}">{@render children?.()}</div>
  <details>
    <summary class="muted">{t.console} ({log.length})</summary>
    <pre class="code">{log.join("\n")}</pre>
  </details>
</section>
