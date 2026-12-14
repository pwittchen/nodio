<script lang="ts">
  /** Daily Note widget: today's daily note (SPEC §4.8) — its tasks, else its first line — or a
   *  button creating it, and the daily note before it. */
  import type { DailyInfo } from "../../lib/api";
  import { app } from "../../lib/stores.svelte";
  import { formatCount, isoDate, plainInline } from "../../lib/util";

  let { daily }: { daily: DailyInfo } = $props();

  /** Tasks shown; the rest are a click away in the note. */
  const MAX_TASKS = 8;
  const open = $derived(daily.tasks.filter((t) => !t.checked).length);
  const shown = $derived(daily.tasks.slice(0, MAX_TASKS));

  // A new day: the summary is fetched again, for the new day's note.
  $effect(() => {
    const date = daily.date;
    const timer = setInterval(() => {
      if (isoDate(new Date()) !== date) app.refreshHome();
    }, 60_000);
    return () => clearInterval(timer);
  });
</script>

<div class="daily" data-testid="daily-widget">
  {#if daily.note}
    {@const note = daily.note}
    <div class="line1">
      <button class="title" onclick={() => app.openNote(note.path)}>{note.title}</button>
      {#if daily.tasks.length}
        <span class="muted small">{formatCount(open)} open · {formatCount(daily.tasks.length - open)} done</span>
      {/if}
    </div>
    {#if daily.tasks.length}
      <ul class="tasks">
        {#each shown as t (t.line)}
          <li class:done={t.checked && app.config.ui.strike_done_tasks}>
            <label class="task">
              <input type="checkbox" checked={t.checked} onchange={() => app.toggleTaskAnywhere(t.path, t.line, t.text)} />
              <span class="text">{plainInline(t.text)}</span>
            </label>
          </li>
        {/each}
      </ul>
      {#if daily.tasks.length > MAX_TASKS}
        <button class="link-btn small" onclick={() => app.openNote(note.path)}>{daily.tasks.length - MAX_TASKS} more</button>
      {/if}
    {:else}
      <p class="excerpt muted">{note.excerpt || "Nothing written yet."}</p>
    {/if}
  {:else}
    <p class="muted">No note for today yet.</p>
    <button class="link-btn" onclick={() => app.openDailyNote()}>Create Today’s Note</button>
  {/if}
  {#if daily.previous}
    {@const prev = daily.previous}
    <p class="previous muted small">
      Previous: <button class="link-btn small" onclick={() => app.openNote(prev.path)}>{prev.title}</button>
      {#if prev.tasks_open}· {prev.tasks_open} open {prev.tasks_open === 1 ? "task" : "tasks"}{/if}
    </p>
  {/if}
</div>

<style>
  .daily p {
    margin: 0 0 6px;
  }

  .line1 {
    display: flex;
    align-items: baseline;
    gap: 10px;
    margin-bottom: 8px;
    min-width: 0;
  }

  .title {
    padding: 0;
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .title:hover {
    color: var(--accent);
  }

  .small {
    font-size: 12px;
    white-space: nowrap;
  }

  .tasks {
    margin: 0 0 4px;
    padding: 0;
    list-style: none;
  }

  .tasks li {
    display: flex;
    align-items: center;
    min-height: 28px;
  }

  .task {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: 1;
    min-width: 0;
  }

  .task .text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tasks li.done .text {
    color: var(--text-muted);
    text-decoration: line-through;
  }

  .excerpt {
    font-size: 13px;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .daily .previous {
    margin: 10px 0 0;
  }
</style>
