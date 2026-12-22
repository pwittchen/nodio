import { expect, test, type Page } from "@playwright/test";
import { mockCalls, mockFile, openApp } from "./helpers";

const SHEET = `---
view: spreadsheet
---

| Item | Price | Qty | Sum    |
| ---- | ----- | --- | ------ |
| Tea  | 3     | 2   | =B1*C1 |
| Cake | 5     | 1   | =B2*C2 |
`;

const cell = (page: Page, at: string) => page.locator(`[data-cell="${at}"]`);

async function openSheet(page: Page, text = SHEET): Promise<void> {
  await openApp(page);
  await page.evaluate((t) => (window.__nodioMock as unknown as { externalWrite(p: string, t: string): Promise<void> }).externalWrite("Costs.md", t), text);
  await page.evaluate(async () => {
    const { app } = await import("/lib/stores.svelte.ts");
    await app.openNote("Costs.md");
  });
  await expect(page.getByTestId("sheet")).toBeVisible();
}

test("New Sheet opens an empty sheet ready to type in", async ({ page }) => {
  await openApp(page);
  await page.getByTestId("sidebar-new-spreadsheet").click();
  await expect(page.getByTestId("sheet")).toBeVisible();
  await expect(page.locator(".editor-pane")).toBeHidden();
  await expect(page.getByTestId("preview-pane")).toBeHidden();
  await expect(page.getByTestId("breadcrumb-title")).toHaveText("Spreadsheet");
  await page.keyboard.type("1");
  await page.keyboard.press("Tab");
  await page.keyboard.type("2");
  await page.keyboard.press("Enter");
  // Enter goes back under the column Tab started in.
  await expect(page.getByTestId("sheet-cell")).toHaveText("A2");
  await page.keyboard.type("=A1+B1");
  await page.keyboard.press("Enter");
  await expect.poll(() => mockFile(page, "Spreadsheet.md"), { timeout: 5000 }).toContain("| =A1+B1 |     |     |");
  expect(await mockFile(page, "Spreadsheet.md")).toMatch(/^---\nview: spreadsheet\n---\n\n\|/);
});

test("a note with view: spreadsheet shows only the sheet; ⌘E shows its Markdown", async ({ page }) => {
  await openSheet(page);
  await expect(cell(page, "-1,1")).toHaveText("Price");
  await expect(cell(page, "1,0")).toHaveText("Cake");
  await page.keyboard.press("Meta+KeyE");
  await expect(page.getByTestId("sheet")).toBeHidden();
  await expect(page.locator(".cm-content")).toContainText("view: spreadsheet");
  await page.keyboard.press("Meta+KeyE");
  await expect(page.getByTestId("sheet")).toBeVisible();
});

test("the pencil and the table icon swap the Markdown and the sheet", async ({ page }) => {
  await openSheet(page);
  const pencil = page.getByRole("button", { name: "Toggle Editor" });
  const table = page.getByRole("button", { name: "Toggle Spreadsheet" });
  await expect(table).toHaveAttribute("aria-pressed", "true");
  await expect(pencil).toHaveAttribute("aria-pressed", "false");
  await pencil.click();
  await expect(page.locator(".cm-content")).toBeVisible();
  await expect(table).toHaveAttribute("aria-pressed", "false");
  await expect(pencil).toHaveAttribute("aria-pressed", "true");
  await table.click();
  await expect(page.getByTestId("sheet")).toBeVisible();
});

test("an edit changes one line and is undone with ⌘Z", async ({ page }) => {
  await openSheet(page);
  await cell(page, "0,1").dblclick();
  await page.keyboard.press("Meta+KeyA");
  await page.keyboard.type("4");
  await page.keyboard.press("Enter");
  await expect.poll(() => mockFile(page, "Costs.md"), { timeout: 5000 }).toBe(SHEET.replace("| Tea  | 3 ", "| Tea  | 4 "));
  await page.keyboard.press("Meta+KeyZ");
  await expect.poll(() => mockFile(page, "Costs.md"), { timeout: 5000 }).toBe(SHEET);
});

test("Escape cancels, Delete clears the selection", async ({ page }) => {
  await openSheet(page);
  await cell(page, "0,0").click();
  await page.keyboard.type("Nope");
  await page.keyboard.press("Escape");
  await expect(cell(page, "0,0")).toHaveText("Tea");
  await page.keyboard.press("Shift+ArrowDown");
  await page.keyboard.press("Delete");
  await expect(cell(page, "0,0")).toHaveText("");
  await expect(cell(page, "1,0")).toHaveText("");
});

