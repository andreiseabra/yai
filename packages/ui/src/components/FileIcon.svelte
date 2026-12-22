<!-- Coloured file and folder icons, shown as images: nothing inside an SVG can run. -->
<script lang="ts" module>
  const files = import.meta.glob<string>("../../icons/files/*.svg", {
    query: "?url",
    import: "default",
    eager: true,
  });
  const icons = Object.fromEntries(
    Object.entries(files).map(([path, url]) => [path.slice(path.lastIndexOf("/") + 1, -4), url]),
  );
</script>

<script lang="ts">
  let { name, kind = "" }: { name: string; kind?: string } = $props();
</script>

<img class="file-icon {kind}" src={icons[name]} alt="" />
