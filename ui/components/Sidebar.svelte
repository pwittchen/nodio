<script lang="ts">
  import { tick } from "svelte";
  import type { TreeNode } from "../lib/api";
  import { app } from "../lib/stores.svelte";
  import { baseName, folderOf, stem, tildePath } from "../lib/util";
  import Icon from "./Icon.svelte";
  import GitIndicator from "./GitIndicator.svelte";
  import McpIndicator from "./McpIndicator.svelte";

  interface Row {
    node: TreeNode;
    depth: number;
  }

  let treeEl: HTMLElement | undefined = $state();
  let dropTarget = $state<string | null>(null);
  let pinDropBefore = $state<string | null | undefined>(undefined);

  const rows = $derived.by(() => {
    const out: Row[] = [];
    const walk = (node: TreeNode, depth: number) => {
      for (const c of app.sortedChildren(node)) {
        out.push({ node: c, depth });
        if (c.kind === "folder" && app.state.expanded.includes(c.path)) walk(c, depth + 1);
      }
    };
    if (app.tree) walk(app.tree, 0);
    return out;
  });

  const pinned = $derived(
    app.state.pinned.map((path) => ({ path, title: app.titleOf(path), exists: app.noteExists(path) })).filter((p) => p.exists),
  );

  function select(path: string) {
    app.selected = path;
  }

  function activate(node: TreeNode) {
    select(node.path);
    if (node.kind === "folder") app.expand(node.path, !app.isExpanded(node.path));
    else if (node.kind === "note") app.openNote(node.path);
    else app.revealInFinder(node.path);
  }

  function onRowClick(e: MouseEvent, node: TreeNode) {
    if (app.renaming === node.path) return;
    if (node.kind === "other") {
      select(node.path);
      import("../lib/api").then(({ api }) => api.openWithDefaultApp(node.path).catch(() => {}));
      return;
    }
    activate(node);
    if (e.detail === 1) treeEl?.focus({ preventScroll: true });
  }

  function onKey(e: KeyboardEvent) {
    if (app.renaming) return;
    const i = rows.findIndex((r) => r.node.path === app.selected);
    const cur = i >= 0 ? rows[i] : null;
    const move = (j: number) => {
      const r = rows[Math.max(0, Math.min(rows.length - 1, j))];
      if (r) {
        select(r.node.path);
        tick().then(() => treeEl?.querySelector(".row.selected")?.scrollIntoView({ block: "nearest" }));
      }
    };
    switch (e.key) {
      case "ArrowDown":
        move(i + 1);
        break;
      case "ArrowUp":
        move(i < 0 ? rows.length - 1 : i - 1);
        break;
      case "ArrowRight":
        if (cur?.node.kind === "folder") {
          if (!app.isExpanded(cur.node.path)) app.expand(cur.node.path, true);
          else move(i + 1);
        }
        break;
      case "ArrowLeft":
        if (cur?.node.kind === "folder" && app.isExpanded(cur.node.path)) app.expand(cur.node.path, false);
        else if (cur) {
          const parent = folderOf(cur.node.path);
          if (parent) select(parent);
        }
        break;
      case "Enter":
        if (!cur) return;
        if (cur.node.kind === "note" && cur.node.path !== app.currentPath) app.openNote(cur.node.path);
        else app.startRename(cur.node.path);
        break;
      case "Backspace":
        if (!e.metaKey || !cur) return;
        app.trashEntry(cur.node.path);
        break;
      case "Escape":
        if (app.currentPath) app.focusEditor();
        else (document.activeElement as HTMLElement | null)?.blur();
        break;
      default:
        return;
    }
    e.preventDefault();
    e.stopPropagation();
  }

  function renameAction(input: HTMLInputElement, node: TreeNode) {
    input.value = node.kind === "note" ? stem(node.name) : node.name;
    input.focus();
    input.select();
    let done = false;
    const commit = () => {
      if (done) return;
      done = true;
      app.commitRename(node.path, input.value);
    };
    const onKeyDown = (e: KeyboardEvent) => {
      e.stopPropagation();
      if (e.key === "Enter") {
        e.preventDefault();
        commit();
      } else if (e.key === "Escape") {
        e.preventDefault();
        done = true;
        app.renaming = null;
        treeEl?.focus();
      }
    };
    input.addEventListener("keydown", onKeyDown);
    input.addEventListener("blur", commit);
    return {
      destroy() {
        input.removeEventListener("keydown", onKeyDown);
        input.removeEventListener("blur", commit);
      },
    };
  }

  // ── drag and drop (move entries; reorder pinned)
  /* Pointer events, not HTML5 drag and drop: in the app's webview Tauri's native drag handling
     (needed for file drops from Finder) swallows the HTML5 drag events (as in Settings). */

  interface Drag {
    kind: "tree" | "pin";
    path: string;
    label: string;
    x: number;
    y: number;
    moved: boolean;
  }

  const EXPAND_DELAY = 600;
  const EDGE = 28;

  let drag: Drag | null = null;
  let ghost = $state<{ label: string; x: number; y: number } | null>(null);
  let scrollEl: HTMLElement | undefined = $state();
  let hoverFolder: { path: string; timer: ReturnType<typeof setTimeout> } | null = null;
  let scrollSpeed = 0;
  let scrollFrame = 0;

  /** The folder an entry dragged to `path`'s row would land in. */
  function dirForPath(path: string, kind: string | undefined): string {
    return kind === "folder" ? path : folderOf(path);
  }

  /** Whether `path` can move into `dir` (not where it already is, not into itself). */
  function canMove(path: string, dir: string): boolean {
    return folderOf(path) !== dir && !(dir === path || dir.startsWith(path + "/"));
  }

  function onPointerDown(e: PointerEvent, kind: Drag["kind"], path: string, label: string) {
    if (e.button !== 0 || e.ctrlKey || app.renaming) return;
    if (kind === "tree" && (e.target as HTMLElement).closest("button, input")) return;
    if ((e.target as HTMLElement).closest(".acts")) return;
    drag = { kind, path, label, x: e.clientX, y: e.clientY, moved: false };
    window.addEventListener("pointermove", onPointerMove, true);
    window.addEventListener("pointerup", onPointerUp, true);
    window.addEventListener("pointercancel", cancelDrag, true);
    window.addEventListener("keydown", onDragKey, true);
  }

  function onPointerMove(e: PointerEvent) {
    if (!drag) return;
    if (!drag.moved) {
      if (Math.hypot(e.clientX - drag.x, e.clientY - drag.y) < 4) return;
      drag.moved = true;
    }
    e.preventDefault();
    ghost = { label: drag.label, x: e.clientX, y: e.clientY };
    const el = document.elementFromPoint(e.clientX, e.clientY) as HTMLElement | null;
    if (drag.kind === "tree") trackTree(el);
    else trackPinned(el, e.clientY);
    autoScroll(e.clientY);
  }

  function trackTree(el: HTMLElement | null) {
    const row = el?.closest<HTMLElement>(".tree .row[data-path]");
    let dir: string | null = null;
    if (row) dir = dirForPath(row.dataset.path!, row.dataset.kind);
    else if (el?.closest(".scroll")) dir = "";
    dropTarget = dir !== null && canMove(drag!.path, dir) ? dir : null;
    // Hovering a collapsed folder opens it after a moment.
    const folder = row?.dataset.kind === "folder" ? row.dataset.path! : null;
    if (hoverFolder?.path === folder) return;
    if (hoverFolder) clearTimeout(hoverFolder.timer);
    hoverFolder = null;
    if (folder && folder !== drag!.path && !app.isExpanded(folder)) {
      hoverFolder = { path: folder, timer: setTimeout(() => app.expand(folder, true), EXPAND_DELAY) };
    }
  }

  function trackPinned(el: HTMLElement | null, y: number) {
    const list = el?.closest(".pinned");
    if (!list) {
      pinDropBefore = undefined;
      return;
    }
    const row = el?.closest<HTMLElement>(".pinned .row[data-pin]");
    if (!row) {
      pinDropBefore = null;
      return;
    }
    const r = row.getBoundingClientRect();
    const at = pinned.findIndex((p) => p.path === row.dataset.pin);
    const i = y < r.top + r.height / 2 ? at : at + 1;
    pinDropBefore = pinned[i]?.path ?? null;
  }

  /** Scrolls the tree while the pointer is near its top or bottom edge. */
  function autoScroll(y: number) {
    if (!scrollEl) return;
    const r = scrollEl.getBoundingClientRect();
    scrollSpeed = y < r.top + EDGE ? -Math.ceil((r.top + EDGE - y) / 3) : y > r.bottom - EDGE ? Math.ceil((y - r.bottom + EDGE) / 3) : 0;
    if (scrollSpeed && !scrollFrame) {
      const step = () => {
        if (!scrollSpeed || !scrollEl) {
          scrollFrame = 0;
          return;
        }
        scrollEl.scrollTop += scrollSpeed;
        scrollFrame = requestAnimationFrame(step);
      };
      scrollFrame = requestAnimationFrame(step);
    }
  }

  function onPointerUp(e: PointerEvent) {
    const d = drag;
    const target = dropTarget;
    const before = pinDropBefore;
    endDrag();
    if (!d?.moved) return;
    e.preventDefault();
    // The pointerup's click would otherwise open the row or clear the selection.
    const swallow = (ev: MouseEvent) => {
      ev.preventDefault();
      ev.stopPropagation();
    };
    window.addEventListener("click", swallow, { capture: true, once: true });
    setTimeout(() => window.removeEventListener("click", swallow, { capture: true }), 0);
    if (d.kind === "tree" && target !== null) app.moveEntry(d.path, target);
    else if (d.kind === "pin" && before !== undefined && before !== d.path) app.reorderPinned(d.path, before);
  }

  function onDragKey(e: KeyboardEvent) {
    if (e.key !== "Escape" || !drag?.moved) return;
    e.preventDefault();
    e.stopPropagation();
    cancelDrag();
  }

  function cancelDrag() {
    const moved = drag?.moved;
    endDrag();
    if (moved) {
      const swallow = (ev: MouseEvent) => ev.stopPropagation();
      window.addEventListener("click", swallow, { capture: true, once: true });
      setTimeout(() => window.removeEventListener("click", swallow, { capture: true }), 0);
    }
  }

  function endDrag() {
    drag = null;
    ghost = null;
    dropTarget = null;
    pinDropBefore = undefined;
    scrollSpeed = 0;
    if (hoverFolder) clearTimeout(hoverFolder.timer);
    hoverFolder = null;
    window.removeEventListener("pointermove", onPointerMove, true);
    window.removeEventListener("pointerup", onPointerUp, true);
    window.removeEventListener("pointercancel", cancelDrag, true);
    window.removeEventListener("keydown", onDragKey, true);
  }

  $effect(() => endDrag);

  function contextMenu(e: MouseEvent, node: TreeNode | null) {
    e.preventDefault();
    e.stopPropagation();
    if (node) select(node.path);
    app.entryMenu(e.clientX, e.clientY, node);
  }

  /** The workspace in the footer: its whole path (`~/…`) when it fits, else its folder name. */
  const workspacePath = $derived(app.workspace?.path ? tildePath(app.workspace.path) : "");
  const workspaceDir = $derived(baseName((app.workspace?.path ?? "").replace(/\/+$/, "")) || workspacePath);
  let footerEl: HTMLElement | undefined = $state();
  let labelEl: HTMLElement | undefined = $state();
  let pathFits = $state(true);
  const workspaceLabel = $derived(pathFits ? workspacePath : workspaceDir);

  /** Whether the label's text is cut off; exact, as `scrollWidth` rounds sub-pixel overflow away. */
  function labelOverflows(): boolean {
    if (!labelEl) return false;
    const range = document.createRange();
    range.selectNodeContents(labelEl);
    return range.getBoundingClientRect().width > labelEl.getBoundingClientRect().width + 0.01;
  }

  /** Tries the whole path and falls back to the folder name when it would be cut off. */
  function fitWorkspaceLabel() {
    pathFits = true;
    tick().then(() => {
      if (labelOverflows()) pathFits = false;
    });
  }

  $effect(() => {
    void workspacePath;
    fitWorkspaceLabel();
  });

  $effect(() => {
    if (!footerEl) return;
    let width = footerEl.clientWidth;
    const observer = new ResizeObserver(() => {
      if (footerEl && footerEl.clientWidth !== width) {
        width = footerEl.clientWidth;
        fitWorkspaceLabel();
      }
    });
    // Late neighbours (the git status loads after the tree) can squeeze the label too.
    const squeezed = new ResizeObserver(() => {
      if (pathFits && labelOverflows()) pathFits = false;
    });
    observer.observe(footerEl);
    if (labelEl) squeezed.observe(labelEl);
    return () => {
      observer.disconnect();
      squeezed.disconnect();
    };
  });

  function workspaceMenu(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    app.workspaceMenu(r.left, r.top - 4);
  }
