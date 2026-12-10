<script lang="ts">
  // The recording's state (SPEC §4.9): a red dot with the time and a stop button while
  // recording, "Transcribing…" while the rest of the audio is turned into text. Shown in the
  // title bar and, when nodio isn't the active window, in the floating recorder.
  import { onDestroy } from "svelte";
  import type { TranscriptionStatus } from "../lib/api";
  import { formatClock, recordingElapsed } from "../lib/util";
  import Icon from "./Icon.svelte";

  let {
    status,
    onstop,
    onopen,
    floating = false,
  }: { status: TranscriptionStatus; onstop: () => void; onopen?: () => void; floating?: boolean } = $props();

  let now = $state(Date.now());
  const timer = setInterval(() => (now = Date.now()), 500);
  onDestroy(() => clearInterval(timer));

  const time = $derived(formatClock(recordingElapsed(status, now)));
  const recording = $derived(status.state === "recording");
  const what = $derived(status.sources.length ? `Recording ${status.sources.join(" and ")}` : "Recording");
</script>

<div class="rec" class:floating data-testid="recording-indicator" data-tauri-drag-region={floating ? "" : undefined}>
  {#if recording}
    <span class="dot" aria-hidden="true"></span>
    <button class="time" tabindex={floating ? -1 : undefined} title={floating ? `${what} — show nodio` : what} aria-label={`${what}, ${time}`} onclick={() => onopen?.()} disabled={!onopen}>
      {time}
    </button>
    <button class="stop" tabindex={floating ? -1 : undefined} title="Stop Transcription" aria-label="Stop Transcription" onclick={onstop}>
      <Icon name="stop" size={floating ? 14 : 12} />
    </button>
  {:else}
    <span class="spinner" aria-hidden="true"></span>
    <button class="time busy" tabindex={floating ? -1 : undefined} title="Turning the recording into text, on this Mac" onclick={() => onopen?.()} disabled={!onopen}>
      Transcribing…
    </button>
  {/if}
</div>

<style>
  .rec {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 24px;
    padding: 0 2px 0 8px;
    border-radius: 12px;
    background: var(--pill);
    color: var(--text);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  /* The floating recorder: the pill is the whole (transparent, borderless) window — no border
     or shadow, which the window's edges would cut into a box around it. */
  .rec.floating {
    width: 100%;
    height: 100%;
    padding: 0 4px 0 14px;
    border-radius: 999px;
    gap: 8px;
    font-size: 13px;
    background: var(--bg-elevated);
  }

  .floating .time {
    flex: 1;
    text-align: left;
  }

  /* The floating recorder is used with the mouse only and never takes the keyboard: no focus
     ring around the time or the stop button when its window is shown or clicked. */
  .floating :focus,
  .floating :focus-visible {
    outline: none;
  }

  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--negative);
    flex: none;
    animation: pulse 1.6s ease-in-out infinite;
  }

  .time {
    color: inherit;
    font: inherit;
    padding: 0;
    cursor: default;
  }

  .time.busy {
    color: var(--text-muted);
    padding-right: 8px;
  }

  .stop {
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    border-radius: 10px;
    color: var(--negative);
    transition: background-color var(--fade);
  }

  .floating .stop {
    width: 28px;
    height: 28px;
    border-radius: 14px;
  }

  .stop:hover {
    background: var(--hover);
  }

  .spinner {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    border: 1.5px solid var(--text-muted);
    border-right-color: transparent;
    flex: none;
    animation: spin 0.9s linear infinite;
  }

  @keyframes pulse {
    50% {
      opacity: 0.35;
    }
  }

  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .dot,
    .spinner {
      animation: none;
    }
  }
</style>
