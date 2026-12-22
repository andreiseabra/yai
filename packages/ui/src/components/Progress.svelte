<script lang="ts">
  let { label, value }: { label: string; value: number } = $props();
  const share = $derived(Math.min(100, Math.max(0, Math.round(value))));
</script>

<div
  class="meter"
  role="progressbar"
  aria-label={label}
  aria-valuemin="0"
  aria-valuemax="100"
  aria-valuenow={share}
>
  <span style="inline-size: {share}%"></span>
</div>
