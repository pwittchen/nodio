<script lang="ts">
  import { onMount } from "svelte";
  import { api, type UnusedImage } from "../lib/api";
  import { app } from "../lib/stores.svelte";
  import { errorMessage, panelIn } from "../lib/util";

  let images = $state.raw<UnusedImage[]>([]);
  let picked = $state<string[]>([]);
  let loading = $state(true);
  let busy = $state(false);
  let panel: HTMLElement | undefined = $state();

  const totalSize = $derived(images.filter((i) => picked.includes(i.path)).reduce((s, i) => s + i.size, 0));

  onMount(async () => {
    panel?.focus();
    try {
      images = await api.unusedImages();
      picked = images.map((i) => i.path);
    } catch (e) {
      app.toast(errorMessage(e), { kind: "error" });
    }
    loading = false;
  });

  function size(n: number): string {
    if (n < 1024) return `${n} B`;
    if (n < 1024 * 1024) return `${(n / 1024).toFixed(0)} KB`;
    return `${(n / 1024 / 1024).toFixed(1)} MB`;
  }

  function toggle(path: string) {
    picked = picked.includes(path) ? picked.filter((p) => p !== path) : [...picked, path];
  }

  function close() {
    app.imageCleanupOpen = false;
  }

  async function trash() {
    busy = true;
    try {
      await api.trashImages(picked);
      app.toast(`Moved ${picked.length === 1 ? "1 image" : `${picked.length} images`} to Trash`);
      close();
    } catch (e) {
      app.toast(errorMessage(e), { kind: "error" });
    }
    busy = false;
  }
</script>

<div class="scrim" role="presentation">
  <div
    class="panel cleanup"
    role="dialog"
    aria-labelledby="cleanup-title"
    tabindex="-1"
    bind:this={panel}
    in:panelIn
    onkeydown={(e) => {
      e.stopPropagation();
      if (e.key === "Escape") close();
    }}
  >
    <h2 id="cleanup-title">Clean Up Unused Images</h2>
    {#if loading}
      <p class="muted">Looking for images no note uses…</p>
    {:else if images.length === 0}
      <p class="muted">Every image in .img folders is used by a note.</p>
    {:else}
      <p class="muted">{images.length === 1 ? "1 image is" : `${images.length} images are`} not referenced by any note. Selected ones go to the Trash.</p>
      <div class="toolbar">
        <button class="link-btn" onclick={() => (picked = images.map((i) => i.path))}>Select All</button>
        <button class="link-btn" onclick={() => (picked = [])}>Select None</button>
      </div>
      <ul class="grid">
        {#each images as img (img.path)}
          <li>
            <button class="thumb" class:on={picked.includes(img.path)} aria-pressed={picked.includes(img.path)} onclick={() => toggle(img.path)} title={img.path}>
              <img src={img.url} alt="" loading="lazy" />
              <input type="checkbox" tabindex="-1" checked={picked.includes(img.path)} aria-hidden="true" />
            </button>
            <span class="name">{img.path}</span>
            <span class="muted size">{size(img.size)}</span>
          </li>
        {/each}
      </ul>
    {/if}
    <div class="buttons">
      <button class="btn" onclick={close}>{images.length ? "Cancel" : "Done"}</button>
      {#if images.length}
        <button class="btn primary" disabled={busy || picked.length === 0} onclick={trash}>
          Move {picked.length} to Trash{#if totalSize} ({size(totalSize)}){/if}
        </button>
      {/if}
    </div>
  </div>
</div>

<style>
  .cleanup {
    width: min(620px, 100%);
    max-height: min(640px, 80vh);
    margin-top: calc(var(--titlebar-height) + 4px);
    padding: 20px;
    display: flex;
    flex-direction: column;
  }

  h2 {
    margin: 0 0 6px;
    font-size: 13px;
    font-weight: 600;
  }

  p {
    margin: 0 0 12px;
    line-height: 1.45;
  }

  .toolbar {
    display: flex;
    gap: 12px;
    margin-bottom: 10px;
    font-size: 12px;
  }

  .grid {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(120px, 1fr));
    gap: 12px;
    margin: 0 0 16px;
    padding: 2px;
    list-style: none;
  }

  li {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    font-size: 11px;
  }

  .thumb {
    position: relative;
    height: 90px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    overflow: hidden;
    background: var(--pill);
  }

  .thumb.on {
    border-color: var(--accent);
    box-shadow: 0 0 0 1px var(--accent);
  }

  .thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .thumb input {
    position: absolute;
    top: 6px;
    left: 6px;
    margin: 0;
    pointer-events: none;
  }

  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
