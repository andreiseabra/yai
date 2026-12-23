<!-- Skills, agents, MCP servers or hooks: the user's and the open folder's. -->
<script lang="ts">
  import { untrack } from "svelte";
  import { visible } from "../approval";
  import { commandLine, type Extensions } from "../extensions/controller.svelte";
  import { type Lang, messages } from "../i18n";
  import type { ExtOrigin, ExtStatus, McpInfo } from "../protocol";
  import Badge from "./Badge.svelte";
  import Button from "./Button.svelte";
  import Dialog from "./Dialog.svelte";
  import SkillReview from "./SkillReview.svelte";
  import Spinner from "./Spinner.svelte";

  let {
    ext,
    section,
    lang = "pt-BR",
    workspace,
    folder = "",
  }: {
    ext: Extensions;
    section: "skills" | "agents" | "mcp" | "hooks";
    lang?: Lang;
    /** The folder open in the editor. */
    workspace?: number;
    /** Its name. */
    folder?: string;
  } = $props();
  const t = $derived(messages[lang]);
  const all = $derived(ext.overview);
  const origins = $derived<Record<ExtOrigin, string>>({
    builtin: t.originBuiltin,
    user: t.originUser,
    project: t.originProject,
  });
  const states = $derived<Record<ExtStatus, string>>({
    active: t.statusActive,
    waiting: t.statusWaiting,
    shadowed: t.statusShadowed,
  });

  const runs = (server: McpInfo) =>
    server.command === null ? visible(server.url ?? "") : commandLine(server.command, server.args);

  let open = $state(false);
  /** `workspace`: the folder it was shown for, which the answer is about. */
  let asked = $state<{ title: string; text: string; code?: string; label: string; workspace?: number; run: () => void }>();
  function ask(next: NonNullable<typeof asked>) {
    asked = next;
    open = true;
  }
  const named = (text: string, name: string) => text.replace("{name}", () => visible(name));

  // A question about another folder is no longer the one on screen.
  $effect(() => {
    if (asked?.workspace !== undefined && asked.workspace !== workspace) {
      open = false;
      asked = undefined;
    }
  });

  // Only another folder asks again, not what listing itself changes.
  $effect(() => {
    const folder = workspace;
    untrack(() => void ext.list(folder));
  });
</script>

{#snippet head(title: string, origin: ExtOrigin, status?: ExtStatus)}
  <div class="card-head">
    <h3 class="card-title grow">{visible(title)}</h3>
    <Badge label={origins[origin]} />
    {#if status}<Badge label={states[status]} tone={status === "active" ? "success" : "neutral"} />{/if}
  </div>
{/snippet}

{#snippet acceptance(status: ExtStatus, id: string | null, name: string, what: string)}
  {#if status === "waiting"}
    <p class="muted">{id === null ? t.acceptElsewhere : t.waitingText}</p>
    {#if id !== null}
      <div class="row">
        <Button
          disabled={ext.asking}
          onclick={() => {
            const shown = workspace;
            if (shown === undefined) return;
            ask({
              title: named(t.acceptTitle, name),
              text: t.acceptText.replace("{folder}", () => visible(folder)),
              code: what,
              label: t.accept,
              workspace: shown,
              run: () => void ext.accept(shown, id),
            });
          }}
        >
          {t.accept}
        </Button>
      </div>
    {/if}
  {/if}
{/snippet}

{#if section === "skills" && ext.review}
  <SkillReview {ext} {lang} />
{:else if !all}
  <Spinner label={t.settings} />
{:else}
  <div class="settings">
    {#each all.problems as problem, at (at)}<p class="notice-error">{visible(problem)}</p>{/each}
    {#if section === "skills"}
      <div class="row">
        <Button variant="primary" disabled={ext.asking} onclick={() => void ext.pick(false)}>{t.installFolder}</Button>
        <Button disabled={ext.asking} onclick={() => void ext.pick(true)}>{t.installZip}</Button>
      </div>
      <div role="status">
        {#if ext.installed}<p>{named(t.installedNames, ext.installed.join(", "))}</p>{/if}
      </div>
      {#each all.skills as skill (`${skill.origin}/${skill.name}`)}
        <div class="card">
          {@render head(skill.name, skill.origin)}
          <p class="muted">{visible(skill.description)}</p>
          {#if skill.origin === "user"}
            <div class="row">
              <Button
                variant="ghost"
                disabled={ext.asking}
                onclick={() =>
                  ask({
                    title: named(t.removeTitle, skill.name),
                    text: t.removeSkillText,
                    label: t.remove,
                    run: () => void ext.removeSkill(skill.name),
                  })}
              >
                {t.remove}
              </Button>
            </div>
          {/if}
        </div>
      {/each}
    {:else if section === "agents"}
      {#each all.agents as agent (agent.name)}
        <div class="card">
          {@render head(agent.name, agent.origin)}
          <p class="muted">{visible(agent.description)}</p>
          <p class="muted">{t.agentTools}: {agent.tools === null ? t.agentReadOnly : visible(agent.tools.join(", "))}</p>
          <details>
            <summary>{t.instructions}</summary>
            <pre class="code">{visible(agent.instructions)}</pre>
          </details>
        </div>
      {/each}
    {:else if section === "mcp"}
      <p class="muted">{t.mcpText}</p>
      {#if !all.mcp.length}<p class="muted">{t.noServers}</p>{/if}
      {#each all.mcp as server (`${server.origin}/${server.name}`)}
        <div class="card">
          {@render head(server.name, server.origin, server.status)}
          <pre class="code">{runs(server)}</pre>
          {#if server.env.length}<p class="muted">{t.environment}: {visible(server.env.join(", "))}</p>{/if}
          {#if server.headers.length}<p class="muted">{t.headers}: {visible(server.headers.join(", "))}</p>{/if}
          {@render acceptance(server.status, server.accept, server.name, runs(server))}
          {#if server.origin === "user"}
            <div class="row">
              <Button
                variant="ghost"
                disabled={ext.asking}
                onclick={() =>
                  ask({
                    title: named(t.removeTitle, server.name),
                    text: t.removeServerText,
                    label: t.remove,
                    run: () => void ext.removeServer(server.name),
                  })}
              >
                {t.remove}
              </Button>
            </div>
          {/if}
        </div>
      {/each}
    {:else}
      <p class="muted">{t.hooksText}</p>
      {#if !all.hooks.length}<p class="muted">{t.noHooks}</p>{/if}
      {#each all.hooks as hook, at (at)}
        <div class="card">
          {@render head(hook.event, hook.origin, hook.status)}
          <p class="muted">{t.hookTools}: {hook.tools === null ? t.allTools : visible(hook.tools)}</p>
          <pre class="code">{visible(hook.command)}</pre>
          {@render acceptance(hook.status, hook.accept, hook.event, `${hook.event}${hook.tools === null ? "" : ` (${visible(hook.tools)})`}\n${visible(hook.command)}`)}
        </div>
      {/each}
    {/if}
  </div>
{/if}

{#if asked}
  <Dialog bind:open focusClose close={t.cancel} title={asked.title} description={asked.text}>
    {#if asked.code !== undefined}<pre class="code code-full">{asked.code}</pre>{/if}
    <Button
      variant={asked.label === t.remove ? "danger" : "primary"}
      onclick={() => {
        open = false;
        asked?.run();
      }}
    >
      {asked.label}
    </Button>
  </Dialog>
{/if}
