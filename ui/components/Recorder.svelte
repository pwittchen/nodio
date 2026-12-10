<script lang="ts">
  // The floating recorder (SPEC §4.9): a small always-on-top window shown while recording when
  // nodio's window isn't the active one — minimized, hidden or behind a meeting app. It shows
  // the time and stops the recording; the time brings nodio back.
  import { onMount } from "svelte";
  import { api, events, type TranscriptionStatus } from "../lib/api";
  import RecordingIndicator from "./RecordingIndicator.svelte";

  let status = $state<TranscriptionStatus>({ state: "recording", started_at: null, elapsed_ms: 0, sources: [], pending_secs: 0 });

  onMount(() => {
    api.transcriptionStatus().then((s) => (status = s)).catch(() => {});
    const off = events.transcribeStatus((s) => (status = s));
    return () => void off.then((f) => f());
  });

  function stop() {
    api.transcriptionStop().then((s) => (status = s)).catch(() => {});
  }
</script>

<main class="recorder" data-tauri-drag-region>
  {#if status.state !== "idle"}
    <RecordingIndicator {status} floating onstop={stop} onopen={() => api.showMainWindow().catch(() => {})} />
  {/if}
</main>

<style>
  :global(html),
  :global(body) {
    background: transparent !important;
    overflow: hidden;
  }

  .recorder {
    height: 100vh;
    display: flex;
    -webkit-user-select: none;
    user-select: none;
  }
</style>
