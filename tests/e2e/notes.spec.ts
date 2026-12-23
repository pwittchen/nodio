import { expect, test } from "@playwright/test";
import { mockCalls, mockFile, openApp, openNote, sideBySide } from "./helpers";

test("⌘N creates a note named from its first heading", async ({ page }) => {
  await openApp(page);
  await page.keyboard.press("Meta+KeyN");
  await expect(page.getByTestId("breadcrumb-title")).toHaveText(/Untitled/);
  await expect(page.locator(".cm-content")).toBeFocused();
  await page.keyboard.type("Shopping list");
  await expect.poll(() => mockFile(page, "Shopping_list.md"), { timeout: 5000 }).toBe("# Shopping list");
  await expect(page.getByTestId("breadcrumb-title")).toHaveText("Shopping list");
  await expect(page.locator(".sidebar .row.active")).toHaveText(/Shopping list/);
});

test("the sidebar title follows the heading as it is typed, and the file name with it", async ({ page }) => {
  await openApp(page);
  await openNote(page, "Ideas");
  await page.locator(".cm-content").click();
  await page.keyboard.press("Meta+ArrowUp");
  await page.keyboard.press("End");
  await page.keyboard.type(" and plans");
  await expect(page.locator(".sidebar .row.active")).toHaveText(/Ideas and plans/, { timeout: 1000 });
  await expect.poll(() => mockFile(page, "work/Ideas_and_plans.md"), { timeout: 5000 }).toContain("# Ideas and plans");
  expect(await mockFile(page, "work/Ideas.md")).toBeUndefined();
});

test("New Note in the sidebar opens an editor", async ({ page }) => {
  await openApp(page);
  await page.getByTestId("sidebar-new-note").click();
  await expect(page.locator(".cm-content")).toBeFocused();
  await page.keyboard.type("Groceries\n\n- milk");
  await expect.poll(() => mockFile(page, "Groceries.md"), { timeout: 5000 }).toBe("# Groceries\n\n- milk");
});

test("autosave writes edits after a pause", async ({ page }) => {
  await openApp(page);
  await openNote(page, "Ideas");
  await page.locator(".cm-content").click();
  await page.keyboard.press("Meta+ArrowDown");
  await page.keyboard.type("\n- [ ] More ideas");
  await expect.poll(() => mockFile(page, "work/Ideas.md"), { timeout: 5000 }).toContain("- [ ] More ideas");
});

test("preview toggles with ⌘⇧P and the eye button", async ({ page }) => {
  await openApp(page);
  await sideBySide(page);
  await openNote(page, "Welcome to nodio");
  const preview = page.getByTestId("preview-pane");
  await expect(preview).toBeVisible();
  await expect(preview.getByRole("heading", { name: "Welcome to nodio" })).toBeVisible();
  await page.keyboard.press("Meta+Shift+KeyP");
  await expect(preview).toBeHidden();
  await page.getByRole("button", { name: "Toggle Preview" }).click();
  await expect(preview).toBeVisible();
});

test("read mode shows only the preview", async ({ page }) => {
  await openApp(page);
  await openNote(page, "Welcome to nodio");
  await page.keyboard.press("Meta+KeyE");
  await expect(page.locator(".editor-pane")).toBeHidden();
  await expect(page.getByTestId("preview-pane")).toBeVisible();
  await page.keyboard.press("Meta+KeyE");
  await expect(page.locator(".editor-pane")).toBeVisible();
});

