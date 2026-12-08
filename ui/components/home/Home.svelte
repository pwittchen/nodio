<script lang="ts">
  import { api, type HomeWidget } from "../../lib/api";
  import { app } from "../../lib/stores.svelte";
  import { formatCount, greeting, plainInline, plural, relativeTime } from "../../lib/util";
  import Icon from "../Icon.svelte";
  import ActivityGrid from "./ActivityGrid.svelte";
  import Today from "./Today.svelte";
  import Weather from "./Weather.svelte";

  const data = $derived(app.home);
  const widgets = $derived<HomeWidget[]>(app.config.home.widgets);
  /** The tasks of the filtered note (null: no filter, the widget shows every note). */
  const noteTasks = $derived(app.homeNoteTasks);
  const filterTitle = $derived(noteTasks?.[0]?.title ?? app.homeTaskNote?.split("/").pop()?.replace(/\.md$/i, "") ?? "");
  const tasksOpen = $derived(noteTasks ? noteTasks.filter((t) => !t.checked).length : (data?.tasks_open ?? 0));
  const tasksDone = $derived(noteTasks ? noteTasks.length - tasksOpen : (data?.tasks_done ?? 0));
  const taskTotal = $derived(tasksOpen + tasksDone);
  const shownTasks = $derived(noteTasks ?? data?.tasks ?? []);

  function filterMenu(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    app.taskFilterMenu(r.left, r.bottom + 4);
  }
  // The greeting follows the clock: checked each minute, so it changes on the hour.
  let hour = $state(new Date().getHours());
  $effect(() => {
    const timer = setInterval(() => (hour = new Date().getHours()), 60_000);
    return () => clearInterval(timer);
  });

  const folderMax = $derived(data ? Math.max(1, ...data.folders_chart.map((f) => f.count)) : 1);
</script>

