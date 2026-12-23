<script lang="ts">
  // Presentation mode (SPEC §8.10): the open note shown slide by slide over the whole window,
  // slides divided by `---` lines, optionally revealed step by step. The note is rendered once
  // (as edited, unsaved changes included) and followed while it changes (e.g. reloaded from disk).
  import { onMount, untrack } from "svelte";
  import { api, type Rendered } from "../lib/api";
  import type { PreviewHandle, PreviewHost } from "../lib/editor/types";
  import { mountPreview } from "../lib/preview";
  import { revealSteps, slideHtml, splitSlides } from "../lib/presentation";
  import { app } from "../lib/stores.svelte";
  import { errorMessage } from "../lib/util";
  import Icon from "./Icon.svelte";

  const path = app.currentPath!;

  let root: HTMLElement | undefined = $state();
  let scroller: HTMLElement | undefined = $state();
  let preview: PreviewHandle | null = null;
  let base: Rendered | null = null;
  let slides = $state<string[]>([]);
  let index = $state(0);
  /** The last revealed step of the slide shown. */
  let step = $state(0);
  /** The steps of the slide shown: groups of elements revealed together. */
  let steps: HTMLElement[][] = [];
  let stepCount = $state(0);
  let loads = 0;

  const count = $derived(slides.length);
  const lastSlide = $derived(index === count - 1);

  /** The preview's host, read-only: slides aren't edited, links leave the presentation. */
  function host(): PreviewHost {
    const main = app.previewHost();
    const none = () => {};
    return {
      ...main,
      onToggleTask: none,
      onTableAction: none,
      onGroupTable: none,
      onWideTable: none,
      onWideChart: none,
      onRevealLine: none,
      onEditLines: none,
      onEditCell: none,
      onScroll: none,
      sourceLines: () => null,
      lineCount: () => null,
      onOpenNote: (p) => {
        app.stopPresentation();
        void app.openNote(p);
      },
    };
  }

  /** Renders the note as it is now and shows the same slide and step, if they still exist. */
  async function load(): Promise<void> {
    const text = app.editor?.getText();
    if (text === undefined) return;
    const deck = splitSlides(text);
    const seq = ++loads;
    try {
      const r = await api.renderNote(deck.text, path, app.tableGroups(path));
      if (seq !== loads || !scroller) return;
      if (r.large) {
        app.stopPresentation();
        return;
      }
      base = { ...r, backlinks: [] };
      slides = slideHtml(r.html, deck.slides);
      show(index, step, false);
    } catch (e) {
      if (seq === loads) app.toast(errorMessage(e), { kind: "error" });
    }
  }

  /** Shows slide `i` with its steps up to `s` revealed (both clamped to what there is). */
  function show(i: number, s: number, fromTop = true): void {
    if (!base || !scroller) return;
    if (!preview) {
      preview = mountPreview(scroller, host());
      preview.setEditable(false);
    }
    preview.setStrikeDone(app.config.ui.strike_done_tasks);
    preview.setClickableLinks(app.config.ui.clickable_links);
    index = Math.max(0, Math.min(slides.length - 1, i));
    preview.update({ ...base, html: slides[index] ?? "" }, path);
    if (fromTop) scroller.scrollTop = 0;
    const body = scroller.querySelector<HTMLElement>(":scope > .markdown-body");
    steps = app.config.ui.presentation_steps && body ? revealSteps(body) : [];
    stepCount = steps.length;
    reveal(s);
  }

  /** Reveals the slide's steps up to `s`; the hidden ones keep their place, so nothing shifts. */
  function reveal(s: number): void {
    step = Math.max(0, Math.min(steps.length - 1, s));
    steps.forEach((group, i) => {
      for (const el of group) el.classList.toggle("slide-pending", i > step);
    });
    steps[step]?.at(-1)?.scrollIntoView?.({ block: "nearest" });
  }

  /** The next step of the slide, or the next slide after its last step. */
  function forward(): void {
    if (step < stepCount - 1) reveal(step + 1);
    else if (!lastSlide) show(index + 1, 0);
  }

  /** Hides the last revealed step, or goes back to the previous slide, revealed in full. */
  function back(): void {
    if (step > 0) reveal(step - 1);
    else if (index > 0) show(index - 1, Infinity);
  }

  function onKey(e: KeyboardEvent): void {
    if (e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey) return;
    if (app.palette || app.dialog || app.menu || app.settingsOpen || app.aboutOpen) return;
    if (e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement) return;
    switch (e.key) {
      case "Escape":
        app.stopPresentation();
        break;
      case "ArrowRight":
      case "ArrowDown":
      case "PageDown":
      case " ":
        if (e.key === " " && e.shiftKey) back();
        else forward();
        break;
      case "ArrowLeft":
      case "ArrowUp":
      case "PageUp":
        back();
        break;
      case "Home":
        show(0, 0);
        break;
      case "End":
        show(slides.length - 1, Infinity);
        break;
      default:
        return;
    }
    e.preventDefault();
    e.stopPropagation();
  }

  // Follows the note: a new render of it (it changed) shows again; another note, the home
  // screen, a large note or one no longer marked as a presentation ends the presentation.
  $effect(() => {
    void app.rendered;
    if (!app.canPresent || app.currentPath !== path) {
      untrack(() => app.stopPresentation());
      return;
    }
    untrack(() => void load());
  });

  // The setting changed while presenting: the slide shows whole or step by step.
  $effect(() => {
    void app.config.ui.presentation_steps;
    untrack(() => show(index, Infinity, false));
  });

  onMount(() => {
    root?.focus();
    // Capture: before the app's shortcuts (and the hidden editor) see the keys.
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      loads++;
      preview?.destroy();
      preview = null;
    };
  });

  /** Buttons keep the focus on the slide, so the keys keep working after a click. */
  const keepFocus = (e: MouseEvent) => e.preventDefault();
