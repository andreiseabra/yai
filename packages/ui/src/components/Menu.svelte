<script lang="ts">
  import { DropdownMenu } from "bits-ui";
  import Icon from "./Icon.svelte";

  let {
    label,
    icon,
    items,
    onselect,
  }: {
    label: string;
    /** Shows the icon alone; the label stays as its name. */
    icon?: string;
    items: { value: string; label: string; disabled?: boolean }[];
    onselect?: (value: string) => void;
  } = $props();
</script>

<DropdownMenu.Root>
  <DropdownMenu.Trigger
    class={icon ? "icon-button" : "button button-secondary"}
    aria-label={icon ? label : undefined}
  >
    {#if icon}<Icon name={icon} />{:else}{label}{/if}
  </DropdownMenu.Trigger>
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
