<script lang="ts">
  import { app, CONFIG_PATH } from "../lib/stores.svelte";
  import { onMount, untrack } from "svelte";
  import { api, type Mode } from "../lib/api";
  import Icon from "./Icon.svelte";
  import RecordingIndicator from "./RecordingIndicator.svelte";

  let { sidebarShown }: { sidebarShown: boolean } = $props();

  const crumbs = $derived.by(() => {
    const p = app.currentPath;
    if (!p || app.view !== "note") return [] as { label: string; path: string }[];
    if (p === CONFIG_PATH) return [];
    const parts = p.split("/").slice(0, -1);
    return parts.map((label, i) => ({ label, path: parts.slice(0, i + 1).join("/") }));
  });

  const title = $derived(
    app.view === "note" && app.currentPath ? app.currentTitle : app.homeKind === "library" ? "Library" : "Home",
  );
  const pinned = $derived(!!app.currentPath && app.state.pinned.includes(app.currentPath));
  const modeIcon = $derived(app.config.ui.mode === "light" ? "sun" : app.config.ui.mode === "dark" ? "moon" : "contrast");

  // Zen mode hides the bar and the traffic lights; the pointer at the top of the window brings
  // both back until it has been away for a moment, or typing goes on (as in kayet).
  const HIDE_DELAY_MS = 800;
  let bar: HTMLElement | undefined = $state();
  let atTop = $state(false);
  let revealed = $state(false);
  let hideTimer: ReturnType<typeof setTimeout> | undefined;

  function reveal() {
    clearTimeout(hideTimer);
    hideTimer = undefined;
    revealed = true;
  }

  function hideSoon() {
    if (!revealed || hideTimer !== undefined) return;
    hideTimer = setTimeout(() => {
      hideTimer = undefined;
      // A menu opened from the bar or a focused control keeps it.
      if (app.menu || bar?.contains(document.activeElement)) hideSoon();
      else revealed = false;
    }, HIDE_DELAY_MS);
  }

  function pointerAt(top: boolean) {
    atTop = top;
    if (!app.zen) return;
    if (top) reveal();
    else hideSoon();
  }

  function onKey(e: KeyboardEvent) {
    if (!app.zen || e.metaKey || e.ctrlKey || bar?.contains(e.target as Node)) return;
    clearTimeout(hideTimer);
    hideTimer = undefined;
    revealed = false;
  }

  $effect(() => {
    // Turned on with the bar's icon, it stays until the pointer leaves it.
    if (app.zen) revealed = untrack(() => atTop);
  });

  const barShown = $derived(!app.zen || revealed);
  let lightsShown = true;
  $effect(() => {
    if (barShown === lightsShown) return;
    lightsShown = barShown;
    api.setTrafficLights(barShown).catch(() => {});
  });

  onMount(() => {
    const leave = () => pointerAt(false);
    document.documentElement.addEventListener("mouseleave", leave);
    return () => {
      document.documentElement.removeEventListener("mouseleave", leave);
      clearTimeout(hideTimer);
    };
  });

  function revealFolder(path: string) {
    app.expandTo(path + "/x");
    app.selected = path;
    app.focusSidebar();
  }

  function appearanceMenu(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const modes: [Mode, string][] = [
      ["system", "System"],
      ["light", "Light"],
      ["dark", "Dark"],
    ];
    app.openMenu({
      x: r.right,
      y: r.bottom + 4,
      alignRight: true,
      items: [
        ...modes.map(([m, label]) => ({ label, checked: app.config.ui.mode === m, run: () => app.setMode(m) })),
        { separator: true },
        { label: "Switch Theme…", run: () => app.togglePalette("theme") },
      ],
    });
  }

  function onDouble(e: MouseEvent) {
    // Double click on empty title bar zooms the window, like native title bars.
    if ((e.target as HTMLElement).closest("button")) return;
    import("@tauri-apps/api/window").then(({ getCurrentWindow }) => getCurrentWindow().toggleMaximize().catch(() => {}));
  }
</script>

