<!-- A state shown by its colour alone; the words are its name and its tooltip. -->
<script lang="ts">
  let { label, tone = "neutral", detail }: { label: string; tone?: "neutral" | "success" | "danger"; detail?: string } = $props();
</script>

<span class="status-dot" role="status" title={detail ? `${label}: ${detail}` : label}>
  <span class="status-mark status-{tone}" aria-hidden="true"></span><span class="sr-only">{label}</span>
</span>