<div class="home" class:full-width={app.config.ui.home_full_width} data-testid="home-summary">
  <div class="column">
    {#if data}
      <header class="head">
        <h1>{greeting(hour)}</h1>
        <p class="muted">
          <span class="workspace">{data.name}</span> · {plural(data.notes, "note")} · {plural(data.folders, "folder")} · {plural(data.words, "word")}
        </p>
      </header>

      {#each widgets as w (w)}
        {#if w === "today"}
          <section class="widget">
            <h2 class="section-label">Today</h2>
            <Today />
          </section>
        {:else if w === "weather"}
          <section class="widget">
            <h2 class="section-label">Weather</h2>
            <Weather />
          </section>
        {:else if w === "recent"}
          <section class="widget">
            <h2 class="section-label">Recent</h2>
            {#if data.recent.length === 0}<p class="muted">No notes yet</p>{/if}
            <ul class="recent">
              {#each data.recent as n (n.path)}
                <li>
                  <button class="recent-row" onclick={() => app.openNote(n.path)}>
                    <span class="line1">
                      <span class="title">{n.title}</span>
                      {#if n.folder}<span class="folder muted">{n.folder}</span>{/if}
                      <span class="when muted">{relativeTime(n.modified)}</span>
                    </span>
                    {#if n.excerpt}<span class="excerpt muted">{n.excerpt}</span>{/if}
                  </button>
                </li>
              {/each}
            </ul>
          </section>
        {:else if w === "pinned"}
          <section class="widget">
            <h2 class="section-label">Pinned</h2>
            {#if data.pinned.length === 0}
              <p class="muted">Pin notes with ⌘⇧D to keep them here.</p>
            {:else}
              <div class="cards">
                {#each data.pinned as n (n.path)}
                  <button class="card" onclick={() => app.openNote(n.path)}>
                    <span class="title">{n.title}</span>
                    <span class="muted small">{n.folder || "—"} · {relativeTime(n.modified)}</span>
                  </button>
                {/each}
              </div>
            {/if}
          </section>
        {:else if w === "tasks"}
          <section class="widget" data-testid="tasks-widget">
            <div class="widget-head">
              <h2 class="section-label">Tasks</h2>
              <div class="head-actions">
                {#if app.homeTaskNote}
                  <span class="chip" data-testid="task-filter-chip">
                    <button class="chip-label" title="Filter by note" onclick={filterMenu}>{filterTitle}</button>
                    <button class="chip-clear" title="Clear Filter" aria-label="Clear filter" onclick={() => app.setHomeTaskNote(null)}>
                      <Icon name="close" size={10} />
                    </button>
                  </span>
                {:else}
                  <button class="link-btn small" data-testid="task-filter" onclick={filterMenu}>Filter by note</button>
                {/if}
                <button class="link-btn small" onclick={() => app.openTaskList()}>Show all</button>
              </div>
            </div>
            <div class="progress-line">
              <span>{formatCount(tasksOpen)} open · {formatCount(tasksDone)} done</span>
              <span class="bar" aria-hidden="true"><span style:width="{taskTotal ? (tasksDone / taskTotal) * 100 : 0}%"></span></span>
            </div>
            <ul class="tasks">
              {#each shownTasks as t (t.path + ":" + t.line)}
                <li class:done={t.checked && app.config.ui.strike_done_tasks}>
                  <label class="task">
                    <input type="checkbox" checked={t.checked} onchange={() => app.toggleTaskAnywhere(t.path, t.line, t.text)} />
                    <span class="text">{plainInline(t.text)}</span>
                  </label>
                  {#if noteTasks}
                    <button class="note-ref muted" onclick={() => app.openNote(t.path, { line: t.line })}>Line {t.line + 1}</button>
                  {:else}
                    <button class="note-ref muted" onclick={() => app.openNote(t.path, { line: t.line })}>{t.title}</button>
                  {/if}
                </li>
              {:else}
                <li class="muted">{noteTasks ? "No tasks in this note." : "Nothing open. Nice."}</li>
              {/each}
            </ul>
          </section>
        {:else if w === "stats"}
          <section class="widget">
            <h2 class="section-label">Stats</h2>
            <div class="tiles">
              {#each [["Notes", data.notes], ["Folders", data.folders], ["Words", data.words], ["Images", data.images], ["Tables", data.tables], ["Charts", data.charts]] as [label, value] (label)}
                <div class="tile"><span class="value">{formatCount(value as number)}</span><span class="muted small">{label}</span></div>
              {/each}
            </div>
            <p class="muted small reading">{data.reading_minutes} min reading time in total</p>
          </section>
        {:else if w === "activity"}
          <section class="widget">
            <h2 class="section-label">Activity</h2>
            <ActivityGrid days={data.activity} />
          </section>
        {:else if w === "folders"}
          <section class="widget">
            <h2 class="section-label">Folders</h2>
            <div class="bars">
              {#each data.folders_chart as f (f.name)}
                <span class="bar-label">{f.name}</span>
                <span class="hbar"><span style:width="{(f.count / folderMax) * 100}%"></span></span>
                <span class="bar-value muted">{f.count}</span>
              {/each}
            </div>
          </section>
        {:else if w === "git" && data.git}
          <section class="widget">
            <h2 class="section-label">Git</h2>
            <div class="git">
              <Icon name={data.git.is_github ? "github" : "branch"} size={14} />
              <span>{data.git.branch ?? data.git.head_short}</span>
              {#if data.git.ahead || data.git.behind}<span class="muted">↑{data.git.ahead} ↓{data.git.behind}</span>{/if}
              <span class="muted">· {data.git.dirty === 0 ? "clean" : `${data.git.dirty} uncommitted`}</span>
            </div>
            {#if data.git.remote_url}<p class="muted small">{data.git.remote_url}</p>{/if}
            {#if data.git.last_commit}
              <p class="small">{data.git.last_commit.subject} <span class="muted">· {relativeTime(data.git.last_commit.time)}</span></p>
            {/if}
            {#if data.git.github_url}
              <button class="link-btn small" onclick={() => api.openUrl(data.git!.github_url!)}>Open on GitHub</button>
            {/if}
          </section>
        {/if}
      {/each}
    {:else}
      <p class="muted loading">Loading…</p>
    {/if}
  </div>
</div>

<style>
  .home {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    background: var(--bg);
  }

  .column {
    max-width: 880px;
    margin: 0 auto;
    padding: 40px 40px 64px;
  }

  /* Expanded (title bar toggle): the summary spans the main area. */
  .full-width .column {
    max-width: none;
  }

  .head h1 {
    margin: 0 0 4px;
    font-size: 24px;
    font-weight: 600;
    letter-spacing: -0.01em;
  }

  .head p {
    margin: 0 0 36px;
  }

  .head .workspace {
    color: var(--text);
    font-weight: 500;
  }

  .widget {
    margin-bottom: 40px;
  }

  .widget-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
  }

  .small {
    font-size: 12px;
  }

  .head-actions {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  /* The active note filter: the note's title (click: pick another) and a clear button. */
  .chip {
    display: inline-flex;
    align-items: center;
    max-width: 260px;
    height: 22px;
    padding: 0 2px 0 8px;
    border-radius: 11px;
    background: var(--pill);
    font-size: 12px;
  }

  .chip-label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text);
  }

  .chip-clear {
    display: grid;
    place-items: center;
    width: 18px;
    height: 18px;
    margin-left: 2px;
    border-radius: 50%;
    color: var(--text-muted);
  }

  .chip-clear:hover {
    color: var(--text);
    background: var(--hover);
  }

  .link-btn.small {
    font-size: 12px;
  }

  .recent,
  .tasks {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .recent-row {
    display: flex;
    flex-direction: column;
    gap: 2px;
    width: 100%;
    padding: 8px 10px;
    margin: 0 -10px;
    width: calc(100% + 20px);
    text-align: left;
    border-radius: var(--radius);
  }

  .recent-row:hover,
  .card:hover {
    background: var(--hover);
  }

  .line1 {
    display: flex;
    align-items: baseline;
    gap: 8px;
    min-width: 0;
  }

  .title {
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .folder {
    font-size: 12px;
    white-space: nowrap;
  }

  .when {
    margin-left: auto;
    font-size: 12px;
    white-space: nowrap;
  }

  .excerpt {
    font-size: 12px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(180px, 1fr));
    gap: 8px;
  }

  .card {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 10px 12px;
    text-align: left;
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }

  .progress-line {
    display: flex;
    align-items: center;
    gap: 12px;
    margin-bottom: 10px;
    font-size: 12px;
    color: var(--text-muted);
  }

  .bar {
    flex: 1;
    height: 3px;
    border-radius: 2px;
    background: var(--pill);
    overflow: hidden;
  }

  .bar span {
    display: block;
    height: 100%;
    background: var(--accent);
  }

  .tasks li {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 28px;
  }

  .task {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: 1;
    min-width: 0;
  }

  .tasks li.done .text {
    color: var(--text-muted);
    text-decoration: line-through;
  }

  .task .text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .note-ref {
    flex: none;
    max-width: 40%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 12px;
  }

  .note-ref:hover {
    color: var(--text);
  }

  .tiles {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(110px, 1fr));
    gap: 20px;
  }

  .tile {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .tile .value {
    font-size: 20px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }

  .reading {
    margin: 14px 0 0;
  }

  .bars {
    display: grid;
    grid-template-columns: max-content 1fr max-content;
    align-items: center;
    gap: 6px 12px;
    font-size: 12px;
  }

  .hbar {
    height: 8px;
    border-radius: 2px;
    background: var(--pill);
    overflow: hidden;
  }

  .hbar span {
    display: block;
    height: 100%;
    background: var(--chart-1);
  }

  .bar-value {
    font-variant-numeric: tabular-nums;
  }

  .git {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .git + p,
  .widget p.small {
    margin: 6px 0 0;
  }

  .loading {
    margin-top: 40px;
  }
</style>
