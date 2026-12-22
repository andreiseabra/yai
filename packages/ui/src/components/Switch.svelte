<script lang="ts">
  import { Switch } from "bits-ui";

  let {
    label,
    checked = $bindable(false),
    disabled = false,
  }: { label: string; checked?: boolean; disabled?: boolean } = $props();
  const id = $props.id();
</script>

<div class="choice">
  <Switch.Root {id} class="switch" bind:checked {disabled}>
    <Switch.Thumb class="switch-thumb" />
  </Switch.Root>
  <label for={id}>{label}</label>
</div>
