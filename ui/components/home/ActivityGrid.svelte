<script lang="ts">
  import type { ActivityDay } from "../../lib/api";
  import { app } from "../../lib/stores.svelte";
  import { activityGrid, activityLevel, activityMonths, longDate } from "../../lib/util";

  let { days }: { days: ActivityDay[] } = $props();

  const weeks = $derived(activityGrid(days));
  const months = $derived(activityMonths(weeks));
  const max = $derived(Math.max(0, ...days.map((d) => d.count)));
  const total = $derived(days.reduce((s, d) => s + d.count, 0));
  let picked = $state<ActivityDay | null>(null);

  function tip(d: ActivityDay): string {
    return `${longDate(d.date)} — ${d.count === 0 ? "no notes" : d.count === 1 ? "1 note" : `${d.count} notes`} modified`;
  }
</script>

<div class="activity">
  <div class="grid-wrap">
    <div class="months" aria-hidden="true">
      {#each months as m, i (i)}<span>{m ?? ""}</span>{/each}
    </div>
    <div class="grid" role="grid" aria-label="Notes modified per day, last 16 weeks">
      {#each weeks as week, wi (wi)}
        <div class="week" role="row">
          {#each week as d, di (di)}
            {#if d}
              <button
                class="day l{activityLevel(d.count, max)}"
                class:picked={picked?.date === d.date}
                role="gridcell"
                title={tip(d)}
                aria-label={tip(d)}
                onclick={() => (picked = picked?.date === d.date || d.count === 0 ? null : d)}
              ></button>
            {:else}
              <span class="day pad" role="gridcell"></span>
            {/if}
          {/each}
        </div>
      {/each}
    </div>
  </div>
  <p class="caption muted">{total} {total === 1 ? "change" : "changes"} in the last 16 weeks</p>
  {#if picked}
    <div class="picked-list">
      <p class="section-label">{longDate(picked.date)}</p>
      {#each picked.notes as p (p)}
        <button class="note-link" onclick={() => app.openNote(p)}>{app.titleOf(p)}</button>
      {:else}
        <p class="muted">Changes from git history</p>
      {/each}
    </div>
  {/if}
</div>

<style>
  .grid-wrap {
    overflow-x: auto;
  }

  .months {
    display: grid;
    grid-auto-flow: column;
    grid-auto-columns: 14px;
    gap: 3px;
    height: 16px;
    font-size: 10px;
    color: var(--text-muted);
  }

  .months span {
    white-space: nowrap;
    overflow: visible;
  }

  .grid {
    display: flex;
    gap: 3px;
  }

  .week {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .day {
    width: 14px;
    height: 14px;
    border-radius: 3px;
    background: var(--pill);
    padding: 0;
  }

  .day.pad {
    background: transparent;
  }

  .day.l1 {
    background: color-mix(in srgb, var(--accent) 28%, transparent);
  }
  .day.l2 {
    background: color-mix(in srgb, var(--accent) 50%, transparent);
  }
  .day.l3 {
    background: color-mix(in srgb, var(--accent) 74%, transparent);
  }
  .day.l4 {
    background: var(--accent);
  }

  button.day:hover,
  .day.picked {
    outline: 1px solid var(--text-muted);
    outline-offset: 1px;
  }

  .caption {
    margin: 8px 0 0;
    font-size: 12px;
  }

  .picked-list {
    margin-top: 12px;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 2px;
  }

  .note-link {
    color: var(--accent);
  }

  .note-link:hover {
    text-decoration: underline;
  }
</style>
