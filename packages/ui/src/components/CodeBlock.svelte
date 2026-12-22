<script lang="ts">
  import { type Lang, messages } from "../i18n";

  let { code, language = "", lang = "pt-BR" }: { code: string; language?: string; lang?: Lang } =
    $props();
  const t = $derived(messages[lang]);
  let outcome = $state<"" | "copied" | "copyFailed">("");

  async function copy() {
    try {
      await navigator.clipboard.writeText(code);
      outcome = "copied";
    } catch {
      outcome = "copyFailed";
    }
    setTimeout(() => (outcome = ""), 2000);
  }
</script>

<figure class="code-block">
  <figcaption class="row">
    <span class="muted grow">{language}</span>
    <span class="muted" role="status">{outcome ? t[outcome] : ""}</span>
    <button class="button button-ghost" type="button" onclick={copy}>{t.copy}</button>
  </figcaption>
  <pre class="code"><code>{code}</code></pre>
</figure>
