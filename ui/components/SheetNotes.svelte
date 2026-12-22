<script lang="ts">
  // What a spreadsheet note holds besides its tables (SPEC §8.11): charts, text and formulas in
  // it, shown beside the grid by the same preview as in any other note.
  import { onMount } from "svelte";
  import { mountPreview } from "../lib/preview";
  import type { PreviewHandle } from "../lib/editor/types";
  import { app } from "../lib/stores.svelte";

  let { html }: { html: string } = $props();

  let el: HTMLElement | undefined = $state();
  let preview = $state.raw<PreviewHandle | null>(null);

  onMount(() => {
    const none = () => {};
    // There is no editor to scroll along, and no readable column to leave.
    const handle = mountPreview(el!, { ...app.previewHost(), onScroll: none, isChartWide: () => false, onWideChart: none });
    preview = handle;
    return () => handle.destroy();
  });

  $effect(() => {
    preview?.setStrikeDone(app.config.ui.strike_done_tasks);
    preview?.setEditable(app.config.ui.preview_editing);
    preview?.setClickableLinks(app.config.ui.clickable_links);
  });

  $effect(() => {
    if (preview && app.rendered && app.currentPath) preview.update({ ...app.rendered, html }, app.currentPath);
  });
</script>

<aside class="sheet-notes" aria-label="Charts and text" data-testid="sheet-notes" style:zoom={app.zoomFactor} bind:this={el}></aside>

<style>
  .sheet-notes {
    flex: 0 0 min(40%, 440px);
    min-width: 0;
    height: auto;
    border-left: 1px solid var(--border);
  }

  .sheet-notes > :global(:is(.markdown-body, .nodio-append)) {
    padding-inline: 20px;
  }

  .sheet-notes > :global(.markdown-body) {
    padding-top: 16px;
  }

  .sheet-notes :global([data-tool="wide-chart"]) {
    display: none;
  }
</style>
