<script lang="ts">
  import { visible } from "../approval";
  import { type Lang, messages } from "../i18n";
  import { type Models, working } from "../models/controller.svelte";
  import { bytes } from "../models/format";
  import type { ModelCalibration, ModelDownload, ModelInfo, ModelTier } from "../protocol";
  import Badge from "./Badge.svelte";
  import Button from "./Button.svelte";
  import Dialog from "./Dialog.svelte";
  import Progress from "./Progress.svelte";
  import Spinner from "./Spinner.svelte";

  let { models, lang = "pt-BR" }: { models: Models; lang?: Lang } = $props();
  const t = $derived(messages[lang]);
  const all = $derived(models.overview);
  const download = $derived(all?.download);
  const busy = $derived(models.asking || !!all?.task);
  const number = $derived(new Intl.NumberFormat(lang, { maximumFractionDigits: 1 }));
  const size = (value: number | null) => (value === null ? "" : bytes(value, lang));
  const tiers = $derived<Record<ModelTier, string>>({
    fast: t.tierFast,
    standard: t.tierStandard,
    deep: t.tierDeep,
  });
  const fill = (text: string, values: Record<string, string>) =>
    text.replace(/\{(\w+)\}/g, (whole, key: string) => values[key] ?? whole);
  const named = (id: string) => all?.models.find((model) => model.id === id)?.name ?? id;

  let open = $state(false);
  let asked = $state<{ what: "download" | "calibrate" | "details"; model: ModelInfo }>();
  function ask(what: "download" | "calibrate" | "details", model: ModelInfo) {
    asked = { what, model };
    open = true;
  }

  // Loading and downloading are followed; the timer stops with the screen.
  $effect(() => void models.refresh());
  // Also until the first answer: the server may still be starting.
  const following = $derived(!models.overview || working(models.overview));
  $effect(() => {
    if (!following) return;
    const timer = setInterval(() => void models.refresh(), 1000);
    return () => clearInterval(timer);
  });

  const progress = (model: ModelInfo, download: ModelDownload) =>
    fill(t.downloading, { name: visible(model.name), done: size(download.received), total: size(download.total) });

  function calibrated(done: ModelCalibration): string {
    const settings = [done.threads && `${done.threads} threads`, done.n_cpu_moe && `n-cpu-moe ${done.n_cpu_moe}`];
    return fill(t.calibrated, {
      speed: number.format(done.tokens_per_second ?? 0),
      usual: number.format(done.default_speed ?? 0),
      load: number.format(done.load_seconds ?? 0),
      first: number.format(done.first_token_seconds ?? 0),
      settings: settings.filter(Boolean).join(", ") || t.calibrationDefault,
    });
  }

  function details(model: ModelInfo): [string, string][] {
    const rows: [string, string | null][] = [
      [t.detailId, model.id],
      [t.detailRepo, model.repo && `huggingface.co/${model.repo}`],
      [t.detailRevision, model.revision],
      [t.detailFiles, model.files.join("\n") || null],
      [t.detailDownload, size(model.download_bytes) || null],
      [t.detailDisk, size(model.disk_bytes) || null],
      [t.detailMemory, model.memory_gb === null ? null : `${number.format(model.memory_gb)} GiB`],
      [t.detailContext, model.context?.toString() ?? null],
      [t.detailChecked, model.license_checked || null],
    ];
    return rows.flatMap(([label, value]) => (value ? [[label, visible(value)]] : []));
  }
</script>

{#if !all}
  <Spinner label={t.settings} />
{:else}
  <div class="settings">
    <p class="muted">{fill(t.machineProfile, { profile: all.profile })}</p>
    <div role="status">
      {#if all.task}
        <p>{all.task === "calibrating" ? t.modelCalibrating : t.modelLoading}</p>
      {/if}
    </div>
    {#if all.error}<p class="notice-error">{visible(all.error)}</p>{/if}
    {#each all.models as model (model.id)}
      <div class="card">
        <div class="card-head">
          <h3 class="card-title grow">{visible(model.name)}</h3>
          {#if model.id === all.current}<Badge label={t.modelInUse} tone="success" />{/if}
          {#if model.installed}<Badge label={t.modelInstalled} />{/if}
          {#if model.recommended}<Badge label={t.modelRecommended} />{/if}
          {#each model.tiers as tier (tier)}<Badge label={tiers[tier]} />{/each}
        </div>
        <p class="muted">
          {size(model.disk_bytes ?? model.download_bytes)} · {visible(model.license)}
        </p>
        {#if download?.id === model.id && download.running}
          <p class="muted">{progress(model, download)}</p>
          <Progress label={progress(model, download)} value={(download.received / Math.max(1, download.total)) * 100} />
        {:else if download?.id === model.id && download.cancelled}
          <p class="muted">{t.downloadCancelled}</p>
        {:else if download?.id === model.id && download.error}
          <p class="notice-error">{fill(t.downloadFailed, { error: visible(download.error) })}</p>
        {/if}
        {#if all.calibration?.id === model.id}
          {#if all.calibration.error}
            <p class="notice-error">{fill(t.calibrationFailed, { error: visible(all.calibration.error) })}</p>
          {:else}
            <p class="muted">{calibrated(all.calibration)}</p>
          {/if}
        {/if}
        <div class="row">
          {#if download?.id === model.id && download.running}
            <Button onclick={() => void models.cancel()}>{t.cancel}</Button>
          {:else if !model.installed && model.download_bytes !== null}
            <Button disabled={models.asking || !!download?.running} onclick={() => ask("download", model)}>
              {t.download}
            </Button>
          {/if}
          {#if model.installed}
            <Button variant="primary" disabled={busy || model.id === all.current} onclick={() => void models.use(model.id)}>
              {t.useModel}
            </Button>
            <Button disabled={busy} onclick={() => ask("calibrate", model)}>{t.calibrate}</Button>
          {/if}
          <Button variant="ghost" onclick={() => ask("details", model)}>{t.details}</Button>
        </div>
      </div>
    {/each}
  </div>
{/if}

{#if asked}
  {#if asked.what === "details"}
    <Dialog bind:open title={visible(asked.model.name)} close={t.close} focusClose
      description={fill(t.basedOn, { model: visible(asked.model.base_model), license: visible(asked.model.license) })}>
      <dl class="details">
        {#each details(asked.model) as [label, value] (label)}
          <dt>{label}</dt>
          <dd>{value}</dd>
        {/each}
      </dl>
    </Dialog>
  {:else}
    <Dialog bind:open close={t.cancel} focusClose
      title={fill(asked.what === "download" ? t.downloadTitle : t.calibrateTitle, { name: visible(named(asked.model.id)) })}
      description={asked.what === "download"
        ? fill(t.downloadText, { size: size(asked.model.download_bytes), repo: asked.model.repo ?? "", license: asked.model.license })
        : t.calibrateText}>
      {#snippet actions()}
        <Button
          variant="primary"
          onclick={() => {
            open = false;
            void (asked!.what === "download" ? models.pull(asked!.model.id) : models.bench(asked!.model.id));
          }}
        >
          {asked!.what === "download" ? t.download : t.calibrate}
        </Button>
      {/snippet}
    </Dialog>
  {/if}
{/if}
