<!-- The first-run guide: the machine, a model, what it takes to run it, and a short tour. Every
  download starts with a click here, after its size and license are shown. -->
<script lang="ts">
  import logo from "../../../../assets/brand/yai-logo.svg";
  import { visible } from "../approval";
  import { type Lang, messages } from "../i18n";
  import { working } from "../models/controller.svelte";
  import { bytes } from "../models/format";
  import { type Onboarding, steps } from "../onboarding/controller.svelte";
  import type { ModelInfo } from "../protocol";
  import Button from "./Button.svelte";
  import Progress from "./Progress.svelte";
  import RadioGroup from "./RadioGroup.svelte";
  import Select from "./Select.svelte";
  import Spinner from "./Spinner.svelte";

  let {
    onboarding,
    lang = "pt-BR",
    onlanguage,
    onfinish,
  }: {
    onboarding: Onboarding;
    lang?: Lang;
    onlanguage?: (lang: Lang) => void;
    onfinish?: () => void;
  } = $props();
  const t = $derived(messages[lang]);
  const models = $derived(onboarding.models);
  const all = $derived(models.overview);
  const download = $derived(all?.download);
  const offered = $derived(all?.models.filter((model) => model.download_bytes !== null || model.installed) ?? []);
  const model = $derived(
    offered.find((one) => one.id === onboarding.chosen) ??
      offered.find((one) => one.id === all?.current) ??
      offered.find((one) => one.recommended),
  );
  const fill = (text: string, values: Record<string, string>) =>
    text.replace(/\{(\w+)\}/g, (whole, key: string) => values[key] ?? whole);
  const size = (value: number | null) => (value === null ? "" : bytes(value, lang));

  function option(one: ModelInfo): string {
    return [
      visible(one.name),
      size(one.disk_bytes ?? one.download_bytes),
      visible(one.license),
      one.recommended && t.optionRecommended,
      one.installed && t.optionInstalled,
      !one.fits && t.optionTooBig,
    ]
      .filter(Boolean)
      .join(" · ");
  }

  $effect(() => void models.refresh());
  const following = $derived(!models.overview || working(models.overview));
  $effect(() => {
    if (!following) return;
    const timer = setInterval(() => void models.refresh(), 1000);
    return () => clearInterval(timer);
  });

  const progress = (name: string) =>
    fill(t.downloading, { name, done: size(download?.received ?? 0), total: size(download?.total ?? 0) });

  function finish() {
    onfinish?.();
    void onboarding.finish();
  }
</script>

