import { expect, test } from "@playwright/test";
import { mockCalls, mockFile, openApp } from "./helpers";

test("rename from the context menu, then trash with undo", async ({ page }) => {
  await openApp(page);
  const sidebar = page.locator(".sidebar");
  await sidebar.getByRole("treeitem", { name: "trips" }).click();
  const lisbon = sidebar.getByRole("treeitem", { name: "Lisbon" });
  await expect(lisbon).toBeVisible();

  await lisbon.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Rename" }).click();
  const input = sidebar.getByRole("textbox", { name: "New name" });
  await expect(input).toBeFocused();
  await input.fill("Lisbon 2027");
  await page.keyboard.press("Enter");
  await expect.poll(() => mockFile(page, "trips/Lisbon 2027.md")).toContain("# Lisbon");
  expect(await mockFile(page, "trips/Lisbon.md")).toBeUndefined();
  // The link to it in Welcome.md follows the new name.
  await expect.poll(() => mockFile(page, "Welcome.md")).toContain("See [Lisbon](trips/Lisbon%202027.md) for a trip plan.");

  // Title stays "Lisbon" (from the heading).
  const row = sidebar.getByRole("treeitem", { name: "Lisbon" });
  await row.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Move to Trash" }).click();
  const dialog = page.getByRole("alertdialog");
  await expect(dialog).toContainText("Move “Lisbon” to Trash?");
  await dialog.getByRole("button", { name: "Move to Trash" }).click();
  await expect.poll(() => mockFile(page, "trips/Lisbon 2027.md")).toBeUndefined();
  const toast = page.getByRole("status").filter({ hasText: "Moved to Trash" });
  await toast.getByRole("button", { name: "Undo" }).click();
  await expect.poll(() => mockFile(page, "trips/Lisbon 2027.md")).toContain("# Lisbon");
});

test("keyboard navigation in the tree", async ({ page }) => {
  await openApp(page);
  await page.keyboard.press("Meta+Digit1");
  const tree = page.getByRole("tree", { name: "Notes" });
  await expect(tree).toBeFocused();
  await page.keyboard.press("ArrowDown"); // trips
  await page.keyboard.press("ArrowRight"); // expand
  await page.keyboard.press("ArrowDown"); // Lisbon
  await page.keyboard.press("Enter");
  await expect(page.getByTestId("breadcrumb-title")).toHaveText("Lisbon");
});

test("dialog Esc cancels the delete", async ({ page }) => {
  await openApp(page);
  const row = page.locator(".sidebar").getByRole("treeitem", { name: "Welcome to nodio" });
  await row.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Move to Trash" }).click();
  await expect(page.getByRole("alertdialog")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("alertdialog")).toBeHidden();
  expect(await mockFile(page, "Welcome.md")).toContain("# Welcome");
});

