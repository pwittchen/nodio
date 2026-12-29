// CONTRACT between the app shell (ui/App.svelte, ui/components/**) and the editor / preview
// modules (ui/lib/editor/**, ui/lib/preview.ts). Both sides are written against this file.

import type { Config, FunctionInfo, FormulaResult, Patch, Rendered, TableAction } from "../api";

export type EditorConfig = Config["editor"] & {
  /** Notes autosave: when false, the editor still reports changes; the shell handles ⌘S. */
  autosave: boolean;
};

/** Callbacks the editor needs from the shell. */
export interface EditorHost {
  /** Buffer text changed (every transaction that changes the doc). */
  onChange(text: string): void;
  /** Cursor moved: 0-based line, and the index of the table the cursor is in (or null). */
  onCursor(line: number, table: number | null): void;
  /** Editor scrolled: 0-based source line at the top of the viewport (for scroll sync). */
  onScroll(topLine: number): void;
  /** Editor lost focus (the shell saves). */
  onBlur(): void;
  /** Save an image for the open note; returns the Markdown-relative path to insert. */
  importImage(source: { path: string } | { bytes: number[]; ext: string }): Promise<string>;
  /** Ask the shell to open the native image picker; resolves to an absolute path or null. */
  pickImage(): Promise<string | null>;
  /** Formula ghost value / autocomplete preview (debounce on the editor side). */
  evalFormula(text: string, table: number | null, row: number | null, formula: string): Promise<FormulaResult>;
  /** Re-align tables (on leaving a table / on save). */
  formatTables(text: string, skipLine: number | null): Promise<Patch[]>;
  /** Built-in formula functions for autocomplete (cached by the shell). */
  functions(): Promise<FunctionInfo[]>;
  /** Table ids + headers of the current note for autocomplete (from the last render). */
  tables(): Rendered["tables"];
  /** Notes `[[` link autocomplete offers (SPEC §4.2): workspace path and title. */
  linkTargets(): { path: string; title: string }[];
  /** Workspace path of the open note (links are relative to it); null: none / not a note. */
  notePath(): string | null;
  /** Open the command palette pre-filtered (e.g. slash menu "Image…" → pickImage instead). */
  notify(message: string): void;
}

/** Commands the shell can run on the editor (from the palette / menu). */
export type EditorCommand =
  | "bold"
  | "italic"
  | "strike"
  | "highlight"
  | "code"
  | "toggle_task"
  | "find"
  | "replace"
  | "insert_table"
  | "insert_chart"
  | "insert_image"
  | "insert_emoji"
  | "insert_row_above"
  | "insert_row_below"
  | "insert_column_left"
  | "insert_column_right"
  | "delete_row"
  | "delete_column"
  | "format_table"
  | "select_all";

export interface EditorHandle {
  /**
   * Show a note. Each path keeps its own EditorState (undo history, selection, scroll) for the
   * session: loading a path seen before restores that state — if `text` differs from the kept
   * state's doc (changed on disk), the doc is replaced as one undoable change.
   */
  load(path: string, text: string): void;
  /** Forget the kept state of a note (deleted / renamed: pass the old path). */
  forget(path: string): void;
  /** Re-key kept state after a rename / move. */
  rename(oldPath: string, newPath: string): void;
  getText(): string;
  /** Apply a patch from Rust as one undoable transaction (preview edits, table actions). */
  applyPatch(patch: Patch): void;
  /** Apply several patches (bottom-up order, as given) as one transaction. */
  applyPatches(patches: Patch[]): void;
  undo(): void;
  redo(): void;
  /** Replace the whole document as one undoable change (Reload from disk). */
  replaceAll(text: string): void;
  focus(): void;
  /** Place the cursor at a 0-based line (optionally select [from, to) UTF-16 columns), centered. */
  revealLine(line: number, from?: number, to?: number): void;
  /** Scroll so that 0-based `line` is at the top (scroll sync from the preview). */
  scrollToLine(line: number): void;
  /** 0-based line of the cursor. */
  cursorLine(): number;
  run(command: EditorCommand): void;
  /** Insert text at the cursor (e.g. image Markdown after a drop on the window). */
  insertAtCursor(text: string): void;
  setConfig(config: EditorConfig): void;
  /** Zen mode: dims every paragraph but the one with the cursor. */
  setZen(on: boolean): void;
  /** Placeholder cursor after "# " in a new note: put the cursor at the end of line 0. */
  /** 0-based line. */
  cursorToEndOfLine(line: number): void;
  destroy(): void;
}

