<script lang="ts">
  /** Today widget: the date and the time, ticking on each minute. */
  let now = $state(new Date());

  $effect(() => {
    let timer: ReturnType<typeof setTimeout>;
    const tick = () => {
      now = new Date();
      timer = setTimeout(tick, 60_000 - (now.getSeconds() * 1000 + now.getMilliseconds()) + 50);
    };
    tick();
    return () => clearTimeout(timer);
  });

  const time = $derived(now.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit", hourCycle: "h23" }));
  const date = $derived(now.toLocaleDateString(undefined, { weekday: "long", day: "numeric", month: "long", year: "numeric" }));
</script>

<div class="today" data-testid="today-widget">
  <time class="time" datetime={now.toISOString()}>{time}</time>
  <span class="date muted">{date}</span>
</div>

<style>
  .today {
    display: flex;
    align-items: baseline;
    flex-wrap: wrap;
    gap: 4px 14px;
  }

  .time {
    font-size: 28px;
    font-weight: 600;
    letter-spacing: -0.01em;
    font-variant-numeric: tabular-nums;
  }

  .date {
    font-size: 15px;
  }
</style>
