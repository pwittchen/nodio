import { expect, test } from "@playwright/test";
import { openApp } from "./helpers";

test("settings switch the MCP server on and off", async ({ page }) => {
  await openApp(page);
  await page.keyboard.press("Meta+Comma");
  const settings = page.getByRole("dialog", { name: "Settings" });
  await expect(settings).toBeVisible();
  await settings.getByRole("tab", { name: "Integrations" }).click();
  await expect(settings.getByTestId("mcp-status")).toHaveText(/Off/);
  await settings.getByTestId("mcp-switch").check();
  await expect(settings.getByTestId("mcp-status")).toContainText("Running at http://127.0.0.1:7339/mcp");
  await expect(settings.getByRole("button", { name: "Regenerate" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(settings).toBeHidden();
  const indicator = page.getByTestId("mcp-indicator");
  await expect(indicator).toBeVisible();
  await indicator.click();
  await expect(settings.getByRole("tab", { name: "Integrations" })).toHaveAttribute("aria-selected", "true");
  await settings.getByTestId("mcp-switch").uncheck();
  await expect(settings.getByTestId("mcp-status")).toHaveText(/Off/);
  await expect(indicator).toBeHidden();
});

test("settings tabs switch with arrow keys and persist changes", async ({ page }) => {
  await openApp(page);
  await page.keyboard.press("Meta+Comma");
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("tab", { name: "General" }).focus();
  await page.keyboard.press("ArrowRight");
  await expect(settings.getByRole("tab", { name: "Appearance" })).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("ArrowRight");
  await expect(settings.getByRole("tab", { name: "Editor" })).toHaveAttribute("aria-selected", "true");
  await settings.getByLabel("Line numbers").check();
  await expect.poll(() => page.evaluate(() => (window.__nodioMock as any).config.editor.line_numbers)).toBe(true);
});

test("settings close with the × button and reset to the default workspace", async ({ page }) => {
  await openApp(page);
  await page.keyboard.press("Meta+Comma");
  const settings = page.getByRole("dialog", { name: "Settings" });
  await expect(settings).toBeVisible();
  await expect(settings.locator(".path")).toHaveText("~/Documents/nodio");
  await settings.getByRole("button", { name: "Reset to Default" }).click();
  await expect(settings.locator(".path")).toHaveText("~/.nodio/workspace");
  await expect(settings.getByRole("button", { name: "Reset to Default" })).toBeHidden();
  await settings.getByRole("button", { name: "Close Settings" }).click();
  await expect(settings).toBeHidden();
});

test("recent workspaces can be removed, except the open one", async ({ page }) => {
  await openApp(page);
  await page.keyboard.press("Meta+Comma");
  const list = page.getByRole("list", { name: "Recent workspaces" });
  const current = list.locator("li.current");
  await expect(current).toContainText("Current");
  await expect(current.getByRole("button")).toHaveCount(0);
  const other = list.locator("li", { hasText: "work-notes" });
  await other.hover();
  await other.getByRole("button", { name: "Remove workspace work-notes" }).click();
  await expect(other).toBeHidden();
  await expect(page.getByRole("status").filter({ hasText: "Removed “work-notes”" })).toBeVisible();
  // Only the open workspace is left, so the list hides.
  await expect(list).toBeHidden();
});