test("hover icons pin and trash a note", async ({ page }) => {
  await openApp(page);
  const sidebar = page.locator(".sidebar");
  const row = sidebar.getByRole("treeitem", { name: "Welcome to nodio" });
  const pin = row.getByRole("button", { name: "Pin Welcome to nodio" });
  await expect(pin).toBeHidden();
  await row.hover();
  await pin.click();
  const pinned = sidebar.locator(".pinned");
  await expect(pinned.getByRole("button", { name: "Welcome to nodio", exact: true })).toBeVisible();
  await expect(row.getByRole("button", { name: "Unpin Welcome to nodio" })).toHaveAttribute("aria-pressed", "true");

  // Unpin from the Pinned section's own hover icon.
  await pinned.locator("li").first().hover();
  await pinned.getByRole("button", { name: "Unpin Welcome to nodio" }).click();
  await expect(pinned).toBeHidden();

  await row.hover();
  await row.getByRole("button", { name: "Move Welcome to nodio to Trash" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Move to Trash" }).click();
  await expect.poll(() => mockFile(page, "Welcome.md")).toBeUndefined();
});

test("the footer shows the workspace path when it fits, else its folder name", async ({ page }) => {
  await openApp(page);
  const label = page.getByTestId("workspace-label");
  await expect(label).toHaveAttribute("title", "/Users/mock/Documents/nodio");
  const edge = page.locator(".sidebar-edge");
  const dragBy = async (dx: number) => {
    const box = (await edge.boundingBox())!;
    await page.mouse.move(box.x + box.width / 2, box.y + 200);
    await page.mouse.down();
    await page.mouse.move(box.x + box.width / 2 + dx, box.y + 200, { steps: 5 });
    await page.mouse.up();
  };
  // Narrowest sidebar: next to the git branch, only the folder name fits.
  await dragBy(-200);
  await expect(label).toHaveText("nodio");
  // Widest sidebar: the whole path fits.
  await dragBy(400);
  await expect(label).toHaveText("~/Documents/nodio");
  await page.keyboard.press("Meta+Shift+KeyO");
  await expect(label).toHaveText("~/Documents/other-notes");
  await expect(label).toHaveAttribute("title", "/Users/mock/Documents/other-notes");
});

test("tree names are colored by git status, as in kayet", async ({ page }) => {
  await openApp(page);
  const welcome = page.locator('.tree .row[data-path="Welcome.md"]');
  await expect(welcome).toHaveClass(/git-modified/);
  const work = page.locator('.tree .row[data-path="work"]');
  await expect(work).toHaveClass(/git-added/);
  const color = (sel: string) => page.locator(sel).locator(".name").evaluate((el) => getComputedStyle(el).color);
  const vars = await page.evaluate(() => {
    const probe = document.createElement("span");
    document.body.append(probe);
    const read = (v: string) => ((probe.style.color = `var(${v})`), getComputedStyle(probe).color);
    const out = { modified: read("--git-modified"), added: read("--git-added") };
    probe.remove();
    return out;
  });
  expect(await color('.tree .row[data-path="Welcome.md"]')).toBe(vars.modified);
  expect(await color('.tree .row[data-path="work"]')).toBe(vars.added);
  await expect(page.locator('.tree .row[data-path="trips"]')).not.toHaveClass(/git-/);
});

test("new folders and notes go inside the selected folder, else next to the selected note", async ({ page }) => {
  await openApp(page);
  const tree = page.getByRole("tree", { name: "Notes" });
  const newFolder = page.getByTestId("sidebar-new-folder");
  const lastCall = async (cmd: string) => (await mockCalls(page, cmd)).at(-1) as { dir: string };

  // A folder is selected: inside it.
  await tree.locator('.row[data-path="work"]').click();
  await newFolder.click();
  await expect(tree.locator('.row[data-path="work/New Folder"]')).toBeVisible();
  await page.keyboard.press("Escape");

  // A top-level note is selected: the top level.
  await tree.locator('.row[data-path="Welcome.md"]').click();
  await newFolder.click();
  await expect(tree.locator('.row[data-path="New Folder"]')).toBeVisible();
  await page.keyboard.press("Escape");

  // A note inside a folder: next to it. Same rule for new notes.
  await tree.locator('.row[data-path="work/Ideas.md"]').click();
  await page.getByTestId("sidebar-new-note").click();
  await expect.poll(async () => (await lastCall("create_note"))?.dir).toBe("work");

  // The section header's buttons follow the same rule; a click on empty space means the top level.
  await tree.locator('.row[data-path="trips"]').click();
  await page.locator(".section-head").filter({ hasText: "Notes" }).hover();
  await page.getByRole("button", { name: "New note", exact: true }).click();
  await expect.poll(async () => (await lastCall("create_note"))?.dir).toBe("trips");
  await page.locator(".sidebar .scroll").click({ position: { x: 100, y: 5 } });
  await page.getByRole("button", { name: "New folder", exact: true }).click({ force: true });
  await expect(tree.locator('.row[data-path="New Folder 2"]')).toBeVisible();
});

test("git sync confirms the commit message, then reports the commit, pull and push", async ({ page }) => {
  await openApp(page);
  await page.locator("button.git").click();
  await page.getByRole("dialog", { name: "Git repository" }).getByRole("button", { name: "Sync" }).click();

  const confirm = page.getByRole("alertdialog", { name: "Sync with Git?" });
  await expect(confirm).toContainText("Commit 2 changed files on main and pull from and push to origin/main.");
  const field = confirm.getByRole("textbox", { name: "Commit message" });
  await expect(field).toHaveValue(/^Sync 2 files\n\n- Update: Welcome.md\n- Add: work\/Ideas.md$/);
  await page.screenshot({ path: "test-results/git-sync-confirm.png" });
  await field.fill("Tidy up notes");
  await confirm.getByRole("button", { name: "Commit & Sync" }).click();

  expect(await mockCalls(page, "git_sync")).toEqual([{ message: "Tidy up notes" }]);
  const done = page.getByRole("alertdialog", { name: "Synced" });
  await expect(done).toContainText("Committed f00ba47 on main. Pushed to origin/main.");
  await expect(done.locator(".detail")).toHaveText("Tidy up notes");
  await page.screenshot({ path: "test-results/git-sync-done.png" });
  await done.getByRole("button", { name: "OK" }).click();
  await expect(done).toBeHidden();
  await expect(page.locator('.tree .row[data-path="Welcome.md"]')).not.toHaveClass(/git-/);

  // Everything is committed and pushed: Sync still pulls from the upstream.
  await page.locator("button.git").click();
  await page.getByRole("dialog", { name: "Git repository" }).getByRole("button", { name: "Sync" }).click();
  const pull = page.getByRole("alertdialog", { name: "Sync with Git?" });
  await expect(pull).toContainText("Pull from origin/main.");
  await pull.getByRole("button", { name: "Sync" }).click();
  await expect(page.getByRole("status").filter({ hasText: "Already up to date with origin/main" })).toBeVisible();
});

test("git sync reports the commits it pulled", async ({ page }) => {
  await openApp(page);
  // The other machine pushed two commits.
  await page.evaluate(() => (window.__nodioMock as any).setGit({ behind: 2 }));
  await page.locator("button.git").click();
  await page.getByRole("dialog", { name: "Git repository" }).getByRole("button", { name: "Sync" }).click();
  await page.getByRole("alertdialog", { name: "Sync with Git?" }).getByRole("button", { name: "Commit & Sync" }).click();
  await expect(page.getByRole("alertdialog", { name: "Synced" })).toContainText(
    "Committed f00ba47 on main. Pulled 2 commits from origin/main. Pushed to origin/main.",
  );
});

test("git discard asks first, then resets; the dialog keeps its buttons inside", async ({ page }) => {
  await openApp(page);
  const popover = page.getByRole("dialog", { name: "Git repository" });
  const confirm = page.getByRole("alertdialog", { name: "Discard all changes?" });

  // Cancel does nothing.
  await page.locator("button.git").click();
  await popover.getByRole("button", { name: "Discard…" }).click();
  await expect(confirm).toContainText("2 changed files will go back to the last commit");
  await expect(confirm).toContainText("Files never added to git are kept.");
  // The safe choice has the focus.
  await expect(confirm.getByRole("button", { name: "Cancel" })).toBeFocused();
  await confirm.getByRole("button", { name: "Cancel" }).click();
  await expect(confirm).toBeHidden();
  expect(await mockCalls(page, "git_discard")).toEqual([]);

  for (const width of [1280, 360]) {
    await page.setViewportSize({ width, height: 800 });
    await page.locator("button.git").click();
    await popover.getByRole("button", { name: "Discard…" }).click();
    await expect(confirm).toBeVisible();
    await expect(confirm).toHaveCSS("opacity", "1");
    await page.screenshot({ path: `test-results/git-discard-confirm-${width}.png` });
    const box = (await confirm.boundingBox())!;
    expect(box.x + box.width).toBeLessThanOrEqual(width);
    for (const button of await confirm.getByRole("button").all()) {
      const b = (await button.boundingBox())!;
      const label = `${width}: ${await button.textContent()}`;
      expect(b.x, label).toBeGreaterThanOrEqual(box.x);
      expect(b.x + b.width, label).toBeLessThanOrEqual(box.x + box.width);
      expect(b.y + b.height, label).toBeLessThanOrEqual(box.y + box.height);
    }
    if (width === 1280) await page.keyboard.press("Escape");
  }

  await confirm.getByRole("button", { name: "Discard Changes" }).click();
  await expect(confirm).toBeHidden();
  expect(await mockCalls(page, "git_discard")).toHaveLength(1);
  await expect(page.getByRole("status").filter({ hasText: "Changes discarded" })).toBeVisible();
  await page.locator("button.git").click();
  await expect(popover.getByRole("button", { name: "Discard…" })).toBeDisabled();
});

test("git popover keeps its buttons inside the box", async ({ page }) => {
  await openApp(page);
  const popover = page.getByRole("dialog", { name: "Git repository" });

  const scenarios = [
    { name: "github", width: 1280, git: {}, syncing: false },
    { name: "github-syncing", width: 1280, git: {}, syncing: true },
    { name: "not-github", width: 1280, git: { is_github: false, github_url: null, remote_url: "ssh://git@example.com/notes.git" }, syncing: false },
    { name: "no-remote", width: 1280, git: { is_github: false, github_url: null, remote_url: null }, syncing: false },
    {
      name: "long-values",
      width: 1280,
      git: { remote_url: "git@github-personal:someone/a-very-long-repository-name-for-notes.git", last_commit: { subject: "x".repeat(120), time: Date.now() } },
      syncing: true,
    },
    { name: "narrow-window", width: 330, git: {}, syncing: true },
  ];

  for (const s of scenarios) {
    await page.setViewportSize({ width: s.width, height: 800 });
    await page.locator("button.git").click();
    await expect(popover).toBeVisible();
    // Opening refreshes the git info; override it afterwards.
    await page.evaluate(async ({ git, syncing }) => {
      const { app } = await import("/lib/stores.svelte.ts");
      await new Promise((r) => setTimeout(r, 200));
      app.git = { ...app.git!, ...git };
      app.gitSyncing = syncing;
    }, s);
    await expect(popover.getByRole("button", { name: s.syncing ? "Syncing…" : "Sync" })).toBeVisible();
    await expect(popover.getByRole("button", { name: "Open on GitHub" })).toHaveCount("github_url" in s.git ? 0 : 1);
    await expect(popover).toHaveCSS("opacity", "1");
    await page.screenshot({ path: `test-results/git-popover-${s.name}.png` });

    const box = (await popover.boundingBox())!;
    expect(box.x, s.name).toBeGreaterThanOrEqual(0);
    expect(box.x + box.width, s.name).toBeLessThanOrEqual(s.width);
    for (const button of await popover.getByRole("button").all()) {
      const b = (await button.boundingBox())!;
      const label = `${s.name}: ${await button.textContent()}`;
      expect(b.x, label).toBeGreaterThanOrEqual(box.x);
      expect(b.x + b.width, label).toBeLessThanOrEqual(box.x + box.width);
      expect(b.y + b.height, label).toBeLessThanOrEqual(box.y + box.height);
    }
    await page.keyboard.press("Escape");
    await expect(popover).toBeHidden();
  }
});

test("the sidebar's Library item opens the library", async ({ page }) => {
  await openApp(page);
  const item = page.getByTestId("sidebar-library");
  await item.click();
  await expect(page.getByTestId("library")).toBeVisible();
  await expect(item).toHaveClass(/active/);
});

test("drag and drop moves notes and folders in the tree", async ({ page }) => {
  await openApp(page);
  const sidebar = page.locator(".sidebar");
  const row = (path: string) => sidebar.locator(`.tree .row[data-path="${path}"]`);
  const dragTo = async (from: string, to: string | null, opts: { escape?: boolean } = {}) => {
    const a = (await row(from).boundingBox())!;
    await page.mouse.move(a.x + 40, a.y + a.height / 2);
    await page.mouse.down();
    if (to) {
      const b = (await row(to).boundingBox())!;
      await page.mouse.move(b.x + 40, b.y + b.height / 2, { steps: 8 });
    } else {
      const s = (await sidebar.locator(".scroll").boundingBox())!;
      await page.mouse.move(s.x + 60, s.y + s.height - 60, { steps: 8 });
    }
    await expect(sidebar.locator(".drag-ghost")).toBeVisible();
    if (opts.escape) await page.keyboard.press("Escape");
    await page.mouse.up();
    await expect(sidebar.locator(".drag-ghost")).toBeHidden();
  };

  // A note into a folder: the link to it in another note follows.
  await dragTo("Welcome.md", "work");
  await expect.poll(() => mockFile(page, "work/Welcome.md")).toContain("# Welcome");
  expect(await mockFile(page, "Welcome.md")).toBeUndefined();
  await expect(row("work")).toHaveAttribute("aria-expanded", "true");

  // A folder into another folder, then a note back to the top level (empty space).
  await dragTo("trips", "work");
  await expect.poll(() => mockFile(page, "work/trips/Lisbon.md")).toContain("# Lisbon");
  await row("work/trips").click();
  await dragTo("work/trips/Lisbon.md", null);
  await expect.poll(() => mockFile(page, "Lisbon.md")).toContain("# Lisbon");

  // Esc cancels; a folder can't go into itself.
  await dragTo("Lisbon.md", "work", { escape: true });
  expect(await mockFile(page, "Lisbon.md")).toContain("# Lisbon");
  await dragTo("work", "work/trips");
  expect(await mockFile(page, "work/Ideas.md")).toBeDefined();

  // A plain click still opens a note.
  await row("Lisbon.md").click();
  await expect(page.getByTestId("breadcrumb-title")).toHaveText("Lisbon");
});

test("pinned notes reorder by dragging", async ({ page }) => {
  await openApp(page);
  const sidebar = page.locator(".sidebar");
  for (const name of ["Welcome to nodio", "Lisbon"]) {
    if (name === "Lisbon") await sidebar.getByRole("treeitem", { name: "trips" }).click();
    const row = sidebar.getByRole("treeitem", { name });
    await row.hover();
    await row.getByRole("button", { name: `Pin ${name}` }).click();
  }
  const items = sidebar.locator(".pinned li");
  await expect(items.nth(0)).toContainText("Welcome to nodio");
  const from = (await items.nth(1).boundingBox())!;
  const to = (await items.nth(0).boundingBox())!;
  await page.mouse.move(from.x + 40, from.y + from.height / 2);
  await page.mouse.down();
  await page.mouse.move(to.x + 40, to.y + 4, { steps: 8 });
  await page.mouse.up();
  await expect(items.nth(0)).toContainText("Lisbon");
  await expect(items.nth(1)).toContainText("Welcome to nodio");
  // The drag didn't open the note.
  await expect(page.getByTestId("breadcrumb-title")).not.toHaveText("Lisbon");
});

test("daily-notes and recordings folders offer New Daily Note and Start Transcription", async ({ page }) => {
  await openApp(page, "?transcription=on");
  await page.evaluate(async () => {
    const { app } = await import("/lib/stores.svelte.ts");
    app.config.notes.daily_folder = "trips";
    app.config.transcription.folder = "/work/";
  });
  const sidebar = page.locator(".sidebar");
  const menu = page.getByRole("menu");

  await sidebar.getByRole("treeitem", { name: "work" }).click({ button: "right" });
  await expect(menu.getByRole("menuitem", { name: "Start Transcription" })).toBeVisible();
  await expect(menu.getByRole("menuitem", { name: "New Daily Note" })).toHaveCount(0);
  await page.keyboard.press("Escape");

  await sidebar.getByRole("treeitem", { name: "trips" }).click({ button: "right" });
  await expect(menu.getByRole("menuitem", { name: "Start Transcription" })).toHaveCount(0);
  await menu.getByRole("menuitem", { name: "New Daily Note" }).click();
  expect(await mockCalls(page, "daily_note")).toHaveLength(1);
});

test("a note opens in kayet when it is installed", async ({ page }) => {
  await openApp(page, "?kayet");
  const sidebar = page.locator(".sidebar");
  await sidebar.getByRole("treeitem", { name: "trips" }).click({ button: "right" });
  await expect(page.getByRole("menuitem", { name: "Reveal in Finder" })).toBeVisible();
  await expect(page.getByRole("menuitem", { name: "Open in kayet" })).toHaveCount(0);
  await page.keyboard.press("Escape");

  await sidebar.getByRole("treeitem", { name: "trips" }).click();
  await sidebar.getByRole("treeitem", { name: "Lisbon" }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "Open in kayet" }).click();
  await expect.poll(() => mockCalls(page, "open_in_kayet")).toEqual([{ path: "trips/Lisbon.md" }]);
});

test("Open in kayet is not offered without kayet", async ({ page }) => {
  await openApp(page);
  const sidebar = page.locator(".sidebar");
  await sidebar.getByRole("treeitem", { name: "trips" }).click();
  await sidebar.getByRole("treeitem", { name: "Lisbon" }).click({ button: "right" });
  await expect(page.getByRole("menuitem", { name: "Reveal in Finder" })).toBeVisible();
  await expect(page.getByRole("menuitem", { name: "Open in kayet" })).toHaveCount(0);
});
