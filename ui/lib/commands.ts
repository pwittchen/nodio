// Command registry (SPEC §5.5, §13): every action of the palette, the native menu (events.menu
// sends these ids), keyboard shortcuts and toast actions.

import type { App } from "./stores.svelte";
import { matchesShortcut } from "./shortcuts";
import { CALCULATIONS } from "./sheet";

export interface Command {
  id: string;
  title: string;
  /** Display form, e.g. "⌘⇧P"; also what the keydown handler matches. */
  shortcut?: string;
  /** Context filter: hidden from the palette and inert when false. */
  when?(ctx: App): boolean;
  run(ctx: App): void | Promise<void>;
  /** The native menu bar holds this accelerator (in Tauri the shell must not handle the key). */
  menu?: boolean;
  /** The editor handles the key itself; the shortcut is only displayed. */
  editorKey?: boolean;
  /** Not listed in the palette (toast actions etc.). */
  hidden?: boolean;
}

const note = (c: App) => c.hasNote;
const textNote = (c: App) => c.hasNote && !c.isConfigNote;
/** Markdown a spreadsheet has no use for: not offered there (SPEC §8.11). */
const prose = (c: App) => textNote(c) && !c.isSheetNote;
const table = (c: App) => c.hasNote && !c.isConfigNote && c.inTable;
const ws = (c: App) => c.hasWorkspace;

