<script lang="ts" module>
  // Our own icon files, bundled as text: nothing is fetched at run time.
  const files = import.meta.glob<string>("../../icons/*.svg", {
    query: "?raw",
    import: "default",
    eager: true,
  });
  const icons = Object.fromEntries(
    Object.entries(files).map(([path, svg]) => [path.slice(path.lastIndexOf("/") + 1, -4), svg]),
  );
</script>

<script lang="ts">
  let { name, size = "md" }: { name: string; size?: "sm" | "md" | "lg" } = $props();
</script>

<span class="icon icon-{size}" aria-hidden="true">{@html icons[name]}</span>
