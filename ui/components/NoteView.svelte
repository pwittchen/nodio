<script lang="ts">
  import { onMount } from "svelte";
  import { createEditor } from "../lib/editor/index";
  import { mountPreview } from "../lib/preview";
  import { app } from "../lib/stores.svelte";
  import Sheet from "./Sheet.svelte";

  let editorEl: HTMLElement | undefined = $state();
  let previewEl: HTMLElement | undefined = $state();
  let splitEl: HTMLElement | undefined = $state();
  let dragging = $state(false);

  const visible = $derived(app.view === "note" && app.currentPath !== null);
  const read = $derived(app.readMode);
  const previewShown = $derived(app.previewShown);
  // The width left beside a docked note panel counts, not the window's.
  const room = $derived(app.windowWidth - (app.notePanelShown && !app.notePanelFloats ? app.config.ui.note_panel_width : 0));
  const overlay = $derived(previewShown && !read && room < 900);
  const split = $derived(Math.max(0.3, Math.min(0.7, app.config.ui.preview_split || 0.5)));

  onMount(() => {
    const editor = createEditor(editorEl!, app.editorHost(), app.editorConfig());
    const preview = mountPreview(previewEl!, app.previewHost());
    app.attachEditor(editor, preview);
    return () => {
      app.detachEditor();
      preview.destroy();
      editor.destroy();
    };
  });

  function startResize(e: PointerEvent) {
    if (!splitEl) return;
    e.preventDefault();
    const rect = splitEl.getBoundingClientRect();
    dragging = true;
    const move = (ev: PointerEvent) => {
      const ratio = (ev.clientX - rect.left) / rect.width;
      app.config.ui.preview_split = Math.round(Math.max(0.3, Math.min(0.7, ratio)) * 1000) / 1000;
    };
    const up = () => {
      dragging = false;
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      app.configChanged();
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  }
</script>

<section
  class="note-view"
  class:hidden={!visible}
  class:read
  class:overlay
  class:with-preview={previewShown && !read && !overlay}
  class:dragging
  aria-hidden={!visible}
>
  {#if app.changedOnDisk}
    <div class="banner" role="alert">
      <span>Changed on disk</span>
      <button class="link-btn" onclick={() => app.reloadFromDisk()}>Reload</button>
      <span class="sep">·</span>
      <button class="link-btn" onclick={() => app.keepMine()}>Keep mine</button>
    </div>
  {/if}
  <div class="split" bind:this={splitEl}>
    <div class="editor-pane" class:full-width={(app.config.ui.editor_full_width && !app.zen) || app.isSheetNote} style:flex-basis={previewShown && !read && !overlay ? `${split * 100}%` : undefined}>
      <div class="editor-host" bind:this={editorEl}></div>
    </div>
    {#if previewShown && !read && !overlay}
      <div class="divider" role="separator" aria-orientation="vertical" onpointerdown={startResize}></div>
    {/if}
    {#if app.sheetShown}
      {#key app.openSeq}<Sheet />{/key}
    {/if}
    <div class="preview-pane" class:shown={previewShown} class:full-width={app.config.ui.preview_full_width} data-testid="preview-pane" bind:this={previewEl} style:zoom={app.zoomFactor}></div>
  </div>
</section>

<style>
  .note-view {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .note-view.hidden {
    display: none;
  }

  .banner {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    height: 30px;
    flex: none;
    font-size: 12px;
    color: var(--text-muted);
    border-bottom: 1px solid var(--border);
    background: color-mix(in srgb, var(--warning) 8%, var(--bg));
  }

  .banner .sep {
    opacity: 0.5;
  }

  .split {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
  }

  .editor-pane {
    position: relative;
    flex: 1 1 0;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }

  .with-preview .editor-pane {
    flex: 0 0 auto;
  }

  .editor-host {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .editor-host > :global(*) {
    flex: 1;
    min-height: 0;
  }

  .divider {
    position: relative;
    flex: 0 0 1px;
    background: var(--border);
    z-index: 5;
  }

  .divider::after {
    content: "";
    position: absolute;
    inset: 0 -4px;
    cursor: col-resize;
  }

  .dragging,
  .dragging :global(*) {
    cursor: col-resize !important;
    user-select: none !important;
  }

  .preview-pane {
    display: none;
    flex: 1 1 0;
    min-width: 0;
    overflow-y: auto;
    background: var(--bg);
  }

  .preview-pane.shown {
    display: block;
  }

  /* Expanded: the text spans the pane instead of the readable column. */
  .preview-pane.full-width :global(:is(.markdown-body, .nodio-append)) {
    max-width: none;
  }

  /* Wide editor: the same editor, without the readable column. */
  .editor-pane.full-width :global(.cm-content) {
    max-width: none;
  }

  .read .editor-pane {
    display: none;
  }

  .overlay .preview-pane.shown {
    position: absolute;
    top: 0;
    right: 0;
    bottom: 0;
    width: max(50%, 340px);
    z-index: 8;
    border-left: 1px solid var(--border);
    box-shadow: var(--shadow-float);
  }
</style>
