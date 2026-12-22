<script lang="ts">
  let { label, tone = "neutral" }: { label: string; tone?: "neutral" | "success" | "danger" } =
    $props();
</script>

<span class="badge badge-{tone}">{label}</span>
