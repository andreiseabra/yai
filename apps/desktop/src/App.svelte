<script lang="ts">
  import { untrack } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import Home from "../../../packages/ui/preview/Home.svelte";
  import StatusDot from "../../../packages/ui/src/components/StatusDot.svelte";
  import { Editor } from "../../../packages/ui/src/editor/controller.svelte";
  import { Agent } from "../../../packages/ui/src/agent/controller.svelte";
  import { agent as agentIO, markdown } from "./agent";
  import { Models } from "../../../packages/ui/src/models/controller.svelte";
  import { Extensions } from "../../../packages/ui/src/extensions/controller.svelte";
  import { extensions as extensionsIO } from "./extensions";
  import { files } from "./files";
  import { Onboarding } from "../../../packages/ui/src/onboarding/controller.svelte";
  import type { Lang } from "../../../packages/ui/src/i18n";
  import { onboarding as onboardingIO } from "./onboarding";
  import { models as modelsIO } from "./models";
  import { terminal } from "./terminal";
  import { indicator, type ServerStatus } from "./server";
  import { notify } from "../../../packages/ui/src/notices.svelte";

  let server = $state<ServerStatus>({ state: "starting", lang: "pt-BR" });
  const shown = $derived(indicator(server));
  const editor = new Editor(files);
  const unsaved = $derived(editor.dirty);
  const agent = new Agent(agentIO);
  const models = new Models(modelsIO);
  const extensions = new Extensions(extensionsIO);
  const onboarding = new Onboarding(onboardingIO, models);
  void onboarding.start();

  function setLanguage(lang: Lang) {
    void onboardingIO.setLanguage(lang).then(
      () => (server = { ...server, lang }),
      () => {},
    );
  }
  const ready = $derived(server.state === "ready" || server.state === "loading");

  // Saved conversations are there to read even with no model to answer.
  const listable = $derived(ready || server.state === "model_unavailable");

  $effect(() => {
    if (listable) void agent.refresh();
  });

  // Another model has another window.
  $effect(() => {
    void server.model;
    agent.window = 0;
  });

  $effect.pre(() => {
    editor.lang = server.lang;
  });

  // The Rust side asks before closing a window that would lose changes.
  $effect(() => {
    void invoke("set_unsaved", { unsaved });
  });

  /** A reload of the page would lose what is not saved. */
  function keydown(event: KeyboardEvent) {
    const reload = event.key === "F5" || ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "r");
    if (reload) event.preventDefault();
  }

  /** The webview's own menu offers Reload: only where text is typed does it show. */
  function contextmenu(event: MouseEvent) {
    const typing = (event.target as Element | null)?.closest?.(".cm-content, .xterm, input, textarea");
    if (!typing) event.preventDefault();
  }

  function beforeunload(event: BeforeUnloadEvent) {
    if (editor.dirty) event.preventDefault();
  }

  $effect(() => {
    let timer: ReturnType<typeof setTimeout>;
    let done = false;
    // One question at a time.
    async function ask() {
      try {
        server = await invoke<ServerStatus>("server_status");
      } catch (error) {
        server = { ...server, state: "failed", detail: String(error) };
      }
      if (!done) timer = setTimeout(ask, 1000);
    }
    void ask();
    return () => {
      done = true;
      clearTimeout(timer);
    };
  });

  // Said once when it happens; the dot keeps showing it.
  const broken = $derived(server.state === "failed" || server.state === "lost" ? server.state : undefined);
  $effect(() => {
    if (broken) untrack(() => notify({ code: `server_${broken}`, subject: server.detail }));
  });

  $effect(() => {
    document.documentElement.lang = server.lang;
  });
</script>

<svelte:window onkeydown={keydown} oncontextmenu={contextmenu} onbeforeunload={beforeunload} />

<Home live lang={server.lang} {editor} {terminal} {agent} {ready} {models} {extensions} {onboarding} onlanguage={setLanguage} {markdown} model={server.model} context={server.context}>
  {#snippet status()}
    <StatusDot label={shown.label} tone={shown.tone} detail={shown.detail} />
  {/snippet}
</Home>
