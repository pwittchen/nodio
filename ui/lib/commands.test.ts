import { describe, expect, it } from "vitest";
import { MENU_IDS, commandForKey, commands, getCommand, paletteCommands, pushRecent } from "./commands";
import { matchesShortcut, parseShortcut } from "./shortcuts";
import type { App } from "./stores.svelte";

function ctx(over: Partial<Record<string, unknown>> = {}): App {
  return {
    hasWorkspace: true,
    hasNote: false,
    isConfigNote: false,
    inTable: false,
    canGoBack: false,
    canGoForward: false,
    singleVariant: false,
    canToggleEditor: true,
    canTogglePreview: true,
    canTranscribe: false,
    recording: false,
    capturing: false,
    ...over,
  } as unknown as App;
}

function key(code: string, mods: { meta?: boolean; shift?: boolean; alt?: boolean; ctrl?: boolean } = {}): KeyboardEvent {
  return new KeyboardEvent("keydown", { code, metaKey: !!mods.meta, shiftKey: !!mods.shift, altKey: !!mods.alt, ctrlKey: !!mods.ctrl });
}

describe("registry", () => {
  it("has unique ids", () => {
    const ids = commands.map((c) => c.id);
    expect(new Set(ids).size).toBe(ids.length);
  });

  it("covers every native menu id", () => {
    for (const id of MENU_IDS) expect(getCommand(id), id).toBeDefined();
    for (const id of MENU_IDS) expect(getCommand(id)!.menu, id).toBe(true);
  });

  it("every shortcut parses", () => {
    for (const c of commands) if (c.shortcut) expect(parseShortcut(c.shortcut), c.id).not.toBeNull();
  });
});

describe("when filtering", () => {
  it("hides note commands without a note", () => {
    const ids = paletteCommands(ctx()).map((c) => c.id);
    expect(ids).toContain("new_note");
    expect(ids).not.toContain("toggle_preview");
    expect(ids).not.toContain("pin_note");
    expect(ids).not.toContain("undo_trash"); // hidden
  });

  it("offers transcription only when it's on, and stop only while recording", () => {
    const off = paletteCommands(ctx()).map((c) => c.id);
    expect(off).not.toContain("start_transcription");
    expect(off).not.toContain("stop_transcription");
    const on = paletteCommands(ctx({ canTranscribe: true })).map((c) => c.id);
    expect(on).toContain("start_transcription");
    expect(on).not.toContain("stop_transcription");
    const rec = paletteCommands(ctx({ canTranscribe: true, recording: true, capturing: true })).map((c) => c.id);
    expect(rec).not.toContain("start_transcription");
    expect(rec).toContain("stop_transcription");
    // Stopped, the rest is being transcribed: neither start nor stop.
    const finishing = paletteCommands(ctx({ canTranscribe: true, recording: true })).map((c) => c.id);
    expect(finishing).not.toContain("start_transcription");
    expect(finishing).not.toContain("stop_transcription");
  });

  it("offers Open in kayet only for a note, with kayet installed", () => {
    const ids = (over: Record<string, unknown>) => paletteCommands(ctx(over)).map((c) => c.id);
    expect(ids({ hasNote: true })).not.toContain("open_in_kayet");
    expect(ids({ kayetInstalled: true })).not.toContain("open_in_kayet");
    expect(ids({ hasNote: true, kayetInstalled: true })).toContain("open_in_kayet");
  });

  it("offers zen mode only while a note is edited", () => {
    expect(paletteCommands(ctx({ canZen: true })).map((c) => c.id)).toContain("zen_mode");
    expect(paletteCommands(ctx({ canZen: false })).map((c) => c.id)).not.toContain("zen_mode");
  });

  it("shows table commands only in a table", () => {
    const note = paletteCommands(ctx({ hasNote: true })).map((c) => c.id);
    expect(note).toContain("toggle_preview");
    expect(note).not.toContain("sort_table");
    expect(note).not.toContain("export_csv");
    const table = paletteCommands(ctx({ hasNote: true, inTable: true })).map((c) => c.id);
    expect(table).toContain("sort_table");
    expect(table).toContain("insert_row_below");
    expect(table).toContain("export_csv");
  });

  it("never offers hiding both the editor and the preview", () => {
    const noPreview = paletteCommands(ctx({ hasNote: true, canToggleEditor: false })).map((c) => c.id);
    expect(noPreview).not.toContain("read_mode");
    expect(noPreview).toContain("toggle_preview");
    const noEditor = paletteCommands(ctx({ hasNote: true, canTogglePreview: false })).map((c) => c.id);
    expect(noEditor).not.toContain("toggle_preview");
    expect(noEditor).toContain("read_mode");
  });

  it("hides note commands for the config pseudo-note", () => {
    const ids = paletteCommands(ctx({ hasNote: true, isConfigNote: true })).map((c) => c.id);
    expect(ids).toContain("save");
    expect(ids).not.toContain("toggle_preview");
    expect(ids).not.toContain("rename_note");
  });

  it("hides workspace commands before a workspace is open", () => {
    const ids = paletteCommands(ctx({ hasWorkspace: false })).map((c) => c.id);
    expect(ids).toContain("open_workspace");
    expect(ids).not.toContain("new_note");
  });

  it("disables appearance switching for single-variant themes", () => {
    expect(paletteCommands(ctx({ singleVariant: true })).map((c) => c.id)).not.toContain("switch_appearance");
  });

  it("puts recent commands first", () => {
    const ids = paletteCommands(ctx(), ["settings", "library"]).map((c) => c.id);
    expect(ids.slice(0, 2)).toEqual(["settings", "library"]);
  });

  it("keeps a short, deduplicated recent list", () => {
    let r: string[] = [];
    for (const id of ["a", "b", "c", "a", "d", "e", "f", "g", "h", "i"]) r = pushRecent(r, id);
    expect(r).toEqual(["i", "h", "g", "f", "e", "d", "a", "c"]);
  });
});

