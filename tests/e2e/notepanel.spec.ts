import { expect, test } from "@playwright/test";
import { mockCalls, mockFile, openApp, openNote } from "./helpers";

test("the note panel is hidden by default and toggles from the title bar and the keyboard", async ({ page }) => {
  await openApp(page);
  await expect(page.getByRole("button", { name: "Toggle Note Panel" })).toHaveCount(0); // home
  await openNote(page, "Welcome to nodio");
  const panel = page.getByTestId("note-panel");
  await expect(panel).toHaveCount(0);
  await page.getByRole("button", { name: "Toggle Note Panel" }).click();
  await expect(panel).toBeVisible();
  await expect.poll(async () => JSON.stringify(await mockCalls(page, "set_config"))).toContain('"note_panel_visible":true');
  await page.keyboard.press("Meta+Shift+KeyJ"); // focus mode
  await expect(panel).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(panel).toBeVisible();
  await page.keyboard.press("Meta+Alt+Backslash");
  await expect(panel).toHaveCount(0);
});

test("the outline follows the cursor, and in read mode the preview", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 420 });
  await openApp(page);
  await openNote(page, "Welcome to nodio");
  await page.keyboard.press("Meta+Alt+Backslash");
  const outline = page.getByRole("region", { name: "Outline" });
  await expect(outline.getByRole("button")).toHaveText(["Welcome to nodio", "Budget", "Chart"]);
  const current = outline.locator('[aria-current="location"]');
  await outline.getByRole("button", { name: "Budget" }).click();
  await expect(current).toHaveText("Budget");
  await expect(page.locator(".cm-content")).toBeFocused();
  await page.keyboard.press("Meta+KeyE");
  await outline.getByRole("button", { name: "Chart" }).click();
  await expect(current).toHaveText("Chart");
  await expect(page.locator(".cm-content")).toBeHidden(); // still reading
  const preview = page.getByTestId("preview-pane");
  await expect.poll(() => preview.evaluate((e) => e.scrollTop)).toBeGreaterThan(0);
  await page.waitForTimeout(300); // past the preview's own-scroll guard
  await preview.evaluate((e) => (e.scrollTop = 0));
  await expect(current).toHaveText("Welcome to nodio");
});

test("open tasks can be completed from the panel", async ({ page }) => {
  await openApp(page);
  await openNote(page, "Welcome to nodio");
  await page.keyboard.press("Meta+Alt+Backslash");
  const tasks = page.getByRole("region", { name: "Tasks" });
  await expect(tasks.getByRole("heading")).toHaveText("Tasks 1/3");
  await tasks.getByRole("checkbox", { name: "Complete Write the first note" }).click();
  await expect(tasks.getByRole("heading")).toHaveText("Tasks 2/3");
  await expect(tasks.getByRole("checkbox")).toHaveCount(1);
  expect(await mockFile(page, "Welcome.md")).toContain("- [x] Write the first note\n- [ ] Try the command palette");
});

test("links in both directions open notes; empty sections are left out", async ({ page }) => {
  await openApp(page);
  await openNote(page, "Welcome to nodio");
  await page.keyboard.press("Meta+Alt+Backslash");
  const panel = page.getByTestId("note-panel");
  await expect(panel.getByRole("region", { name: "Linked from" })).toHaveCount(0);
  await panel.getByRole("region", { name: "Links to" }).getByRole("button", { name: "Lisbon" }).click();
  await expect(page.getByTestId("breadcrumb-title")).toHaveText("Lisbon");
  await expect(panel.getByRole("region", { name: "Links to" })).toHaveCount(0);
  await expect(panel.getByRole("region", { name: "History" })).toHaveCount(0);
  await expect(panel.getByRole("region", { name: "Linked from" }).getByRole("button")).toHaveText("Welcome to nodio");
  await expect(panel.locator(".info")).toContainText("Reading time");
});

test("the history lists commits and shows an older version, read-only", async ({ page }) => {
  await openApp(page);
  await openNote(page, "Welcome to nodio");
  await page.keyboard.press("Meta+Alt+Backslash");
  const history = page.getByRole("region", { name: "History" });
  await expect(history.getByRole("listitem")).toHaveCount(8);
  await history.getByRole("button", { name: "Show 2 more" }).click();
  await expect(history.getByRole("listitem")).toHaveCount(10);
  const before = await mockFile(page, "Welcome.md");
  await history.getByRole("button", { name: "Add Welcome.md" }).click();
  const dialog = page.getByRole("dialog", { name: /Quick Look/ });
  await expect(dialog).toContainText("Version 9 of this note.");
  expect((await dialog.locator(".markdown-body").boundingBox())!.width).toBeGreaterThan(400);
  await expect(dialog.getByRole("button", { name: "Open" })).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  expect(await mockFile(page, "Welcome.md")).toBe(before);
});

test("in a narrow window the panel lies over the note", async ({ page }) => {
  await page.setViewportSize({ width: 900, height: 700 });
  await openApp(page);
  await openNote(page, "Welcome to nodio");
  const main = page.locator("main.main");
  const width = (await main.boundingBox())!.width;
  await page.keyboard.press("Meta+Alt+Backslash");
  await expect(page.getByTestId("note-panel")).toHaveClass(/floating/);
  expect((await main.boundingBox())!.width).toBe(width);
});
