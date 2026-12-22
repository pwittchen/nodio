<script lang="ts">
  import { onMount } from "svelte";
  import { api, type NoteCommit } from "../lib/api";
  import { app } from "../lib/stores.svelte";
  import { errorMessage, panelIn, relativeTime } from "../lib/util";
  import Icon from "./Icon.svelte";

  /** `version`: the note as of that commit instead of as it is now (note panel, History). */
  let { path, version }: { path: string; version?: NoteCommit } = $props();

  let html = $state("");
  let title = $state("");
  let panel: HTMLElement | undefined = $state();

  onMount(() => {
    panel?.focus();
  });

  $effect(() => {
    const p = path;
    title = app.titleOf(p);
    html = "";
    (async () => {
      try {
        const r = await api.renderNote(version ? await api.noteVersion(p, version.hash) : await api.readNote(p), p);
        if (p === path) {
          html = r.html;
          title = r.title || title;
        }
      } catch (e) {
        app.toast(errorMessage(e), { kind: "error" });
      }
    })();
  });

  function close() {
    app.quickLook = null;
    app.noteVersion = null;
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape" || e.key === " ") {
      e.preventDefault();
      e.stopPropagation();
      close();
    } else if (e.key === "Enter") {
      e.preventDefault();
      e.stopPropagation();
      close();
      if (!version) app.openNote(path);
    }
  }
</script>

<div class="scrim centered" role="presentation" onmousedown={(e) => e.target === e.currentTarget && close()}>
  <div class="panel quicklook" role="dialog" aria-label="Quick Look: {title}" tabindex="-1" bind:this={panel} onkeydown={onKey} in:panelIn>
    <div class="panel-head">
      <h2>{title}{#if version}<span class="version">{version.subject} · {relativeTime(version.time)}</span>{/if}</h2>
      <div class="actions">
        {#if !version}<button class="btn small" onclick={() => { close(); app.openNote(path); }}>Open</button>{/if}
        <button class="icon-btn small" aria-label="Close" onclick={close}><Icon name="close" size={12} /></button>
      </div>
    </div>
    <!-- Links would replace the app in the web view; there is nothing to follow in a peek. -->
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="content nodio-preview" onclick={(e) => (e.target as Element).closest("a") && e.preventDefault()}>
      <div class="markdown-body">{@html html}</div>
    </div>
  </div>
</div>

<style>
  .quicklook {
    width: min(760px, 100%);
    height: min(720px, 82vh);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .panel-head {
    border-bottom: 1px solid var(--border);
    padding-bottom: 12px;
  }

  .version {
    margin-left: 8px;
    font-weight: 400;
    color: var(--text-muted);
  }

  .actions {
    display: flex;
    gap: 6px;
    align-items: center;
  }

  .content {
    flex: 1;
    overflow-y: auto;
    -webkit-user-select: text;
    user-select: text;
    pointer-events: auto;
  }

  .content > .markdown-body {
    padding: 20px 28px;
  }

  .content :global(input) {
    pointer-events: none;
  }
</style>