test("by default the editor and the preview show one at a time", async ({ page }) => {
  await openApp(page);
  await openNote(page, "Welcome to nodio");
  const editorBtn = page.getByRole("button", { name: "Toggle Editor" });
  const previewBtn = page.getByRole("button", { name: "Toggle Preview" });
  const editor = page.locator(".editor-pane");
  const preview = page.getByTestId("preview-pane");

  await expect(editor).toBeVisible();
  await expect(preview).toBeHidden();
  // Showing the preview hides the editor…
  await previewBtn.click();
  await expect(preview.getByRole("heading", { name: "Welcome to nodio" })).toBeVisible();
  await expect(editor).toBeHidden();
  // …and showing the editor hides the preview.
  await editorBtn.click();
  await expect(editor).toBeVisible();
  await expect(preview).toBeHidden();
  // Both shortcuts swap the two.
  await page.keyboard.press("Meta+Shift+KeyP");
  await expect(preview).toBeVisible();
  await expect(editor).toBeHidden();
  await page.keyboard.press("Meta+Shift+KeyP");
  await expect(editor).toBeVisible();
  await page.keyboard.press("Meta+KeyE");
  await expect(preview).toBeVisible();
  await expect(editor).toBeHidden();
  await page.keyboard.press("Meta+KeyE");
  await expect(editor).toBeVisible();
  await expect(preview).toBeHidden();
});

test("side by side: the editor hides only while the preview shows, and vice versa", async ({ page }) => {
  await openApp(page);
  await sideBySide(page);
  await openNote(page, "Welcome to nodio");
  const editorBtn = page.getByRole("button", { name: "Toggle Editor" });
  const previewBtn = page.getByRole("button", { name: "Toggle Preview" });
  const editor = page.locator(".editor-pane");
  const preview = page.getByTestId("preview-pane");

  // Editor hidden: the preview can't be hidden too.
  await editorBtn.click();
  await expect(editor).toBeHidden();
  await expect(preview).toBeVisible();
  await expect(previewBtn).toBeDisabled();
  await page.keyboard.press("Meta+Shift+KeyP");
  await expect(preview).toBeVisible();
  await editorBtn.click();
  await expect(editor).toBeVisible();

  // Preview hidden: the editor can't be hidden (button grayed out, ⌘E inert).
  await previewBtn.click();
  await expect(preview).toBeHidden();
  await expect(editorBtn).toBeDisabled();
  await page.keyboard.press("Meta+KeyE");
  await expect(editor).toBeVisible();
  await previewBtn.click();
  await expect(editorBtn).toBeEnabled();
});

test("sidebar hides and shows", async ({ page }) => {
  await openApp(page);
  const sidebar = page.locator(".sidebar");
  await expect(sidebar).toBeVisible();
  await page.keyboard.press("Meta+Backslash");
  await expect(sidebar).toBeHidden();
  await page.getByRole("button", { name: "Toggle Sidebar" }).click();
  await expect(sidebar).toBeVisible();
});

test("clicking a checkbox in the preview updates the file", async ({ page }) => {
  await openApp(page);
  await sideBySide(page);
  await openNote(page, "Welcome to nodio");
  const box = page.getByTestId("preview-pane").locator("li.task", { hasText: "Write the first note" }).locator("input.task-box");
  await box.click();
  await expect.poll(() => mockFile(page, "Welcome.md")).toContain("- [x] Write the first note");
  await expect(page.locator(".cm-content")).toContainText("- [x] Write the first note");
});

test("Σ in the table toolbar adds a summary row", async ({ page }) => {
  await openApp(page);
  await sideBySide(page);
  await openNote(page, "Welcome to nodio");
  const table = page.getByTestId("preview-pane").locator(".nodio-table").first();
  await table.hover();
  await table.locator('[data-tool="summary"]').click();
  await expect.poll(async () => (await mockCalls(page, "table_action")).length).toBeGreaterThan(0);
  const [args] = (await mockCalls(page, "table_action")) as { table: number; action: { kind: string } }[];
  expect(args.table).toBe(0);
  expect(args.action).toEqual({ kind: "toggle_summary" });
  await expect.poll(() => mockFile(page, "Welcome.md")).toContain("| Total |  | =SUM(C) |");
});

