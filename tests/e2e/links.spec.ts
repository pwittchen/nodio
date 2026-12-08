import { expect, test } from "@playwright/test";
import { mockCalls, mockFile, openApp, openNote } from "./helpers";

/** Today as the UI's clock gives it (the daily note's file name). */
const today = () => {
  const d = new Date();
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
};

// CodeMirror ignores Enter for interactionDelay (75 ms) after a completion list opens.
async function accept(page: import("@playwright/test").Page) {
  await page.waitForTimeout(100);
  await page.keyboard.press("Enter");
}

test("the preview lists the notes linking to a note; a click opens one", async ({ page }) => {
  await openApp(page);
  await openNote(page, "Lisbon");
  await page.keyboard.press("Meta+KeyE");
  const section = page.getByTestId("preview-pane").getByRole("region", { name: "Linked from" });
  await expect(section).toContainText("Linked from 1 note");
  await expect(section.locator("[data-backlink]")).toHaveText(/Welcome to nodio\s*See Lisbon for a trip plan\./);
  await page.screenshot({ path: "test-results/backlinks.png" });
  await section.locator("[data-backlink]").click();
  await expect(page.getByTestId("breadcrumb-title")).toHaveText("Welcome to nodio");
});

test("[[ lists notes and inserts a relative Markdown link", async ({ page }) => {
  await openApp(page);
  await page.keyboard.press("Meta+KeyN");
  await expect(page.locator(".cm-content")).toBeFocused();
  await page.keyboard.type("Trip\n\nRead [[lis");
  const list = page.locator(".cm-tooltip-autocomplete");
  await expect(list.locator("li").first()).toContainText("Lisbon");
  await page.screenshot({ path: "test-results/link-complete.png" });
  await accept(page);
  await page.keyboard.type(" first.");
  await expect.poll(() => mockFile(page, "Trip.md"), { timeout: 5000 }).toBe("# Trip\n\nRead [Lisbon](trips/Lisbon.md) first.");
});

test("moving a note rewrites the links to it and tells how many notes changed", async ({ page }) => {
  await openApp(page);
  await openNote(page, "Lisbon");
  await page.keyboard.press("Meta+KeyK");
  await page.getByRole("combobox").fill("Move Note To");
  await page.keyboard.press("Enter");
  await page.getByRole("combobox").fill("work");
  await expect(page.getByRole("option").first()).toHaveText("work");
  await page.keyboard.press("Enter");
  await expect.poll(() => mockFile(page, "work/Lisbon.md")).toContain("# Lisbon");
  await expect.poll(() => mockFile(page, "Welcome.md")).toContain("See [Lisbon](work/Lisbon.md) for a trip plan.");
  await expect(page.getByRole("status").filter({ hasText: "Updated links in 1 note" })).toBeVisible();
});

test("Open Today’s Note creates the daily note once, from the Daily template", async ({ page }) => {
  await openApp(page);
  await page.evaluate(() =>
    (window.__nodioMock as any).externalWrite("Templates/Daily.md", "# {{date}}\n\n## Plan\n- [ ] Review the inbox\n"),
  );
  await page.keyboard.press("Meta+Shift+KeyT");
  const path = `Daily/${today()}.md`;
  await expect(page.getByTestId("breadcrumb-title")).toHaveText(today());
  expect(await mockFile(page, path)).toBe(`# ${today()}\n\n## Plan\n- [ ] Review the inbox\n`);
  await expect(page.locator(".cm-content")).toBeFocused();
  // Again: the same note opens, nothing is overwritten.
  await page.keyboard.type("Shipped it.");
  await expect.poll(() => mockFile(page, path), { timeout: 5000 }).toContain("Shipped it.");
  await page.keyboard.press("Meta+KeyW");
  await page.keyboard.press("Meta+Shift+KeyT");
  await expect(page.getByTestId("breadcrumb-title")).toHaveText(today());
  expect(await mockFile(page, path)).toContain("Shipped it.");
  expect(await mockCalls(page, "daily_note")).toHaveLength(2);
  // Template tasks are not tasks: only the daily note's own checkbox counts.
  const tasks = (await page.evaluate(async () => {
    const { api } = await import("/lib/api.ts");
    return api.listTasks("all");
  })) as { path: string }[];
  expect(tasks.some((t) => t.path.startsWith("Templates/"))).toBe(false);
  expect(tasks.some((t) => t.path === path)).toBe(true);
});

test("New Note from Template… fills in the template and asks for a title", async ({ page }) => {
  await openApp(page);
  await page.evaluate(() =>
    (window.__nodioMock as any).externalWrite("Templates/Meeting.md", "# {{title}}\n\nDate: {{date}}\n\n## Notes\n"),
  );
  await page.keyboard.press("Meta+KeyK");
  await page.getByRole("combobox").fill("from template");
  await page.keyboard.press("Enter");
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await expect(palette.getByRole("option")).toHaveText(["Meeting"]);
  await page.keyboard.press("Enter");
  await expect(page.locator(".cm-content")).toBeFocused();
  await page.keyboard.type("Kickoff");
  await expect.poll(() => mockFile(page, "Kickoff.md"), { timeout: 5000 }).toBe(`# Kickoff\n\nDate: ${today()}\n\n## Notes\n`);
});
