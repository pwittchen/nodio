// Typed wrappers around the Rust side (SPEC §11.3, §11.4).
//
// CONTRACT between the UI and the Tauri app (app/src/commands.rs). Field names mirror the Rust
// structs (snake_case). Paths are always relative to the workspace root, with `/` separators;
// "" is the root folder itself. Line numbers are 0-based unless stated otherwise.

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

// ───────────────────────────── configuration (SPEC §12) ─────────────────────────────

export type HomeScreen = "summary" | "last_note" | "library" | "note";
export type TemperatureUnit = "celsius" | "fahrenheit";
export type HomeWidget = "today" | "weather" | "daily" | "recent" | "pinned" | "tasks" | "stats" | "activity" | "folders" | "git";
export type Mode = "system" | "light" | "dark";

export interface Config {
  workspace: { path: string; recent: string[] };
  home: {
    screen: HomeScreen;
    note: string;
    widgets: HomeWidget[];
    beside: HomeWidget[];
    below: HomeWidget[];
    /** Weather widget temperatures. */
    temperature_unit: TemperatureUnit;
  };
  ui: {
    theme: string;
    mode: Mode;
    sidebar_visible: boolean;
    sidebar_width: number;
    /** The note panel on the right: outline, tasks, links, history, info (SPEC §5.14). */
    note_panel_visible: boolean;
    note_panel_width: number;
    preview_visible: boolean;
    /** Editor and preview side by side; off (default): one of the two at a time. */
    side_by_side: boolean;
    preview_editing: boolean;
    preview_split: number;
    library_view: "list" | "grid";
    strike_done_tasks: boolean;
    clickable_links: boolean;
    ui_font_size: number;
    /** The editor's text spans the pane instead of the readable column. */
    editor_full_width: boolean;
    /** The preview's text spans the pane instead of the readable column. */
    preview_full_width: boolean;
    /** The home summary spans the main area instead of its centered column. */
    home_full_width: boolean;
    /** The sidebar and the title bar are translucent; the note pane stays opaque. */
    transparency: boolean;
    /** Presentation mode: notes with `view: slides` shown slide by slide, slides divided by `---` (SPEC §8.10). */
    presentation: boolean;
    /** Slides are revealed step by step (block by block, list item by list item). */
    presentation_steps: boolean;
  };
  sidebar: { sort: "name" | "modified"; show_other_files: boolean };
  notes: {
    autosave: boolean;
    rename_from_title: boolean;
    /** Renaming / moving a note or folder rewrites the links to it (SPEC §4.2). */
    update_links: boolean;
    /** Folder of the daily notes, workspace-relative ("" = the root) (SPEC §4.8). */
    daily_folder: string;
    /** Folder of the note templates, workspace-relative (SPEC §4.8). */
    templates_folder: string;
  };
  editor: {
    font_family: string; // "mono" | "system" | a font name
    font_size: number;
    line_height: number;
    max_line_width: number;
    line_numbers: boolean;
    line_wrapping: boolean;
    spell_check: boolean;
    smart_markdown: boolean;
    table_autoformat: boolean;
    vim: boolean;
  };
  sheets: {
    decimal_separator: string;
    thousands_separator: string;
    currency: string;
    date_format: string;
    inline_formulas: boolean;
  };
  mcp: { enabled: boolean; access: "read" | "read_write"; port: number };
  /** Transcription of recordings (SPEC §4.9); `enabled` only while the model is downloaded. */
  transcription: {
    enabled: boolean;
    microphone: boolean;
    /** The sound of other apps: online meetings (Zoom, Google Meet, …). */
    system_audio: boolean;
    /** Where transcripts are saved, workspace-relative ("" = the root). */
    folder: string;
    /** A language code ("pl"); "" detects the language. */
    language: string;
  };
  /** `skipped_version`: a release Skip This Version hid from automatic checks (absent when none). */
  updates: { check_automatically: boolean; skipped_version?: string };
}