</script>

<section class="presentation" bind:this={root} tabindex="-1" aria-label="Presentation" data-testid="presentation">
  <div class="slide" bind:this={scroller}></div>
  <div class="top" data-tauri-drag-region>
    <button class="icon-btn" title="Exit Presentation (Esc)" aria-label="Exit Presentation" onmousedown={keepFocus} onclick={() => app.stopPresentation()}>
      <Icon name="close" />
    </button>
  </div>
  <button class="nav prev" title="Previous (←)" aria-label="Previous" disabled={index === 0 && step === 0} onmousedown={keepFocus} onclick={back}>
    <Icon name="chevronLeft" size={20} />
  </button>
  <button
    class="nav next"
    title="Next (→)"
    aria-label="Next"
    disabled={lastSlide && step >= stepCount - 1}
    onmousedown={keepFocus}
    onclick={forward}
  >
    <Icon name="chevronRight" size={20} />
  </button>
  <div class="footer">
    {#if count > 1 && lastSlide}
      <button class="icon-btn small" title="Back to the First Slide (Home)" aria-label="Back to the First Slide" onmousedown={keepFocus} onclick={() => show(0, 0)}>
        <Icon name="toStart" size={14} />
      </button>
    {/if}
    <span class="counter" aria-live="polite" data-testid="slide-counter">{count ? `${index + 1} / ${count}` : ""}</span>
  </div>
</section>

<style>
  .presentation {
    position: fixed;
    inset: 0;
    z-index: 45;
    background: var(--bg);
    outline: none;
  }

  /* Centered while it fits, scrolls from the top when it doesn't. */
  .slide {
    position: absolute;
    inset: 0;
    display: flex;
    height: auto;
    overflow-y: auto;
  }

  .slide > :global(.markdown-body) {
    width: 100%;
    max-width: 44em;
    margin: auto;
    padding: 72px 96px;
    font-size: clamp(17px, 2.4vmin + 6px, 34px);
    line-height: 1.5;
  }

  .slide > :global(.markdown-body h1) {
    font-size: 2.1em;
  }

  .slide > :global(.markdown-body h2) {
    font-size: 1.6em;
  }

  /* Not revealed yet: keeps its place, so the slide doesn't shift as its steps appear. */
  .slide :global(.slide-pending) {
    visibility: hidden;
  }

  /* Nothing to edit or add on a slide. */
  .slide :global(:is(.nodio-append, .nodio-tools)) {
    display: none;
  }

  .slide :global(input[type="checkbox"]) {
    pointer-events: none;
  }

  /* Like a title bar: drags the window; its exit button shows on hover. */
  .top {
    position: absolute;
    inset: 0 0 auto 0;
    height: var(--titlebar-height);
    display: flex;
    align-items: center;
    justify-content: flex-end;
    padding: 0 10px;
    opacity: 0;
    transition: opacity 150ms var(--ease-out);
  }

  .top:hover,
  .top:focus-within {
    opacity: 1;
  }

  .nav {
    position: absolute;
    top: 50%;
    width: 36px;
    height: 36px;
    margin-top: -18px;
    display: grid;
    place-items: center;
    border-radius: 50%;
    color: var(--text-muted);
    transition:
      color 120ms var(--ease-out),
      background-color 120ms var(--ease-out),
      opacity 120ms var(--ease-out);
  }

  .nav:hover:not(:disabled) {
    color: var(--text);
    background: var(--hover);
  }

  .nav:disabled {
    opacity: 0.3;
  }

  .prev {
    left: 16px;
  }

  .next {
    right: 16px;
  }

  .footer {
    position: absolute;
    right: 20px;
    bottom: 12px;
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .counter {
    font-size: 12px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }
</style>
