<script lang="ts">
  import { api, type HomeWidget } from "../../lib/api";
  import { dropOnWidget, fromLayout, moveWidget, removeWidget, toLayout, type Drop, type Layout } from "../../lib/homeLayout";
  import { app } from "../../lib/stores.svelte";
  import { formatCount, greeting, plainInline, plural, relativeTime } from "../../lib/util";
  import Icon from "../Icon.svelte";
  import ActivityGrid from "./ActivityGrid.svelte";
  import DailyNote from "./DailyNote.svelte";
  import Today from "./Today.svelte";
  import Weather from "./Weather.svelte";

  const data = $derived(app.home);
  /** Every enabled widget: rows of columns of stacked widgets (`[home] widgets`, `beside`, `below`). */
  const layout = $derived(toLayout<HomeWidget>(app.config.home.widgets, app.config.home.beside ?? [], app.config.home.below ?? []));
  /** The rows shown: Git only in repositories. */
  const rows = $derived<Layout<HomeWidget>>(
    layout.map((r) => r.map((c) => c.filter((w) => w !== "git" || data?.git)).filter((c) => c.length > 0)).filter((r) => r.length > 0),
  );

  const LABELS: Record<HomeWidget, string> = {
    today: "Today",
    weather: "Weather",
    daily: "Daily Note",
    recent: "Recent",
    pinned: "Pinned",
    tasks: "Tasks",
    stats: "Stats",
    activity: "Activity",
    folders: "Folders",
    git: "Git",
  };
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

  /* Arranging by drag: the grip of a widget drags it onto another one — its left / right
     quarter places it in a column beside that widget's column, the rest above or below it (in
     its column when the row has several, else in a row of its own); onto the free space under
     a shorter column, at the bottom of that column; between rows, in a row of its own. Pointer
     events, not HTML5 drag and drop, which the app's webview doesn't deliver reliably (Tauri's
     file drops). */
  let scroller: HTMLElement | undefined = $state();
  let columnEl: HTMLElement | undefined = $state();
  let start: { id: HomeWidget; x: number; y: number } | null = null;
  /** The widget dragged, where it would land and the indicator line (relative to the column). */
  let drag = $state<{
    id: HomeWidget;
    drop: Drop<HomeWidget> | null;
    line: { x: number; y: number; w: number; h: number } | null;
  } | null>(null);

  function gripDown(e: PointerEvent, id: HomeWidget) {
    if (e.button !== 0) return;
    e.preventDefault();
    start = { id, x: e.clientX, y: e.clientY };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }

  function gripMove(e: PointerEvent) {
    if (!start) return;
    if (!drag) {
      if (Math.hypot(e.clientX - start.x, e.clientY - start.y) < 4) return;
      drag = { id: start.id, drop: null, line: null };
    }
    autoscroll(e.clientY);
    const found = dropAt(drag.id, e.clientX, e.clientY);
    if (found === undefined) return;
    drag.drop = found?.drop ?? null;
    drag.line = found?.line ?? null;
  }

  type Box = { left: number; top: number; right: number; bottom: number; width: number; height: number };

  /** The drop under the pointer: null where it would change nothing, undefined outside any
   *  widget, column or gap between rows (the last drop stays). */
  function dropAt(id: HomeWidget, x: number, y: number): { drop: Drop<HomeWidget>; line: NonNullable<NonNullable<typeof drag>["line"]> } | null | undefined {
    const el = document.elementFromPoint(x, y);
    if (!el || !columnEl) return undefined;
    const origin = columnEl.getBoundingClientRect();
    const hLine = (b: Box, y: number) => ({ x: b.left - origin.left, y: y - origin.top - 1, w: b.width, h: 2 });
    const vLine = (b: Box, x: number) => ({ x: x - origin.left - 1, y: b.top - origin.top, w: 2, h: b.height });

    const cell = el.closest<HTMLElement>("[data-home-widget]");
    if (cell) {
      const target = cell.dataset.homeWidget as HomeWidget;
      if (target === id) return null;
      const box = cell.getBoundingClientRect();
      const drop = dropOnWidget(target, box, x, y);
      const col = cell.closest<HTMLElement>("[data-home-column]")!.getBoundingClientRect();
      const row = cell.closest<HTMLElement>(".row")!;
      if (drop.kind === "beside") return { drop, line: vLine(col, drop.side === "left" ? col.left - 24 : col.right + 24) };
      if (drop.kind === "stack" && row.querySelectorAll("[data-home-column]").length === 1) {
        const r = row.getBoundingClientRect();
        return { drop, line: hLine(r, drop.side === "top" ? r.top - 20 : r.bottom + 20) };
      }
      return { drop, line: hLine(box, drop.side === "top" ? box.top - 20 : box.bottom + 20) };
    }

    const column = el.closest<HTMLElement>("[data-home-column]");
    if (column) {
      // The free space under a shorter column: at its bottom.
      const cells = [...column.querySelectorAll<HTMLElement>("[data-home-widget]")].filter((c) => c.dataset.homeWidget !== id);
      const last = cells.at(-1);
      if (!last) return null;
      const box = last.getBoundingClientRect();
      return { drop: { kind: "stack", target: last.dataset.homeWidget as HomeWidget, side: "bottom" }, line: hLine(box, box.bottom + 20) };
    }

    const gap = el.closest<HTMLElement>("[data-home-gap]");
    if (gap) {
      const i = Number(gap.dataset.homeGap);
      const before = rows.slice(i).flat(2).find((w) => w !== id) ?? null;
      const box = gap.getBoundingClientRect();
      return { drop: { kind: "row", before }, line: hLine(origin, box.top + box.height / 2) };
    }
    return undefined;
  }

  function gripUp(e: PointerEvent) {
    const d = drag;
    start = null;
    drag = null;
    (e.currentTarget as HTMLElement).releasePointerCapture?.(e.pointerId);
    if (!d?.drop || e.type === "pointercancel") return;
    save(moveWidget(layout, d.id, d.drop));
  }

  function save(next: Layout<HomeWidget>) {
    app.config.home = { ...app.config.home, ...fromLayout(next) };
    app.configChanged();
  }

  async function removeFromHome(w: HomeWidget) {
    const r = await app.ask({
      title: `Remove “${LABELS[w]}” from the home screen?`,
      message: "You can show it again in Settings → General.",
      buttons: [
        { id: "remove", label: "Remove", destructive: true },
        { id: "cancel", label: "Cancel", primary: true },
      ],
    });
    if (r.button !== "remove") return;
    save(removeWidget(layout, w));
    app.refreshHome();
  }

  function cancelDrag(e: KeyboardEvent) {
    if (e.key === "Escape" && drag) {
      e.preventDefault();
      start = null;
      drag = null;
    }
  }

  function autoscroll(y: number) {
    if (!scroller) return;
    const r = scroller.getBoundingClientRect();
    if (y < r.top + 48) scroller.scrollBy(0, -12);
    else if (y > r.bottom - 48) scroller.scrollBy(0, 12);
  }

  const folderMax = $derived(data ? Math.max(1, ...data.folders_chart.map((f) => f.count)) : 1);