/** Per-workspace UI state, stored in ~/.nodio/workspaces/<hash>.toml. */
export interface WorkspaceState {
  pinned: string[];
  expanded: string[];
  last_note: string | null;
  history: string[];
  library_sort: "modified" | "created" | "title" | "words";
  library_desc: boolean;
  library_folder: string | null;
  library_tag: string | null;
  recent_commands: string[];
  /** Notes the user renamed by hand: never auto-renamed from their title again (SPEC §4.2). */
  user_named: string[];
  /** Preview-only table grouping (SPEC §8.6): note path → table id (or tableN) → column header. */
  table_groups: Record<string, Record<string, string>>;
  /** Tables shown at the preview's full width (SPEC §8.6): note path → table ids (or tableN). */
  wide_tables: Record<string, string[]>;
  /** Charts shown at the preview's full width: note path → `chartN` (position among its charts). */
  wide_charts: Record<string, string[]>;
  /** Column widths of the spreadsheet view (SPEC §8.11): note path → table id (or tableN) → px, 0 = automatic. */
  sheet_columns: Record<string, Record<string, number[]>>;
}

/** `nodio open [note | folder]` from the command line (SPEC §4.7). */
export interface CliOpen {
  workspace: string | null; // absolute folder
  note: string | null; // relative to `workspace`
}

export interface WorkspaceInfo {
  path: string; // absolute
  name: string; // folder name
}

export interface Startup {
  config: Config;
  /** null → show the welcome sheet. */
  workspace: WorkspaceInfo | null;
  /** Set when the persisted workspace folder no longer exists (absolute path). */
  missing_workspace: string | null;
  state: WorkspaceState;
  /** Absolute path of ~/.nodio/config.toml (for "Edit as Text File"). */
  config_path: string;
  version: string;
  /** Absolute path of the default workspace, ~/.nodio/workspace (may not exist yet). */
  default_workspace: string;
}

// ───────────────────────────── tree & notes ─────────────────────────────

export interface TreeNode {
  name: string; // file / folder name
  path: string; // relative
  kind: "folder" | "note" | "other";
  /** Note title (SPEC §4.2); folder / file name for others. */
  title: string;
  modified: number; // unix ms
  children: TreeNode[]; // folders only, already sorted per config
}

export interface NoteMeta {
  path: string;
  title: string;
  folder: string; // relative folder path, "" for root
  tags: string[];
  modified: number; // unix ms
  created: number; // unix ms
  words: number;
  excerpt: string; // first ~140 chars of body text
  first_image: string | null; // nodio-img:// URL usable as <img src>
  tasks_open: number;
  tasks_done: number;
}

// ───────────────────────────── rendering (SPEC §8) ─────────────────────────────

export interface Heading {
  level: number;
  text: string;
  line: number;
}

/** A dropdown option; `color` is one of OPTION_COLORS (theme token `tag-<color>`), null = by position. */
export interface ColumnOption {
  name: string;
  color: string | null;
}

/** Named option colors, in the order the menu offers them (OPTION_COLORS in tables.rs). */
export const OPTION_COLORS = ["gray", "brown", "orange", "yellow", "green", "blue", "purple", "pink", "red"] as const;

export interface TableInfo {
  index: number; // 0-based order in the note
  id: string; // resolved id (directive id or tableN)
  /** First line of the table (header row) and the line after its last row. */
  start_line: number;
  end_line: number;
  /** Line of the `<!-- nodio:table … -->` directive, if present. */
  directive_line: number | null;
  headers: string[];
  /** Per column: "number" when most data cells are numeric, else "text". */
  kinds: ("number" | "text")[];
  has_summary: boolean;
  /** Per column: its dropdown options (directive `options`), null for a plain column. */
  options: (ColumnOption[] | null)[];
}

export interface Rendered {
  /** Sanitized HTML. Blocks carry data-line (0-based source line). See "preview DOM" below. */
  html: string;
  title: string;
  headings: Heading[];
  tables: TableInfo[];
  words: number;
  /** True when the note is over ~5MB and was rendered as plain text (SPEC §6). */
  large: boolean;
  /** Notes linking to this one, by title (SPEC §4.2). */
  backlinks: Backlink[];
  /** Existing notes this one links to, by title. */
  links: LinkedNote[];
  /** The note's task list items, in source order (empty for a large note). */
  tasks: NoteTask[];
}

export interface LinkedNote {
  path: string;
  title: string;
}

export interface NoteTask {
  line: number; // 0-based
  text: string; // without the "- [ ] " marker
  checked: boolean;
}