describe("shortcuts", () => {
  it("matches by code, including ⌥ combos", () => {
    expect(matchesShortcut(key("KeyP", { meta: true, shift: true }), "⌘⇧P")).toBe(true);
    expect(matchesShortcut(key("KeyP", { meta: true }), "⌘⇧P")).toBe(false);
    expect(matchesShortcut(key("KeyF", { meta: true, alt: true }), "⌘⌥F")).toBe(true);
    expect(matchesShortcut(key("Backslash", { meta: true }), "⌘\\")).toBe(true);
    expect(matchesShortcut(key("Equal", { meta: true, shift: true }), "⌘+")).toBe(true);
    expect(matchesShortcut(key("Equal", { meta: true }), "⌘+")).toBe(true);
  });

  it("uses Ctrl for ⌘ off macOS", () => {
    expect(matchesShortcut(key("KeyK", { ctrl: true }), "⌘K", false)).toBe(true);
    expect(matchesShortcut(key("KeyK", { ctrl: true }), "⌘K", true)).toBe(false);
  });

  it("leaves menu shortcuts to the native menu in Tauri", () => {
    const e = key("KeyK", { meta: true });
    expect(commandForKey(e, ctx(), false)?.id).toBe("command_palette");
    expect(commandForKey(e, ctx(), true)).toBeNull();
    // ⌘⇧D (pin) is not in the menu: handled in both cases when a note is open.
    const pin = key("KeyD", { meta: true, shift: true });
    expect(commandForKey(pin, ctx({ hasNote: true }), true)?.id).toBe("pin_note");
    expect(commandForKey(pin, ctx(), true)).toBeNull();
  });

  it("never handles editor keys", () => {
    expect(commandForKey(key("KeyB", { meta: true }), ctx({ hasNote: true }), false)).toBeNull();
  });
});
