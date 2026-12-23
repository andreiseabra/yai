<script lang="ts">
  import { percent } from "../context";
  import { type Lang, messages } from "../i18n";

  let { used, total, lang = "pt-BR" }: { used: number; total: number; lang?: Lang } = $props();
  const t = $derived(messages[lang]);
  const share = $derived(percent(used, total));
  const count = $derived(new Intl.NumberFormat(lang));
</script>

<div class="context-details">
  <p class="details-row">
    <span class="details-title">{t.contextWindow}</span>
    <span class="details-value">{share}%</span>
  </p>
  <div
    class="meter"
    role="progressbar"
    aria-label={t.contextWindow}
    aria-valuemin="0"
    aria-valuemax="100"
    aria-valuenow={share}
  >
    <span style="inline-size: {share}%"></span>
  </div>
  <p class="details-value">
    {t.tokensOf.replace("{used}", count.format(used)).replace("{total}", count.format(total))}
  </p>
</div>
