<!-- What surrounds the session on screen. Only what there is: an empty part is left out.
  Names and paths come from the folder and its files, so they show as plain visible text. -->
<script lang="ts">
  import type { Activity } from "../agent/controller.svelte";
  import type { Todo } from "../agent/state";
  import { visible } from "../approval";
  import { percent } from "../context";
  import { type Lang, messages } from "../i18n";
  import { baseName } from "../sessions";
  import Icon from "./Icon.svelte";
  import TodoList from "./TodoList.svelte";

  let {
    activity,
    todos = [],
    context,
    lang = "pt-BR",
  }: {
    activity?: Activity;
    todos?: Todo[];
    /** Absent before a session has a window. */
    context?: { used: number; total: number };
    lang?: Lang;
  } = $props();
  const t = $derived(messages[lang]);
  const share = $derived(context && context.total > 0 ? percent(context.used, context.total) : undefined);
  const states = $derived<Record<string, string>>({
    connected: t.connectorConnected,
    configured: t.connectorConfigured,
    waiting: t.statusWaiting,
    failed: t.connectorFailed,
  });
</script>

{#snippet line(icon: string, text: string, title?: string)}
  <li class="activity-line" title={visible(title ?? text)}><Icon name={icon} /><span>{visible(text)}</span></li>
{/snippet}

{#snippet files(label: string, paths: string[])}
  {#if paths.length}
    <section>
      <h3 class="nav-label">{label}</h3>
      <ul>
        {#each paths as path, at (at)}{@render line("file", baseName(path) || path, path)}{/each}
      </ul>
    </section>
  {/if}
{/snippet}

<aside class="activity" aria-label={t.activity}>
  <section>
    <h3 class="nav-label">{t.activityEnvironment}</h3>
    <ul>
      {@render line("laptop", t.localEnvironment)}
      {#if activity?.folder}
        {@render line("folder", `${activity.folder.name} · ${activity.folder.path}`)}
      {/if}
      {#if activity?.branch}{@render line("git-branch", activity.branch)}{/if}
    </ul>
  </section>
  {@render files(t.activityInstructions, activity?.instructions ?? [])}
  {@render files(t.memory, activity?.memory ?? [])}
  {#if share !== undefined}
    <section class="activity-context">
      <h3 class="nav-label">{t.context}</h3>
      <span class="details-value">{share}%</span>
      <div class="meter" role="progressbar" aria-label={t.contextWindow} aria-valuemin="0" aria-valuemax="100" aria-valuenow={share}>
        <span style="inline-size: {share}%"></span>
      </div>
    </section>
  {/if}
  {#if activity?.connectors.length}
    <section>
      <h3 class="nav-label">{t.connectors}</h3>
      <ul>
        {#each activity.connectors as connector, at (at)}
          <li class="activity-line">
            <Icon name="globe" /><span>{visible(connector.name)}</span>
            <span class="menu-value">{states[connector.state] ?? visible(connector.state)}</span>
          </li>
        {/each}
      </ul>
    </section>
  {/if}
  {@render files(t.outputs, activity?.outputs ?? [])}
  {#if todos.length}
    <section>
      <h3 class="nav-label">{t.tasks}</h3>
      <div class="activity-todos"><TodoList items={todos} {lang} /></div>
    </section>
  {/if}
</aside>
