<script lang="ts">
  import { app } from "./lib/stores.svelte";
  import TitleBar from "./components/TitleBar.svelte";
  import Sidebar from "./components/Sidebar.svelte";
  import NoteView from "./components/NoteView.svelte";
  import Home from "./components/home/Home.svelte";
  import Library from "./components/Library.svelte";
  import Palette from "./components/Palette.svelte";
  import Settings from "./components/Settings.svelte";
  import About from "./components/About.svelte";
  import Dialog from "./components/Dialog.svelte";
  import Toasts from "./components/Toasts.svelte";
  import Menu from "./components/Menu.svelte";
  import Welcome from "./components/Welcome.svelte";
  import NotePanel from "./components/NotePanel.svelte";
  import QuickLook from "./components/QuickLook.svelte";
  import TaskList from "./components/TaskList.svelte";
  import ImageCleanup from "./components/ImageCleanup.svelte";
  import Presentation from "./components/Presentation.svelte";

  const sidebarShown = $derived(app.hasWorkspace && app.config.ui.sidebar_visible && !app.bare);
  let resizing = $state(false);

  $effect(() => app.syncZen());

  function startResize(e: PointerEvent, key: "sidebar_width" | "note_panel_width") {
    e.preventDefault();
    const startX = e.clientX;
    const startW = app.config.ui[key];
    const dir = key === "sidebar_width" ? 1 : -1;
    resizing = true;
    const move = (ev: PointerEvent) => {
      app.config.ui[key] = Math.round(Math.max(200, Math.min(420, startW + dir * (ev.clientX - startX))));
    };
    const up = () => {
      resizing = false;
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      app.configChanged();
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  }
</script>

<svelte:window onkeydown={(e) => app.handleKey(e)} />

{#if app.ready}
  <div
    class="shell"
    class:focus-mode={app.bare}
    class:with-sidebar={sidebarShown}
    class:with-panel={app.notePanelShown && !app.notePanelFloats}
    class:resizing
    inert={app.presenting}
    style:--sidebar-width="{sidebarShown ? app.config.ui.sidebar_width : 0}px"
  >
    {#if app.hasWorkspace}
      <TitleBar sidebarShown={sidebarShown} />
      {#if sidebarShown}
        <Sidebar />
        <div class="sidebar-edge" role="separator" aria-orientation="vertical" onpointerdown={(e) => startResize(e, "sidebar_width")}>
          <span class="sidebar-grip"></span>
        </div>
      {/if}
      <main class="main">
        {#if app.view === "home"}
          {#if app.homeKind === "library"}
            <Library />
          {:else}
            <Home />
          {/if}
        {/if}
        <NoteView />
      </main>
      {#if app.notePanelShown}
        {#if !app.notePanelFloats}
          <div class="sidebar-edge panel-edge" role="separator" aria-orientation="vertical" onpointerdown={(e) => startResize(e, "note_panel_width")}>
            <span class="sidebar-grip"></span>
          </div>
        {/if}
        <NotePanel />
      {/if}
    {:else}
      <div class="empty-window" data-tauri-drag-region></div>
      <Welcome />
    {/if}
  </div>

  {#if app.presenting}<Presentation />{/if}
  {#if app.palette}
    {#key app.palette}
      <Palette source={app.palette} />
    {/key}
  {/if}
  {#if app.settingsOpen}<Settings />{/if}
  {#if app.aboutOpen}<About />{/if}
  {#if app.taskListOpen}<TaskList />{/if}
  {#if app.imageCleanupOpen}<ImageCleanup />{/if}
  {#if app.noteVersion}<QuickLook path={app.noteVersion.path} version={app.noteVersion} />{/if}
  {#if app.quickLook}<QuickLook path={app.quickLook} />{/if}
  {#if app.menu}
    {#key app.menu}
      <Menu request={app.menu} />
    {/key}
  {/if}
  {#if app.dialog}
    {#key app.dialog}
      <Dialog request={app.dialog} />
    {/key}
  {/if}
  <Toasts />
{/if}

<style>
  /* Like zora: the sidebar and the title band share one material; the main area is a pane set
     into the window below the band, with a rounded corner and hairline edges. */
  .shell {
    position: relative;
    display: flex;
    height: 100vh;
    overflow: hidden;
    background: var(--sidebar-bg);
  }

  .shell.focus-mode {
    background: var(--bg);
  }

  .shell.resizing,
  .shell.resizing :global(*) {
    cursor: col-resize !important;
  }

  /* No line of its own: the pane's left edge is the divider. Only a grab area for resizing,
     with a small grip in its vertical middle. */
  .sidebar-edge {
    position: relative;
    flex: 0 0 0;
    z-index: 6;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .sidebar-grip {
    position: relative;
    z-index: 1;
    flex: none;
    width: 4px;
    height: 32px;
    border-radius: 2px;
    background: var(--border);
    pointer-events: none;
    transform: translateX(-6px);
    transition: background-color 120ms var(--ease-out);
  }

  .sidebar-edge:hover .sidebar-grip,
  .shell.resizing .sidebar-grip {
    background: var(--text-muted);
  }

  .sidebar-edge::after {
    content: "";
    position: absolute;
    inset: 0 -4px 0 -10px;
    cursor: col-resize;
  }

  .main {
    position: relative;
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    margin-top: var(--titlebar-height);
    background: var(--bg);
    border-top: 1px solid var(--border);
    overflow: hidden;
    transition: border-radius 200ms var(--ease-out);
  }

  .shell.with-sidebar .main {
    border-left: 1px solid var(--border);
    border-top-left-radius: var(--radius-pane);
  }

  .shell.with-panel .main {
    border-right: 1px solid var(--border);
    border-top-right-radius: var(--radius-pane);
  }

  /* The note panel's edge mirrors the sidebar's: the grip sits on the panel's side. */
  .panel-edge .sidebar-grip {
    transform: translateX(6px);
  }

  .panel-edge::after {
    inset: 0 -10px 0 -4px;
  }

  /* Focus and zen mode: the note fills the window; the bar appears on hover over it. */
  .shell.focus-mode .main {
    margin-top: 0;
    padding-top: var(--titlebar-height);
    border-top: none;
  }

  .empty-window {
    position: absolute;
    inset: 0;
    background: var(--bg);
  }
</style>