export const commands: Command[] = [
  // ── navigation & panels
  { id: "command_palette", title: "Command Palette", shortcut: "⌘K", menu: true, run: (c) => c.togglePalette("commands") },
  { id: "quick_open", title: "Quick Open…", shortcut: "⌘P", menu: true, when: ws, run: (c) => c.togglePalette("quick_open") },
  { id: "search", title: "Search All Notes…", shortcut: "⌘⇧F", menu: true, when: ws, run: (c) => c.togglePalette("search") },
  { id: "go_to_heading", title: "Go to Heading…", shortcut: "⌘⇧R", menu: true, when: textNote, run: (c) => c.togglePalette("headings") },
  { id: "home", title: "Go Home", shortcut: "⌘⇧H", menu: true, when: ws, run: (c) => c.goHome() },
  { id: "show_summary", title: "Show Summary", when: ws, run: (c) => c.showHome("summary") },
  { id: "library", title: "Show Library", shortcut: "⌘⇧Y", menu: true, when: ws, run: (c) => c.showHome("library") },
  { id: "show_all_tasks", title: "Show All Tasks", when: ws, run: (c) => c.openTaskList() },
  { id: "back", title: "Go Back", shortcut: "⌘[", menu: true, when: (c) => c.canGoBack, run: (c) => c.goBack() },
  { id: "forward", title: "Go Forward", shortcut: "⌘]", menu: true, when: (c) => c.canGoForward, run: (c) => c.goForward() },
  { id: "toggle_sidebar", title: "Toggle Sidebar", shortcut: "⌘\\", menu: true, when: ws, run: (c) => c.toggleSidebar() },
  { id: "toggle_note_panel", title: "Toggle Note Panel", shortcut: "⌘⌥\\", menu: true, when: textNote, run: (c) => c.toggleNotePanel() },
  { id: "toggle_preview", title: "Toggle Preview", shortcut: "⌘⇧P", menu: true, when: (c) => textNote(c) && c.canTogglePreview, run: (c) => c.togglePreview() },
  { id: "toggle_line_wrapping", title: "Toggle Line Wrapping", menu: true, when: (c) => prose(c) && !c.readMode, run: (c) => c.toggleLineWrapping() },
  { id: "toggle_editor_width", title: "Toggle Editor Full Width", menu: true, when: (c) => prose(c) && !c.readMode, run: (c) => c.toggleEditorWidth() },
  { id: "toggle_preview_width", title: "Toggle Preview Full Width", menu: true, when: (c) => textNote(c) && c.previewShown, run: (c) => c.togglePreviewWidth() },
  { id: "toggle_home_width", title: "Toggle Home Full Width", when: (c) => c.hasWorkspace && c.onHomeSummary, run: (c) => c.toggleHomeWidth() },
  { id: "read_mode", title: "Toggle Editor (Read Mode)", shortcut: "⌘E", menu: true, when: (c) => textNote(c) && c.canToggleEditor, run: (c) => c.toggleReadMode() },
  { id: "toggle_spreadsheet", title: "Toggle Spreadsheet View", when: textNote, run: (c) => c.toggleSpreadsheet() },
  { id: "toggle_presentation", title: "Toggle Presentation", menu: true, when: (c) => c.canPresent || c.presenting, run: (c) => c.togglePresentation() },
  { id: "focus_mode", title: "Toggle Focus Mode", shortcut: "⌘⇧J", menu: true, when: ws, run: (c) => c.toggleFocusMode() },
  { id: "zen_mode", title: "Toggle Zen Mode", menu: true, when: (c) => c.canZen, run: (c) => c.toggleZen() },
  { id: "focus_sidebar", title: "Focus Sidebar", shortcut: "⌘1", when: ws, run: (c) => c.focusSidebar() },
  { id: "focus_editor", title: "Focus Editor", shortcut: "⌘2", when: note, run: (c) => c.focusEditor() },
  { id: "zoom_in", title: "Zoom In", shortcut: "⌘+", menu: true, run: (c) => c.zoom(1) },
  { id: "zoom_out", title: "Zoom Out", shortcut: "⌘-", menu: true, run: (c) => c.zoom(-1) },
  { id: "zoom_reset", title: "Actual Size", shortcut: "⌘0", menu: true, run: (c) => c.zoom(0) },

  // ── notes & folders
  { id: "new_note", title: "New Note", shortcut: "⌘N", menu: true, when: ws, run: (c) => c.newNote() },
  { id: "new_spreadsheet", title: "New Sheet", menu: true, when: ws, run: (c) => c.newSpreadsheet() },
  { id: "new_presentation", title: "New Slides", menu: true, when: (c) => c.canCreatePresentation, run: (c) => c.newPresentation() },
  { id: "new_folder", title: "New Folder", shortcut: "⌘⇧N", menu: true, when: ws, run: (c) => c.newFolder() },
  { id: "daily_note", title: "Open Today’s Note", shortcut: "⌘⇧T", menu: true, when: ws, run: (c) => c.openDailyNote() },
  { id: "new_from_template", title: "New Note from Template…", menu: true, when: ws, run: (c) => c.togglePalette("templates") },
  { id: "close_note", title: "Close Note", shortcut: "⌘W", menu: true, when: note, run: (c) => c.closeNote() },
  { id: "save", title: "Save", shortcut: "⌘S", menu: true, when: note, run: (c) => c.saveNow() },
  { id: "pin_note", title: "Pin / Unpin Note", shortcut: "⌘⇧D", when: textNote, run: (c) => c.togglePin(c.currentPath!) },
  { id: "rename_note", title: "Rename Note…", when: textNote, run: (c) => c.startRename(c.currentPath!) },
  { id: "move_note", title: "Move Note To…", when: textNote, run: (c) => c.togglePalette("move") },
  { id: "duplicate_note", title: "Duplicate Note", when: textNote, run: (c) => c.duplicateEntry(c.currentPath!) },
  { id: "trash_note", title: "Move Note to Trash", when: textNote, run: (c) => c.trashEntry(c.currentPath!) },
  { id: "reveal_in_finder", title: "Reveal in Finder", when: textNote, run: (c) => c.revealInFinder(c.currentPath!) },
  { id: "open_in_kayet", title: "Open in kayet", when: (c) => textNote(c) && c.kayetInstalled, run: (c) => c.openInKayet(c.currentPath!) },
  { id: "copy_path", title: "Copy Path", when: textNote, run: (c) => c.copyPath(c.currentPath!) },
  { id: "undo_trash", title: "Undo Move to Trash", hidden: true, run: (c) => c.undoTrash() },

  // ── workspace, appearance, settings
  { id: "open_workspace", title: "Open Workspace…", shortcut: "⌘⇧O", menu: true, run: (c) => c.chooseWorkspace() },
  { id: "switch_theme", title: "Switch Theme…", run: (c) => c.togglePalette("theme") },
  { id: "switch_appearance", title: "Switch Appearance…", shortcut: "⌘⇧L", menu: true, when: (c) => !c.singleVariant, run: (c) => c.togglePalette("appearance") },
  { id: "settings", title: "Settings…", shortcut: "⌘,", menu: true, run: (c) => c.openSettings() },
  { id: "edit_config", title: "Edit Config as Text File", run: (c) => c.openConfigFile() },
  { id: "about", title: "About nodio", menu: true, run: (c) => c.openAbout() },
  { id: "check_for_updates", title: "Check for Updates…", menu: true, run: (c) => c.checkForUpdates() },
  { id: "git_sync", title: "Git: Sync (Commit, Pull & Push)…", when: (c) => c.hasWorkspace && !!c.git, run: (c) => c.syncGit() },
  { id: "git_discard", title: "Git: Discard All Changes…", when: (c) => c.hasWorkspace && !!c.git && c.git.dirty > 0, run: (c) => c.discardGit() },
  { id: "toggle_mcp", title: "Toggle MCP Server", run: (c) => c.toggleMcp() },
  { id: "start_transcription", title: "Start Transcription", when: (c) => c.canTranscribe && !c.recording, run: (c) => c.startTranscription() },
  { id: "stop_transcription", title: "Stop Transcription", when: (c) => c.capturing, run: (c) => c.stopTranscription() },
  { id: "install_cli", title: "Install Command Line Tool…", menu: true, when: (c) => !c.cliInstalled, run: (c) => c.installCli() },
  { id: "uninstall_cli", title: "Uninstall Command Line Tool…", menu: true, when: (c) => c.cliInstalled, run: (c) => c.uninstallCli() },

  // ── images & export
  { id: "clean_up_images", title: "Clean Up Unused Images…", when: ws, run: (c) => c.openImageCleanup() },
  { id: "download_remote_images", title: "Download Remote Images", when: prose, run: (c) => c.downloadRemoteImages() },
  { id: "export", title: "Export…", when: textNote, run: (c) => c.togglePalette("export") },
  { id: "export_html", title: "Export as HTML…", menu: true, when: textNote, run: (c) => c.exportHtml() },
  { id: "export_pdf", title: "Export as PDF…", menu: true, when: textNote, run: (c) => c.exportPdf() },
  { id: "export_csv", title: "Export Table as CSV…", menu: true, when: table, run: (c) => c.exportCsv() },

  // ── editing (the editor owns these keys)
  { id: "find", title: "Find", shortcut: "⌘F", menu: true, when: note, run: (c) => c.editorCommand("find") },
  { id: "replace", title: "Replace", shortcut: "⌘⌥F", menu: true, when: note, run: (c) => c.editorCommand("replace") },
  { id: "bold", title: "Bold", shortcut: "⌘B", editorKey: true, when: prose, run: (c) => c.editorCommand("bold") },
  { id: "italic", title: "Italic", shortcut: "⌘I", editorKey: true, when: prose, run: (c) => c.editorCommand("italic") },
  { id: "strike", title: "Strikethrough", shortcut: "⌘⇧X", editorKey: true, when: prose, run: (c) => c.editorCommand("strike") },
  { id: "highlight", title: "Highlight", shortcut: "⌘⇧M", editorKey: true, when: prose, run: (c) => c.editorCommand("highlight") },
  { id: "inline_code", title: "Inline Code", shortcut: "⌘⇧C", editorKey: true, when: prose, run: (c) => c.editorCommand("code") },
  { id: "toggle_task", title: "Toggle Task Checkbox", shortcut: "⌘L", editorKey: true, when: prose, run: (c) => c.editorCommand("toggle_task") },
  { id: "insert_image", title: "Insert Image…", menu: true, when: prose, run: (c) => c.insertImage() },
  { id: "insert_table", title: "Insert Table", shortcut: "⌘⌥T", menu: true, when: prose, run: (c) => c.editorCommand("insert_table") },
  { id: "insert_chart", title: "Insert Chart", menu: true, when: prose, run: (c) => c.editorCommand("insert_chart") },
  { id: "insert_emoji", title: "Insert Emoji…", menu: true, when: prose, run: (c) => c.editorCommand("insert_emoji") },

  // ── tables (cursor in a table)
  { id: "insert_row_above", title: "Insert Row Above", when: table, run: (c) => c.editorCommand("insert_row_above") },
  { id: "insert_row_below", title: "Insert Row Below", when: table, run: (c) => c.editorCommand("insert_row_below") },
  { id: "insert_column_left", title: "Insert Column Left", when: table, run: (c) => c.editorCommand("insert_column_left") },
  { id: "insert_column_right", title: "Insert Column Right", when: table, run: (c) => c.editorCommand("insert_column_right") },
  { id: "delete_row", title: "Delete Row", when: table, run: (c) => c.editorCommand("delete_row") },
  { id: "delete_column", title: "Delete Column", when: table, run: (c) => c.editorCommand("delete_column") },
  { id: "format_table", title: "Format Table", when: table, run: (c) => c.editorCommand("format_table") },
  { id: "sort_table", title: "Sort Table by Column…", when: table, run: (c) => c.togglePalette("sort_column") },
  { id: "toggle_summary_row", title: "Toggle Summary Row", when: table, run: (c) => c.tableActionAtCursor({ kind: "toggle_summary" }) },
  { id: "insert_table_chart", title: "Insert Chart for Table", when: (c) => table(c) && (!c.isSheetNote || c.sheetShown), run: (c) => (c.sheetShown ? c.editorCommand("insert_chart") : c.tableActionAtCursor({ kind: "insert_chart" })) },
  { id: "copy_table_csv", title: "Copy Table as CSV", when: table, run: (c) => c.copyTableAtCursor("csv") },
  { id: "copy_table_markdown", title: "Copy Table as Markdown", when: table, run: (c) => c.copyTableAtCursor("markdown") },

  // ── calculations on the selected cells of a spreadsheet (the Sheet menu)
  ...CALCULATIONS.filter((x) => x !== null).map(
    (x): Command => ({ id: `sheet_${x.id}`, title: `Calculate: ${x.label}`, menu: true, when: (c) => c.sheetShown, run: (c) => c.sheet?.calculate(x.id) }),
  ),
];

