import { expect, test } from "@playwright/test";
import { openApp } from "./helpers";

test("home shows the summary with widgets", async ({ page }) => {
  await openApp(page);
  const home = page.getByTestId("home-summary");
  await expect(home.getByRole("heading", { level: 1 })).toHaveText(/^Good (morning|afternoon|evening)$/);
  await expect(home.getByText(/^nodio · \d+ notes · \d+ folders/)).toBeVisible();
  await expect(home.getByRole("heading", { name: "Recent" })).toBeVisible();
  await expect(home.getByRole("heading", { name: "Tasks" })).toBeVisible();
  await expect(home.getByRole("heading", { name: "Activity" })).toBeVisible();
  await expect(home.getByRole("button", { name: /Welcome to nodio/ }).first()).toBeVisible();
  await expect(page.getByTestId("breadcrumb-title")).toHaveText("Home");
});

test("welcome sheet creates the default workspace", async ({ page }) => {
  await page.goto("/?welcome");
  const sheet = page.getByRole("dialog", { name: "Welcome to nodio" });
  await expect(sheet).toBeVisible();
  await sheet.getByRole("button", { name: "Create ~/.nodio/workspace" }).click();
  await expect(sheet).toBeHidden();
  await expect(page.getByTestId("home-summary")).toBeVisible();
});

test("welcome sheet mentions a missing workspace", async ({ page }) => {
  await page.goto("/?welcome&missing");
  await expect(page.getByText("“~/Gone” can't be found anymore.")).toBeVisible();
  await page.getByRole("button", { name: "Choose Folder…" }).click();
  await expect(page.locator(".sidebar")).toBeVisible();
  await expect(page.locator(".sidebar .workspace")).toHaveText(/other-notes/);
});

test("tasks widget toggles a task on disk", async ({ page }) => {
  await openApp(page);
  const widget = page.getByTestId("tasks-widget");
  const task = widget.getByRole("checkbox", { name: "hotel" });
  await task.click();
  await expect
    .poll(() => page.evaluate(() => window.__nodioMock!.files.get("trips/Lisbon.md")))
    .toContain("- [x] hotel");
});

test("tasks widget filters by note and clears the filter", async ({ page }) => {
  await openApp(page);
  const widget = page.getByTestId("tasks-widget");
  await expect(widget.getByRole("checkbox", { name: "Learn to sail" })).toBeVisible();
  await widget.getByTestId("task-filter").click();
  const menu = page.getByRole("menu");
  await expect(menu.getByRole("menuitemcheckbox", { name: /All Notes/ })).toBeVisible();
  await menu.getByRole("menuitemcheckbox", { name: /Lisbon/ }).click();

  // Only Lisbon's tasks, done ones included; the counts are the note's.
  await expect(widget.getByTestId("task-filter-chip")).toContainText("Lisbon");
  await expect(widget.getByRole("checkbox")).toHaveCount(3);
  await expect(widget.getByRole("checkbox", { name: "book flights" })).toBeChecked();
  await expect(widget.getByRole("checkbox", { name: "Learn to sail" })).toHaveCount(0);
  await expect(widget.getByText("2 open · 1 done")).toBeVisible();

  // Toggling keeps the filter and updates the counts.
  await widget.getByRole("checkbox", { name: "hotel" }).click();
  await expect(widget.getByText("1 open · 2 done")).toBeVisible();
  await expect(widget.getByTestId("task-filter-chip")).toBeVisible();

  await widget.getByRole("button", { name: "Clear filter" }).click();
  await expect(widget.getByTestId("task-filter-chip")).toHaveCount(0);
  await expect(widget.getByRole("checkbox", { name: "Learn to sail" })).toBeVisible();
});