</script>

<aside class="sidebar" style:width="{app.config.ui.sidebar_width}px" aria-label="Sidebar">
  <div class="drag-strip" data-tauri-drag-region></div>
  <div class="top">
    <button class="nav-item" class:active={app.view === "home" && app.homeKind === "summary"} onclick={() => app.goHome()}>
      <Icon name="home" /><span>Home</span>
    </button>
    <button class="nav-item" data-testid="sidebar-library" class:active={app.view === "home" && app.homeKind === "library"} onclick={() => app.showHome("library")}>
      <Icon name="library" /><span>Library</span>
    </button>
    <button class="nav-item" onclick={() => app.togglePalette("search")}>
      <Icon name="search" /><span>Search</span>
    </button>
    <button class="nav-item" data-testid="sidebar-new-note" onclick={() => app.newNote()}>
      <Icon name="newNote" /><span>New Note</span>
    </button>
    <button class="nav-item" data-testid="sidebar-new-spreadsheet" onclick={() => app.newSpreadsheet()}>
      <Icon name="table" /><span>New Sheet</span>
    </button>
    {#if app.canCreatePresentation}
      <button class="nav-item" data-testid="sidebar-new-presentation" onclick={() => app.newPresentation()}>
        <Icon name="present" /><span>New Slides</span>
      </button>
    {/if}
    <button class="nav-item" data-testid="sidebar-new-folder" onclick={() => app.newFolder()}>
      <Icon name="newFolder" /><span>New Folder</span>
    </button>
  </div>

  <div
    class="scroll"
    role="presentation"
    data-drop-dir=""
    class:drop={dropTarget === ""}
    bind:this={scrollEl}
    oncontextmenu={(e) => contextMenu(e, null)}
    onclick={(e) => {
      // A click on empty space clears the selection: new notes / folders go to the top level.
      if (!(e.target as HTMLElement).closest(".row, button, input")) app.selected = null;
    }}
  >
    {#if pinned.length > 0}
      <div class="section-head"><span>Pinned</span></div>
      <ul class="pinned" role="list">
        {#each pinned as p, i (p.path)}
          <li
            class="row"
            class:active={app.view === "note" && app.currentPath === p.path}
            class:drop-before={pinDropBefore === p.path}
            class:drop-after={pinDropBefore === null && i === pinned.length - 1}
            data-pin={p.path}
            onpointerdown={(e) => onPointerDown(e, "pin", p.path, p.title)}
          >
            <button class="row-btn" style:padding-left="10px" onclick={() => app.openNote(p.path)} title={p.path}>
              <span class="name">{p.title}</span>
            </button>
            <span class="acts">
              <button class="icon-btn small act on" title="Unpin" aria-label="Unpin {p.title}" aria-pressed="true" onclick={() => app.togglePin(p.path)}>
                <Icon name="pin" size={13} />
              </button>
              <button class="icon-btn small act" title="Move to Trash" aria-label="Move {p.title} to Trash" onclick={() => app.trashEntry(p.path)}>
                <Icon name="trash" size={13} />
              </button>
            </span>
          </li>
        {/each}
      </ul>
    {/if}

    <div class="section-head">
      <span>Notes</span>
      <span class="head-acts">
        <button class="icon-btn small" title="New Note (⌘N)" aria-label="New note" onclick={() => app.newNote()}><Icon name="newNote" size={14} /></button>
        <button class="icon-btn small" title="New Folder (⌘⇧N)" aria-label="New folder" onclick={() => app.newFolder()}><Icon name="newFolder" size={14} /></button>
      </span>
    </div>

    <div
      class="tree"
      role="tree"
      tabindex="0"
      aria-label="Notes"
      bind:this={treeEl}
      onkeydown={onKey}
    >
      {#each rows as { node, depth } (node.path)}
        {@const expanded = node.kind === "folder" && app.state.expanded.includes(node.path)}
        {@const git = app.gitFileStatus(node.path)}
        <div
          class="row {node.kind}{git ? ` git-${git}` : ''}"
          class:selected={app.selected === node.path}
          class:active={app.view === "note" && app.currentPath === node.path}
          class:drop={node.kind === "folder" && dropTarget === node.path}
          role="treeitem"
          aria-label={node.kind === "folder" ? node.name : node.title}
          aria-selected={app.selected === node.path}
          aria-expanded={node.kind === "folder" ? expanded : undefined}
          tabindex="-1"
          data-path={node.path}
          data-kind={node.kind}
          data-drop-dir={node.kind === "folder" ? node.path : undefined}
          onpointerdown={(e) => onPointerDown(e, "tree", node.path, node.kind === "note" ? node.title : node.name)}
          oncontextmenu={(e) => contextMenu(e, node)}
          onclick={(e) => onRowClick(e, node)}
          ondblclick={() => node.kind !== "other" && app.startRename(node.path)}
          onkeydown={() => {}}
          title={node.kind === "note" && node.title !== stem(node.name) ? node.name : undefined}
          style:padding-left="{8 + depth * 14}px"
        >
          <span class="chev" class:open={expanded} aria-hidden="true">
            {#if node.kind === "folder"}<Icon name="chevron" size={12} />{/if}
          </span>
          {#if app.renaming === node.path}
            <input class="rename" use:renameAction={node} spellcheck="false" aria-label="New name" onclick={(e) => e.stopPropagation()} />
          {:else}
            <span class="name">{node.kind === "folder" ? node.name : node.title}</span>
            {#if node.kind === "folder"}
              <button
                class="icon-btn small add"
                title="New note in {node.name}"
                aria-label="New note in {node.name}"
                onclick={(e) => {
                  e.stopPropagation();
                  app.newNote(node.path);
                }}
              >
                <Icon name="plus" size={14} />
              </button>
            {:else if node.kind === "note"}
              {@const isPinned = app.state.pinned.includes(node.path)}
              <span class="acts">
                <button
                  class="icon-btn small act"
                  class:on={isPinned}
                  title={isPinned ? "Unpin" : "Pin"}
                  aria-label="{isPinned ? 'Unpin' : 'Pin'} {node.title}"
                  aria-pressed={isPinned}
                  onclick={(e) => {
                    e.stopPropagation();
                    app.togglePin(node.path);
                  }}
                >
                  <Icon name="pin" size={13} />
                </button>
                <button
                  class="icon-btn small act"
                  title="Move to Trash"
                  aria-label="Move {node.title} to Trash"
                  onclick={(e) => {
                    e.stopPropagation();
                    app.trashEntry(node.path);
                  }}
                >
                  <Icon name="trash" size={13} />
                </button>
              </span>
            {/if}
          {/if}
        </div>
      {/each}
      {#if rows.length === 0}
        <p class="empty">No notes yet</p>
      {/if}
    </div>
  </div>

  {#if ghost}
    <div class="drag-ghost" style:left="{ghost.x + 12}px" style:top="{ghost.y + 8}px" aria-hidden="true">{ghost.label}</div>
  {/if}

  <footer class="footer" bind:this={footerEl}>
    <button class="workspace" title={app.workspace?.path} data-testid="workspace-label" onclick={workspaceMenu}>
      <span bind:this={labelEl}>{workspaceLabel}</span>
      <Icon name="chevronUp" size={12} />
    </button>
    <GitIndicator />
    <McpIndicator />
  </footer>
</aside>

<style>
  .sidebar {
    position: relative;
    flex: none;
    display: flex;
    flex-direction: column;
    min-width: 0;
    padding-top: var(--titlebar-height);
    /* The window's material (App.svelte's shell) shows through, shared with the title band. */
    background: transparent;
  }

  .drag-strip {
    position: absolute;
    inset: 0 0 auto 0;
    height: var(--titlebar-height);
  }

  .top {
    display: flex;
    flex-direction: column;
    gap: 1px;
    padding: 4px 8px 8px;
  }

  .nav-item {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 30px;
    transition: background-color var(--fade);
    padding: 0 8px;
    border-radius: var(--radius);
    color: var(--text);
    text-align: left;
  }

  .nav-item :global(.icon) {
    color: var(--text-muted);
  }

  .nav-item:hover {
    background: var(--hover);
  }

  .nav-item.active {
    background: var(--pill);
  }

  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0 8px 12px;
  }

  .scroll.drop {
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--accent) 50%, transparent);
    border-radius: var(--radius);
  }

  .section-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: 26px;
    margin-top: 8px;
    padding: 0 4px 0 10px;
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--text-muted);
  }

  .head-acts {
    display: flex;
    gap: 2px;
  }

  .section-head .icon-btn {
    opacity: 0;
  }

  .section-head:hover .icon-btn,
  .section-head .icon-btn:focus-visible {
    opacity: 1;
  }

  .pinned {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .tree {
    outline: none;
  }

  .row {
    position: relative;
    display: flex;
    align-items: center;
    gap: 4px;
    height: 28px;
    transition: background-color var(--fade), color var(--fade);
    padding-right: 4px;
    border-radius: var(--radius);
    color: var(--text);
    white-space: nowrap;
  }

  .row:hover {
    background: var(--hover);
  }

  .row.active {
    background: var(--pill);
    color: var(--accent);
  }

  .tree:focus .row.selected:not(.active) {
    background: var(--pill);
  }

  .tree:focus-visible .row.selected {
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--accent) 45%, transparent);
  }

  .row.drop {
    background: color-mix(in srgb, var(--accent) 14%, transparent);
  }

  .row.drop-before {
    box-shadow: inset 0 2px 0 var(--accent);
  }

  .row.drop-after {
    box-shadow: inset 0 -2px 0 var(--accent);
  }

  /* The dragged entry's name, following the pointer. */
  .drag-ghost {
    position: fixed;
    z-index: 100;
    max-width: 220px;
    padding: 3px 8px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text);
    background: var(--bg-elevated);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    box-shadow: var(--shadow-float);
    pointer-events: none;
  }

  .row.other .name {
    color: var(--text-muted);
  }

  /* Git status colors, as in kayet (SPEC §4.5). */
  .row.git-added .name {
    color: var(--git-added);
  }

  .row.git-modified .name,
  .row.git-deleted .name {
    color: var(--git-modified);
  }

  .row.git-conflict .name {
    color: var(--git-conflict);
  }

  .row.git-ignored .name {
    color: var(--text-muted);
  }

  .row-btn {
    display: flex;
    align-items: center;
    width: 100%;
    height: 100%;
    text-align: left;
    color: inherit;
  }

  .chev {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 14px;
    color: var(--text-muted);
    transition: transform var(--fade);
  }

  .chev.open {
    transform: rotate(90deg);
  }

  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .add {
    display: none;
  }

  .row.folder:hover .add {
    display: inline-flex;
  }

  /* Pin and trash, shown over the row's right end on hover (and to the keyboard). */
  .acts {
    display: none;
    flex: none;
    align-items: center;
    gap: 1px;
  }

  .row:hover .acts,
  .row:focus-within .acts {
    display: inline-flex;
  }

  .act.on {
    color: var(--accent);
  }

  .rename {
    flex: 1;
    min-width: 0;
    height: 22px;
    padding: 0 6px;
    font: inherit;
    color: var(--text);
    background: var(--bg-elevated);
    border: 1px solid var(--accent);
    border-radius: 4px;
    outline: none;
    -webkit-user-select: text;
    user-select: text;
  }

  .empty {
    margin: 6px 10px;
    color: var(--text-muted);
  }

  .footer {
    display: flex;
    align-items: center;
    gap: 4px;
    height: 32px;
    flex: none;
    padding: 0 8px;
    border-top: 1px solid var(--border);
  }

  .workspace {
    display: flex;
    align-items: center;
    gap: 4px;
    flex: 0 1 auto;
    min-width: 0;
    height: 22px;
    padding: 0 6px;
    border-radius: var(--radius);
    color: var(--text-muted);
    font-size: 12px;
    font-weight: 500;
  }

  .workspace span {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .workspace:hover {
    color: var(--text);
    background: var(--hover);
  }
</style>
