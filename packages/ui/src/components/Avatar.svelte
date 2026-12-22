<script lang="ts">
  import { Avatar } from "bits-ui";

  let { name, src }: { name: string; src?: string } = $props();
  const initials = $derived(
    name
      .split(/\s+/)
      .filter(Boolean)
      .slice(0, 2)
      .map((word) => word[0]?.toUpperCase())
      .join(""),
  );
</script>

<Avatar.Root class="avatar" role="img" aria-label={name}>
  {#if src}<Avatar.Image {src} alt="" />{/if}
  <Avatar.Fallback>{initials}</Avatar.Fallback>
</Avatar.Root>
