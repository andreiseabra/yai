<!-- A labelled Input, or a Textarea with `multiline`. -->
<script lang="ts">
  let {
    label,
    value = $bindable(""),
    placeholder,
    error,
    multiline = false,
    disabled = false,
  }: {
    label: string;
    value?: string;
    placeholder?: string;
    error?: string;
    multiline?: boolean;
    disabled?: boolean;
  } = $props();
  const id = $props.id();
  const described = $derived(error ? `${id}-error` : undefined);
  const invalid = $derived(error ? "true" : undefined);
</script>

<div class="field">
  <label for={id}>{label}</label>
  {#if multiline}
    <textarea
      class="input"
      rows="3"
      {id}
      {placeholder}
      {disabled}
      aria-invalid={invalid}
      aria-describedby={described}
      bind:value
    ></textarea>
  {:else}
    <input
      class="input"
      type="text"
      {id}
      {placeholder}
      {disabled}
      aria-invalid={invalid}
      aria-describedby={described}
      bind:value
    />
  {/if}
  <!-- Always there, so an error that appears later is announced. -->
  <span class="field-error" id="{id}-error" aria-live="polite">{error}</span>
</div>
