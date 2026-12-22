<script lang="ts">
  import { Tooltip } from "bits-ui";

  let { label, tip }: { label: string; tip: string } = $props();
</script>

<Tooltip.Provider>
  <Tooltip.Root>
    <Tooltip.Trigger class="button button-ghost">{label}</Tooltip.Trigger>
    <Tooltip.Portal>
      <Tooltip.Content class="tooltip" sideOffset={8}>{tip}</Tooltip.Content>
    </Tooltip.Portal>
  </Tooltip.Root>
</Tooltip.Provider>
