<script lang="ts">
  import { onMount, tick } from "svelte";
  import type { NoteMeta } from "../lib/api";
  import { app } from "../lib/stores.svelte";
  import { naturalCompare, plural, relativeTime } from "../lib/util";
  import Icon from "./Icon.svelte";

  let query = $state("");
  let selected = $state(0);
  let listEl: HTMLElement | undefined = $state();

  const view = $derived(app.config.ui.library_view);
  const folders = $derived([...new Set(app.notes.map((n) => n.folder))].sort(naturalCompare));
  const tags = $derived([...new Set(app.notes.flatMap((n) => n.tags))].sort(naturalCompare));

  const items = $derived.by(() => {
    const q = query.trim().toLowerCase();
    const f = app.state.library_folder;
    const tag = app.state.library_tag;
    const list = app.notes.filter((n) => {
      if (f !== null && f !== undefined && !(n.folder === f || n.folder.startsWith(f + "/"))) return false;
      if (tag && !n.tags.includes(tag)) return false;
      if (!q) return true;
      return n.title.toLowerCase().includes(q) || n.folder.toLowerCase().includes(q) || n.tags.some((t) => t.toLowerCase().includes(q));
    });
    const dir = app.state.library_desc ? -1 : 1;
    const key = app.state.library_sort;
    const cmp = (a: NoteMeta, b: NoteMeta) => {
      switch (key) {
        case "title":
          return naturalCompare(a.title, b.title);
        case "created":
          return a.created - b.created;
        case "words":
          return a.words - b.words;
        default:
          return a.modified - b.modified;
      }
    };
    return list.sort((a, b) => dir * cmp(a, b));
  });

  onMount(() => {
    app.refreshNotes();
    listEl?.focus({ preventScroll: true });
  });

  $effect(() => {
    if (selected >= items.length) selected = Math.max(0, items.length - 1);
  });

  function setView(v: "list" | "grid") {
    app.config.ui.library_view = v;
    app.configChanged();
  }

  function stateChanged() {
    app.stateChanged();
  }

  function columns(): number {
    if (view !== "grid" || !listEl) return 1;
    const cards = listEl.querySelectorAll<HTMLElement>(".card");
    if (cards.length < 2) return 1;
    const top = cards[0].offsetTop;
    let n = 0;
    for (const c of cards) {
      if (c.offsetTop !== top) break;
      n++;
    }
    return Math.max(1, n);
  }

  function move(to: number) {
    selected = Math.max(0, Math.min(items.length - 1, to));
    tick().then(() => listEl?.querySelector(".sel")?.scrollIntoView({ block: "nearest" }));
  }

  function onKey(e: KeyboardEvent) {
    const cols = columns();
    const cur = items[selected];
    switch (e.key) {
      case "ArrowDown":
        move(selected + cols);
        break;
      case "ArrowUp":
        move(selected - cols);
        break;
      case "ArrowRight":
        if (view !== "grid") return;
        move(selected + 1);
        break;
      case "ArrowLeft":
        if (view !== "grid") return;
        move(selected - 1);
        break;
      case "Enter":
        if (cur) app.openNote(cur.path);
        break;
      case " ":
        if (cur) app.quickLook = cur.path;
        break;
      case "Backspace":
        if (!e.metaKey || !cur) return;
        app.trashEntry(cur.path);
        break;
      default:
        return;
    }
    e.preventDefault();
    e.stopPropagation();
  }
</script>

