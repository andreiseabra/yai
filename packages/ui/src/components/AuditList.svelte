<!-- What the agent did: read only, except for undoing, which asks first. -->
<script lang="ts">
  import { visible } from "../approval";
  import { type Lang, messages } from "../i18n";
  import type { Models } from "../models/controller.svelte";
  import Badge from "./Badge.svelte";
  import Button from "./Button.svelte";
  import Checkbox from "./Checkbox.svelte";
  import Dialog from "./Dialog.svelte";
  import Field from "./Field.svelte";
  import Select from "./Select.svelte";

  let {
    models,
    lang = "pt-BR",
    sessions = [],
    workspace,
  }: {
    models: Models;
    lang?: Lang;
    sessions?: { id: string; label: string }[];
    workspace?: number;
  } = $props();
  const t = $derived(messages[lang]);

  // A select has no empty value: "all" stands for no filter.
  let session = $state("all");
  let outcome = $state("all");
  let tool = $state("");
  let here = $state(false);
  let open = $state(false);
  let undoing = $state(0);

  const outcomes = $derived<Record<string, string>>({ ok: t.resultOk, error: t.resultError, denied: t.resultDenied });

  function list() {
    void models.list({
      session: session === "all" ? null : session,
      outcome: outcome === "all" ? null : outcome,
      tool: tool.trim() || null,
      workspace: here && workspace !== undefined ? workspace : null,
      limit: 200,
    });
  }

  $effect(() => void models.list());
</script>

<div class="settings">
  <div class="row">
    <Select
      label={t.filterSession}
      bind:value={session}
      options={[{ value: "all", label: t.allSessions }, ...sessions.map((s) => ({ value: s.id, label: s.label }))]}
    />
    <Select
      label={t.filterResult}
      bind:value={outcome}
      options={[
        { value: "all", label: t.allResults },
        { value: "ok", label: t.resultOk },
        { value: "error", label: t.resultError },
        { value: "denied", label: t.resultDenied },
      ]}
    />
    {#if workspace !== undefined}<Checkbox label={t.onlyFolder} bind:checked={here} />{/if}
  </div>
  <Field label={t.filterTool} bind:value={tool} />
  <div class="row"><Button onclick={list}>{t.applyFilters}</Button></div>
  <div role="status">
    {#if models.restored}
      <p>{t.restored.replace("{files}", () => visible(models.restored?.join(", ") ?? ""))}</p>
    {/if}
  </div>
  {#if models.entries && !models.entries.length}<p class="muted">{t.nothingRecorded}</p>{/if}
  <!-- The newest first. -->
  {#each [...(models.entries ?? [])].reverse() as entry (entry.id)}
    <div class="card">
      <div class="card-head">
        <h3 class="card-title grow">{entry.id} · {visible(entry.tool)}</h3>
        {#if entry.flagged}<Badge label={t.sensitive} tone="danger" />{/if}
        <Badge
          label={entry.outcome === null ? t.resultNone : (outcomes[entry.outcome] ?? entry.outcome)}
          tone={entry.outcome === "ok" ? "success" : entry.outcome === null ? "neutral" : "danger"}
        />
      </div>
      <pre class="code">{visible(entry.subject)}</pre>
      <p class="muted">{entry.at} · {visible(entry.rule)} · {entry.mode} · {entry.session} · {visible(entry.workspace)}</p>
      {#if entry.undoable}
        <div class="row">
          <Button
            onclick={() => {
              undoing = entry.id;
              open = true;
            }}
          >
            {t.undo}
          </Button>
        </div>
      {/if}
    </div>
  {/each}
</div>

<Dialog bind:open focusClose close={t.cancel} description={t.undoText} title={t.undoTitle.replace("{id}", String(undoing))}>
  <Button
    variant="danger"
    onclick={() => {
      open = false;
      void models.undo(undoing);
    }}
  >
    {t.undo}
  </Button>
</Dialog>
