<script lang="ts">
  import { app } from "../lib/stores.svelte";
  import Icon from "./Icon.svelte";

  const status = $derived(app.mcp);
  const tooltip = $derived(
    status?.running
      ? `MCP server running at ${status.url ?? "?"} · ${status.clients} ${status.clients === 1 ? "client" : "clients"}`
      : "",
  );
</script>

{#if status?.running}
  <button
    class="icon-btn small mcp"
    title={tooltip}
    aria-label={tooltip}
    data-testid="mcp-indicator"
    onclick={() => app.openSettings("integrations")}
  >
    <Icon name="plug" size={14} />
    {#if status.clients > 0}<span class="live" aria-hidden="true"></span>{/if}
  </button>
{/if}

<style>
  .mcp {
    position: relative;
  }

  .live {
    position: absolute;
    right: 3px;
    top: 3px;
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--positive);
  }
</style>
