<script lang="ts">
  import { onMount } from "svelte";
  import type { DialogRequest } from "../lib/stores.svelte";
  import { panelIn } from "../lib/util";

  let { request }: { request: DialogRequest } = $props();

  let sheet: HTMLElement | undefined = $state();
  let checked = $state(false);
  let value = $state("");
  let previousFocus: Element | null = null;

  // Destructive buttons sit on the left, the rest right-aligned (default last).
  const leading = $derived(request.buttons.filter((b) => b.destructive));
  const trailing = $derived(request.buttons.filter((b) => !b.destructive));

  onMount(() => {
    checked = request.checkbox?.checked ?? false;
    value = request.input?.value ?? "";
    previousFocus = document.activeElement;
    sheet?.querySelector<HTMLElement>(request.input?.line ? "textarea" : "button.primary")?.focus();
    return () => (previousFocus as HTMLElement | null)?.focus?.();
  });

  function done(button: string | null) {
    request.resolve({ button, checked, ...(request.input ? { value } : {}) });
  }

  function onKey(e: KeyboardEvent) {
    e.stopPropagation();
    if (e.key === "Escape") {
      e.preventDefault();
      done(request.buttons.find((b) => b.id === "cancel") ? "cancel" : null);
    } else if (e.key === "Enter" && request.input && (e.metaKey || (request.input.line && (e.target as Element).matches("textarea")))) {
      // ⌘↩ confirms from the text field (plain ↩ is a new line there, unless it holds one line).
      e.preventDefault();
      const primary = request.buttons.find((b) => b.primary);
      if (primary) done(primary.id);
    } else if (e.key === "Tab" && sheet) {
      const focusables = [...sheet.querySelectorAll<HTMLElement>("button, input, textarea")];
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
    {#if request.detail}<pre class="detail">{request.detail}</pre>{/if}
    {#if request.input}
      <label class="input">
        {#if request.input.label}<span>{request.input.label}</span>{/if}
        <textarea class="field" rows={request.input.rows ?? 1} spellcheck="false" bind:value></textarea>
      </label>
    {/if}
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

  .detail,
  textarea {
    box-sizing: border-box;
    width: 100%;
    margin: 0 0 16px;
    padding: 8px 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    font-family: var(--font-mono);
    font-size: 12px;
    line-height: 1.45;
  }

  .detail {
    max-height: 200px;
    overflow: auto;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    -webkit-user-select: text;
    user-select: text;
  }

  textarea {
    display: block;
    height: auto;
    resize: vertical;
    max-height: 260px;
  }

  .input span {
    display: block;
    margin-bottom: 4px;
    font-size: 12px;
    color: var(--text-muted);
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
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 8px;
  }

  /* Long labels shrink with an ellipsis rather than leave the sheet. */
  .buttons .btn {
    min-width: 0;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .gap {
    flex: 1;
  }
</style>