{#snippet previewWidth()}
  <button
    class="icon-btn"
    title={app.config.ui.preview_full_width ? "Narrow Preview" : "Expand Preview to Full Width"}
    aria-label={app.config.ui.preview_full_width ? "Narrow Preview" : "Expand Preview"}
    onclick={() => app.togglePreviewWidth()}
  >
    <Icon name={app.config.ui.preview_full_width ? "narrow" : "widen"} />
  </button>
{/snippet}

<svelte:window onmousemove={(e) => pointerAt(e.clientY <= (bar?.offsetHeight ?? 0))} onkeydown={onKey} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<header
  class="titlebar"
  class:hide={app.focusMode}
  class:zen={app.zen}
  class:revealed
  bind:this={bar}
  data-tauri-drag-region
  ondblclick={onDouble}
  onfocusin={() => app.zen && reveal()}
  onfocusout={() => app.zen && !atTop && hideSoon()}
>
  <div class="left" class:aligned={sidebarShown} data-tauri-drag-region>
    <button class="icon-btn" title="Toggle Sidebar (⌘\)" aria-label="Toggle Sidebar" aria-pressed={sidebarShown} onclick={() => app.toggleSidebar()}>
      <Icon name="sidebar" />
    </button>
    <button class="icon-btn" title="Back (⌘[)" aria-label="Back" disabled={!app.canGoBack} onclick={() => app.goBack()}>
      <Icon name="arrowLeft" />
    </button>
    <button class="icon-btn" title="Forward (⌘])" aria-label="Forward" disabled={!app.canGoForward} onclick={() => app.goForward()}>
      <Icon name="arrowRight" />
    </button>
  </div>

  <nav class="crumbs" class:aligned={sidebarShown} data-tauri-drag-region aria-label="Breadcrumb">
    {#each crumbs as c (c.path)}
      <button class="crumb" onclick={() => revealFolder(c.path)}>{c.label}</button>
      <span class="sep" aria-hidden="true">/</span>
    {/each}
    <span class="current" data-tauri-drag-region data-testid="breadcrumb-title">{title}</span>
    {#if app.dirty && !app.autosave && app.view === "note"}
      <span class="edited" data-tauri-drag-region>· edited</span>
    {/if}
  </nav>

  <div class="right" data-tauri-drag-region>
    {#if app.recording}
      <span class="recording"><RecordingIndicator status={app.transcription} onstop={() => app.stopTranscription()} /></span>
    {:else if app.canTranscribe}
      <button class="icon-btn" title="Start Transcription" aria-label="Start Transcription" data-testid="start-transcription" onclick={() => app.startTranscription()}>
        <Icon name="mic" />
      </button>
    {/if}
    <button class="icon-btn" title="Command Palette (⌘K)" aria-label="Command Palette" onclick={() => app.togglePalette("commands")}>
      <Icon name="command" />
    </button>
    {#if app.hasNote && !app.isConfigNote}
      <button
        class="icon-btn"
        class:on={pinned}
        title={pinned ? "Unpin (⌘⇧D)" : "Pin (⌘⇧D)"}
        aria-label={pinned ? "Unpin note" : "Pin note"}
        aria-pressed={pinned}
        onclick={() => app.togglePin(app.currentPath!)}
      >
        <Icon name="pin" />
      </button>
    {/if}
    <button
      class="icon-btn"
      title={app.singleVariant ? "This theme has a single appearance" : "Appearance (⌘⇧L)"}
      aria-label="Appearance"
      disabled={app.singleVariant}
      onclick={appearanceMenu}
    >
      <Icon name={modeIcon} />
    </button>
    {#if app.onHomeSummary}
      <button
        class="icon-btn"
        title={app.config.ui.home_full_width ? "Narrow Home" : "Expand Home to Full Width"}
        aria-label={app.config.ui.home_full_width ? "Narrow Home" : "Expand Home"}
        onclick={() => app.toggleHomeWidth()}
      >
        <Icon name={app.config.ui.home_full_width ? "narrow" : "widen"} />
      </button>
    {/if}
    {#if app.hasNote && !app.isConfigNote}
      {#if !app.isSheetNote}
        <button class="icon-btn" title="Insert Image…" aria-label="Insert Image" onclick={() => app.insertImage()}>
          <Icon name="image" />
        </button>
      {/if}
      {#if app.canZen}
        <button
          class="icon-btn"
          class:on={app.zen}
          title={app.zen ? "Leave Zen Mode" : "Zen Mode"}
          aria-label="Zen Mode"
          aria-pressed={app.zen}
          data-testid="toggle-zen"
          onclick={() => app.toggleZen()}
        >
          <Icon name="zen" />
        </button>
      {/if}
      {#if !app.readMode && !app.isSheetNote}
        <button
          class="icon-btn"
          class:on={app.config.editor.line_wrapping}
          title={app.config.editor.line_wrapping ? "Unwrap Lines" : "Wrap Lines"}
          aria-label="Wrap Lines"
          aria-pressed={app.config.editor.line_wrapping}
          data-testid="toggle-wrap"
          onclick={() => app.toggleLineWrapping()}
        >
          <Icon name={app.config.editor.line_wrapping ? "wrap" : "noWrap"} />
        </button>
        <!-- Zen mode always has the centered column. -->
        {#if !app.zen}
          <button
            class="icon-btn"
            title={app.config.ui.editor_full_width ? "Narrow Editor" : "Expand Editor to Full Width"}
            aria-label={app.config.ui.editor_full_width ? "Narrow Editor" : "Expand Editor"}
            onclick={() => app.toggleEditorWidth()}
          >
            <Icon name={app.config.ui.editor_full_width ? "narrow" : "widen"} />
          </button>
        {/if}
      {:else if !app.sideBySide && !app.isSheetNote}
        <!-- One at a time: the preview's width toggle takes the editor's slot, so it never moves. -->
        {@render previewWidth()}
      {/if}
      <button
        class="icon-btn"
        class:on={!app.readMode}
        title={app.isSheetNote ? (app.readMode ? "Show Markdown (⌘E)" : "Show Spreadsheet (⌘E)") : app.readMode ? "Show Editor (⌘E)" : !app.sideBySide ? "Show Preview (⌘E)" : app.canToggleEditor ? "Hide Editor (⌘E)" : "Show the preview to hide the editor"}
        aria-label="Toggle Editor"
        aria-pressed={!app.readMode}
        disabled={!app.canToggleEditor}
        onclick={() => app.toggleReadMode()}
      >
        <Icon name={app.readMode ? "pencilOff" : "pencil"} />
      </button>
      {#if app.previewShown && app.sideBySide}
        {@render previewWidth()}
      {/if}
      {#if app.isSheetNote}
        <!-- In the eye's place: the sheet is what a spreadsheet note shows instead of a preview. -->
        <button
          class="icon-btn"
          class:on={app.sheetShown}
          title={app.sheetShown ? "Show Markdown (⌘⇧P)" : "Show Spreadsheet (⌘⇧P)"}
          aria-label="Toggle Spreadsheet"
          aria-pressed={app.sheetShown}
          onclick={() => app.togglePreview()}
        >
          <Icon name="table" />
        </button>
      {:else}
        <button
          class="icon-btn"
          class:on={app.previewShown}
          title={!app.sideBySide ? (app.previewShown ? "Show Editor (⌘⇧P)" : "Show Preview (⌘⇧P)") : app.canTogglePreview ? "Toggle Preview (⌘⇧P)" : "Show the editor to hide the preview"}
          aria-label="Toggle Preview"
          aria-pressed={app.previewShown}
          disabled={!app.canTogglePreview}
          onclick={() => app.togglePreview()}
        >
          <Icon name={app.previewShown ? "eye" : "eyeOff"} />
        </button>
      {/if}
      {#if app.canPresent}
        <button class="icon-btn" title="Present as Slides" aria-label="Present as Slides" data-testid="start-presentation" onclick={() => app.togglePresentation()}>
          <Icon name="present" />
        </button>
      {/if}
      <button
        class="icon-btn"
        class:on={app.notePanelShown}
        title="Toggle Note Panel (⌘⌥\)"
        aria-label="Toggle Note Panel"
        aria-pressed={app.notePanelShown}
        onclick={() => app.toggleNotePanel()}
      >
        <Icon name="notePanel" />
      </button>
    {/if}
    <button class="icon-btn" title="Settings (⌘,)" aria-label="Settings" onclick={() => app.openSettings()}>
      <Icon name="settings" />
    </button>
  </div>
</header>

<style>
  .titlebar {
    position: absolute;
    inset: 0 0 auto 0;
    z-index: 20;
    height: var(--titlebar-height);
    display: flex;
    align-items: center;
    gap: 8px;
    /* The 1px top padding lines the controls up with the traffic lights, which sit a little
       below the bar's middle (as in zora). */
    padding: 1px 12px 0 var(--traffic-lights);
  }

  .titlebar.hide,
  .titlebar.zen {
    opacity: 0;
    transition: opacity var(--fade);
  }

  .titlebar.hide:hover,
  .titlebar.hide:focus-within,
  .titlebar.zen.revealed {
    opacity: 1;
    background: var(--bar-bg);
    -webkit-backdrop-filter: saturate(180%) blur(20px);
    backdrop-filter: saturate(180%) blur(20px);
  }

  .left,
  .right {
    display: flex;
    align-items: center;
    gap: 2px;
    flex: none;
  }

  .crumbs {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 4px;
    overflow: hidden;
    white-space: nowrap;
    font-size: 13px;
  }

  /* With the sidebar shown, the controls fill the bar above it, so the breadcrumb starts at the
     main area's left edge. */
  .left.aligned {
    width: calc(var(--sidebar-width) + 1px + 24px - var(--traffic-lights) - 8px);
  }

  .crumb {
    color: var(--text-muted);
    padding: 2px 4px;
    border-radius: var(--radius);
    max-width: 180px;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .crumb {
    transition: color var(--fade), background-color var(--fade);
  }

  .crumb:hover {
    color: var(--text);
    background: var(--hover);
  }

  .sep {
    color: var(--text-muted);
    opacity: 0.6;
  }

  .current {
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    padding: 2px 0;
  }

  .edited {
    color: var(--text-muted);
  }

  .recording {
    display: inline-flex;
    margin-right: 6px;
  }
</style>
