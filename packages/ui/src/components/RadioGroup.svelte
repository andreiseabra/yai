<script lang="ts">
  import { RadioGroup } from "bits-ui";

  let {
    label,
    options,
    value = $bindable(""),
  }: { label: string; options: { value: string; label: string }[]; value?: string } = $props();
  const id = $props.id();
</script>

<RadioGroup.Root class="radio-group" aria-label={label} bind:value>
  {#each options as option (option.value)}
    <div class="choice">
      <RadioGroup.Item id="{id}-{option.value}" class="radio" value={option.value} />
      <label for="{id}-{option.value}">{option.label}</label>
    </div>
  {/each}
</RadioGroup.Root>
