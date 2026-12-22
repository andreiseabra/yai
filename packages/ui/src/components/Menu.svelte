<script lang="ts">
  import { DropdownMenu } from "bits-ui";

  let {
    label,
    items,
    onselect,
  }: {
    label: string;
    items: { value: string; label: string; disabled?: boolean }[];
    onselect?: (value: string) => void;
  } = $props();
</script>

<DropdownMenu.Root>
  <DropdownMenu.Trigger class="button button-secondary">{label}</DropdownMenu.Trigger>
  <DropdownMenu.Portal>
    <DropdownMenu.Content class="menu" sideOffset={4} align="start">
      {#each items as item (item.value)}
        <DropdownMenu.Item
          class="menu-item"
          disabled={item.disabled}
          onSelect={() => onselect?.(item.value)}
        >
          {item.label}
        </DropdownMenu.Item>
      {/each}
    </DropdownMenu.Content>
  </DropdownMenu.Portal>
</DropdownMenu.Root>