test("rows are inserted and deleted from the preview", async ({ page }) => {
  await openApp(page);
  await sideBySide(page);
  await openNote(page, "Welcome to nodio");
  const preview = page.getByTestId("preview-pane");
  const table = preview.locator('.nodio-table[data-table="0"]');
  await table.locator('td[data-row="1"][data-col="0"]').hover();
  const tools = table.locator(".nodio-row-tools");
  await expect(tools).toBeVisible();
  await tools.locator('[data-tool="row-add"]').click();
  await expect.poll(() => mockFile(page, "Welcome.md")).toContain("| Jan   | Food     | 430.5  |\n|   |   |   |\n| Feb");

  await table.locator('td[data-row="0"][data-col="0"]').hover();
  await tools.locator('[data-tool="row-delete"]').click();
  await expect.poll(() => mockFile(page, "Welcome.md")).toContain("|-------|----------|-------:|\n| Jan   | Food     | 430.5  |");

  await table.hover();
  await table.locator('[data-tool="add-row"]').click();
  await expect.poll(async () => ((await mockCalls(page, "table_action")) as { action: { kind: string } }[]).at(-1)?.action.kind).toBe("insert_row");
});

test("a table column turns into a dropdown and its cells pick values from it", async ({ page }) => {
  await openApp(page);
  await sideBySide(page);
  await openNote(page, "Welcome to nodio");
  const preview = page.getByTestId("preview-pane");
  await preview.locator('.nodio-table[data-table="0"] th[data-col="1"]').click();
  await page.locator(".nodio-menu").getByText("Turn into dropdown").click();
  await expect.poll(() => mockFile(page, "Welcome.md")).toContain('<!-- nodio:table id=expenses options="Category: Rent, Food" -->');
  const cell = preview.locator('.nodio-table[data-table="0"] td[data-row="1"][data-col="1"]');
  await expect(cell.locator(".nodio-tag.tag-2")).toHaveText("Food");

  // Pick an existing option.
  await cell.click();
  await page.locator(".nodio-options").getByRole("option", { name: "Rent" }).click();
  await expect.poll(() => mockFile(page, "Welcome.md")).toContain("| Jan | Rent | 430.5 |");

  // Type a new one: it becomes an option too.
  await cell.click();
  await page.locator(".nodio-options input").fill("Travel");
  await page.keyboard.press("Enter");
  await expect.poll(() => mockFile(page, "Welcome.md")).toContain('options="Category: Rent, Food, Travel"');
  await expect(cell.locator(".nodio-tag.tag-3")).toHaveText("Travel");

  // Color an option from the column menu.
  await preview.locator('.nodio-table[data-table="0"] th[data-col="1"]').click();
  await page.locator(".nodio-menu").getByText("Dropdown").click();
  await page.locator(".nodio-menu").getByText("Travel").click();
  await page.locator(".nodio-menu").getByText("Green").click();
  await expect.poll(() => mockFile(page, "Welcome.md")).toContain('options="Category: Rent, Food, Travel=green"');
  await expect(cell.locator(".nodio-tag.tag-green")).toHaveText("Travel");
});

test("external change reloads a clean buffer and offers a banner for a dirty one", async ({ page }) => {
  await openApp(page);
  await openNote(page, "Ideas");
  await page.evaluate(() => (window.__nodioMock as any).externalWrite("work/Ideas.md", "# Ideas\n\nChanged elsewhere.\n"));
  await expect(page.locator(".cm-content")).toContainText("Changed elsewhere.");

  // Autosave off, so the edit stays unsaved.
  await page.evaluate(async () => {
    const { app } = await import("/lib/stores.svelte.ts");
    app.config.notes.autosave = false;
  });
  await page.locator(".cm-content").click();
  await page.keyboard.press("Meta+ArrowDown");
  await page.keyboard.type("Mine.");
  await expect(page.getByText("· edited")).toBeVisible();
  await page.evaluate(() => (window.__nodioMock as any).externalWrite("work/Ideas.md", "# Ideas\n\nTheirs.\n"));
  const banner = page.getByRole("alert").filter({ hasText: "Changed on disk" });
  await expect(banner).toBeVisible();
  await banner.getByRole("button", { name: "Reload" }).click();
  await expect(banner).toBeHidden();
  await expect(page.locator(".cm-content")).toContainText("Theirs.");
});