/** A commit that changed a note (note panel, SPEC §5.14). */
export interface NoteCommit {
  hash: string;
  time: number; // unix ms
  author: string;
  subject: string;
  /** Where the note was in that commit. */
  path: string;
}

/** A note linking to the open one, with its first linking line (0-based) and that line's text. */
export interface Backlink {
  path: string;
  title: string;
  line: number;
  context: string;
}

/** A note made by `dailyNote` / `createFromTemplate`; `created` is false for an existing daily note. */
export interface CreatedNote {
  path: string;
  created: boolean;
}

/*
 * Preview DOM produced by render_note (the HTML the preview injects):
 *  - Every block element (p, h1–h6, li, blockquote, pre, table, hr, .nodio-chart-block,
 *    .callout) has data-line="<0-based source line>".
 *  - Task items: <li class="task" data-line="N"><input type="checkbox" class="task-box"
 *    data-line="N" [checked]> …</li>; checked items also have class "done".
 *  - Tables: <div class="nodio-table" data-table="<index>" data-line="N"><table>…</table></div>.
 *    <th data-col="<i>">, <td data-row="<r>" data-col="<c>">; summary rows <tr class="summary">;
 *    formula cells <td class="formula" title="=SUM([Amount])">value</td>; errors
 *    <span class="sheet-error" title="explanation">#REF!</span>; checkbox cells
 *    <input type="checkbox" class="cell-box" data-table data-row data-col [checked]>;
 *    progress bars <span class="cell-bar" data-value="0.42"><span class="cell-bar-fill"
 *    style="width:42%"></span></span><span class="cell-bar-label">42%</span>;
 *    sparklines inline <svg class="nodio-spark">; numeric cells have class "num" (right-aligned);
 *    data cells of dropdown columns <td class="select"> holding <span class="nodio-tag tag-N">
 *    (N = option position % 8 + 1, "tag-<color>" for an option with a color, "tag-none" for a
 *    value that isn't an option) or nothing.
 *  - Charts: <div class="nodio-chart-block" data-line="N" data-chart="<k>"><svg class="nodio-chart">…
 *    with marks carrying data-tip; invalid → <div class="nodio-chart-error" data-line="N">message</div>.
 *  - Inline formulas: <span class="inline-formula" title="=…">value</span>.
 *  - Links: <a href="…" data-href="…">; relative .md links have data-note="<relative path>".
 *  - Images: <img src="nodio-img://localhost/<relative path>">.
 *  - Callouts: <div class="callout callout-note|tip|important|warning|caution"><p class="callout-title">Note</p>…</div>.
 */

/**
 * A text edit for the open buffer: replace lines [from_line, to_line) (0-based, to_line
 * exclusive) with `lines`. from_line == to_line inserts before line from_line (or appends at
 * the end of the document when from_line == number of lines). `lines: []` deletes.
 */
export interface Patch {
  from_line: number;
  to_line: number;
  lines: string[];
}

export type CalcFunc = "none" | "sum" | "avg" | "min" | "max" | "count" | "counta" | "median" | "checked" | "progress";

export type TableAction =
  | { kind: "toggle_summary" }
  | { kind: "calculate"; column: number; func: CalcFunc }
  | { kind: "format"; column: number; pattern: string | null }
  | { kind: "insert_chart" }
  | { kind: "sort"; column: number; desc: boolean }
  | { kind: "format_table" }
  | { kind: "insert_row"; row: number; below: boolean } // row: 0-based data row
  | { kind: "delete_row"; row: number }
  | { kind: "insert_column"; column: number; right: boolean }
  | { kind: "delete_column"; column: number }
  | { kind: "toggle_cell"; row: number; column: number } // checkbox cell [ ] ↔ [x]
  // Dropdown column: options, [] = seeded from the column's values, null = plain column again.
  | { kind: "column_options"; column: number; options: string[] | null } // each "name" or "name=color"
  | { kind: "option_color"; column: number; option: string; color: string | null }
  // Dropdown cell set to `value` ("" clears); a new value is added to the column's options.
  | { kind: "select_option"; row: number; column: number; value: string };

export interface FormulaResult {
  display: string;
  error: string | null; // error explanation when the result is an error
}

export interface FunctionInfo {
  name: string;
  signature: string;
  help: string;
}

// ───────────────────────────── search, home, library ─────────────────────────────

