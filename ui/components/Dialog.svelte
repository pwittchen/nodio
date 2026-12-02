<script lang="ts">
  import { onMount } from "svelte";
  import type { DialogRequest } from "../lib/stores.svelte";
  import { panelIn } from "../lib/util";

  let { request }: { request: DialogRequest } = $props();

  let sheet: HTMLElement | undefined = $state();
  let checked = $state(false);
  let previousFocus: Element | null = null;

  // Destructive buttons sit on the left, the rest right-aligned (default last).
  const leading = $derived(request.buttons.filter((b) => b.destructive));
  const trailing = $derived(request.buttons.filter((b) => !b.destructive));

  onMount(() => {
    checked = request.checkbox?.checked ?? false;
    previousFocus = document.activeElement;
    sheet?.querySelector<HTMLElement>("button.primary")?.focus();
    return () => (previousFocus as HTMLElement | null)?.focus?.();
  });

  function done(button: string | null) {
    request.resolve({ button, checked });
  }

  function onKey(e: KeyboardEvent) {
    e.stopPropagation();
    if (e.key === "Escape") {
      e.preventDefault();
      done(request.buttons.find((b) => b.id === "cancel") ? "cancel" : null);
    } else if (e.key === "Tab" && sheet) {
      const focusables = [...sheet.querySelectorAll<HTMLElement>("button, input")];
      const i = focusables.indexOf(document.activeElement as HTMLElement);
      const next = focusables[(i + (e.shiftKey ? -1 : 1) + focusables.length) % focusables.length];
      next?.focus();
      e.preventDefault();
    }
  }
</script>

<div class="scrim" role="presentation">
  <div
    class="panel sheet"
    role="alertdialog"
    aria-modal="true"
    aria-labelledby="dialog-title"
    tabindex="-1"
    bind:this={sheet}
    onkeydown={onKey}
    in:panelIn
  >
    <h2 id="dialog-title">{request.title}</h2>
    {#if request.message}<p>{request.message}</p>{/if}
    {#if request.checkbox}
      <label class="check"><input type="checkbox" bind:checked />{request.checkbox.label}</label>
    {/if}
    <div class="buttons">
      {#each leading as b (b.id)}
        <button class="btn" class:destructive={b.destructive} class:primary={b.primary} onclick={() => done(b.id)}>{b.label}</button>
      {/each}
      <span class="gap"></span>
      {#each trailing as b (b.id)}
        <button class="btn" class:primary={b.primary} onclick={() => done(b.id)}>{b.label}</button>
      {/each}
    </div>
  </div>
</div>

<style>
  .scrim {
    z-index: 90;
  }

  .sheet {
    width: min(400px, 100%);
    margin-top: calc(var(--titlebar-height) + 4px);
    padding: 20px;
  }

  h2 {
    margin: 0 0 6px;
    font-size: 13px;
    font-weight: 600;
  }

  p {
    margin: 0 0 16px;
    line-height: 1.45;
    color: var(--text-muted);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .check {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: -4px 0 16px;
    font-size: 12px;
  }

  .buttons {
    display: flex;
    gap: 8px;
  }

  .gap {
    flex: 1;
  }
</style>
