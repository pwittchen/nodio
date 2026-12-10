import { expect, test } from "@playwright/test";
import { mockCalls, mockFile, openApp } from "./helpers";

test("transcription is off until the model is downloaded, then records into a new recording note", async ({ page }) => {
  await openApp(page);
  // Off by default: no record button.
  await expect(page.getByTestId("start-transcription")).toHaveCount(0);

  await page.keyboard.press("Meta+Comma");
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("tab", { name: "Transcription" }).click();
  const toggle = settings.getByTestId("transcription-switch");
  await expect(toggle).toBeDisabled();
  await expect(toggle).not.toBeChecked();
  await expect(settings.getByTestId("model-status")).toContainText("1.6 GB");
  // Access is asked for from Settings, so macOS lists nodio before the first recording.
  await expect(settings.getByTestId("mic-access")).toContainText("Not asked yet");
  await expect(settings.getByTestId("not-bundled")).toHaveCount(0);
  await settings.getByTestId("allow-microphone").click();
  await expect(settings.getByTestId("mic-access")).toContainText("Allowed");
  await settings.getByTestId("allow-system-audio").click();
  expect(await mockCalls(page, "transcription_request_permission")).toEqual([{ source: "microphone" }, { source: "system_audio" }]);
  await settings.getByTestId("privacy-system-audio").click();
  expect(await mockCalls(page, "open_privacy_settings")).toEqual([{ pane: "system_audio" }]);

  await settings.getByTestId("download-model").click();
  await expect(settings.getByTestId("model-status")).toContainText("Downloaded");
  await expect(toggle).toBeEnabled();
  await toggle.check();
  await expect.poll(() => page.evaluate(() => (window.__nodioMock as any).config.transcription.enabled)).toBe(true);
  await page.keyboard.press("Escape");

  // The dedicated button starts a recording; the title bar shows its time and a stop button.
  await page.getByTestId("start-transcription").click();
  const indicator = page.getByTestId("recording-indicator");
  await expect(indicator).toBeVisible();
  await expect(indicator).toContainText(/0:0\d/);
  await expect(page.getByTestId("start-transcription")).toHaveCount(0);
  expect(await mockCalls(page, "transcription_start")).toHaveLength(1);

  await indicator.getByRole("button", { name: "Stop Transcription" }).click();
  // The transcript becomes a note in Recordings/ and opens.
  await expect(page.getByTestId("breadcrumb-title")).toHaveText(/^Recording \d{4}-\d{2}-\d{2} \d{2}:\d{2}$/);
  await expect(indicator).toBeHidden();
  await expect(page.getByTestId("start-transcription")).toBeVisible();
  const paths = await page.evaluate(() => [...window.__nodioMock!.files.keys()].filter((p) => p.startsWith("Recordings/")));
  expect(paths).toHaveLength(1);
  expect(await mockFile(page, paths[0])).toContain("Good morning everyone.");
});

test("transcription starts and stops from the palette", async ({ page }) => {
  await openApp(page, "?transcription=on");
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await page.keyboard.press("Meta+KeyK");
  await palette.getByRole("combobox").fill("Stop Transcription");
  await expect(palette.getByRole("option", { name: /Stop Transcription/ })).toHaveCount(0);
  await palette.getByRole("combobox").fill("Start Transcription");
  await page.keyboard.press("Enter");
  await expect(page.getByTestId("recording-indicator")).toBeVisible();

  await page.keyboard.press("Meta+KeyK");
  await palette.getByRole("combobox").fill("Stop Transcription");
  await page.keyboard.press("Enter");
  await expect(page.getByTestId("breadcrumb-title")).toHaveText(/^Recording /);
});

test("removing the model turns transcription off", async ({ page }) => {
  await openApp(page, "?transcription=on");
  await expect(page.getByTestId("start-transcription")).toBeVisible();
  await page.keyboard.press("Meta+Comma");
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("tab", { name: "Transcription" }).click();
  await expect(settings.getByTestId("transcription-switch")).toBeChecked();
  await settings.getByRole("button", { name: "Remove…" }).click();
  await page.getByRole("button", { name: "Remove", exact: true }).click();
  await expect(settings.getByTestId("model-status")).toContainText("Download");
  await expect(settings.getByTestId("transcription-switch")).toBeDisabled();
  await expect(settings.getByTestId("transcription-switch")).not.toBeChecked();
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("start-transcription")).toHaveCount(0);
});

test("denied microphone access links to System Settings", async ({ page }) => {
  await openApp(page, "?mic=denied");
  await page.keyboard.press("Meta+Comma");
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("tab", { name: "Transcription" }).click();
  await expect(settings.getByTestId("mic-access")).toContainText("Not allowed");
  await settings.getByTestId("privacy-microphone").click();
  expect(await mockCalls(page, "open_privacy_settings")).toEqual([{ pane: "microphone" }]);
});

test("a bare binary says macOS can't grant it access", async ({ page }) => {
  await openApp(page, "?bundled=no");
  await page.keyboard.press("Meta+Comma");
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("tab", { name: "Transcription" }).click();
  await expect(settings.getByTestId("not-bundled")).toContainText("nodio.app");
});

test("the floating recorder is one pill that fills its window and stops the recording", async ({ page }) => {
  await page.setViewportSize({ width: 148, height: 36 });
  await page.goto("/?recorder&recording=on");
  const pill = page.getByTestId("recording-indicator");
  await expect(pill).toContainText(/0:0\d/);
  // No frame inside the window: the pill is the window, with no border or shadow of its own.
  expect(await pill.boundingBox()).toEqual({ x: 0, y: 0, width: 148, height: 36 });
  const style = await pill.evaluate((el) => getComputedStyle(el));
  expect([style.borderTopWidth, style.boxShadow]).toEqual(["0px", "none"]);
  // Nothing in it takes focus, so no focus ring is drawn around the time.
  await page.keyboard.press("Tab");
  expect(await page.evaluate(() => document.activeElement?.tagName)).not.toBe("BUTTON");
  const time = pill.getByRole("button", { name: /Recording/ });
  await time.focus();
  expect(await time.evaluate((el) => getComputedStyle(el).outlineStyle)).toBe("none");
  await pill.getByRole("button", { name: "Stop Transcription" }).click();
  await expect(pill).toContainText("Transcribing…");
});