export interface SearchHit {
  line: number;
  text: string; // the line (trimmed to ~200 chars around the match)
  ranges: [number, number][]; // UTF-16 offsets into text
}

export interface SearchResult {
  path: string;
  title: string;
  folder: string;
  hits: SearchHit[]; // up to 3
}

export interface TaskItem {
  path: string;
  title: string; // note title
  line: number;
  text: string; // task text without the "- [ ] " marker
  checked: boolean;
  modified: number;
}

export interface ActivityDay {
  date: string; // YYYY-MM-DD
  count: number;
  notes: string[]; // paths
}

/** Current weather (°C) and today's range; `code` is a WMO weather interpretation code. */
export interface Weather {
  city: string;
  temperature: number;
  high: number;
  low: number;
  code: number;
  is_day: boolean;
}

export interface HomeData {
  name: string;
  notes: number;
  folders: number;
  words: number;
  images: number;
  tables: number;
  charts: number;
  reading_minutes: number;
  recent: NoteMeta[]; // 8
  pinned: NoteMeta[];
  tasks_open: number;
  tasks_done: number;
  tasks: TaskItem[]; // up to 10 open, newest notes first
  activity: ActivityDay[]; // 16 weeks = 112 days, oldest first, ending today
  folders_chart: { name: string; count: number }[];
  git: GitInfo | null;
  daily: DailyInfo;
}

/** The Daily Note widget: today's daily note (SPEC §4.8), when it exists, and the one before it. */
export interface DailyInfo {
  date: string; // today, YYYY-MM-DD
  note: NoteMeta | null;
  tasks: TaskItem[]; // the note's tasks, open first
  previous: NoteMeta | null;
}

/** A file's git status in the tree (as in kayet): added / untracked, modified (staged or not,
 *  renamed), deleted, conflicted, ignored. */
export type GitFileStatus = "added" | "modified" | "deleted" | "conflict" | "ignored";

/** Git status by workspace-relative path: changed files and the folders holding them
 *  (`paths`), and folders whose whole contents share a status — untracked or ignored (`trees`). */
export interface GitFiles {
  paths: Record<string, GitFileStatus>;
  trees: Record<string, GitFileStatus>;
}

export interface GitInfo {
  root: string;
  branch: string | null; // null when detached
  head_short: string | null;
  remote_url: string | null;
  is_github: boolean;
  github_url: string | null; // https URL of the repo / branch page
  dirty: number; // changed files count
  ahead: number;
  behind: number;
  upstream: string | null; // e.g. "origin/main": Git Sync pulls from it
  last_commit: { subject: string; time: number } | null; // unix ms
}

/** A change Git Sync commits (SPEC §4.5); `path` is workspace-relative. */
export interface GitChange {
  kind: "added" | "modified" | "deleted" | "renamed";
  path: string;
  from: string | null; // old path of a rename
}

/** What Git Sync would do: the changes, the proposed message and where it pushes. */
export interface GitSyncPlan {
  changes: GitChange[];
  message: string;
  branch: string | null;
  push_to: string | null; // e.g. "origin/main"; null: no remote
  ahead: number; // commits already waiting to be pushed
  pull_from: string | null; // the upstream the sync pulls from first; null: none
  conflicts: string[];
}

export interface GitSyncResult {
  commit: string | null; // short hash; null: nothing was committed, only pushed
  message: string;
  pushed_to: string | null;
  push_error: string | null;
  pulled: number; // commits brought in from the upstream
  pull_error: string | null; // the pull failed: nothing was pushed, the commit is kept
}

export interface UnusedImage {
  path: string; // relative
  url: string; // nodio-img:// URL
  size: number;
}

export interface Theme {
  name: string;
  light: Record<string, string> | null;
  dark: Record<string, string> | null;
}

export interface McpStatus {
  enabled: boolean;
  running: boolean;
  url: string | null; // http://127.0.0.1:<port>/mcp
  port: number | null;
  clients: number;
  token: string | null;
  access: "read" | "read_write";
  error: string | null;
}

/** A recording being transcribed (`transcribe://status`). */
export interface TranscriptionStatus {
  /** `finishing`: stopped, the rest of the audio is being transcribed. */
  state: "idle" | "recording" | "finishing";
  /** Unix ms. */
  started_at: number | null;
  /** Length of the recording (ms) when the status was sent; fixed once it stops. */
  elapsed_ms: number;
  sources: ("microphone" | "system audio")[];
  /** Seconds of audio not transcribed yet. */
  pending_secs: number;
}