{#snippet transfer(id: string, name: string, start: () => void)}
  {#if download?.id === id && download.running}
    <p class="muted">{progress(name)}</p>
    <Progress label={progress(name)} value={(download.received / Math.max(1, download.total)) * 100} />
    <div class="row"><Button onclick={() => void models.cancel()}>{t.cancel}</Button></div>
  {:else}
    {#if download?.id === id && download.cancelled}
      <p class="muted">{t.downloadCancelled}</p>
    {:else if download?.id === id && download.error}
      <p class="notice-error" role="alert">{fill(t.downloadFailed, { error: visible(download.error) })}</p>
    {/if}
    <div class="row">
      <Button variant="primary" disabled={models.asking || !!download?.running} onclick={start}>{t.download}</Button>
    </div>
  {/if}
{/snippet}

<section class="settings" aria-label={t.guide}>
  <p class="muted">
    {fill(t.step, { current: String(steps.indexOf(onboarding.step) + 1), total: String(steps.length) })}
  </p>

  {#if onboarding.step === "welcome"}
    <img class="guide-logo" src={logo} alt="" />
    <h2 class="greeting">{t.welcomeTitle}</h2>
    <p>{t.welcomeText}</p>
    {#if onlanguage}
      <div class="row">
        <Select
          label={t.language}
          options={[
            { value: "pt-BR", label: "Português (Brasil)" },
            { value: "en", label: "English" },
          ]}
          bind:value={() => lang, (chosen) => onlanguage(chosen as Lang)}
        />
      </div>
    {/if}
  {:else if onboarding.step === "tour"}
    <h2 class="card-title">{t.tourTitle}</h2>
    {#each [t.tourChat, t.tourModes, t.tourPanel, t.tourSettings] as text (text)}
      <div class="card"><p>{text}</p></div>
    {/each}
  {:else if !all}
    <Spinner label={t.serverStarting} />
    {#if models.error}<p class="notice-error" role="alert">{visible(models.error.message)}</p>{/if}
  {:else if onboarding.step === "machine"}
    <h2 class="card-title">{t.machineTitle}</h2>
    <dl class="details">
      <dt>{t.machineCpu}</dt>
      <dd>{visible(all.machine.cpu)}</dd>
      <dt>{t.machineCores}</dt>
      <dd>{all.machine.cores}</dd>
      <dt>{t.machineRam}</dt>
      <dd>{new Intl.NumberFormat(lang, { maximumFractionDigits: 1 }).format(all.machine.ram_bytes / 2 ** 30)} GiB</dd>
      <dt>{t.machineGpu}</dt>
      <dd>
        {all.machine.gpus.map(visible).join(", ") || t.machineNoGpu}
        {all.machine.unified_memory ? t.machineShared : ""}
      </dd>
    </dl>
    <p class="muted">{fill(t.machineProfile, { profile: all.profile })}</p>
    <h3 class="card-title">{t.chooseModel}</h3>
    <RadioGroup
      label={t.chooseModel}
      options={offered.map((one) => ({ value: one.id, label: option(one) }))}
      bind:value={() => model?.id ?? "", (id) => (onboarding.chosen = id)}
    />
  {:else}
    <h2 class="card-title">{t.downloadStep}</h2>
    {#if models.error}<p class="notice-error" role="alert">{visible(models.error.message)}</p>{/if}
    {#if !all.runtime.installed}
      <div class="card">
        {#if all.runtime.download_bytes === null}
          <p class="notice-error">{t.runtimeMissing}</p>
        {:else}
          <h3 class="card-title">{fill(t.runtimeName, { version: all.runtime.version ?? "" })}</h3>
          <p class="muted">{fill(t.runtimeText, { size: size(all.runtime.download_bytes) })}</p>
          {@render transfer("llama.cpp", "llama.cpp", () => void models.installRuntime())}
        {/if}
      </div>
    {/if}
    {#if model}
      <div class="card">
        <h3 class="card-title">{visible(model.name)}</h3>
        <p class="muted">{fill(t.basedOn, { model: visible(model.base_model), license: visible(model.license) })}</p>
        {#if !model.installed}
          <p class="muted">
            {fill(t.downloadText, { size: size(model.download_bytes), repo: model.repo ?? "", license: model.license })}
          </p>
          {@render transfer(model.id, visible(model.name), () => void models.pull(model.id))}
        {:else if all.task}
          <p class="muted" role="status">{t.modelLoading}</p>
        {:else if all.current === model.id}
          <p role="status">{fill(t.modelReady, { name: visible(model.name) })}</p>
        {:else if all.runtime.installed}
          {#if all.error}<p class="notice-error">{visible(all.error)}</p>{/if}
          <div class="row">
            <Button variant="primary" disabled={models.asking} onclick={() => void models.use(model.id)}>
              {t.useModel}
            </Button>
          </div>
        {:else}
          <p class="muted">{t.downloadFirst}</p>
        {/if}
      </div>
    {/if}
  {/if}

  <div class="row">
    {#if onboarding.step !== "welcome"}
      <Button onclick={() => onboarding.back()}>{t.back}</Button>
    {/if}
    {#if onboarding.step === "tour"}
      <Button variant="primary" onclick={finish}>{t.finishGuide}</Button>
    {:else}
      <Button variant="primary" onclick={() => onboarding.next()}>{t.continueStep}</Button>
      <Button variant="ghost" onclick={finish}>{t.skipGuide}</Button>
    {/if}
  </div>
</section>
