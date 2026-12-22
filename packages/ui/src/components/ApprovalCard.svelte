<!-- `docs/plano/10-permissoes.md` §3.4. Keys 1, 2, 3 and Esc work with the focus inside. -->
<script lang="ts">
  import { approvalChoice, type Choice, command, isShortcut, visible } from "../approval";
  import { type Lang, messages } from "../i18n";
  import type { ApprovalRequest, Decision } from "../protocol";
  import { isSendKey } from "../submit";

  let {
    request,
    lang = "pt-BR",
    ondecide,
  }: {
    request: ApprovalRequest;
    lang?: Lang;
    ondecide?: (decision: Decision) => void;
  } = $props();
  const t = $derived(messages[lang]);
  const id = $props.id();
  let denying = $state(false);
  let instruction = $state("");
  const shown = $derived(command(request.call.arguments));
  const lineCount = $derived(shown.split("\n").length);
  const pattern = $derived(
    request.allow_always_pattern === undefined ? undefined : visible(request.allow_always_pattern),
  );

  // A new request starts clean: nothing typed for one may go to another.
  $effect.pre(() => {
    void request.id;
    denying = false;
    instruction = "";
  });

  function choose(choice: Choice) {
    if (choice === "once") ondecide?.({ decision: "allow_once" });
    else if (choice === "always" && request.allow_always_pattern !== undefined)
      ondecide?.({ decision: "allow_always", pattern: request.allow_always_pattern });
    else if (choice === "deny") denying = true;
  }

  function refuse() {
    ondecide?.({ decision: "deny", instruction: instruction.trim() || undefined });
  }

  function keydown(event: KeyboardEvent) {
    if (!isShortcut(event)) return;
    // Once refusing, no key approves; digits are text and Esc sends the refusal.
    if (denying) {
      if (event.key === "Escape" && !event.repeat) {
        event.preventDefault();
        refuse();
      }
      return;
    }
    const choice = approvalChoice(event.key, request.allow_always_pattern);
    // A held key must not answer the next request too.
    if (!choice || event.repeat) return;
    event.preventDefault();
    choose(choice);
  }

  /** The second click of a double click must not approve the request that follows. */
  function click(event: MouseEvent, choice: Choice) {
    if (event.detail <= 1) choose(choice);
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div class="card" role="group" tabindex="-1" aria-labelledby="{id}-title" onkeydown={keydown}>
  <p class="card-title" id="{id}-title">{visible(request.summary)}</p>
  <p class="muted">{visible(request.call.name)}</p>
  <!-- Never cut: all of what will run is on screen. -->
  <pre class="code code-full">{shown}</pre>
  {#if lineCount > 1}<p class="muted">{t.lines.replace("{count}", String(lineCount))}</p>{/if}
  {#if denying}
    <input
      class="input"
      type="text"
      aria-label={t.instruction}
      placeholder={t.instruction}
      bind:value={instruction}
      {@attach (input) => input.focus()}
      onkeydown={(event) => isSendKey(event) && !event.repeat && refuse()}
    />
    <button class="button button-danger" type="button" onclick={refuse}>{t.sendDeny}</button>
  {:else}
    <div class="row">
      <button class="button button-primary" type="button" onclick={(event) => click(event, "once")}>
        <kbd class="kbd">1</kbd>{t.approve}
      </button>
      {#if request.allow_always_pattern !== undefined}
        <button class="button button-secondary" type="button" onclick={(event) => click(event, "always")}>
          <kbd class="kbd">2</kbd>{t.approveAlways.replace("{pattern}", () => pattern ?? "")}
        </button>
      {/if}
      <button class="button button-ghost" type="button" onclick={() => choose("deny")}>
        <kbd class="kbd">3</kbd>{t.deny}
      </button>
    </div>
  {/if}
</div>
