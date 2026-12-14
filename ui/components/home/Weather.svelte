<script lang="ts">
  /** Weather widget: current conditions at the Mac's approximate location. */
  import { api, type Weather } from "../../lib/api";
  import { condition, degrees } from "../../lib/weather";
  import { app } from "../../lib/stores.svelte";
  import Icon from "../Icon.svelte";

  /** How often the weather is asked for again (the backend caches it, too). */
  const INTERVAL = 20 * 60_000;

  let weather = $state<Weather | null>(null);
  let failed = $state(false);

  $effect(() => {
    let alive = true;
    const load = () =>
      api.weather().then(
        (w) => {
          if (!alive) return;
          weather = w;
          failed = false;
        },
        () => alive && (failed = true), // keep the last reading, if any
      );
    load();
    const timer = setInterval(load, INTERVAL);
    return () => {
      alive = false;
      clearInterval(timer);
    };
  });

  const fahrenheit = $derived(app.config.home.temperature_unit === "fahrenheit");
  const sky = $derived(weather ? condition(weather.code, weather.is_day) : null);
</script>

<div class="weather" data-testid="weather-widget">
  {#if weather && sky}
    <span class="sky" title={sky.label}><Icon name={sky.icon} size={28} /></span>
    <span class="temp">{degrees(weather.temperature, fahrenheit)}</span>
    <span class="details">
      <span>{sky.label}</span>
      <span class="muted">
        H {degrees(weather.high, fahrenheit)} · L {degrees(weather.low, fahrenheit)}{#if weather.city}
          · {weather.city}{/if}
      </span>
    </span>
  {:else if failed}
    <p class="muted">Weather unavailable</p>
  {:else}
    <p class="muted">Loading…</p>
  {/if}
</div>

<style>
  .weather {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px 12px;
  }

  .sky {
    display: inline-flex;
  }

  .temp {
    font-size: 28px;
    font-weight: 600;
    letter-spacing: -0.01em;
    font-variant-numeric: tabular-nums;
  }

  .details {
    display: flex;
    flex-direction: column;
    font-size: 14px;
  }

  p {
    margin: 0;
  }
</style>
