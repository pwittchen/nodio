<script lang="ts">
  import { onMount } from "svelte";
  import { app, type MenuRequest } from "../lib/stores.svelte";
  import { fadeIn } from "../lib/util";
  import Icon from "./Icon.svelte";

  let { request }: { request: MenuRequest } = $props();

  let el: HTMLElement | undefined = $state();
  let active = $state(-1);
  let pos = $state({ left: -9999, top: -9999 });

  const actionable = $derived(request.items.map((it, i) => (!it.separator && !it.disabled ? i : -1)).filter((i) => i >= 0));

  onMount(() => {
    if (!el) return;
    const r = el.getBoundingClientRect();
    let left = request.alignRight ? request.x - r.width : request.x;
    let top = request.above ? request.y - r.height : request.y;
    left = Math.max(6, Math.min(left, window.innerWidth - r.width - 6));
    top = Math.max(6, Math.min(top, window.innerHeight - r.height - 6));
    pos = { left, top };
    el.focus();
  });

  function close() {
    app.menu = null;
  }

  function choose(i: number) {
    const item = request.items[i];
    if (!item || item.separator || item.disabled) return;
    close();
    item.run?.();
  }

  function onKey(e: KeyboardEvent) {
    e.stopPropagation();
    const k = actionable.indexOf(active);
    if (e.key === "ArrowDown") active = actionable[(k + 1) % actionable.length];
    else if (e.key === "ArrowUp") active = actionable[(k - 1 + actionable.length) % actionable.length];
    else if (e.key === "Enter" || e.key === " ") {
      if (active >= 0) choose(active);
    } else if (e.key === "Escape" || e.key === "Tab") close();
    else return;
    e.preventDefault();
  }
</script>

<div
  class="menu-scrim"
  role="presentation"
  onmousedown={close}
  oncontextmenu={(e) => {
    e.preventDefault();
    close();
  }}
></div>
<div
  class="menu"
  role="menu"
  tabindex="-1"
  bind:this={el}
  style:left="{pos.left}px"
  style:top="{pos.top}px"
  onkeydown={onKey}
  in:fadeIn={{ duration: 100 }}
>
  {#each request.items as item, i (i)}
    {#if item.separator}
      <div class="menu-sep" role="separator"></div>
    {:else}
      <button
        class="menu-item"
        class:active={active === i}
        class:destructive={item.destructive}
        role={item.checked !== undefined ? "menuitemcheckbox" : "menuitem"}
        aria-checked={item.checked}
        disabled={item.disabled}
        onmouseenter={() => (active = i)}
        onmouseleave={() => (active = -1)}
        onclick={() => choose(i)}
      >
        {#if request.items.some((x) => x.checked !== undefined)}
          <span class="check">{#if item.checked}<Icon name="check" size={13} />{/if}</span>
        {/if}
        {#if item.swatch}<span class="nodio-swatch {item.swatch}"></span>{/if}
        <span class="label">{#if item.tag}<span class="nodio-tag {item.tag}">{item.label}</span>{:else}{item.label}{/if}</span>
        {#if item.shortcut}<span class="hint">{item.shortcut}</span>{/if}
      </button>
    {/if}
  {/each}
</div>

<style>
  .menu-scrim {
    position: fixed;
    inset: 0;
    z-index: 79;
  }

  .check {
    display: inline-flex;
    width: 14px;
    margin-right: -10px;
  }
</style>