test("typing past the edge grows the table", async ({ page }) => {
  await openSheet(page);
  await cell(page, "3,5").click();
  await page.keyboard.type("x");
  await page.keyboard.press("Enter");
  await expect.poll(async () => (await mockFile(page, "Costs.md"))?.trimEnd().split("\n").length, { timeout: 5000 }).toBe(10);
  await expect(cell(page, "3,5")).toHaveText("x");
});

test("clicking cells while typing a formula inserts references", async ({ page }) => {
  await openSheet(page);
  await cell(page, "2,3").click();
  await page.keyboard.type("=su");
  await expect(page.getByRole("option", { name: /^SUM\b/ }).first()).toBeVisible();
  await page.keyboard.press("Tab");
  const from = (await cell(page, "0,1").boundingBox())!;
  const to = (await cell(page, "1,2").boundingBox())!;
  await page.mouse.move(from.x + 10, from.y + 10);
  await page.mouse.down();
  await page.mouse.move(to.x + 10, to.y + 10);
  await page.mouse.up();
  await page.keyboard.type(")");
  await page.keyboard.press("Enter");
  await expect.poll(() => mockFile(page, "Costs.md"), { timeout: 5000 }).toContain("=SUM(B1:C2)");
});

test("copied and filled formulas move their references", async ({ page, context, browserName }) => {
  if (browserName === "chromium") await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await openSheet(page);
  await cell(page, "0,3").click();
  await page.keyboard.press("Meta+KeyC");
  await cell(page, "2,3").click();
  await page.keyboard.press("Meta+KeyV");
  await expect.poll(() => mockFile(page, "Costs.md"), { timeout: 5000 }).toContain("=B3*C3");
  // The fill handle.
  const handle = (await page.locator(".fill").boundingBox())!;
  const to = (await cell(page, "4,3").boundingBox())!;
  await page.mouse.move(handle.x + 3, handle.y + 3);
  await page.mouse.down();
  await page.mouse.move(to.x + 10, to.y + 10);
  await page.mouse.up();
  await expect.poll(() => mockFile(page, "Costs.md"), { timeout: 5000 }).toContain("=B5*C5");
});

test("inserting a row from its menu keeps formulas on their cells", async ({ page }) => {
  await openSheet(page);
  await page.locator('[data-head="row"][data-at="0"]').click({ button: "right" });
  await page.getByText("Insert Row Above").click();
  await expect.poll(() => mockFile(page, "Costs.md"), { timeout: 5000 }).toContain("=B2*C2");
  await expect(cell(page, "1,0")).toHaveText("Tea");
});

test("a selection shows its sum; a column resizes and is remembered", async ({ page }) => {
  await openSheet(page);
  await page.locator('[data-head="col"][data-at="1"]').click();
  await expect(page.getByTestId("sheet-stats")).toContainText("Sum 8");
  const edge = (await page.locator('[data-resize="1"]').boundingBox())!;
  const before = (await cell(page, "0,1").boundingBox())!.width;
  await page.mouse.move(edge.x + 3, edge.y + 5);
  await page.mouse.down();
  await page.mouse.move(edge.x + 63, edge.y + 5);
  await page.mouse.up();
  expect((await cell(page, "0,1").boundingBox())!.width).toBeCloseTo(before + 60, 0);
  await expect
    .poll(async () => ((await mockCalls(page, "set_state")).at(-1) as { state: { sheet_columns: Record<string, unknown> } })?.state.sheet_columns["Costs.md"])
    .toEqual({ table1: [0, before + 60] });
});

test("leaving the note writes the cell being edited to it", async ({ page }) => {
  await openSheet(page);
  await cell(page, "0,0").click();
  await page.keyboard.type("Coffee");
  await page.evaluate(async () => {
    const { app } = await import("/lib/stores.svelte.ts");
    await app.openNote("work/Ideas.md");
  });
  await expect(page.locator(".cm-content")).toContainText("Ideas");
  expect(await mockFile(page, "Costs.md")).toContain("Coffee");
  expect(await mockFile(page, "work/Ideas.md")).not.toContain("Coffee");
});

test("an ordinary note turns into a spreadsheet and back", async ({ page }) => {
  await openApp(page);
  const toggle = () =>
    page.evaluate(async () => {
      const { app } = await import("/lib/stores.svelte.ts");
      if (!app.currentPath) await app.openNote("trips/Lisbon.md");
      await app.runCommand("toggle_spreadsheet");
    });
  const before = await mockFile(page, "trips/Lisbon.md");
  await toggle();
  await expect(cell(page, "0,1")).toHaveText("120");
  await toggle();
  await expect(page.getByTestId("sheet")).toBeHidden();
  await expect.poll(() => mockFile(page, "trips/Lisbon.md"), { timeout: 5000 }).toBe(before);
});

