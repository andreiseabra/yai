<!-- Settings: the models of this machine and what the agent did. -->
<script lang="ts">
  import { type Lang, messages } from "../i18n";
  import type { Models } from "../models/controller.svelte";
  import AuditList from "./AuditList.svelte";
  import ModelList from "./ModelList.svelte";
  import Tabs from "./Tabs.svelte";

  let {
    models,
    lang = "pt-BR",
    sessions = [],
    workspace,
    tab = $bindable("models"),
  }: {
    models: Models;
    lang?: Lang;
    sessions?: { id: string; label: string }[];
    /** The folder open in the editor. */
    workspace?: number;
    tab?: string;
  } = $props();
  const t = $derived(messages[lang]);
  const problem = $derived.by(() => {
    const error = models.error;
    if (!error) return undefined;
    const known: Record<string, string> = {
      busy: t.errorBusy,
      unavailable: t.errorUnavailable,
      unknown_action: t.errorUnknownAction,
      nothing_to_undo: t.errorNothingToUndo,
      unknown_workspace: t.errorWorkspace,
    };
    return known[error.code] ?? error.message;
  });
</script>

<div class="settings">
  {#if problem}<p class="notice-error" role="alert">{problem}</p>{/if}
  <Tabs
    label={t.settings}
    tabs={[
      { value: "models", label: t.models },
      { value: "audit", label: t.audit },
    ]}
    bind:value={tab}
  >
    {#snippet panel(value)}
      <!-- Only the one shown: each asks the server when it appears. -->
      {#if value === tab && value === "models"}
        <ModelList {models} {lang} />
      {:else if value === tab}
        <AuditList {models} {lang} {sessions} {workspace} />
      {/if}
    {/snippet}
  </Tabs>
</div>