/** Microphone access as macOS reports it; system audio has no readable status. */
export type Access = "granted" | "denied" | "undetermined";
export interface TranscriptionPermissions {
  microphone: Access;
  /** False for a bare binary started from a terminal (`tauri dev`): macOS can't grant it access. */
  bundled: boolean;
}

/** The speech model (Settings → Transcription; `transcribe://model`). */
export interface TranscriptionModel {
  name: string;
  state: "absent" | "downloading" | "ready";
  /** Bytes of the whole download. */
  size: number;
  downloaded: number;
  /** Why the last download failed. */
  error: string | null;
  /** ~/.nodio/models/… */
  path: string;
}

// ───────────────────────────── commands ─────────────────────────────

export const api = {
  startup: () => invoke<Startup>("startup"),
  getConfig: () => invoke<Config>("get_config"),
  setConfig: (config: Config) => invoke<Config>("set_config", { config }),
  setState: (state: WorkspaceState) => invoke<void>("set_state", { state }),

  /** Switch workspace (absolute path). Returns the new info + its state. */
  openWorkspace: (path: string) => invoke<{ info: WorkspaceInfo; state: WorkspaceState }>("open_workspace", { path }),
  /** Creates ~/.nodio/workspace with Welcome.md and opens it. */
  /** Forgets a workspace that isn't open (recent list, state, cache); its folder stays on disk. */
  removeWorkspace: (path: string) => invoke<Config>("remove_workspace", { path }),
  createDefaultWorkspace: () => invoke<{ info: WorkspaceInfo; state: WorkspaceState }>("create_default_workspace"),

  listTree: () => invoke<TreeNode>("list_tree"),
  listNotes: () => invoke<NoteMeta[]>("list_notes"),
  listFolders: () => invoke<string[]>("list_folders"),
  readNote: (path: string) => invoke<string>("read_note", { path }),
  writeNote: (path: string, text: string) => invoke<void>("write_note", { path, text }),
  /** Creates Untitled.md (Untitled 2.md …) in dir; returns its path. Content is "# ". */
  createNote: (dir: string) => invoke<string>("create_note", { dir }),
  /** Creates Spreadsheet.md (Spreadsheet_2.md …) in dir: an empty table with `view: spreadsheet`. */
  createSpreadsheet: (dir: string) => invoke<string>("create_spreadsheet", { dir }),
  /** Creates Slides.md (Slides_2.md …) in dir: an empty title slide with `view: slides`. */
  createPresentation: (dir: string) => invoke<string>("create_presentation", { dir }),
  /** Create a note with a given title (quick open "Create note …"). */
  createNoteTitled: (dir: string, title: string) => invoke<string>("create_note_titled", { dir, title }),
  /** Today's daily note, created from the Daily template when missing (SPEC §4.8). */
  dailyNote: (date: string, time: string) => invoke<CreatedNote>("daily_note", { date, time }),
  /** A new note in `dir` from a template note, placeholders filled in (SPEC §4.8). */
  createFromTemplate: (dir: string, template: string, date: string, time: string) =>
    invoke<CreatedNote>("create_from_template", { dir, template, date, time }),
  createFolder: (dir: string, name: string) => invoke<string>("create_folder", { dir, name }),
  /** Rename a note / folder; for notes `name` is without extension. Returns the new path. */
  rename: (path: string, name: string) => invoke<string>("rename", { path, name }),
  /** Writes the note and renames it after its title (slug rules, SPEC §4.2) when it is
   *  `Untitled…` or its file name follows the title of `previous`; returns the new path or null. */
  renameFromTitle: (path: string, text: string, previous?: string) =>
    invoke<string | null>("rename_from_title", { path, text, previous: previous ?? null }),
  /** Move a note (images follow, paths rewritten) or folder into destDir; returns the new path. */
  moveEntry: (path: string, destDir: string) => invoke<string>("move_entry", { path, destDir }),
  duplicate: (path: string) => invoke<string>("duplicate", { path }),
  /** Number of notes inside a folder (for the delete confirmation). */
  countNotes: (path: string) => invoke<number>("count_notes", { path }),
  /** Number of images only this note references (delete dialog). */
  exclusiveImages: (path: string) => invoke<number>("exclusive_images", { path }),
  trash: (path: string, withImages: boolean) => invoke<void>("trash", { path, withImages }),
  /** Restore the last trashed entry ("Moved to Trash — Undo"). */
  undoTrash: () => invoke<void>("undo_trash"),
  /** Import an image for a note, from an absolute file path or raw bytes (+ extension, e.g. "png"). Returns the Markdown-relative path, e.g. ".img/lisbon-20261202-101500.png". */
  importImage: (note: string, source: { path: string } | { bytes: number[]; ext: string }) =>
    invoke<string>("import_image", { note, source }),
  /** Copy dropped Finder files into a folder (.md copied, images into .img/). Returns created note paths. */
  importFiles: (dir: string, paths: string[]) => invoke<string[]>("import_files", { dir, paths }),
  unusedImages: () => invoke<UnusedImage[]>("unused_images"),
  trashImages: (paths: string[]) => invoke<void>("trash_images", { paths }),
  downloadRemoteImages: (path: string, text: string) => invoke<Patch | null>("download_remote_images", { path, text }),

  /** `groups`: preview-only grouping of the note's tables, `[table id, column header]` pairs. */
  renderNote: (text: string, path: string, groups: [string, string][] = []) => invoke<Rendered>("render_note", { text, path, groups }),
  toggleTask: (text: string, line: number) => invoke<Patch | null>("toggle_task", { text, line }),
  toggleTaskOnDisk: (path: string, line: number, expected: string) =>
    invoke<void>("toggle_task_on_disk", { path, line, expected }),
  tableAction: (text: string, table: number, action: TableAction) =>
    invoke<Patch | null>("table_action", { text, table, action }),
  /** Re-align every table the cursor is not in (on save / leaving a table). Returns patches bottom-up. */
  formatTables: (text: string, skipLine: number | null) => invoke<Patch[]>("format_tables", { text, skipLine }),
  /** Evaluate a formula in a table's scope (editor ghost value). table/row null = note scope. */
  evalFormula: (text: string, table: number | null, row: number | null, formula: string) =>
    invoke<FormulaResult>("eval_formula", { text, table, row, formula }),
  functions: () => invoke<FunctionInfo[]>("functions"),
  /** Computed values of a table as CSV / Markdown (values baked in). */
  tableCsv: (text: string, table: number) => invoke<string>("table_csv", { text, table }),
  tableMarkdown: (text: string, table: number) => invoke<string>("table_markdown", { text, table }),

  search: (query: string, openPath: string | null, openText: string | null) =>
    invoke<SearchResult[]>("search", { query, openPath, openText }),
  homeData: () => invoke<HomeData>("home_data"),
  /** Current weather at the Mac's approximate (IP) location, for the Weather widget. */
  weather: () => invoke<Weather>("weather"),
  listTasks: (status: "open" | "done" | "all") => invoke<TaskItem[]>("list_tasks", { status }),
  gitStatus: () => invoke<GitInfo | null>("git_status"),
  /** Per-file git status for the tree colors (`null`: not in a repository). */
  gitFiles: () => invoke<GitFiles | null>("git_files"),
  /** The latest commits (at most 50) that changed a note, newest first, followed through renames. */
  noteHistory: (path: string) => invoke<NoteCommit[]>("note_history", { path }),
  /** A note's text as of a commit (`path` and `hash` of a NoteCommit). */
  noteVersion: (path: string, hash: string) => invoke<string>("note_version", { path, hash }),
  /** What Git Sync would commit and push (read-only). */
  gitSyncPlan: () => invoke<GitSyncPlan>("git_sync_plan"),
  /** Commits the workspace's changes with `message` and pushes. */
  gitSync: (message: string) => invoke<GitSyncResult>("git_sync", { message }),
  /** Discards every uncommitted change of the repository (`git reset --hard`), once confirmed. */
  gitDiscard: () => invoke<void>("git_discard"),

  listThemes: () => invoke<string[]>("list_themes"),
  getTheme: (name: string) => invoke<Theme>("get_theme", { name }),

  /** Export: dest is an absolute path chosen with the save dialog. */
  exportHtml: (text: string, path: string, dest: string) => invoke<void>("export_html", { text, path, dest }),
  /** Self-contained export HTML (light theme), used for printing to PDF from the web view. */
  exportHtmlString: (text: string, path: string) => invoke<string>("export_html_string", { text, path }),
  /** Print the given HTML through the web view's print operation (PDF). */
  printHtml: (html: string) => invoke<void>("print_html", { html }),
  exportCsv: (text: string, table: number, dest: string) => invoke<void>("export_csv", { text, table, dest }),

  /** Shows / hides the native traffic lights (zen mode). */
  setTrafficLights: (visible: boolean) => invoke<void>("set_traffic_lights", { visible }),
  revealInFinder: (path: string) => invoke<void>("reveal_in_finder", { path }),
  /** Open a relative path (e.g. a non-note file) in its default macOS app. */
  openWithDefaultApp: (path: string) => invoke<void>("open_with_default_app", { path }),
  /** Whether the kayet text editor is installed on this Mac. */
  kayetInstalled: () => invoke<boolean>("kayet_installed"),
  openInKayet: (path: string) => invoke<void>("open_in_kayet", { path }),
  openUrl: (url: string) => invoke<void>("open_url", { url }),
  absolutePath: (path: string) => invoke<string>("absolute_path", { path }),
  /** Read / write ~/.nodio/config.toml as text (Settings → Edit as Text File). */
  readConfigText: () => invoke<string>("read_config_text"),
  writeConfigText: (text: string) => invoke<Config>("write_config_text", { text }),

  mcpSetEnabled: (enabled: boolean) => invoke<McpStatus>("mcp_set_enabled", { enabled }),
  mcpStatus: () => invoke<McpStatus>("mcp_status"),
  mcpRegenerateToken: () => invoke<McpStatus>("mcp_regenerate_token"),
  mcpClientConfig: (kind: "claude_code" | "claude_desktop" | "http") => invoke<string>("mcp_client_config", { kind }),

  transcriptionStatus: () => invoke<TranscriptionStatus>("transcription_status"),
  /** Starts recording (fails when transcription is off, the model is missing or no source opens). */
  transcriptionStart: () => invoke<TranscriptionStatus>("transcription_start"),
  /** Stops recording; the transcript note follows as `transcribe://done`. */
  transcriptionStop: () => invoke<TranscriptionStatus>("transcription_stop"),
  transcriptionModel: () => invoke<TranscriptionModel>("transcription_model"),
  /** Starts the download in the background; progress comes as `transcribe://model`. */
  transcriptionDownloadModel: () => invoke<TranscriptionModel>("transcription_download_model"),
  transcriptionCancelDownload: () => invoke<void>("transcription_cancel_download"),
  /** Deletes the model and turns transcription off. */
  transcriptionRemoveModel: () => invoke<TranscriptionModel>("transcription_remove_model"),
  /** Brings nodio's window to the front (from the floating recorder). */
  showMainWindow: () => invoke<void>("show_main_window"),
  openPrivacySettings: (pane: "microphone" | "system_audio") => invoke<void>("open_privacy_settings", { pane }),
  transcriptionPermissions: () => invoke<TranscriptionPermissions>("transcription_permissions"),
  /** Shows the macOS access prompt (first time) and resolves once it is answered. */
  transcriptionRequestPermission: (source: "microphone" | "system_audio") =>
    invoke<TranscriptionPermissions>("transcription_request_permission", { source }),

  /** Looks for a newer release on GitHub (SPEC §5.12). */
  checkForUpdates: () => invoke<UpdateChecked>("check_for_updates"),
  /** Installs the release the last check found; `download`: nodio can't replace itself, open its page. */
  installUpdate: () => invoke<"installed" | "cancelled" | "download">("install_update"),
  /** Restarts into the update just installed. */
  restartApp: () => invoke<void>("restart_app"),
  hideWindow: () => invoke<void>("hide_window"),
  /** What `nodio open` asked for and the UI hasn't handled yet (SPEC §4.7). */
  cliPending: () => invoke<CliOpen | null>("cli_pending"),
  /** Whether /usr/local/bin/nodio links to this app (Settings → Terminal, menu, palette). */
  cliStatus: () => invoke<boolean>("cli_status"),
  /** Links /usr/local/bin/nodio to the app binary (asks for a password when needed). */
  installCli: () => invoke<CliOutcome>("install_cli"),
  /** Removes /usr/local/bin/nodio, only when it's this app's link. */
  uninstallCli: () => invoke<CliOutcome>("uninstall_cli"),
};

