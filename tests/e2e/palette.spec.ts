import { expect, test } from "@playwright/test";
import { openApp } from "./helpers";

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

test("focus mode hides the sidebar; Esc leaves it", async ({ page }) => {
  await openApp(page);
  await page.keyboard.press("Meta+Shift+KeyJ");
  await expect(page.locator(".sidebar")).toBeHidden();
  await page.keyboard.press("Escape");
  await expect(page.locator(".sidebar")).toBeVisible();
});
