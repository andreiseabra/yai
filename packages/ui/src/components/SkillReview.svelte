<!-- All that a skill brings, read before it is installed. Every text here is from
  someone else: it is only ever text, with what cannot be seen written out. -->
<script lang="ts">
  import { visible } from "../approval";
  import type { Extensions } from "../extensions/controller.svelte";
  import { type Lang, messages } from "../i18n";
  import { bytes } from "../models/format";
  import Badge from "./Badge.svelte";
  import Button from "./Button.svelte";
  import Dialog from "./Dialog.svelte";

  let { ext, lang = "pt-BR" }: { ext: Extensions; lang?: Lang } = $props();
  const t = $derived(messages[lang]);
  const review = $derived(ext.review);
  const unseen = $derived(ext.unseen);
  let confirming = $state(false);
</script>

{#if review}
  <div class="settings">
    <h3 class="card-title">{t.reviewTitle}</h3>
    <p class="muted">{t.nothingRan}</p>
    {#if unseen.length}<p class="notice-error" role="alert">{t.notAllShown}</p>{/if}
    {#each review.problems as problem, at (at)}<p class="notice-error">{visible(problem)}</p>{/each}
    {#each review.skills as skill (skill.name)}
      <div class="card">
        <h4 class="card-title">{visible(skill.name)}</h4>
        {#if skill.replaces_builtin}<p class="notice-error" role="alert">{t.replacesBuiltin}</p>{/if}
        <p>{visible(skill.description)}</p>
        <p class="muted">{t.skillSaysItUses}</p>
        <pre class="code">{skill.allowed_tools === null ? "-" : visible(skill.allowed_tools)}</pre>
        <p class="muted">{t.skillFiles.replace("{count}", String(skill.files.length))}</p>
        {#each skill.files as file (file.path)}
          <details open={file.script || file.path === "SKILL.md"}>
            <summary class="row">
              <span class="code-name grow">{visible(file.path)}</span>
              {#if file.script}<Badge label={t.script} tone="danger" />{/if}
              <span class="muted">{bytes(file.size, lang)}</span>
            </summary>
            {#if file.content === null}
              <p class="notice-error">{t.fileNotShown}</p>
            {:else}
              <pre class="code">{visible(file.content)}</pre>
            {/if}
          </details>
        {/each}
      </div>
    {/each}
    <div class="row">
      <Button
        variant="primary"
        disabled={ext.asking}
        onclick={() => (unseen.length ? (confirming = true) : void ext.install())}
      >
        {t.install}
      </Button>
      <Button onclick={() => void ext.cancel()}>{t.cancel}</Button>
    </div>
  </div>
  <Dialog bind:open={confirming} focusClose close={t.cancel} title={t.unseenTitle} description={t.unseenText}>
    <pre class="code">{unseen.map((path) => visible(path)).join("\n")}</pre>
    <Button
      variant="danger"
      onclick={() => {
        confirming = false;
        void ext.install(true);
      }}
    >
      {t.installAnyway}
    </Button>
  </Dialog>
{/if}
