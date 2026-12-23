<!-- The model in use and the others: an installed one is taken; the rest are downloaded
  after a yes to their size, source and licence. Names are display names. -->
<script lang="ts">
  import { DropdownMenu } from "bits-ui";
  import "../input";
  import { visible } from "../approval";
  import { type Lang, messages } from "../i18n";
  import { type Models, working } from "../models/controller.svelte";
  import { bytes } from "../models/format";
  import type { ModelDownload, ModelInfo } from "../protocol";
  import Button from "./Button.svelte";
  import Dialog from "./Dialog.svelte";
  import Icon from "./Icon.svelte";
  import Spinner from "./Spinner.svelte";

  let {
    name,
    models,
    lang = "pt-BR",
    open = $bindable(false),
  }: { name: string; models: Models; lang?: Lang; open?: boolean } = $props();
  const t = $derived(messages[lang]);
  const all = $derived(models.overview);
  const offered = $derived(all?.models.filter((model) => model.installed || model.download_bytes !== null) ?? []);
  const download = $derived(all?.download);
  const busy = $derived(models.asking || !!all?.task);
  const fill = (text: string, values: Record<string, string>) =>
    text.replace(/\{(\w+)\}/g, (whole, key: string) => values[key] ?? whole);
  const problem = $derived.by(() => {
    if (models.error) {
      const known: Record<string, string> = { busy: t.errorBusy, unavailable: t.errorUnavailable };
      return known[models.error.code] ?? visible(models.error.message);
    }
    if (download?.error) return fill(t.downloadFailed, { error: visible(download.error) });
    return all?.error ? visible(all.error) : undefined;
  });

  let asked = $state.raw<ModelInfo>();
  let asking = $state(false);
  function ask(model: ModelInfo) {
    asked = model;
    asking = true;
  }
  function accept() {
    asking = false;
    void models.pull(asked!.id);
    // Back to the list, where the progress shows.
    setTimeout(() => (open = true));
  }

  $effect(() => {
    if (open) void models.refresh();
  });
  // Followed only while the list is on screen.
  const following = $derived(open && (!all || working(all)));
  $effect(() => {
    if (!following) return;
    const timer = setInterval(() => void models.refresh(), 1000);
    return () => clearInterval(timer);
  });

  const share = ({ received, total }: ModelDownload) => Math.min(100, Math.round((received / Math.max(1, total)) * 100));
</script>

<DropdownMenu.Root bind:open>
  <DropdownMenu.Trigger class="select" aria-label="{t.models}: {name}">
    {name}<Icon name="chevron-down" size="sm" />
  </DropdownMenu.Trigger>
  <DropdownMenu.Portal>
    <DropdownMenu.Content class="menu" side="top" align="end" sideOffset={8}>
      {#if !all && !models.error}<Spinner label={t.models} />{/if}
      {#each offered as model (model.id)}
        {#if model.installed}
          <DropdownMenu.CheckboxItem
            class="menu-item"
            checked={model.id === all?.current}
            disabled={busy && model.id !== all?.current}
            onSelect={() => {
              if (model.id !== all?.current) void models.use(model.id);
            }}
          >
            {#snippet children({ checked })}
              {visible(model.name)}
              {#if checked}<span class="menu-check menu-mark"><Icon name="check" size="sm" /></span>{/if}
            {/snippet}
          </DropdownMenu.CheckboxItem>
        {:else}
          <div class="menu-row">
            <span>{visible(model.name)}</span>
            {#if download?.id === model.id && download.running}
              <span class="push"></span>
              <span
                class="context-ring"
                role="progressbar"
                style="--context-used: {share(download)}%"
                aria-valuemin="0"
                aria-valuemax="100"
                aria-valuenow={share(download)}
                aria-label={fill(t.downloading, { name: visible(model.name), done: bytes(download.received, lang), total: bytes(download.total, lang) })}
              ></span>
              <DropdownMenu.Item
                class="menu-action"
                closeOnSelect={false}
                aria-label={fill(t.cancelDownload, { name: visible(model.name) })}
                onSelect={() => void models.cancel()}
              >
                <Icon name="x" size="sm" />
              </DropdownMenu.Item>
            {:else}
              <DropdownMenu.Item
                class="menu-action"
                disabled={models.asking || !!download?.running}
                aria-label={fill(t.downloadModel, { name: visible(model.name) })}
                onSelect={() => ask(model)}
              >
                <Icon name="download" size="sm" />
              </DropdownMenu.Item>
            {/if}
          </div>
        {/if}
      {/each}
      {#if problem}<p class="notice-error menu-note" role="alert">{problem}</p>{/if}
    </DropdownMenu.Content>
  </DropdownMenu.Portal>
</DropdownMenu.Root>

{#if asked}
  <Dialog
    bind:open={asking}
    close={t.cancel}
    focusClose
    title={fill(t.downloadTitle, { name: visible(asked.name) })}
    description={fill(t.downloadText, {
      size: asked.download_bytes === null ? "" : bytes(asked.download_bytes, lang),
      repo: asked.repo ?? "",
      license: asked.license,
    })}
  >
    {#snippet actions()}
      <Button variant="primary" onclick={accept}>{t.download}</Button>
    {/snippet}
  </Dialog>
{/if}
