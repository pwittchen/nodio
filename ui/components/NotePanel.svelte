<script lang="ts">
  // The note panel (SPEC §5.14): what's in the open note — outline, tasks, links, history, info.
  import { api, type NoteCommit } from "../lib/api";
  import { app } from "../lib/stores.svelte";
  import { currentHeading, formatCount, plainInline, plural, readingMinutes, relativeTime } from "../lib/util";

  const HISTORY_SHOWN = 8;

  const path = $derived(app.currentPath);
  const headings = $derived(app.rendered?.headings ?? []);
  const topLevel = $derived(Math.min(...headings.map((h) => h.level), 6));
  const current = $derived(currentHeading(headings, app.sectionLine));
  const tasks = $derived(app.rendered?.tasks ?? []);
  const open = $derived(tasks.filter((t) => !t.checked));
  const backlinks = $derived(app.rendered?.backlinks ?? []);
  const links = $derived(app.rendered?.links ?? []);
  const meta = $derived(app.notes.find((n) => n.path === path));
  const words = $derived(app.rendered?.words ?? 0);

  let commits = $state.raw<NoteCommit[]>([]);
  let allCommits = $state(false);
  let outline: HTMLElement | undefined = $state();

  // Another note, or another commit checked out / made: the history is read again.
  const head = $derived(app.git?.head_short ?? null);
  let shownPath: string | null = null;
  $effect(() => {
    const p = path;
    if (p !== shownPath) {
      shownPath = p;
      commits = [];
      allCommits = false;
    }
    if (!p || !head) {
      commits = [];
      return;
    }
    let stale = false;
    api
      .noteHistory(p)
      .catch(() => [])
      .then((c) => {
        if (!stale) commits = c;
      });
    return () => (stale = true);
  });

  // The current section stays in sight in a long outline.
  $effect(() => {
    outline?.children[current]?.scrollIntoView({ block: "nearest" });
  });

  const fullDate = (ms: number) => new Date(ms).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
</script>

<aside class="note-panel" class:floating={app.notePanelFloats} style:width="{app.config.ui.note_panel_width}px" aria-label="Note Panel" data-testid="note-panel">
  <div class="scroll">
    {#if headings.length > 0}
      <section aria-label="Outline">
        <h2>Outline</h2>
        <ul bind:this={outline}>
          {#each headings as h, i (h.line)}
            <li>
              <button
                class="item"
                class:current={i === current}
                aria-current={i === current ? "location" : undefined}
                style:padding-left="{8 + (h.level - topLevel) * 12}px"
                title={plainInline(h.text)}
                onclick={() => app.goToLine(h.line)}>{plainInline(h.text)}</button
              >
            </li>
          {/each}
        </ul>
      </section>
    {/if}

    {#if tasks.length > 0}
      <section aria-label="Tasks">
        <h2>Tasks <span class="count">{tasks.length - open.length}/{tasks.length}</span></h2>
        <ul>
          {#each open as t (t.line)}
            <li class="task">
              <input type="checkbox" checked={false} aria-label="Complete {plainInline(t.text)}" onchange={(e) => { e.currentTarget.checked = false; app.toggleNoteTask(t); }} />
              <button class="item wrap" onclick={() => app.goToLine(t.line)}>{plainInline(t.text)}</button>
            </li>
          {/each}
        </ul>
        {#if open.length === 0}<p class="quiet">All done</p>{/if}
      </section>
    {/if}

    {#if backlinks.length > 0}
      <section aria-label="Linked from">
        <h2>Linked from <span class="count">{backlinks.length}</span></h2>
        <ul>
          {#each backlinks as b (b.path)}
            <li><button class="item" title="{b.path}&#10;{plainInline(b.context)}" onclick={() => app.openNote(b.path)}>{b.title}</button></li>
          {/each}
        </ul>
      </section>
    {/if}

    {#if links.length > 0}
      <section aria-label="Links to">
        <h2>Links to <span class="count">{links.length}</span></h2>
        <ul>
          {#each links as l (l.path)}
            <li><button class="item" title={l.path} onclick={() => app.openNote(l.path)}>{l.title}</button></li>
          {/each}
        </ul>
      </section>
    {/if}

    {#if commits.length > 0}
      <section aria-label="History">
        <h2>History</h2>
        <ul>
          {#each allCommits ? commits : commits.slice(0, HISTORY_SHOWN) as c (c.hash)}
            <li>
              <button class="item commit" title="{c.subject}&#10;{c.author}, {fullDate(c.time)}" onclick={() => (app.noteVersion = c)}>
                <span class="subject">{c.subject}</span>
                <span class="when">{relativeTime(c.time)}</span>
              </button>
            </li>
          {/each}
        </ul>
        {#if !allCommits && commits.length > HISTORY_SHOWN}
          <button class="more" onclick={() => (allCommits = true)}>Show {commits.length - HISTORY_SHOWN} more</button>
        {/if}
      </section>
    {/if}
  </div>

  <dl class="info" aria-label="Info">
    <dt>Words</dt>
    <dd>{formatCount(words)}</dd>
    <dt>Reading time</dt>
    <dd>{plural(readingMinutes(words), "minute")}</dd>
    {#if meta}
      <dt>Modified</dt>
      <dd title={fullDate(meta.modified)}>{relativeTime(meta.modified)}</dd>
      <dt>Created</dt>
      <dd title={fullDate(meta.created)}>{relativeTime(meta.created)}</dd>
    {/if}
  </dl>
</aside>

<style>
  .note-panel {
    flex: none;
    display: flex;
    flex-direction: column;
    min-width: 0;
    padding-top: var(--titlebar-height);
    /* The window's material shows through, as in the sidebar. */
    background: transparent;
    font-size: 12px;
  }

  /* No room beside the note: over its right edge instead of squeezing it. */
  .note-panel.floating {
    position: absolute;
    top: var(--titlebar-height);
    right: 0;
    bottom: 0;
    z-index: 9;
    padding-top: 0;
    background: var(--bg-sidebar);
    border-top: 1px solid var(--border);
    border-left: 1px solid var(--border);
    box-shadow: var(--shadow-float);
  }

  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 4px 8px 12px;
  }

  section + section {
    margin-top: 14px;
  }

  h2 {
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: 26px;
    margin: 0;
    padding: 0 8px;
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--text-muted);
  }

  .count {
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .item {
    display: block;
    width: 100%;
    padding: 4px 8px;
    line-height: 16px;
    text-align: left;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    border-radius: var(--radius);
    transition: background-color var(--fade);
  }

  .item:hover {
    background: var(--hover);
  }

  .item.current {
    background: var(--pill);
  }

  .item.wrap {
    flex: 1;
    min-width: 0;
    padding-left: 6px;
    white-space: normal;
    overflow-wrap: anywhere;
  }

  .task {
    display: flex;
    align-items: flex-start;
    padding-left: 8px;
  }

  .task input {
    flex: none;
    width: 13px;
    height: 13px;
    margin: 5px 0 0;
  }

  .commit {
    display: flex;
    gap: 8px;
  }

  .subject {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .when,
  .quiet,
  .more {
    color: var(--text-muted);
  }

  .quiet {
    margin: 0;
    padding: 4px 8px;
  }

  .more {
    padding: 4px 8px;
  }

  .more:hover {
    color: var(--text);
  }

  .info {
    flex: none;
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 3px 12px;
    margin: 0;
    padding: 10px 16px 12px;
    font-size: 11px;
    color: var(--text-muted);
    border-top: 1px solid var(--border);
  }

  .info dd {
    margin: 0;
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
</style>
