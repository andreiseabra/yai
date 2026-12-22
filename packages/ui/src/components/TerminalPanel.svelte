<!-- Output only: an interactive terminal (xterm.js) comes with the app. -->
<script lang="ts">
  import { type Lang, messages } from "../i18n";

  let { output, lang = "pt-BR" }: { output: string; lang?: Lang } = $props();
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex (it scrolls) -->
<pre class="code terminal" role="log" aria-label={messages[lang].terminal} tabindex="0">{output}</pre>