test("preview expands to the full width and narrows back", async ({ page }) => {
  await openApp(page);
  await sideBySide(page);
  await openNote(page, "Welcome to nodio");
  await page.keyboard.press("Meta+KeyE"); // the preview alone, wider than the readable column
  const body = page.getByTestId("preview-pane").locator(".markdown-body");
  const narrow = await body.evaluate((el) => el.getBoundingClientRect().width);
  await page.getByRole("button", { name: "Expand Preview" }).click();
  await expect.poll(() => body.evaluate((el) => getComputedStyle(el).maxWidth)).toBe("none");
  expect(await body.evaluate((el) => el.getBoundingClientRect().width)).toBeGreaterThan(narrow);
  await page.getByRole("button", { name: "Narrow Preview" }).click();
  await expect.poll(() => body.evaluate((el) => getComputedStyle(el).maxWidth)).not.toBe("none");
  // Only offered while the preview shows.
  await page.keyboard.press("Meta+KeyE");
  await page.keyboard.press("Meta+Shift+KeyP");
  await expect(page.getByRole("button", { name: "Expand Preview" })).toBeHidden();
});

test("the editor widens to the pane and narrows back, staying the same editor", async ({ page }) => {
  await openApp(page);
  await sideBySide(page);
  await openNote(page, "Welcome to nodio");
  await page.keyboard.press("Meta+Shift+KeyP"); // the editor alone, wider than the readable column
  const content = page.locator(".cm-content");
  const narrow = await content.evaluate((el) => el.getBoundingClientRect().width);
  await page.getByRole("button", { name: "Expand Editor" }).click();
  await expect.poll(() => content.evaluate((el) => getComputedStyle(el).maxWidth)).toBe("none");
  expect(await content.evaluate((el) => el.getBoundingClientRect().width)).toBeGreaterThan(narrow);
  // No extra features: no line numbers, folding or code-mode look.
  await expect(page.locator(".cm-lineNumbers, .cm-foldGutter")).toHaveCount(0);
  await page.getByRole("button", { name: "Narrow Editor" }).click();
  await expect.poll(() => content.evaluate((el) => getComputedStyle(el).maxWidth)).not.toBe("none");
  // Only offered while the editor shows.
  await page.keyboard.press("Meta+Shift+KeyP");
  await page.keyboard.press("Meta+KeyE");
  await expect(page.getByRole("button", { name: "Expand Editor" })).toBeHidden();
});

test("the title-bar image button inserts a picked image", async ({ page }) => {
  await openApp(page);
  await openNote(page, "Ideas");
  await page.getByRole("button", { name: "Insert Image" }).click();
  await expect.poll(() => mockFile(page, "work/Ideas.md"), { timeout: 5000 }).toMatch(/!\[[^\]]*\]\(\.img\/image-\d+\.png\)/);
});

test("a preview table groups by a column, is remembered, and ungroups — the Markdown never changes", async ({ page }) => {
  await openApp(page);
  await sideBySide(page);
  await openNote(page, "Welcome to nodio");
  const before = await mockFile(page, "Welcome.md");
  const preview = page.getByTestId("preview-pane");
  await preview.locator('.nodio-table[data-table="0"] th[data-col="0"]').click();
  await page.locator(".nodio-menu").getByText("Group by Month").click();

  const groups = preview.locator('.nodio-table-groups[data-table="0"]');
  await expect(groups.locator(".nodio-group")).toHaveCount(2);
  await expect(groups.locator(".nodio-group-name")).toHaveText(["Feb", "Jan"]);
  await expect(groups.locator(".nodio-group-count")).toHaveText(["1", "2"]);
  await expect(groups.locator(".nodio-chip")).toContainText("Grouped by Month");
  expect(await mockFile(page, "Welcome.md")).toBe(before);
  await expect
    .poll(async () => ((await mockCalls(page, "set_state")).at(-1) as { state: { table_groups: unknown } })?.state.table_groups)
    .toEqual({ "Welcome.md": { expenses: "Month" } });

  // Remembered: still grouped after opening another note and coming back.
  await openNote(page, "Lisbon");
  await openNote(page, "Welcome to nodio");
  await expect(preview.locator(".nodio-table-groups .nodio-group")).toHaveCount(2);

  // Sort applies inside every group; ungroup from the chip.
  await preview.locator('.nodio-group th[data-col="2"]').first().click();
  await expect(page.locator(".nodio-menu").getByText("Ungroup")).toBeVisible();
  await page.keyboard.press("Escape");
  await preview.getByRole("button", { name: "Ungroup" }).click();
  await expect(preview.locator(".nodio-table-groups")).toHaveCount(0);
  await expect(preview.locator('.nodio-table[data-table="0"] tbody tr')).toHaveCount(3);
  expect(await mockFile(page, "Welcome.md")).toBe(before);
});

