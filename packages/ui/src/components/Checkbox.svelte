<script lang="ts">
  import { Checkbox } from "bits-ui";
  import Icon from "./Icon.svelte";

  let {
    label,
    checked = $bindable(false),
    disabled = false,
  }: { label: string; checked?: boolean; disabled?: boolean } = $props();
  const id = $props.id();
</script>

<div class="choice">
  <Checkbox.Root {id} class="checkbox" bind:checked {disabled}>
    {#snippet children({ checked })}
      {#if checked}<Icon name="check" size="sm" />{/if}
    {/snippet}
  </Checkbox.Root>
  <label for={id}>{label}</label>
</div>
