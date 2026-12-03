import { expect, type Page } from "@playwright/test";

/** Text of a file in the mock workspace (ui/lib/mock.ts). */
export function mockFile(page: Page, path: string): Promise<string | undefined> {
  return page.evaluate((p) => window.__nodioMock?.files.get(p), path);
}

export function mockCalls(page: Page, cmd: string): Promise<unknown[]> {
  return page.evaluate((c) => window.__nodioMock!.calls.filter((x) => x.cmd === c).map((x) => x.args), cmd);
}

export async function openApp(page: Page, query = ""): Promise<void> {
  await page.goto("/" + query);
  await expect(page.locator(".shell")).toBeVisible();
}

/** Switches to the side-by-side layout (editor and preview at once; the default is one at a time). */
export async function sideBySide(page: Page): Promise<void> {
  await page.evaluate(async () => {
    const { app } = await import("/lib/stores.svelte.ts");
    app.config.ui.side_by_side = true;
  });
}

export async function openNote(page: Page, title: string): Promise<void> {
  await page.keyboard.press("Meta+KeyP");
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await palette.getByRole("combobox").fill(title);
  await expect(palette.getByRole("option").first()).toContainText(title);
  await page.keyboard.press("Enter");
  await expect(page.getByTestId("breadcrumb-title")).toHaveText(title);
  await expect(page.locator(".cm-content")).toBeVisible();
}

declare global {
  interface Window {
    __nodioMock?: { files: Map<string, string>; calls: { cmd: string; args: unknown }[] };
  }
}
