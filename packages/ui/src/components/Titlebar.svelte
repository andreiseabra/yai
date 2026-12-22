<script lang="ts">
  import type { Snippet } from "svelte";
  import { type Lang, messages, unavailable } from "../i18n";
  import IconButton from "./IconButton.svelte";

  let {
    title,
    lang = "pt-BR",
    panel = false,
    onpanel,
    soon = false,
    status,
  }: {
    title: string;
    lang?: Lang;
    panel?: boolean;
    onpanel?: () => void;
    /** Nothing here works yet: shown disabled. */
    soon?: boolean;
    status?: Snippet;
  } = $props();
  const t = $derived(messages[lang]);
  const name = $derived((label: string) => (soon ? unavailable(lang, label) : label));
</script>

<header class="titlebar">
  <div class="titlebar-history">
    <IconButton label={name(t.back)} disabled={soon} icon="arrow-left" />
    <IconButton label={name(t.forward)} disabled={soon} icon="arrow-right" />
  </div>
  <div class="titlebar-main">
    <div class="titlebar-group">
      <h1 class="session-title">{title}</h1>
      <IconButton label={name(t.sessionOptions)} disabled={soon} icon="ellipsis" />
    </div>
    <div class="titlebar-group">
      {@render status?.()}
      <IconButton label={name(t.tasks)} disabled={soon} icon="list-todo" />
      <IconButton label={onpanel ? t.rightPanel : name(t.rightPanel)} disabled={soon && !onpanel} icon="panel-right" pressed={panel} onclick={onpanel} />
    </div>
  </div>
</header>