<div class="library" data-testid="library">
  <div class="toolbar">
    <input class="field filter" type="search" placeholder="Filter by title, tag, folder" bind:value={query} onkeydown={(e) => {
      if (e.key === "ArrowDown" || e.key === "Enter") {
        e.preventDefault();
        listEl?.focus();
        if (e.key === "Enter" && items[selected]) app.openNote(items[selected].path);
      }
    }} />
    <select class="field" aria-label="Folder" value={app.state.library_folder ?? "\u0000"} onchange={(e) => {
      const v = (e.currentTarget as HTMLSelectElement).value;
      app.state.library_folder = v === "\u0000" ? null : v;
      stateChanged();
    }}>
      <option value={"\u0000"}>All folders</option>
      {#each folders as f (f)}
        <option value={f}>{f === "" ? "/ (root)" : " ".repeat(f.split("/").length - 1) + f.split("/").pop()}</option>
      {/each}
    </select>
    {#if tags.length}
      <select class="field" aria-label="Tag" value={app.state.library_tag ?? ""} onchange={(e) => {
        const v = (e.currentTarget as HTMLSelectElement).value;
        app.state.library_tag = v || null;
        stateChanged();
      }}>
        <option value="">All tags</option>
        {#each tags as t (t)}<option value={t}>#{t}</option>{/each}
      </select>
    {/if}
    <select class="field" aria-label="Sort by" value={app.state.library_sort} onchange={(e) => {
      app.state.library_sort = (e.currentTarget as HTMLSelectElement).value as typeof app.state.library_sort;
      stateChanged();
    }}>
      <option value="modified">Modified</option>
      <option value="created">Created</option>
      <option value="title">Title</option>
      <option value="words">Words</option>
    </select>
    <button class="icon-btn" title={app.state.library_desc ? "Descending" : "Ascending"} aria-label="Sort direction" onclick={() => {
      app.state.library_desc = !app.state.library_desc;
      stateChanged();
    }}>
      <span class="dir" class:asc={!app.state.library_desc}><Icon name="arrowRight" size={14} /></span>
    </button>
    <span class="spacer"></span>
    <button class="icon-btn" class:on={view === "list"} aria-label="List view" aria-pressed={view === "list"} onclick={() => setView("list")}><Icon name="list" /></button>
    <button class="icon-btn" class:on={view === "grid"} aria-label="Grid view" aria-pressed={view === "grid"} onclick={() => setView("grid")}><Icon name="grid" /></button>
  </div>

  <div class="items {view}" role="listbox" tabindex="0" aria-label="Notes" bind:this={listEl} onkeydown={onKey}>
    {#each items as n, i (n.path)}
      <div
        class={view === "grid" ? "card" : "row"}
        class:sel={i === selected}
        role="option"
        tabindex="-1"
        aria-selected={i === selected}
        onclick={() => {
          selected = i;
          listEl?.focus();
        }}
        ondblclick={() => app.openNote(n.path)}
        onkeydown={() => {}}
        oncontextmenu={(e) => {
          e.preventDefault();
          selected = i;
          app.entryMenu(e.clientX, e.clientY, app.findNode(n.path));
        }}
      >
        {#if view === "grid" && n.first_image}
          <div class="thumb"><img src={n.first_image} alt="" loading="lazy" /></div>
        {/if}
        <div class="meta">
          <div class="line1">
            <button class="title" onclick={() => app.openNote(n.path)}>{n.title}</button>
            {#if n.folder && view !== "grid"}<span class="muted small">{n.folder}</span>{/if}
          </div>
          {#if n.excerpt}<p class="excerpt muted">{n.excerpt}</p>{/if}
          <div class="line3 muted small">
            {#each n.tags as t (t)}<span class="tag">#{t}</span>{/each}
            <span>{relativeTime(n.modified)}</span>
            <span>· {plural(n.words, "word")}</span>
          </div>
        </div>
      </div>
    {:else}
      <p class="muted empty">{app.notes.length ? "No notes match" : "No notes yet"}</p>
    {/each}
  </div>
  <footer class="hint muted small">↵ open · Space quick look · ⌘⌫ move to Trash</footer>
</div>

<style>
  .library {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--bg);
  }

  .toolbar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 20px;
    border-bottom: 1px solid var(--border);
  }

  .filter {
    width: 240px;
  }

  .spacer {
    flex: 1;
  }

  .dir {
    display: inline-flex;
    transform: rotate(90deg);
  }

  .dir.asc {
    transform: rotate(-90deg);
  }

  .items {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 8px 12px 20px;
    outline: none;
  }

  .items.grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
    align-content: start;
    gap: 12px;
    padding: 16px 20px;
  }

  .row {
    padding: 10px 12px;
    border-radius: var(--radius);
  }

  .card {
    display: flex;
    flex-direction: column;
    border: 1px solid var(--border);
    border-radius: 8px;
    overflow: hidden;
    min-height: 220px;
  }

  .row:hover,
  .card:hover {
    background: var(--hover);
  }

  .items:focus .sel,
  .sel {
    background: var(--pill);
  }

  .items:focus .sel {
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--accent) 45%, transparent);
  }

  .thumb {
    height: 110px;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    background: var(--pill);
  }

  .thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .card .meta {
    flex: 1;
    display: flex;
    flex-direction: column;
    padding: 12px 14px;
  }

  .card .excerpt {
    flex: 1;
    -webkit-line-clamp: 8;
    line-clamp: 8;
  }

  .line1 {
    display: flex;
    align-items: baseline;
    gap: 8px;
    min-width: 0;
  }

  .title {
    font-weight: 500;
    text-align: left;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .title:hover {
    text-decoration: underline;
  }

  .excerpt {
    margin: 3px 0;
    font-size: 12px;
    overflow: hidden;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
  }

  .line3 {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .tag {
    color: var(--accent);
  }

  .small {
    font-size: 12px;
  }

  .empty {
    padding: 12px;
  }

  .hint {
    padding: 6px 20px;
    border-top: 1px solid var(--border);
  }
</style>