test("library lists notes and quick-looks with Space", async ({ page }) => {
  await openApp(page);
  await page.keyboard.press("Meta+Shift+KeyY");
  const lib = page.getByTestId("library");
  await expect(lib).toBeVisible();
  await expect(lib.getByRole("listbox").getByRole("option")).toHaveCount(9);
  await lib.getByRole("searchbox").fill("lisb");
  await expect(lib.getByRole("listbox").getByRole("option")).toHaveCount(1);
  await lib.getByRole("listbox").focus();
  await page.keyboard.press("Space");
  await expect(page.getByRole("dialog", { name: "Quick Look: Lisbon" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog", { name: /Quick Look/ })).toBeHidden();
});

test("home summary expands to the full width and narrows back", async ({ page }) => {
  await openApp(page);
  const column = page.getByTestId("home-summary").locator(".column");
  await expect.poll(() => column.evaluate((el) => getComputedStyle(el).maxWidth)).toBe("880px");
  await page.getByRole("button", { name: "Expand Home" }).click();
  await expect.poll(() => column.evaluate((el) => getComputedStyle(el).maxWidth)).toBe("none");
  await page.getByRole("button", { name: "Narrow Home" }).click();
  await expect.poll(() => column.evaluate((el) => getComputedStyle(el).maxWidth)).toBe("880px");
});

test("the Today widget shows the date and time when enabled", async ({ page }) => {
  await openApp(page);
  const home = page.getByTestId("home-summary");
  await expect(home.getByTestId("today-widget")).toHaveCount(0);
  await page.evaluate(async () => {
    const { app } = await import("/lib/stores.svelte.ts");
    app.config.home.widgets = ["today", ...app.config.home.widgets];
  });
  const today = home.getByTestId("today-widget");
  await expect(home.getByRole("heading", { name: "Today" })).toBeVisible();
  await expect(today.locator("time")).toHaveText(/^([01]\d|2[0-3])[:.]\d{2}$/);
  const year = String(new Date().getFullYear());
  await expect(today).toContainText(year);
});

test("the Weather widget shows the current weather when enabled", async ({ page }) => {
  await openApp(page);
  const home = page.getByTestId("home-summary");
  await expect(home.getByTestId("weather-widget")).toHaveCount(0);
  await page.evaluate(async () => {
    const { app } = await import("/lib/stores.svelte.ts");
    app.config.home.widgets = ["weather", ...app.config.home.widgets];
  });
  await expect(home.getByRole("heading", { name: "Weather" })).toBeVisible();
  const weather = home.getByTestId("weather-widget");
  await expect(weather).toContainText("Partly cloudy");
  await expect(weather).toContainText("Lisbon");
  await expect(weather.locator("svg.icon")).toBeVisible();
  await expect(weather.locator(".temp")).toHaveText("18°");
  await page.evaluate(async () => {
    const { app } = await import("/lib/stores.svelte.ts");
    app.config.home.temperature_unit = "fahrenheit";
  });
  await expect(weather.locator(".temp")).toHaveText("64°");
});

test("the Daily Note widget creates today's note and then shows its tasks", async ({ page }) => {
  await openApp(page);
  const home = page.getByTestId("home-summary");
  await expect(home.getByTestId("daily-widget")).toHaveCount(0);
  await page.evaluate(async () => {
    const { app } = await import("/lib/stores.svelte.ts");
    app.config.home.widgets = ["daily", ...app.config.home.widgets];
  });
  await expect(home.getByRole("heading", { name: "Daily Note" })).toBeVisible();
  const daily = home.getByTestId("daily-widget");
  await expect(daily).toContainText("No note for today yet.");
  await daily.getByRole("button", { name: "Create Today’s Note" }).click();
  await expect(page.getByTestId("home-summary")).toHaveCount(0);

  // Back home with a task in the note: it shows, checkable.
  await page.evaluate(async () => {
    const { app } = await import("/lib/stores.svelte.ts");
    const { api } = await import("/lib/api.ts");
    const path = app.currentPath!;
    await app.goHome();
    await api.writeNote(path, (await api.readNote(path)) + "- [ ] Water the plants\n");
    await app.refreshHome();
  });
  const today = new Date();
  const iso = `${today.getFullYear()}-${String(today.getMonth() + 1).padStart(2, "0")}-${String(today.getDate()).padStart(2, "0")}`;
  await expect(daily.getByRole("button", { name: iso })).toBeVisible();
  await expect(daily).toContainText("1 open · 0 done");
  await daily.getByRole("checkbox").check();
  await expect(daily).toContainText("0 open · 1 done");
});

test("home widgets are arranged by dragging their handles: side by side, stacked, in rows", async ({ page }) => {
  // Tall enough for every widget: no autoscroll moving them under the pointer.
  await page.setViewportSize({ width: 1400, height: 1600 });
  await openApp(page);
  const home = page.getByTestId("home-summary");
  const layout = () =>
    page.evaluate(async () => {
      const { app } = await import("/lib/stores.svelte.ts");
      const h = app.config.home;
      return { widgets: [...h.widgets], beside: [...h.beside], below: [...h.below] };
    });
  const box = async (name: string) => (await home.locator(`[data-home-widget="${name}"]`).boundingBox())!;
  const drag = async (name: string, to: { x: number; y: number }) => {
    const cell = home.locator(`[data-home-widget="${name}"]`);
    await cell.hover();
    const grip = (await cell.getByRole("button", { name: `Move ${name[0].toUpperCase()}${name.slice(1)}`, exact: true }).boundingBox())!;
    await page.mouse.move(grip.x + grip.width / 2, grip.y + grip.height / 2);
    await page.mouse.down();
    await page.mouse.move(to.x, to.y, { steps: 8 });
    await expect(home.locator(".drop-line")).toBeVisible();
    await page.mouse.up();
  };

  // Onto the right quarter of Recent: Stats gets a column beside it, in the same row.
  let r = await box("recent");
  await drag("stats", { x: r.x + r.width * 0.9, y: r.y + r.height / 2 });
  expect(await layout()).toEqual({ widgets: ["recent", "stats", "tasks", "activity"], beside: ["stats"], below: [] });
  r = await box("recent");
  const s = await box("stats");
  expect(s.x).toBeGreaterThan(r.x + r.width);
  expect(Math.abs(s.y - r.y)).toBeLessThan(2);

  // Into the free space under Stats (Recent is taller): Activity is stacked below Stats.
  await drag("activity", { x: s.x + s.width / 2, y: s.y + s.height + 80 });
  expect(await layout()).toEqual({ widgets: ["recent", "stats", "activity", "tasks"], beside: ["stats"], below: ["activity"] });
  const a = await box("activity");
  expect(Math.abs(a.x - s.x)).toBeLessThan(2);
  expect(a.y).toBeLessThan(r.y + r.height);

  // Into the space after the last row: Recent gets a row of its own; the column left alone
  // in its row becomes rows.
  const gap = (await home.locator("[data-home-gap]").last().boundingBox())!;
  await drag("recent", { x: gap.x + gap.width / 2, y: gap.y + gap.height / 2 });
  expect(await layout()).toEqual({ widgets: ["stats", "activity", "tasks", "recent"], beside: [], below: [] });
});

test("a home widget is removed with its x button after confirming", async ({ page }) => {
  await openApp(page);
  const home = page.getByTestId("home-summary");
  const tasks = home.locator('[data-home-widget="tasks"]');
  const dialog = page.getByRole("alertdialog", { name: "Remove “Tasks” from the home screen?" });
  await tasks.hover();
  await tasks.getByRole("button", { name: "Remove Tasks" }).click();
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(tasks).toBeVisible();

  await tasks.hover();
  await tasks.getByRole("button", { name: "Remove Tasks" }).click();
  await dialog.getByRole("button", { name: "Remove", exact: true }).click();
  await expect(tasks).toHaveCount(0);
  const widgets = await page.evaluate(async () => {
    const { app } = await import("/lib/stores.svelte.ts");
    return [...app.config.home.widgets];
  });
  expect(widgets).toEqual(["recent", "stats", "activity"]);
});