/** ui/lib/editor/index.ts must export: */
export type CreateEditor = (parent: HTMLElement, host: EditorHost, config: EditorConfig) => EditorHandle;

// ───────────────────────────── preview ─────────────────────────────

export interface PreviewHost {
  /** A task checkbox was clicked (0-based source line). */
  onToggleTask(line: number): void;
  /** A table interaction (Σ, calculate, format, chart insert, checkbox cell…). */
  onTableAction(table: number, action: TableAction): void;
  /** Copy a table's computed values. */
  onCopyTable(table: number, as: "csv" | "markdown"): void;
  /** Group the table by a column header in the preview (null: ungroup). View state only. */
  onGroupTable(table: number, column: string | null): void;
  /** Whether table `table` of the open note is shown at the preview's full width (remembered). */
  isTableWide(table: number): boolean;
  /** The table was widened to the preview's full width or narrowed back. View state only. */
  onWideTable(table: number, wide: boolean): void;
  /** Whether chart `chart` (its position among the note's chart blocks) is shown at the
   *  preview's full width (remembered). */
  isChartWide(chart: number): boolean;
  /** The chart was widened to the preview's full width or narrowed back. View state only. */
  onWideChart(chart: number, wide: boolean): void;
  /** A link was clicked: relative note path (resolved, workspace-relative) or external URL. */
  onOpenNote(path: string): void;
  onOpenUrl(url: string): void;
  /** ⌥-click on a block: move the editor cursor to its source line. */
  onRevealLine(line: number): void;
  /** Source lines [from, to) of the open note's buffer (editing in the preview); null: none. */
  sourceLines(from: number, to: number): string[] | null;
  /** Number of lines in the open note's buffer (text added at its end); null: none. */
  lineCount(): number | null;
  /**
   * A block edited in the preview: replace lines [from, to), which read `expected` when the
   * edit started, with `lines` (one undoable change, saved).
   */
  onEditLines(from: number, to: number, expected: string[], lines: string[]): void;
  /**
   * A table cell edited in the preview: set cell `column` of the row on 0-based `line` (data
   * row `row` of its table, summary rows included), which read `expected`, to `value`.
   */
  onEditCell(line: number, row: number, column: number, expected: string, value: string): void;
  /** Preview scrolled by the user: 0-based source line at the top (scroll sync). */
  onScroll(topLine: number): void;
  notify(message: string): void;
}

export interface PreviewHandle {
  /** Replace the content with a new render, keeping scroll position and view-only state
   * (column sort / filter chips) for tables whose index + headers are unchanged. */
  update(rendered: Rendered, notePath: string): void;
  /** Clear view-only sort / filter state (note reopened). */
  reset(): void;
  /** Scroll so that the block of 0-based source `line` is at the top (scroll sync). */
  scrollToLine(line: number): void;
  setStrikeDone(strike: boolean): void;
  /** Clicking a block, chart, table cell… edits its Markdown source in place (`[ui] preview_editing`). */
  setEditable(editable: boolean): void;
  /** Clicking a link opens it (`[ui] clickable_links`); off: a link is text to click. */
  setClickableLinks(clickable: boolean): void;
  destroy(): void;
}

/** ui/lib/preview.ts must export: */
export type MountPreview = (container: HTMLElement, host: PreviewHost) => PreviewHandle;
