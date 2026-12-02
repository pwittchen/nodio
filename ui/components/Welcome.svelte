<script lang="ts">
  import appIcon from "../assets/app-icon.png";
  import { onMount } from "svelte";
  import { app } from "../lib/stores.svelte";
  import { panelIn } from "../lib/util";

  let primary: HTMLButtonElement | undefined = $state();
  let busy = $state(false);

  onMount(() => primary?.focus());

  async function choose() {
    busy = true;
    await app.chooseWorkspace();
    busy = false;
  }

  async function create() {
    busy = true;
    await app.createDefaultWorkspace();
    busy = false;
  }
</script>

<div class="scrim centered welcome-scrim" role="presentation" data-tauri-drag-region>
  <div class="panel welcome" role="dialog" aria-labelledby="welcome-title" in:panelIn>
    <img class="logo" src={appIcon} width="64" height="64" alt="" draggable="false" />
    <h1 id="welcome-title">Welcome to nodio</h1>
    <p class="lead">Your notes are plain Markdown files in a folder you choose.</p>
    {#if app.missingWorkspace}
      <p class="missing">“{app.missingWorkspace.replace(/^\/Users\/[^/]+/, "~")}” can't be found anymore.</p>
    {/if}
    <div class="buttons">
      <button class="btn" disabled={busy} onclick={create}>Create ~/.nodio/workspace</button>
      <button class="btn primary" bind:this={primary} disabled={busy} onclick={choose}>Choose Folder…</button>
    </div>
  </div>
</div>

<style>
  .welcome-scrim {
    background: transparent;
  }

  .welcome {
    width: min(420px, 100%);
    padding: 28px 28px 22px;
    text-align: center;
  }

  .logo {
    display: block;
    margin: 0 auto 10px;
  }

  h1 {
    margin: 0 0 6px;
    font-size: 17px;
    font-weight: 600;
  }

  .lead {
    margin: 0 0 18px;
    color: var(--text-muted);
    line-height: 1.45;
  }

  .missing {
    margin: -8px 0 18px;
    font-size: 12px;
    color: var(--text-muted);
  }

  .buttons {
    display: flex;
    justify-content: center;
    gap: 8px;
  }
</style>