test("cells of a grouped preview table are edited in place, editing text in the preview off", async ({ page }) => {
  await openApp(page);
  await sideBySide(page);
  await openNote(page, "Welcome to nodio");
  const preview = page.getByTestId("preview-pane");
  await preview.locator('.nodio-table[data-table="0"] th[data-col="0"]').click();
  await page.locator(".nodio-menu").getByText("Group by Month").click();
  await expect(preview.locator(".nodio-group")).toHaveCount(2);
  const jan = preview.locator('.nodio-group[data-group="1"]');
  await jan.locator('td[data-row="1"][data-col="1"]').click();
  const input = preview.locator("input.nodio-cell-edit");
  await expect(input).toBeFocused();
  await expect(input).toHaveValue("Food");
  await input.fill("Books");
  await page.keyboard.press("Enter");
  await expect(input).toHaveCount(0);
  await expect(jan.locator('td[data-row="1"][data-col="1"]')).toHaveText("Books");
  await expect.poll(() => mockFile(page, "Welcome.md")).toContain("| Jan   | Books    | 430.5  |\n");
  await expect(preview.locator(".nodio-group")).toHaveCount(2);
});

test("one at a time: the width arrows stay in one place when the editor and the preview swap", async ({ page }) => {
  await openApp(page);
  await openNote(page, "Welcome to nodio");
  const x = (name: string) => page.getByRole("button", { name }).evaluate((el) => el.getBoundingClientRect().x);
  const editorX = await x("Expand Editor");
  await page.keyboard.press("Meta+Shift+KeyP");
  await expect(page.getByRole("button", { name: "Expand Editor" })).toBeHidden();
  expect(await x("Expand Preview")).toBe(editorX);
  await page.getByRole("button", { name: "Expand Preview" }).click();
  await expect.poll(() => page.getByTestId("preview-pane").locator(".markdown-body").evaluate((el) => getComputedStyle(el).maxWidth)).toBe("none");
});

test("a preview table widens to the full width, is remembered, and narrows back — the Markdown never changes", async ({ page }) => {
  await openApp(page);
  await sideBySide(page);
  await openNote(page, "Welcome to nodio");
  const before = await mockFile(page, "Welcome.md");
  const preview = page.getByTestId("preview-pane");
  const table = preview.locator('.nodio-table[data-table="0"]');
  const body = preview.locator(".markdown-body");
  const narrowWidth = (await table.locator("table").boundingBox())!.width;
  await table.hover();
  await table.getByRole("button", { name: "Full width" }).click();
  await expect(table).toHaveClass(/\bwide\b/);
  const wideWidth = (await table.locator("table").boundingBox())!.width;
  // Spans the pane: wider than the readable column, less the side padding.
  expect(wideWidth).toBeGreaterThanOrEqual((await body.boundingBox())!.width - 96 - 1);
  expect(wideWidth).toBeGreaterThan(narrowWidth);
  await expect
    .poll(async () => ((await mockCalls(page, "set_state")).at(-1) as { state: { wide_tables: unknown } })?.state.wide_tables)
    .toEqual({ "Welcome.md": ["expenses"] });
  expect(await mockFile(page, "Welcome.md")).toBe(before);

  // Remembered: still wide after opening another note and coming back.
  await openNote(page, "Lisbon");
  await openNote(page, "Welcome to nodio");
  await expect(table).toHaveClass(/\bwide\b/);
  await table.hover();
  await table.getByRole("button", { name: "Narrow table" }).click();
  await expect(table).not.toHaveClass(/\bwide\b/);
  await expect
    .poll(async () => ((await mockCalls(page, "set_state")).at(-1) as { state: { wide_tables: unknown } })?.state.wide_tables)
    .toEqual({});
});

