import { expect, test } from "@playwright/test";
import { mockCalls, openApp, openNote, sideBySide } from "./helpers";

test("command palette filters and runs a command", async ({ page }) => {
  await openApp(page);
  await page.keyboard.press("Meta+KeyK");
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await expect(palette).toBeVisible();
  await expect(palette.getByRole("option").first()).toBeVisible();
  await palette.getByRole("combobox").fill("show libr");
  await expect(palette.getByRole("option").first()).toContainText("Show Library");
  await page.keyboard.press("Enter");
  await expect(palette).toBeHidden();
  await expect(page.getByTestId("library")).toBeVisible();

  // Recently used commands come first.
  await page.keyboard.press("Meta+KeyK");
  await expect(palette.getByRole("option").first()).toContainText("Show Library");
  await page.keyboard.press("Escape");
  await expect(palette).toBeHidden();
});

test("command palette lists notes too", async ({ page }) => {
  await openApp(page);
  await page.getByRole("button", { name: "Command Palette" }).click();
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await palette.getByRole("combobox").fill("lisbon");
  await expect(palette.getByText("Open note")).toBeVisible();
  await palette.getByRole("option", { name: /Lisbon/ }).click();
  await expect(page.getByTestId("breadcrumb-title")).toHaveText("Lisbon");
});

test("quick open opens a note and offers to create one", async ({ page }) => {
  await openApp(page);
  await page.keyboard.press("Meta+KeyP");
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await palette.getByRole("combobox").fill("lisb");
  await expect(palette.getByRole("option").first()).toContainText("Lisbon");
  await page.keyboard.press("Enter");
  await expect(page.getByTestId("breadcrumb-title")).toHaveText("Lisbon");
  await expect(page.getByRole("navigation", { name: "Breadcrumb" })).toContainText("trips");

  await page.keyboard.press("Meta+KeyP");
  await palette.getByRole("combobox").fill("Packing list");
  await expect(palette.getByRole("option")).toHaveText(/Create note “Packing list”/);
  await page.keyboard.press("Enter");
  await expect(page.getByTestId("breadcrumb-title")).toHaveText("Packing list");
});

test("search finds text and opens the note", async ({ page }) => {
  await openApp(page);
  await page.keyboard.press("Meta+Shift+KeyF");
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await palette.getByRole("combobox").fill("sail");
  await expect(palette.getByText("Ideas · work")).toBeVisible();
  await expect(palette.locator("mark", { hasText: "sail" })).toBeVisible();
  await page.keyboard.press("Enter");
  await expect(page.getByTestId("breadcrumb-title")).toHaveText("Ideas");
});

test("appearance and theme switch with live preview", async ({ page }) => {
  await openApp(page);
  const html = page.locator("html");
  await page.keyboard.press("Meta+Shift+KeyL");
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await palette.getByRole("combobox").fill("dark");
  await page.keyboard.press("Enter");
  await expect(html).toHaveAttribute("data-theme", "dark");

  // Theme: live preview while moving, Esc restores.
  const bg = () => page.evaluate(() => document.documentElement.style.getPropertyValue("--bg"));
  await page.keyboard.press("Meta+KeyK");
  await palette.getByRole("combobox").fill("switch theme");
  await page.keyboard.press("Enter");
  await expect(palette.getByRole("combobox")).toHaveAttribute("placeholder", "Switch theme…");
  await palette.getByRole("option", { name: /catppuccin/ }).hover();
  await expect.poll(bg).toBe("#1e1e2e");
  await page.keyboard.press("Escape");
  await expect.poll(bg).toBe("#161618");

  await page.keyboard.press("Meta+KeyK");
  await palette.getByRole("combobox").fill("switch theme");
  await page.keyboard.press("Enter");
  await palette.getByRole("combobox").fill("catpp");
  await page.keyboard.press("Enter");
  await expect.poll(bg).toBe("#1e1e2e");

  // A dark-only theme disables the appearance toggle.
  await page.keyboard.press("Meta+KeyK");
  await palette.getByRole("combobox").fill("switch theme");
  await page.keyboard.press("Enter");
  await palette.getByRole("combobox").fill("1984");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("button", { name: "Appearance" })).toBeDisabled();
});

test("an appearance preview survives system appearance changes when the mode is System", async ({ page }) => {
  await page.emulateMedia({ colorScheme: "dark" });
  await openApp(page);
  const html = page.locator("html");
  await expect(html).toHaveAttribute("data-theme", "dark");
  await page.keyboard.press("Meta+Shift+KeyL");
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await expect(palette.getByRole("option", { name: "System" })).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("ArrowDown");
  await expect(html).toHaveAttribute("data-theme", "light");

  // In the app, forcing the window's appearance changes prefers-color-scheme too.
  await page.emulateMedia({ colorScheme: "light" });
  await page.emulateMedia({ colorScheme: "dark" });
  await page.waitForTimeout(100);
  await expect(html).toHaveAttribute("data-theme", "light");

  // Esc restores System, which follows the system again.
  await page.keyboard.press("Escape");
  await expect(html).toHaveAttribute("data-theme", "dark");
  await page.emulateMedia({ colorScheme: "light" });
  await expect(html).toHaveAttribute("data-theme", "light");
});

