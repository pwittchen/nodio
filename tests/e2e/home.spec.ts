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
});