test("a chart widens to the preview's full width, remembered per note", async ({ page }) => {
  await openApp(page);
  await openNote(page, "Welcome to nodio");
  await page.keyboard.press("Meta+KeyE"); // read mode: the preview alone, wider than the chart
  const before = await mockFile(page, "Welcome.md");
  const preview = page.getByTestId("preview-pane");
  const chart = preview.locator(".nodio-chart-block").first();
  const body = preview.locator(".markdown-body");
  const narrowWidth = (await chart.locator("svg.nodio-chart").boundingBox())!.width;
  await chart.hover();
  await chart.getByRole("button", { name: "Full width" }).click();
  await expect(chart).toHaveClass(/\bwide\b/);
  const wideWidth = (await chart.locator("svg.nodio-chart").boundingBox())!.width;
  expect(wideWidth).toBeGreaterThanOrEqual((await body.boundingBox())!.width - 96 - 1);
  expect(wideWidth).toBeGreaterThan(narrowWidth);
  await expect
    .poll(async () => ((await mockCalls(page, "set_state")).at(-1) as { state: { wide_charts: unknown } })?.state.wide_charts)
    .toEqual({ "Welcome.md": ["chart0"] });
  expect(await mockFile(page, "Welcome.md")).toBe(before);

  // Remembered: still wide after opening another note and coming back.
  await page.keyboard.press("Meta+KeyE");
  await openNote(page, "Lisbon");
  await openNote(page, "Welcome to nodio");
  await page.keyboard.press("Meta+KeyE");
  await expect(chart).toHaveClass(/\bwide\b/);
  await chart.hover();
  await chart.getByRole("button", { name: "Narrow chart" }).click();
  await expect(chart).not.toHaveClass(/\bwide\b/);
  await expect
    .poll(async () => ((await mockCalls(page, "set_state")).at(-1) as { state: { wide_charts: unknown } })?.state.wide_charts)
    .toEqual({});
});

test("emoji: :shortcode completes, :name: converts, slash and Insert open the list", async ({ page }) => {
  await openApp(page);
  await page.keyboard.press("Meta+KeyN");
  await expect(page.locator(".cm-content")).toBeFocused();
  const list = page.locator(".cm-tooltip-autocomplete");
  // CodeMirror ignores Enter for interactionDelay (75 ms) after the list opens: wait past it.
  const accept = async () => {
    await page.waitForTimeout(100);
    await page.keyboard.press("Enter");
  };
  await page.keyboard.type("Party\n\nYay :tad");
  await expect(list.locator("li").first()).toHaveText(/🎉\s+:tada:/);
  await accept();
  await page.keyboard.type(" ok :+1:");
  await expect.poll(() => mockFile(page, "Party.md"), { timeout: 5000 }).toBe("# Party\n\nYay 🎉 ok 👍");
  // Times and code stay as typed.
  await page.keyboard.type("\n\nat 12:30 `:tada:`");
  await expect(list).toBeHidden();
  // Slash menu → the full list.
  await page.keyboard.type("\n\n/emoji");
  await expect(list.locator("li").first()).toHaveText(/Emoji…/);
  await accept();
  await expect(list.locator("li").first()).toHaveText(/😀/);
  await page.keyboard.type("rocke");
  await expect(list.locator("li").first()).toHaveText(/🚀\s+:rocket:/);
  await accept();
  await expect.poll(() => mockFile(page, "Party.md"), { timeout: 5000 }).toBe("# Party\n\nYay 🎉 ok 👍\n\nat 12:30 `:tada:`\n\n🚀");
});

