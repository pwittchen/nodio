import { expect, test } from "@playwright/test";
import { mockCalls, mockFile, openApp, openNote, sideBySide } from "./helpers";

test("settings switch the MCP server on and off", async ({ page }) => {
  await openApp(page);
  await page.keyboard.press("Meta+Comma");
  const settings = page.getByRole("dialog", { name: "Settings" });
  await expect(settings).toBeVisible();
  await settings.getByRole("tab", { name: "MCP" }).click();
  await expect(settings.getByTestId("mcp-status")).toHaveText(/Off/);
  await settings.getByTestId("mcp-switch").check();
  await expect(settings.getByTestId("mcp-status")).toContainText("Running at http://127.0.0.1:7339/mcp");
  await expect(settings.getByRole("button", { name: "Regenerate" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(settings).toBeHidden();
  const indicator = page.getByTestId("mcp-indicator");
  await expect(indicator).toBeVisible();
  await indicator.click();
  await expect(settings.getByRole("tab", { name: "MCP" })).toHaveAttribute("aria-selected", "true");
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

test("line wrapping is on by default and can be turned off in Settings → Editor", async ({ page }) => {
  await openApp(page);
  await openNote(page, "Ideas");
  await expect(page.locator(".cm-content.cm-lineWrapping")).toHaveCount(1);
  await page.keyboard.press("Meta+Comma");
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("tab", { name: "Editor" }).click();
  await expect(settings.getByLabel("Wrap lines")).toBeChecked();
  await settings.getByLabel("Wrap lines").uncheck();
  await expect.poll(() => page.evaluate(() => (window.__nodioMock as any).config.editor.line_wrapping)).toBe(false);
  await expect(page.locator(".cm-content.cm-lineWrapping")).toHaveCount(0);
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

test("about panel shows the version and links, and closes with Esc", async ({ page }) => {
  await openApp(page);
  await page.keyboard.press("Meta+KeyK");
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await palette.getByRole("combobox").fill("about nodio");
  await expect(palette.getByRole("option").first()).toContainText("About nodio");
  await page.keyboard.press("Enter");
  const about = page.getByRole("dialog", { name: "About" });
  await expect(about).toBeVisible();
  await expect(about.getByText(/^version \d/)).toBeVisible();
  await about.getByRole("link", { name: "source code" }).click();
  await expect.poll(() => mockCalls(page, "open_url")).toEqual([{ url: "https://github.com/pwittchen/nodio" }]);
  await expect(about).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(about).toBeHidden();
});

test("the side-by-side setting brings back the editor and the preview at once", async ({ page }) => {
  await openApp(page);
  await openNote(page, "Welcome to nodio");
  const preview = page.getByTestId("preview-pane");
  await expect(preview).toBeHidden();
  await page.keyboard.press("Meta+Comma");
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("tab", { name: "Editor" }).click();
  const toggle = settings.getByLabel("Editor and preview side by side");
  await expect(toggle).not.toBeChecked();
  await toggle.check();
  await expect.poll(() => page.evaluate(() => (window.__nodioMock as any).config.ui.side_by_side)).toBe(true);
  await page.keyboard.press("Escape");
  await expect(page.locator(".editor-pane")).toBeVisible();
  await expect(preview.getByRole("heading", { name: "Welcome to nodio" })).toBeVisible();
});

test("editing in the preview is on by default and can be turned off in Settings → Editor", async ({ page }) => {
  await openApp(page);
  await openNote(page, "Ideas");
  await page.keyboard.press("Meta+Shift+KeyP");
  const preview = page.locator(".nodio-preview");
  const heading = preview.locator("h1").first();
  await expect(heading).toBeVisible();
  await heading.click();
  const box = preview.locator("textarea.nodio-block-edit");
  await expect(box).toBeFocused();
  const source = await box.inputValue();
  expect(source.startsWith("# ")).toBe(true);
  await box.fill("# Renamed in preview");
  await page.keyboard.press("Meta+Enter");
  await expect(box).toHaveCount(0);
  await expect(preview.locator("h1").first()).toHaveText("Renamed in preview");
  await expect.poll(() => mockFile(page, "work/Ideas.md")).toMatch(/^# Renamed in preview\n/);

  // Text added below the content becomes a block of its own at the end of the note.
  await preview.locator(".nodio-append").click();
  await expect(box).toBeFocused();
  await box.fill("Added at the end");
  await page.keyboard.press("Meta+Enter");
  await expect(preview.locator("p").last()).toHaveText("Added at the end");
  await expect.poll(() => mockFile(page, "work/Ideas.md")).toMatch(/\S\n\nAdded at the end\n$/);

  await page.keyboard.press("Meta+Comma");
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("tab", { name: "Editor" }).click();
  const toggle = settings.getByLabel("Edit in the preview");
  await expect(toggle).toBeChecked();
  await toggle.uncheck();
  await expect.poll(() => page.evaluate(() => (window.__nodioMock as any).config.ui.preview_editing)).toBe(false);
  await page.keyboard.press("Escape");
  await preview.locator("h1").first().click();
  await expect(box).toHaveCount(0);
});

test("table cells are edited in place", async ({ page }) => {
  await openApp(page);
  await openNote(page, "Welcome to nodio");
  await page.keyboard.press("Meta+Shift+KeyP");
  const preview = page.locator(".nodio-preview");
  await preview.locator('td[data-row="1"][data-col="1"]').click();
  const input = preview.locator("input.nodio-cell-edit");
  await expect(input).toBeFocused();
  await expect(input).toHaveValue("Food");
  await input.fill("Books");
  await page.keyboard.press("Tab");
  await expect(input).toHaveValue("430.5");
  await input.fill("12");
  await page.keyboard.press("Enter");
  await expect(input).toHaveCount(0);
  await expect(preview.locator('td[data-row="1"][data-col="1"]')).toHaveText("Books");
  // Only the edited row changes; the cells keep their width.
  await expect.poll(() => mockFile(page, "Welcome.md")).toContain("| Jan   | Books    |     12 |\n");
});

test("preview links are clickable by default and can be turned off in Settings → Appearance", async ({ page }) => {
  await openApp(page);
  await sideBySide(page);
  await openNote(page, "Welcome to nodio");
  const link = page.getByTestId("preview-pane").getByRole("link", { name: "Lisbon" });
  await page.keyboard.press("Meta+Comma");
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("tab", { name: "Appearance" }).click();
  await expect(settings.getByLabel("Clickable links in the preview")).toBeChecked();
  await settings.getByLabel("Clickable links in the preview").uncheck();
  await expect.poll(() => page.evaluate(() => (window.__nodioMock as any).config.ui.clickable_links)).toBe(false);
  await page.keyboard.press("Escape");
  // Shown as the text around it: same color, no pointer cursor or underline on hover.
  const style = () =>
    link.evaluate((a) => {
      const s = getComputedStyle(a);
      return { same: s.color === getComputedStyle(a.parentElement!).color, cursor: s.cursor, line: s.textDecorationLine };
    });
  await link.hover();
  expect(await style()).toEqual({ same: true, cursor: "text", line: "none" });
  await link.click();
  await expect(page.getByTestId("breadcrumb-title")).toHaveText("Welcome to nodio");
  await page.keyboard.press("Meta+Comma");
  await settings.getByRole("tab", { name: "Appearance" }).click();
  await settings.getByLabel("Clickable links in the preview").check();
  await page.keyboard.press("Escape");
  await link.click();
  await expect(page.getByTestId("breadcrumb-title")).toHaveText("Lisbon");
});

test("summary widgets reorder by dragging with the mouse; a click still toggles", async ({ page }) => {
  await openApp(page);
  await page.keyboard.press("Meta+Comma");
  const settings = page.getByRole("dialog", { name: "Settings" });
  const rows = settings.locator(".widgets li");
  await expect(rows.nth(3)).toContainText("Activity");
  const from = (await rows.nth(3).boundingBox())!;
  const to = (await rows.nth(0).boundingBox())!;
  await page.mouse.move(from.x + 40, from.y + from.height / 2);
  await page.mouse.down();
  await page.mouse.move(to.x + 30, to.y + to.height / 2, { steps: 8 });
  await page.mouse.up();
  await expect(rows.nth(0)).toContainText("Activity");
  await expect(rows.nth(0).getByRole("checkbox")).toBeChecked();
  const widgets = () =>
    page.evaluate(async () => {
      const { app } = await import("/lib/stores.svelte.ts");
      return [...app.config.home.widgets];
    });
  expect(await widgets()).toEqual(["activity", "recent", "tasks", "stats"]);

  await settings.getByText("Today", { exact: true }).click();
  expect(await widgets()).toContain("today");
});

test("settings → Terminal installs and uninstalls the command line tool", async ({ page }) => {
  await openApp(page);
  await page.keyboard.press("Meta+Comma");
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("tab", { name: "Terminal" }).click();
  await expect(settings.getByTestId("cli-status")).toBeHidden();
  await settings.getByRole("button", { name: "Install Command Line Tool…" }).click();
  await expect(settings.getByTestId("cli-status")).toHaveText("Installed in /usr/local/bin");
  await expect(page.getByText("Installed the nodio command.")).toBeVisible();
  await settings.getByRole("button", { name: "Uninstall Command Line Tool…" }).click();
  await expect(settings.getByRole("button", { name: "Install Command Line Tool…" })).toBeVisible();
  await expect(settings.getByTestId("cli-status")).toBeHidden();
});