const byId = new Map(commands.map((c) => [c.id, c]));

export function getCommand(id: string): Command | undefined {
  return byId.get(id);
}

export function isAvailable(cmd: Command, ctx: App): boolean {
  return cmd.when ? cmd.when(ctx) : true;
}

/** Commands for the palette: available ones, recently used first when there's no query. */
export function paletteCommands(ctx: App, recent: string[] = []): Command[] {
  const list = commands.filter((c) => !c.hidden && isAvailable(c, ctx));
  if (recent.length === 0) return list;
  const rank = new Map(recent.map((id, i) => [id, i]));
  return [...list].sort((a, b) => (rank.get(a.id) ?? 1e9) - (rank.get(b.id) ?? 1e9));
}

/**
 * The command a keydown triggers, if any. With the native menu present (`nativeMenu`), keys of
 * menu commands are left to the menu so they don't fire twice; editor keys are never handled.
 */
export function commandForKey(e: KeyboardEvent, ctx: App, nativeMenu: boolean, isMac = true): Command | null {
  for (const c of commands) {
    if (!c.shortcut || c.editorKey) continue;
    if (nativeMenu && c.menu) continue;
    if (matchesShortcut(e, c.shortcut, isMac) && isAvailable(c, ctx)) return c;
  }
  return null;
}

/** Remembers a used command id, most recent first, at most 8. */
export function pushRecent(recent: string[], id: string): string[] {
  return [id, ...recent.filter((r) => r !== id)].slice(0, 8);
}

/** Ids the native menu sends (events.menu); each must be a registry id. */
export const MENU_IDS = [
  "about", "settings", "check_for_updates", "new_note", "new_spreadsheet", "new_presentation", "new_folder", "daily_note", "new_from_template", "open_workspace", "quick_open", "close_note", "save",
  "export_html", "export_pdf", "export_csv", "find", "replace", "toggle_sidebar", "toggle_note_panel", "toggle_preview", "read_mode",
  "focus_mode", "zen_mode", "toggle_presentation", "home", "library", "command_palette", "search", "zoom_in", "zoom_out", "zoom_reset",
  "switch_appearance", "insert_image", "insert_table", "insert_chart", "insert_emoji", "back", "forward", "go_to_heading",
  "sheet_sum", "sheet_average", "sheet_min", "sheet_max", "sheet_median", "sheet_product", "sheet_count", "sheet_counta",
  "sheet_share", "sheet_running", "sheet_change", "sheet_percent", "sheet_multiply", "sheet_round",
] as const;