test("Σ calculates on the selection without overwriting anything", async ({ page }) => {
  await openSheet(page);
  await cell(page, "0,1").click();
  await cell(page, "1,2").click({ modifiers: ["Shift"] });
  await page.getByRole("button", { name: "Calculate" }).click();
  await page.getByRole("menuitem", { name: /^Sum/ }).click();
  await expect.poll(() => mockFile(page, "Costs.md"), { timeout: 5000 }).toMatch(/=SUM\(B1:B2\) \| =SUM\(C1:C2\)/);
  // A new column goes between Price and Qty.
  await cell(page, "0,1").click();
  await cell(page, "1,1").click({ modifiers: ["Shift"], button: "left" });
  await cell(page, "1,1").click({ button: "right" });
  await page.getByRole("menuitem", { name: "Calculate…" }).click();
  await page.getByRole("menuitem", { name: "Running Total" }).click();
  await expect(cell(page, "-1,2")).toHaveText("Running Total");
  await expect(cell(page, "-1,3")).toHaveText("Qty");
  // In place, by a percentage.
  await cell(page, "0,1").click();
  await page.getByRole("button", { name: "Calculate" }).click();
  await page.getByRole("menuitem", { name: /Increase/ }).click();
  await page.keyboard.type("10");
  await page.keyboard.press("Enter");
  await expect(cell(page, "0,1")).toHaveText("3.3");
});

test("the text of a spreadsheet has no Markdown tools and can't be broken", async ({ page }) => {
  await openSheet(page);
  await page.keyboard.press("Meta+KeyE");
  const editor = page.locator(".cm-content");
  await expect(editor).toBeFocused();
  for (const name of ["Insert Image", "Wrap Lines", "Expand Editor", "Toggle Preview"]) await expect(page.getByRole("button", { name })).toHaveCount(0);
  await page.keyboard.press("Meta+KeyA");
  await page.keyboard.press("Backspace");
  await expect(editor).toContainText("Cake");
  await expect(page.getByText("That would break the sheet")).toBeVisible();
  await page.keyboard.press("Meta+KeyB");
  await expect(editor).not.toContainText("**");
  await page.evaluate(async () => {
    const { app } = await import("/lib/stores.svelte.ts");
    app.editor!.revealLine(7, 2, 6);
  });
  await page.keyboard.type("Pie");
  await expect.poll(() => mockFile(page, "Costs.md"), { timeout: 5000 }).toBe(SHEET.replace("Cake", "Pie"));
  // An ordinary note has everything back.
  await page.evaluate(async () => {
    const { app } = await import("/lib/stores.svelte.ts");
    await app.openNote("work/Ideas.md");
  });
  await expect(page.getByRole("button", { name: "Insert Image" })).toBeVisible();
  await editor.click();
  await page.keyboard.press("Meta+KeyA");
  await page.keyboard.press("Backspace");
  await expect(editor).toHaveText("");
});

const STOCK = `---
view: spreadsheet
---

# Stock

| Item | Kind  | Price |
| ---- | ----- | ----- |
| Tea  | drink | 3     |
| Cake | food  | 5     |
| Milk | drink | 1     |
| Sum  |       | =SUM(C) |
`;

/** The cells of column A as shown, top to bottom. */
const names = (page: Page) => page.locator('.row [data-cell$=",0"]').evaluateAll((all) => all.map((x) => x.textContent).filter(Boolean));

async function columnItem(page: Page, col: number, name: string | RegExp): Promise<void> {
  await page.locator(`[data-head="col"][data-at="${col}"]`).click({ button: "right" });
  await page.getByRole("menuitem", { name }).click();
}

test("filter and view sort only change what shows; edits reach the right rows", async ({ page }) => {
  await openSheet(page, STOCK);
  await columnItem(page, 2, "Sort View Ascending");
  expect(await names(page)).toEqual(["Milk", "Tea", "Cake", "Sum"]);
  await columnItem(page, 1, "Filter…");
  await page.keyboard.type("drink");
  await page.keyboard.press("Enter");
  await expect(page.getByTestId("sheet-chips")).toContainText("Kind: drink");
  expect(await names(page)).toEqual(["Milk", "Tea", "Sum"]);
  // Down goes to the next row shown, which keeps its own number.
  await cell(page, "2,0").click();
  await page.keyboard.press("ArrowDown");
  await expect(page.getByTestId("sheet-cell")).toHaveText("A1");
  // A row edited out of the filter stays until it is left.
  await cell(page, "0,1").click();
  await page.keyboard.type("food");
  await page.keyboard.press("Tab");
  await expect.poll(() => mockFile(page, "Costs.md"), { timeout: 5000 }).toContain("| Tea  | food  | 3     |");
  expect(await names(page)).toEqual(["Milk", "Tea", "Sum"]);
  await page.keyboard.press("ArrowUp");
  expect(await names(page)).toEqual(["Milk", "Sum"]);
  // They outlive ⌘E.
  await page.keyboard.press("Meta+KeyE");
  await page.keyboard.press("Meta+KeyE");
  expect(await names(page)).toEqual(["Milk", "Sum"]);
  await page.getByRole("button", { name: "Clear Filter" }).click();
  await page.getByRole("button", { name: "Clear Sort" }).click();
  expect(await names(page)).toEqual(["Tea", "Cake", "Milk", "Sum"]);
});

