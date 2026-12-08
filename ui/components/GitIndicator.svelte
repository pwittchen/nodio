<script lang="ts">
  import { api } from "../lib/api";
  import { app } from "../lib/stores.svelte";
  import { panelIn, relativeTime } from "../lib/util";
  import Icon from "./Icon.svelte";

  const git = $derived(app.git);
  let anchor: HTMLElement | undefined = $state();
  let pos = $state({ left: 0, bottom: 0 });
  const POPOVER_WIDTH = 384;
  const EDGE = 8;

  const label = $derived(git ? (git.branch ?? git.head_short ?? "detached") : "");
  const tooltip = $derived.by(() => {
    if (!git) return "";
    const parts = [git.branch ? `On ${git.branch}` : `Detached at ${git.head_short ?? "?"}`];
    if (git.dirty > 0) parts.push(`${git.dirty} uncommitted ${git.dirty === 1 ? "change" : "changes"}`);
    if (git.ahead) parts.push(`${git.ahead} ahead`);
    if (git.behind) parts.push(`${git.behind} behind`);
    return parts.join(" · ");
  });

  function toggle() {
    if (!anchor) return;
    const r = anchor.getBoundingClientRect();
    // Keep the popover inside the window (it is at most POPOVER_WIDTH wide).
    const width = Math.min(POPOVER_WIDTH, window.innerWidth - 2 * EDGE);
    pos = { left: Math.max(EDGE, Math.min(r.left, window.innerWidth - width - EDGE)), bottom: window.innerHeight - r.top + 6 };
    app.gitPopoverOpen = !app.gitPopoverOpen;
    if (app.gitPopoverOpen) app.refreshGit();
  }

  function close() {
    app.gitPopoverOpen = false;
  }
</script>

{#if git}
  <button class="git" bind:this={anchor} title={tooltip} aria-label="Git: {tooltip}" aria-expanded={app.gitPopoverOpen} onclick={toggle}>
    <Icon name={git.is_github ? "github" : "branch"} size={13} />
    <span class="branch">{label}</span>
    {#if git.dirty > 0}<span class="dot" aria-hidden="true"></span>{/if}
    {#if git.ahead || git.behind}
      <span class="ab">{#if git.ahead}↑{git.ahead}{/if}{#if git.behind}{git.ahead ? " " : ""}↓{git.behind}{/if}</span>
    {/if}
  </button>

  {#if app.gitPopoverOpen}
    <div class="scrim clear" role="presentation" onclick={close} onkeydown={(e) => e.key === "Escape" && close()}></div>
    <div
      class="panel popover"
      role="dialog"
      aria-label="Git repository"
      tabindex="-1"
      style:left="{pos.left}px"
      style:bottom="{pos.bottom}px"
      in:panelIn={{ y: 8 }}
      onkeydown={(e) => {
        if (e.key === "Escape") {
          e.stopPropagation();
          close();
        }
      }}
    >
      <dl>
        <dt>Repository</dt>
        <dd title={git.root}>{git.root.replace(/^\/Users\/[^/]+/, "~")}</dd>
        {#if git.remote_url}<dt>Remote</dt><dd title={git.remote_url}>{git.remote_url}</dd>{/if}
        <dt>Branch</dt>
        <dd>{label}{#if git.ahead || git.behind}<span class="muted">{" · "}↑{git.ahead} ↓{git.behind}</span>{/if}</dd>
        <dt>Changes</dt>
        <dd>{git.dirty === 0 ? "Clean" : `${git.dirty} changed ${git.dirty === 1 ? "file" : "files"}`}</dd>
        {#if git.last_commit}
          <dt>Last commit</dt>
          <dd>{git.last_commit.subject} <span class="muted">· {relativeTime(git.last_commit.time)}</span></dd>
        {/if}
      </dl>
      <div class="actions">
        {#if git.is_github && git.github_url}
          <button class="btn small" onclick={() => { api.openUrl(git.github_url!); close(); }}><Icon name="github" size={13} />Open on GitHub</button>
        {/if}
        <button class="btn small" onclick={() => { app.revealInFinder(""); close(); }}><Icon name="folder" size={13} />Reveal in Finder</button>
        <button
          class="btn small destructive"
          disabled={app.gitSyncing || git.dirty === 0}
          title={git.dirty === 0 ? "No changes to discard" : "Discard all uncommitted changes (git reset --hard)"}
          onclick={() => app.discardGit()}><Icon name="trash" size={13} />Discard…</button
        >
        <button
          class="btn small primary sync"
          disabled={app.gitSyncing || !git.branch || (git.dirty === 0 && git.ahead === 0 && !git.upstream)}
          title={git.dirty === 0 && git.ahead === 0 && !git.upstream
            ? "Nothing to sync"
            : git.upstream
              ? `Commit all changes, pull from ${git.upstream} and push`
              : "Commit all changes and push"}
          onclick={() => app.syncGit()}><Icon name="sync" size={13} />{app.gitSyncing ? "Syncing…" : "Sync"}</button
        >
      </div>
    </div>
  {/if}
{/if}

<style>
  .git {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    height: 22px;
    padding: 0 6px;
    border-radius: var(--radius);
    color: var(--text-muted);
    font-size: 12px;
  }

  .git:hover,
  .git[aria-expanded="true"] {
    color: var(--text);
    background: var(--hover);
  }

  .branch {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 90px;
  }

  .dot {
    width: 6px;
    height: 6px;
    flex: none;
    border-radius: 50%;
    background: var(--warning);
  }

  .ab {
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .scrim.clear {
    z-index: 55;
  }

  .popover {
    position: fixed;
    z-index: 56;
    box-sizing: border-box;
    width: min(384px, calc(100vw - 16px));
    padding: 14px 16px;
  }

  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 6px 12px;
    margin: 0 0 12px;
    font-size: 12px;
  }

  dt {
    color: var(--text-muted);
  }

  dd {
    margin: 0;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    -webkit-user-select: text;
    user-select: text;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

</style>
