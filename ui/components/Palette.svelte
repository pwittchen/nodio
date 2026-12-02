<script lang="ts">
  import { onMount, tick } from "svelte";
  import { highlightRuns } from "../lib/fuzzy";
  import type { PaletteItem, PaletteSection, PaletteSource } from "../lib/palettes";
  import { app } from "../lib/stores.svelte";
  import { panelIn } from "../lib/util";

  let { source }: { source: PaletteSource } = $props();

  let input: HTMLInputElement | undefined = $state();
  let listEl: HTMLElement | undefined = $state();
  let query = $state("");
  let sections = $state.raw<PaletteSection[]>([]);
  let loading = $state(false);
  let selected = $state(0);
  let seq = 0;
  let timer: ReturnType<typeof setTimeout> | null = null;
  let armed = false;

  const flat = $derived(sections.flatMap((s) => s.items));

  async function refresh(q: string, first = false) {
    const id = ++seq;
    const result = source.sections(q);
    if (result instanceof Promise) {
      loading = true;
      const r = await result;
      if (id !== seq) return;
      sections = r;
      loading = false;
    } else sections = result;
    if (first && source.initial) {
      const i = sections.flatMap((s) => s.items).findIndex((it) => it.key === source.initial);
      selected = i >= 0 ? i : 0;
    } else selected = 0;
    await tick();
    scrollToSelected();
    if (armed) flat[selected]?.preview?.();
  }

  function onInput() {
    if (timer) clearTimeout(timer);
    if (source.delay) timer = setTimeout(() => refresh(query), source.delay);
    else refresh(query);
  }

  onMount(() => {
    refresh("", true).then(() => (armed = true));
    input?.focus();
    return () => {
      if (timer) clearTimeout(timer);
    };
  });

  function scrollToSelected() {
    listEl?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
  }

  function setSelected(i: number) {
    if (i === selected || i < 0 || i >= flat.length) return;
    selected = i;
    tick().then(scrollToSelected);
    flat[i]?.preview?.();
  }

  function run(item: PaletteItem, meta: boolean) {
    app.closePalette(false);
    item.run({ meta });
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "ArrowDown") setSelected(Math.min(flat.length - 1, selected + 1));
    else if (e.key === "ArrowUp") setSelected(Math.max(0, selected - 1));
    else if (e.key === "PageDown") setSelected(Math.min(flat.length - 1, selected + 8));
    else if (e.key === "PageUp") setSelected(Math.max(0, selected - 8));
    else if (e.key === "Enter" && !e.isComposing) {
      const it = flat[selected];
      if (it) run(it, e.metaKey);
    } else if (e.key === "Escape") app.closePalette(true);
    else return; // ⌘K / ⌘P … reach the window handler, which toggles palettes.
    e.preventDefault();
    e.stopPropagation();
  }

  function indexOf(item: PaletteItem): number {
    return flat.indexOf(item);
  }
</script>

<div class="palette-wrap" role="presentation" onmousedown={(e) => e.target === e.currentTarget && app.closePalette(true)}>
  <div class="palette panel" role="dialog" aria-label="Command palette" data-kind={source.kind} in:panelIn>
    <input
      bind:this={input}
      bind:value={query}
      oninput={onInput}
      onkeydown={onKey}
      type="text"
      spellcheck="false"
      autocomplete="off"
      placeholder={source.placeholder}
      role="combobox"
      aria-expanded="true"
      aria-controls="palette-list"
    />
    <div class="list" id="palette-list" role="listbox" bind:this={listEl}>
      {#each sections as section, si (si)}
        {#if section.title}
          <div class="section-title" class:first={si === 0}>{section.title}</div>
        {/if}
        {#each section.items as item (item.key)}
          {@const i = indexOf(item)}
          <div
            class="item"
            role="option"
            tabindex="-1"
            aria-selected={i === selected}
            style:padding-left="{10 + (item.indent ?? 0) * 14}px"
            onmousemove={() => setSelected(i)}
            onclick={(e) => run(item, e.metaKey)}
            onkeydown={() => {}}
          >
            <span class="label">
              {#each highlightRuns(item.label, item.marks ?? []) as r, k (k)}{#if r.mark}<mark>{r.text}</mark>{:else}{r.text}{/if}{/each}
              {#if item.detail}<span class="detail">{item.detail}</span>{/if}
            </span>
            {#if item.shortcut}<kbd>{item.shortcut}</kbd>{:else if item.aside}<span class="aside">{item.aside}</span>{/if}
          </div>
        {/each}
      {/each}
      {#if flat.length === 0}
        <div class="empty">
          {#if loading}Searching…{:else if !query.trim() && source.prompt}{source.prompt}{:else}{source.empty}{/if}
        </div>
      {/if}
    </div>
    <footer>
      {#each source.hints as [k, label] (k)}<span><kbd>{k}</kbd>{label}</span>{/each}
    </footer>
  </div>
</div>

<style>
  .palette-wrap {
    position: fixed;
    inset: 0;
    z-index: 60;
    display: flex;
    justify-content: center;
    align-items: flex-start;
    padding: 14vh 20px 20px;
  }

  .palette {
    width: min(580px, 100%);
    max-height: 62vh;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    background: var(--bar-bg);
    -webkit-backdrop-filter: saturate(180%) blur(24px);
    backdrop-filter: saturate(180%) blur(24px);
  }

  input {
    flex: none;
    width: 100%;
    padding: 14px 16px;
    font: 16px var(--font-ui);
    color: var(--text);
    background: transparent;
    border: 0;
    border-bottom: 1px solid var(--border);
    outline: none;
    caret-color: var(--caret);
    -webkit-user-select: text;
    user-select: text;
  }

  input::placeholder {
    color: var(--text-muted);
  }

  .list {
    padding: 6px;
    overflow-y: auto;
  }

  .section-title {
    padding: 10px 10px 4px;
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.04em;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .section-title.first {
    padding-top: 4px;
  }

  .item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 7px 10px;
    border-radius: var(--radius);
    color: var(--text);
  }

  .item[aria-selected="true"] {
    background: var(--pill);
  }

  .label {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .detail {
    margin-left: 8px;
    font-size: 12px;
    color: var(--text-muted);
  }

  mark {
    color: inherit;
    background: var(--selection);
    border-radius: 2px;
  }

  kbd,
  .aside {
    flex: none;
    font: 12px var(--font-ui);
    color: var(--text-muted);
    white-space: nowrap;
  }

  .empty {
    padding: 8px 10px;
    color: var(--text-muted);
  }

  footer {
    flex: none;
    display: flex;
    gap: 16px;
    padding: 7px 16px;
    border-top: 1px solid var(--border);
    font: 11px var(--font-ui);
    color: var(--text-muted);
  }

  footer kbd {
    display: inline-block;
    min-width: 16px;
    margin-right: 4px;
    padding: 0 4px;
    font-size: 11px;
    line-height: 16px;
    text-align: center;
    background: var(--pill);
    border-radius: 4px;
  }
</style>