test("deleting filtered rows leaves the hidden ones", async ({ page }) => {
  await openSheet(page, STOCK);
  await columnItem(page, 1, "Filter…");
  await page.keyboard.type("drink");
  await page.keyboard.press("Enter");
  await page.locator('[data-head="row"][data-at="0"]').click();
  await page.locator('[data-head="row"][data-at="2"]').click({ modifiers: ["Shift"] });
  await page.locator('[data-head="row"][data-at="2"]').click({ button: "right" });
  await page.getByRole("menuitem", { name: "Delete 2 Rows" }).click();
  await expect.poll(() => mockFile(page, "Costs.md"), { timeout: 5000 }).not.toContain("Milk");
  expect(await mockFile(page, "Costs.md")).toContain("Cake");
  expect(await mockFile(page, "Costs.md")).not.toContain("Tea");
});

test("rows group by a column without changing the note", async ({ page }) => {
  await openSheet(page, STOCK);
  await columnItem(page, 1, "Group by Kind");
  await expect(page.getByTestId("sheet-group")).toHaveText(["drink2", "food1"]);
  await expect(page.getByTestId("sheet-subtotal")).toHaveCount(2);
  expect(await names(page)).toEqual(["Tea", "Milk", "Cake", "Sum"]);
  // Arrows step over headings and group totals.
  await cell(page, "2,0").click();
  await page.keyboard.press("ArrowDown");
  await expect(page.getByTestId("sheet-cell")).toHaveText("A2");
  // The grouping follows the column's new name.
  await cell(page, "-1,1").click();
  await page.keyboard.type("Type");
  await page.keyboard.press("Enter");
  await expect(page.getByTestId("sheet-chips")).toContainText("Grouped by Type");
  await expect(page.getByTestId("sheet-group")).toHaveCount(2);
  await page.getByRole("button", { name: "Ungroup" }).click();
  await expect(page.getByTestId("sheet-group")).toHaveCount(0);
  expect(await mockFile(page, "Costs.md")).toContain("| Tea  | drink | 3     |");
});

test("a column becomes a dropdown with colored options", async ({ page }) => {
  await openSheet(page, STOCK);
  await columnItem(page, 1, "Turn into Dropdown");
  await expect.poll(() => mockFile(page, "Costs.md"), { timeout: 5000 }).toContain('options="Kind: drink, food"');
  await columnItem(page, 1, "Dropdown…");
  await page.getByRole("menuitem", { name: "food" }).click();
  await page.getByRole("menuitemcheckbox", { name: "Green" }).click();
  await expect.poll(() => mockFile(page, "Costs.md"), { timeout: 5000 }).toContain("food=green");
  await cell(page, "0,1").dblclick();
  await page.getByRole("menuitem", { name: "New Option…" }).click();
  await page.keyboard.type("leaf");
  await page.keyboard.press("Enter");
  await expect.poll(() => mockFile(page, "Costs.md"), { timeout: 5000 }).toMatch(/options="Kind: drink, food=green, leaf"[^]*\| Tea \| leaf/);
});

test("charts and text show beside the sheet", async ({ page }) => {
  await openSheet(page, STOCK);
  const beside = page.getByTestId("sheet-notes");
  await expect(beside).toHaveCount(0); // a title alone
  await columnItem(page, 2, "Insert Chart");
  await expect(beside.locator("svg.nodio-chart")).toBeVisible();
  await expect(beside.locator("table")).toHaveCount(0);
  await page.getByRole("button", { name: "Charts and Text" }).click();
  await expect(beside).toHaveCount(0);
  await page.getByRole("button", { name: "Charts and Text" }).click();
  // Text is edited there like in a preview.
  await beside.getByRole("heading", { name: "Stock" }).click();
  await page.keyboard.press("End");
  await page.keyboard.type(" 2026");
  await page.keyboard.press("Meta+Enter");
  await expect.poll(() => mockFile(page, "Costs.md"), { timeout: 5000 }).toContain("# Stock 2026");
  await expect(page.getByTestId("sheet")).toBeVisible();
});
