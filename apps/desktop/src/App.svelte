<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import Home from "../../../packages/ui/preview/Home.svelte";
  import Badge from "../../../packages/ui/src/components/Badge.svelte";
  import { indicator, type ServerStatus } from "./server";

  let server = $state<ServerStatus>({ state: "starting", lang: "pt-BR" });
  const shown = $derived(indicator(server));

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

  $effect(() => {
    document.documentElement.lang = server.lang;
  });
</script>

<Home live lang={server.lang}>
  {#snippet status()}
    <span role="status" title={shown.detail}><Badge label={shown.label} tone={shown.tone} /></span>
  {/snippet}
</Home>