test("zen mode leaves only the edited paragraph; the title bar comes back on hover", async ({ page }) => {
  await openApp(page);
  // Not on the home screen.
  const zen = page.getByTestId("toggle-zen");
  await expect(zen).toHaveCount(0);
  await openNote(page, "Welcome to nodio");

  const bar = page.locator(".titlebar");
  await zen.click();
  await expect(page.locator(".sidebar")).toBeHidden();
  await expect(page.locator(".cm-content")).toBeFocused();
  // It stays while the pointer is on it, then goes with the traffic lights.
  await expect(bar).toHaveCSS("opacity", "1");
  expect(await mockCalls(page, "set_traffic_lights")).toEqual([]);
  await page.mouse.move(500, 400);
  await expect(bar).toHaveCSS("opacity", "0");
  expect(await mockCalls(page, "set_traffic_lights")).toEqual([{ visible: false }]);

  await page.locator(".cm-line").first().click();
  await expect(page.locator(".cm-line.cm-zen-active").first()).toHaveCSS("opacity", "1");
  await expect(page.locator(".cm-line:not(.cm-zen-active)").first()).toHaveCSS("opacity", "0.3");

  await page.mouse.move(500, 10);
  await expect(bar).toHaveCSS("opacity", "1");
  expect(await mockCalls(page, "set_traffic_lights")).toEqual([{ visible: false }, { visible: true }]);
  await zen.click();
  await expect(page.locator(".sidebar")).toBeVisible();
  await expect(page.locator(".cm-zen")).toHaveCount(0);
});

test("zen mode turns on from the palette and ends on the home screen", async ({ page }) => {
  await openApp(page);
  await openNote(page, "Welcome to nodio");
  await page.keyboard.press("Meta+KeyK");
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await palette.getByRole("combobox").fill("zen mode");
  await page.keyboard.press("Enter");
  await expect(page.locator(".cm-zen")).toHaveCount(1);
  await expect(page.locator(".sidebar")).toBeHidden();
  await page.keyboard.press("Meta+Shift+KeyH");
  await expect(page.locator(".sidebar")).toBeVisible();
  await expect.poll(() => mockCalls(page, "set_traffic_lights")).toEqual([{ visible: false }, { visible: true }]);
  // Back in the note it is off.
  await openNote(page, "Welcome to nodio");
  await expect(page.locator(".cm-zen")).toHaveCount(0);
});

test("focus mode hides the sidebar; Esc leaves it", async ({ page }) => {
  await openApp(page);
  await page.keyboard.press("Meta+Shift+KeyJ");
  await expect(page.locator(".sidebar")).toBeHidden();
  await page.keyboard.press("Escape");
  await expect(page.locator(".sidebar")).toBeVisible();
});

test("zen mode hides the preview beside the editor, which catches up after it", async ({ page }) => {
  await openApp(page);
  await sideBySide(page);
  await openNote(page, "Welcome to nodio");
  const preview = page.getByTestId("preview-pane");
  await expect(preview).toBeVisible();
  await page.getByTestId("toggle-zen").click();
  await expect(preview).toBeHidden();
  await page.keyboard.press("Meta+ArrowDown");
  await page.keyboard.type("\n\nwritten in zen");
  await page.waitForTimeout(300);
  await page.keyboard.press("Escape");
  await expect(preview).toBeVisible();
  await expect(preview).toContainText("written in zen");
});

test("zen mode centers the text, also with the full-width editor and line numbers", async ({ page }) => {
  await openApp(page);
  await openNote(page, "Welcome to nodio");
  await page.evaluate(async () => {
    const { app } = await import("/lib/stores.svelte.ts");
    app.config.ui.editor_full_width = true;
    app.config.editor.line_numbers = true;
    app.configChanged();
  });
  const margins = () =>
    page.locator(".cm-line").first().evaluate((el) => {
      const r = el.getBoundingClientRect();
      return [Math.round(r.left), Math.round(window.innerWidth - r.right)];
    });
  await expect(page.locator(".cm-lineNumbers")).toHaveCount(1);
  await page.getByTestId("toggle-zen").click();
  await expect(page.locator(".cm-lineNumbers")).toHaveCount(0);
  await expect.poll(async () => (await margins())[0]).toBeGreaterThan(200);
  const [left, right] = await margins();
  expect(Math.abs(left - right)).toBeLessThanOrEqual(1);
  // The settings come back with the rest.
  await page.keyboard.press("Escape");
  await expect(page.locator(".cm-lineNumbers")).toHaveCount(1);
  await expect(page.locator(".editor-pane")).toHaveClass(/full-width/);
});
