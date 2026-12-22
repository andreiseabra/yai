<script lang="ts">
  let { label }: { label: string } = $props();
</script>

<span class="spinner" role="status"><span class="sr-only">{label}</span></span>
