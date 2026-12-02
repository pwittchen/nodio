import { describe, expect, it } from "vitest";
import type { NoteMeta } from "./api";
import { buildPalette } from "./palettes";
import type { App } from "./stores.svelte";

const note = (path: string, title: string, modified = 0): NoteMeta => ({
  path, title, folder: path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : "", tags: [], modified, created: 0,
  words: 0, excerpt: "", first_image: null, tasks_open: 0, tasks_done: 0,
});

function fakeApp(): App {
  return {
    notes: [note("budget/2026.md", "Taxes", 3), note("Budget plan.md", "Budget plan", 1), note("misc/x.md", "Groceries", 2)],
    state: { recent_commands: [] },
    hasWorkspace: true,
    hasNote: false,
    isConfigNote: false,
    inTable: false,
    canGoBack: false,
    canGoForward: false,
    singleVariant: false,
    targetFolder: () => "",
  } as unknown as App;
}

describe("quick open", () => {
  it("ranks title matches above path matches", () => {
    const src = buildPalette(fakeApp(), "quick_open");
    const items = (src.sections("budget") as { items: { label: string }[] }[])[0].items;
    expect(items.map((i) => i.label)).toEqual(["Budget plan", "Taxes"]);
  });

  it("lists recent notes first for an empty query", () => {
    const src = buildPalette(fakeApp(), "quick_open");
    const items = (src.sections("") as { items: { label: string }[] }[])[0].items;
    expect(items.map((i) => i.label)).toEqual(["Taxes", "Groceries", "Budget plan"]);
  });

  it("offers to create a note when nothing matches", () => {
    const src = buildPalette(fakeApp(), "quick_open");
    const items = (src.sections("Packing") as { items: { label: string }[] }[])[0].items;
    expect(items.map((i) => i.label)).toEqual(["Create note “Packing”"]);
  });
});

describe("command palette", () => {
  it("adds an Open note section for title matches", () => {
    const src = buildPalette(fakeApp(), "commands");
    const sections = src.sections("groc") as { title?: string; items: { label: string }[] }[];
    expect(sections.at(-1)?.title).toBe("Open note");
    expect(sections.at(-1)?.items[0].label).toBe("Groceries");
  });
});
