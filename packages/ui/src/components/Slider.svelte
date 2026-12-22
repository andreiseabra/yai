<script lang="ts">
  import { Slider } from "bits-ui";

  let {
    label,
    value = $bindable(0),
    min = 0,
    max = 100,
    step = 1,
  }: { label: string; value?: number; min?: number; max?: number; step?: number } = $props();
</script>

<Slider.Root type="single" class="slider" bind:value {min} {max} {step}>
  <span class="slider-track"><Slider.Range class="slider-range" /></span>
  <Slider.Thumb index={0} class="slider-thumb" aria-label={label} />
</Slider.Root>