test("the title bar wraps and unwraps the editor's lines", async ({ page }) => {
  await openApp(page);
  await openNote(page, "Welcome to nodio");
  const wrap = page.getByTestId("toggle-wrap");
  const content = page.locator(".cm-content");
  await expect(wrap).toHaveAttribute("aria-pressed", "true");
  await expect(content).toHaveClass(/cm-lineWrapping/);
  await wrap.click();
  await expect(wrap).toHaveAttribute("aria-pressed", "false");
  await expect(content).not.toHaveClass(/cm-lineWrapping/);
  await expect.poll(() => page.evaluate(() => (window.__nodioMock as any).config.editor.line_wrapping)).toBe(false);
  await wrap.click();
  await expect(content).toHaveClass(/cm-lineWrapping/);
  // Only while the editor shows.
  await page.keyboard.press("Meta+Shift+KeyP");
  await expect(wrap).toBeHidden();
});

test("New Slides creates a note that can be presented; ordinary notes can't", async ({ page }) => {
  await openApp(page);
  await openNote(page, "Welcome to nodio");
  const start = page.getByTestId("start-presentation");
  await expect(page.getByRole("button", { name: "Toggle Preview" })).toBeVisible();
  await expect(start).toBeHidden();
  await page.getByTestId("sidebar-new-presentation").click();
  await expect(page.getByTestId("breadcrumb-title")).toHaveText("Slides");
  await expect(start).toBeVisible();
  // The cursor waits in the title.
  await page.keyboard.type("Kickoff");
  const text = () => page.evaluate(() => [...window.__nodioMock!.files.values()].find((t) => t.includes("Kickoff")));
  await expect.poll(text, { timeout: 5000 }).toBe("---\nview: slides\n---\n\n# Kickoff\n\n---\n\n");
  await start.click();
  await expect(page.getByTestId("presentation").getByRole("heading", { name: "Kickoff" })).toBeVisible();
  // No longer marked as a presentation: it ends, and the icon goes away.
  await page.evaluate(async () => {
    const { app } = await import("/lib/stores.svelte.ts");
    app.editor!.replaceAll("# Kickoff\n");
  });
  await expect(page.getByTestId("presentation")).toBeHidden();
  await expect(start).toBeHidden();
});

test("a presentation is shown as slides divided by ---, step by step", async ({ page }) => {
  await openApp(page);
  await openNote(page, "Welcome to nodio");
  await page.evaluate(async () => {
    const { app } = await import("/lib/stores.svelte.ts");
    app.editor!.replaceAll("---\nview: slides\n---\n\n# Deck\n\nIntro\n\n---\n\n- one\n- two\n\n---\n\nThe end");
  });
  await page.getByTestId("start-presentation").click();
  const deck = page.getByTestId("presentation");
  const counter = page.getByTestId("slide-counter");
  await expect(counter).toHaveText("1 / 3");
  await expect(deck.getByRole("heading", { name: "Deck" })).toBeVisible();
  await expect(deck.getByText("Intro")).toBeHidden();
  await page.keyboard.press("ArrowRight");
  await expect(deck.getByText("Intro")).toBeVisible();
  await page.keyboard.press("ArrowRight");
  await expect(counter).toHaveText("2 / 3");
  await expect(deck.getByText("one")).toBeVisible();
  await expect(deck.getByText("two")).toBeHidden();
  // Back on the first step: the previous slide, revealed in full; back again hides its last step.
  await page.keyboard.press("ArrowLeft");
  await expect(counter).toHaveText("1 / 3");
  await expect(deck.getByText("Intro")).toBeVisible();
  await page.keyboard.press("ArrowLeft");
  await expect(deck.getByText("Intro")).toBeHidden();
  await page.keyboard.press("End");
  await expect(counter).toHaveText("3 / 3");
  await expect(deck.getByText("The end")).toBeVisible();
  await deck.getByRole("button", { name: "Back to the First Slide" }).click();
  await expect(counter).toHaveText("1 / 3");
  await page.keyboard.press("Escape");
  await expect(deck).toBeHidden();
  await expect(page.locator(".cm-content")).toBeVisible();
  // Turned off in Settings: no title bar icon, no palette command.
  await page.evaluate(async () => {
    const { app } = await import("/lib/stores.svelte.ts");
    app.config.ui.presentation = false;
    app.configChanged();
  });
  await expect(page.getByTestId("start-presentation")).toBeHidden();
  await expect(page.getByTestId("sidebar-new-presentation")).toBeHidden();
});
