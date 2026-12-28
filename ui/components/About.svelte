<script lang="ts">
  // About (SPEC §5.11): the app icon, name, version, update action and project links in a
  // floating panel centred over the dimmed window, like kayet. Links open in the default browser.
  import appIcon from "../assets/app-icon.png";
  import { onMount } from "svelte";
  import { api } from "../lib/api";
  import { app } from "../lib/stores.svelte";
  import { panelIn } from "../lib/util";
  import Icon from "./Icon.svelte";

  const SITE = "https://wittchen.io/p/nodio/";
  const REPO = "https://github.com/pwittchen/nodio";

  let panel: HTMLElement | undefined = $state();

  onMount(() => panel?.focus());

  function close() {
    app.aboutOpen = false;
  }

  function onKey(e: KeyboardEvent) {
    e.stopPropagation();
    if (e.key === "Escape") {
      e.preventDefault();
      close();
    }
  }

  function open(e: MouseEvent, href: string) {
    // An unhandled href would navigate the app web view itself.
    e.preventDefault();
    void api.openUrl(href);
  }

  function checkUpdates(e: MouseEvent) {
    e.preventDefault();
    void app.checkForUpdates();
  }
</script>

<div class="scrim centered" role="presentation" onmousedown={(e) => e.target === e.currentTarget && close()}>
  <div class="panel about" role="dialog" aria-modal="true" aria-labelledby="about-title" tabindex="-1" bind:this={panel} onkeydown={onKey} in:panelIn>
    <header class="head" data-tauri-drag-region>
      <h2 id="about-title" data-tauri-drag-region>About</h2>
      <button class="icon-btn" aria-label="Close About" title="Close (Esc)" onclick={close}><Icon name="close" size={14} /></button>
    </header>
    <div class="body">
      <img class="icon" src={appIcon} width="96" height="96" alt="" draggable="false" />
      <h3 class="name">nodio</h3>
      <p class="version">{app.version ? `version ${app.version}` : ""}</p>
      <p class="links actions">
        <a href="#check" onclick={checkUpdates}>Check for Updates…</a>
      </p>
      <p class="tagline">The minimalistic note taking app for macOS</p>
      <p class="links">
        <a href={SITE} onclick={(e) => open(e, SITE)}>wittchen.io/p/nodio</a>
        <span aria-hidden="true">·</span>
        <a href={REPO} onclick={(e) => open(e, REPO)}>source code</a>
      </p>
      <p class="links credits">
        made by Piotr Wittchen
        <span aria-hidden="true">·</span>
        <a href="https://wittchen.io" onclick={(e) => open(e, "https://wittchen.io")}>wittchen.io</a>
      </p>
    </div>
  </div>
</div>

<style>
  .about {
    width: min(380px, 100%);
    overflow: hidden;
  }

  /* As in Settings: the title is centred; the left padding balances the close button. */
  .head {
    display: flex;
    align-items: center;
    height: 40px;
    padding: 0 6px 0 34px;
    border-bottom: 1px solid var(--border);
  }

  .head h2 {
    flex: 1;
    margin: 0;
    font-size: 13px;
    font-weight: 600;
    text-align: center;
  }

  .body {
    display: flex;
    flex-direction: column;
    align-items: center;
    padding: 24px 24px 28px;
    text-align: center;
    -webkit-user-select: text;
    user-select: text;
  }

  .icon {
    display: block;
    width: 96px;
    height: 96px;
    margin-bottom: 12px;
  }

  .name {
    margin: 0;
    font-size: 17px;
    font-weight: 600;
  }

  .version {
    margin: 6px 0 0;
    font-size: 12px;
    color: var(--text-muted);
  }

  .tagline {
    margin: 12px 0 0;
  }

  .links {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 6px;
    margin: 12px 0 0;
    font-size: 12px;
    color: var(--text-muted);
  }

  .links.actions,
  .links.credits {
    margin-top: 8px;
  }

  .links a {
    color: var(--accent);
    text-decoration: none;
    cursor: pointer;
  }

  .links a:hover {
    text-decoration: underline;
  }
</style>
