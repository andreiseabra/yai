<script lang="ts">
  import { type Lang, messages } from "../i18n";
  import IconButton from "./IconButton.svelte";

  let {
    title,
    lang = "pt-BR",
    panel = false,
    onpanel,
  }: { title: string; lang?: Lang; panel?: boolean; onpanel?: () => void } = $props();
  const t = $derived(messages[lang]);
</script>

<header class="titlebar">
  <div class="titlebar-history">
    <IconButton label={t.back} icon="arrow-left" />
    <IconButton label={t.forward} icon="arrow-right" />
  </div>
  <div class="titlebar-main">
    <div class="titlebar-group">
      <h1 class="session-title">{title}</h1>
      <IconButton label={t.sessionOptions} icon="ellipsis" />
    </div>
    <div class="titlebar-group">
      <IconButton label={t.tasks} icon="list-todo" />
      <IconButton label={t.rightPanel} icon="panel-right" pressed={panel} onclick={onpanel} />
    </div>
  </div>
</header>