// ───────────────────────────── events (Rust → UI) ─────────────────────────────

export interface FsChanged {
  /** Relative paths that changed (created / modified / removed). */
  paths: string[];
  /** True when folders / files were added, removed or renamed (tree must be reloaded). */
  structure: boolean;
}

export interface Notice {
  message: string;
  kind: "info" | "error";
  /** Optional action button: the UI runs the palette command with this id (e.g. "undo_trash"). */
  action: { label: string; command: string } | null;
}

/** What became of Install / Uninstall Command Line Tool…. */
export type CliOutcome = "installed" | "alreadyInstalled" | "uninstalled" | "notInstalled" | "cancelled";

/** What an update check found (also emitted as `update://checked` by background checks). */
export type UpdateChecked =
  | { kind: "available"; version: string; current: string; page: string }
  | { kind: "up-to-date"; current: string };

/** An MCP client changed a note (SPEC §4.6 "Visibility"). */
export interface McpWrite {
  client: string;
  path: string;
  title: string;
  /** Text before the write, for Undo. */
  previous: string | null;
}

export const events = {
  fsChanged: (cb: (e: FsChanged) => void): Promise<UnlistenFn> => listen<FsChanged>("fs://changed", (e) => cb(e.payload)),
  indexUpdated: (cb: () => void): Promise<UnlistenFn> => listen("index://updated", () => cb()),
  gitChanged: (cb: (g: GitInfo | null) => void): Promise<UnlistenFn> => listen<GitInfo | null>("git://changed", (e) => cb(e.payload)),
  notice: (cb: (n: Notice) => void): Promise<UnlistenFn> => listen<Notice>("notice", (e) => cb(e.payload)),
  mcpStatus: (cb: (s: McpStatus) => void): Promise<UnlistenFn> => listen<McpStatus>("mcp://status", (e) => cb(e.payload)),
  mcpWrite: (cb: (w: McpWrite) => void): Promise<UnlistenFn> => listen<McpWrite>("mcp://write", (e) => cb(e.payload)),
  transcribeStatus: (cb: (s: TranscriptionStatus) => void): Promise<UnlistenFn> =>
    listen<TranscriptionStatus>("transcribe://status", (e) => cb(e.payload)),
  transcribeModel: (cb: (m: TranscriptionModel) => void): Promise<UnlistenFn> =>
    listen<TranscriptionModel>("transcribe://model", (e) => cb(e.payload)),
  /** A recording's transcript was saved as a new note. */
  transcribeDone: (cb: (d: { path: string }) => void): Promise<UnlistenFn> =>
    listen<{ path: string }>("transcribe://done", (e) => cb(e.payload)),
  /** Native menu bar item chosen: id is a palette command id (see ui/lib/commands.ts). */
  menu: (cb: (id: string) => void): Promise<UnlistenFn> => listen<string>("menu", (e) => cb(e.payload)),
  /** A background check found a newer release that wasn't skipped. */
  updateAvailable: (cb: (u: UpdateChecked) => void): Promise<UnlistenFn> => listen<UpdateChecked>("update://checked", (e) => cb(e.payload)),
  /** `nodio open` sent a request: fetch it with `api.cliPending()`. */
  cliOpen: (cb: () => void): Promise<UnlistenFn> => listen("cli://open", () => cb()),
  /** The nodio command was installed or removed (here or in a terminal). */
  cliChanged: (cb: (installed: boolean) => void): Promise<UnlistenFn> => listen<boolean>("cli://changed", (e) => cb(e.payload)),
  /** Files dropped from Finder onto the window (absolute paths, window position in CSS px). */
  fileDrop: (cb: (d: { paths: string[]; x: number; y: number }) => void): Promise<UnlistenFn> =>
    listen<{ paths: string[]; position: { x: number; y: number } }>("tauri://drag-drop", (e) =>
      cb({ paths: e.payload.paths, x: e.payload.position.x, y: e.payload.position.y }),
    ),
};

/** URL for an image inside the workspace (relative path). */
export const imageUrl = (rel: string): string =>
  "nodio-img://localhost/" + rel.split("/").map(encodeURIComponent).join("/");
