<script lang="ts">
  import { type Lang, messages } from "../i18n";
  import type { PermissionMode } from "../protocol";
  import Select from "./Select.svelte";

  let {
    mode = $bindable("manual"),
    lang = "pt-BR",
    disabled = false,
  }: { mode?: PermissionMode; lang?: Lang; disabled?: boolean } = $props();
  const t = $derived(messages[lang]);
  const options = $derived([
    { value: "plan", label: t.modePlan },
    { value: "manual", label: t.modeManual },
    { value: "accept_edits", label: t.modeAcceptEdits },
    { value: "auto", label: t.modeAuto },
    { value: "dont_ask", label: t.modeDontAsk },
    { value: "full_access", label: t.modeFullAccess },
  ]);
</script>

<Select label={t.mode} {options} typeahead={false} {disabled} bind:value={() => mode, (next) => (mode = next as PermissionMode)} />
