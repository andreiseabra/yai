<!-- Announced politely; an error interrupts. Keep it mounted and set `message`: a live
  region that appears with its text is often not announced. -->
<script lang="ts">
  let { message, tone = "info" }: { message: string; tone?: "info" | "success" | "danger" } =
    $props();
</script>

<div role="status">
  {#if message && tone !== "danger"}<div class="toast toast-{tone}">{message}</div>{/if}
</div>
<div role="alert">
  {#if message && tone === "danger"}<div class="toast toast-danger">{message}</div>{/if}
</div>