</script>

<svelte:window onkeydown={cancelDrag} />

<div class="home" bind:this={scroller} class:full-width={app.config.ui.home_full_width} data-testid="home-summary">
  <div class="column" bind:this={columnEl}>
    {#if data}
      <header class="head">
        <h1>{greeting(hour)}</h1>
        <p class="muted">
          <span class="workspace">{data.name}</span> · {plural(data.notes, "note")} · {plural(data.folders, "folder")} · {plural(data.words, "word")}
        </p>
      </header>

      {#each rows as row, ri (row[0][0])}
        <div class="gap" data-home-gap={ri}></div>
        <div class="row">
          {#each row as col (col[0])}
            <div class="col" data-home-column>
              {#each col as w (w)}
                <div class="cell" data-home-widget={w} class:dragging={drag?.id === w}>
                  <button
                    class="grip"
                    aria-label="Move {LABELS[w]}"
                    title="Drag to move: beside another widget, above or below it"
                    onpointerdown={(e) => gripDown(e, w)}
                    onpointermove={gripMove}
                    onpointerup={gripUp}
                    onpointercancel={gripUp}
                  >
                    <Icon name="grip" size={14} />
                  </button>
                  <button class="remove" aria-label="Remove {LABELS[w]}" title="Remove from the home screen" onclick={() => removeFromHome(w)}>
                    <Icon name="close" size={10} />
                  </button>
                  {@render widget(w, data)}
                </div>
              {/each}
            </div>
          {/each}
        </div>
      {/each}
      <div class="gap last" data-home-gap={rows.length}></div>
      {#if drag?.line}
        <div class="drop-line" style:left="{drag.line.x}px" style:top="{drag.line.y}px" style:width="{drag.line.w}px" style:height="{drag.line.h}px"></div>
      {/if}
    {:else}
      <p class="muted loading">Loading…</p>
    {/if}
  </div>
</div>

{#snippet widget(w: HomeWidget, data: NonNullable<typeof app.home>)}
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
  {:else if w === "daily"}
    <section class="widget">
      <h2 class="section-label">Daily Note</h2>
      <DailyNote daily={data.daily} />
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
{/snippet}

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
    position: relative;
    padding: 40px 40px 24px;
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
    margin: 0;
  }

  .head .workspace {
    color: var(--text);
    font-weight: 500;
  }

  /* The space between rows: dropping there puts a widget in a row of its own. */
  .gap {
    height: 40px;
  }

  /* A row of columns side by side, sharing its width; they wrap below each other when the
     column is too narrow for all of them. A column stacks its widgets. */
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 40px 48px;
  }

  .col {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    gap: 40px;
    min-width: 240px;
  }

  .cell {
    position: relative;
  }

  .cell.dragging {
    opacity: 0.4;
  }

  /* The drag handle left of the widget's heading and the remove button right of it, shown on
     hover. */
  .grip,
  .remove {
    position: absolute;
    top: -2px;
    display: grid;
    place-items: center;
    width: 18px;
    height: 18px;
    padding: 0;
    border-radius: var(--radius);
    color: var(--text-muted);
    opacity: 0;
    transition: opacity 0.12s;
  }

  .grip {
    left: -22px;
    cursor: grab;
    touch-action: none;
  }

  .remove {
    right: -22px;
  }

  .cell:hover > .grip,
  .cell:hover > .remove,
  .grip:focus-visible,
  .remove:focus-visible,
  .cell.dragging > .grip {
    opacity: 1;
  }

  .grip:hover,
  .remove:hover {
    color: var(--text);
    background: var(--hover);
  }

  .cell.dragging > .grip {
    cursor: grabbing;
  }

  /* While dragging, nothing else reacts to the pointer's hover. */
  .column:has(.dragging) .cell:not(.dragging) > .grip,
  .column:has(.dragging) .remove {
    opacity: 0;
  }

  /* Where the dragged widget lands. */
  .drop-line {
    position: absolute;
    border-radius: 1px;
    background: var(--accent);
    pointer-events: none;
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
