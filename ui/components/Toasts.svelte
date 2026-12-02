<script lang="ts">
  import { app } from "../lib/stores.svelte";
  import { panelIn } from "../lib/util";
  import Icon from "./Icon.svelte";
</script>

<div class="toasts" role="status" aria-live="polite">
  {#each app.toasts as t (t.id)}
    <div class="toast panel" class:error={t.kind === "error"} in:panelIn={{ y: 8 }}>
      <span class="msg">{t.message}</span>
      {#if t.action}
        <button class="action" onclick={() => app.runToastAction(t)}>{t.action.label}</button>
      {/if}
      <button class="icon-btn small" aria-label="Dismiss" onclick={() => app.dismissToast(t.id)}><Icon name="close" size={12} /></button>
    </div>
  {/each}
</div>

<style>
  .toasts {
    position: fixed;
    right: 16px;
    bottom: 16px;
    z-index: 95;
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 8px;
    pointer-events: none;
  }

  .toast {
    pointer-events: auto;
    display: flex;
    align-items: center;
    gap: 10px;
    max-width: min(420px, calc(100vw - 32px));
    min-height: 36px;
    padding: 4px 6px 4px 12px;
    font-size: 12.5px;
    border-radius: 10px;
    box-shadow: var(--shadow);
  }

  .toast.error .msg::before {
    content: "";
    display: inline-block;
    width: 6px;
    height: 6px;
    margin-right: 8px;
    vertical-align: 1px;
    border-radius: 50%;
    background: var(--negative);
  }

  .msg {
    overflow-wrap: anywhere;
  }

  .action {
    flex: none;
    padding: 3px 6px;
    font-weight: 600;
    color: var(--accent);
    border-radius: var(--radius);
  }

  .action:hover {
    background: var(--hover);
  }
</style>
