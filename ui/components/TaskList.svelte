<script lang="ts">
  import { onMount } from "svelte";
  import { api, type TaskItem } from "../lib/api";
  import { app } from "../lib/stores.svelte";
  import { errorMessage, panelIn, plainInline } from "../lib/util";
  import Icon from "./Icon.svelte";

  let filter = $state<"open" | "done" | "all">("open");
  let tasks = $state.raw<TaskItem[]>([]);
  let loaded = $state(false);
  let panel: HTMLElement | undefined = $state();

  const groups = $derived.by(() => {
    const map = new Map<string, { path: string; title: string; items: TaskItem[] }>();
    for (const t of tasks) {
      let g = map.get(t.path);
      if (!g) map.set(t.path, (g = { path: t.path, title: t.title, items: [] }));
      g.items.push(t);
    }
    return [...map.values()];
  });

  async function load() {
    try {
      tasks = await api.listTasks(filter);
    } catch (e) {
      app.toast(errorMessage(e), { kind: "error" });
    }
    loaded = true;
  }

  onMount(() => {
    load();
    panel?.focus();
  });

  async function toggle(t: TaskItem) {
    await app.toggleTaskAnywhere(t.path, t.line, t.text);
    await load();
  }

  function close() {
    app.taskListOpen = false;
  }
</script>

<div class="scrim centered" role="presentation" onmousedown={(e) => e.target === e.currentTarget && close()}>
  <div
    class="panel tasklist"
    role="dialog"
    aria-label="All tasks"
    tabindex="-1"
    bind:this={panel}
    in:panelIn
    onkeydown={(e) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        close();
      }
    }}
  >
    <div class="panel-head">
      <h2>Tasks</h2>
      <div class="seg" role="radiogroup" aria-label="Filter">
        {#each ["open", "done", "all"] as const as f (f)}
          <button role="radio" aria-checked={filter === f} class:on={filter === f} onclick={() => { filter = f; load(); }}>{f[0].toUpperCase() + f.slice(1)}</button>
        {/each}
      </div>
      <button class="icon-btn small" aria-label="Close" onclick={close}><Icon name="close" size={12} /></button>
    </div>
    <div class="body">
      {#each groups as g (g.path)}
        <section>
          <button class="note" onclick={() => { close(); app.openNote(g.path); }}>{g.title}</button>
          <ul>
            {#each g.items as t (t.line)}
              <li>
                <label class:done={t.checked}>
                  <input type="checkbox" checked={t.checked} onchange={() => toggle(t)} />
                  <span>{plainInline(t.text)}</span>
                </label>
              </li>
            {/each}
          </ul>
        </section>
      {:else}
        {#if loaded}<p class="muted">No {filter === "all" ? "" : filter + " "}tasks</p>{/if}
      {/each}
    </div>
  </div>
</div>

<style>
  .tasklist {
    width: min(560px, 100%);
    max-height: min(640px, 80vh);
    display: flex;
    flex-direction: column;
  }

  .panel-head h2 {
    flex: 1;
  }

  .seg {
    display: flex;
    gap: 2px;
    padding: 2px;
    border-radius: 7px;
    background: var(--pill);
  }

  .seg button {
    padding: 2px 10px;
    font-size: 12px;
    border-radius: 5px;
    color: var(--text-muted);
  }

  .seg button.on {
    color: var(--text);
    background: var(--bg-elevated);
    box-shadow: 0 1px 2px rgb(0 0 0 / 10%);
  }

  .body {
    overflow-y: auto;
    padding: 4px 16px 16px;
  }

  section + section {
    margin-top: 14px;
  }

  .note {
    font-weight: 600;
    margin-bottom: 4px;
  }

  .note:hover {
    color: var(--accent);
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  label {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 26px;
  }

  label.done span {
    color: var(--text-muted);
    text-decoration: line-through;
  }
</style>
