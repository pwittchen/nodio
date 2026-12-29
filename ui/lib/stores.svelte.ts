// App-wide state and actions. Components read from `app`; Rust events (wired in init) keep it
// fresh. Every command of the registry (lib/commands.ts) is a method here.

import { tick } from "svelte";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import {
  api,
  events,
  type CliOpen,
  type Config,
  type FsChanged,
  type GitFileStatus,
  type GitFiles,
  type GitInfo,
  type HomeData,
  type HomeScreen,
  type McpStatus,
  type McpWrite,
  type Mode,
  type NoteCommit,
  type NoteMeta,
  type NoteTask,
  type Notice,
  type Patch,
  type Rendered,
  type TableAction,
  type TaskItem,
  type Theme,
  type TranscriptionModel,
  type TranscriptionStatus,
  type TreeNode,
  type UpdateChecked,
  type WorkspaceInfo,
  type WorkspaceState,
  type FunctionInfo,
} from "./api";
import type { EditorCommand, EditorConfig, EditorHandle, EditorHost, PreviewHandle, PreviewHost } from "./editor/types";
import { commandForKey, getCommand, isAvailable, pushRecent } from "./commands";
import {
  BUILTIN_THEME,
  applyColors,
  builtinTheme,
  onlyVariant,
  resolveColors,
  resolveVariant,
  systemPrefersDark,
  type Variant,
} from "./theme";
import {
  baseName,
  debounce,
  errorMessage,
  folderOf,
  gitStatusOf,
  isImagePath,
  isInside,
  isoDate,
  isUntitled,
  naturalCompare,
  remapPath,
  samePath,
  stem,
  stemTitle,
  tildePath,
  withTitle,
} from "./util";
import { buildPalette, type PaletteKind, type PaletteSource } from "./palettes";
import { columnAlign, setCellText } from "./editor/table";
import { isPresentation } from "./presentation";
import { MAX_CELLS, isSpreadsheet, linePatch, withSpreadsheet, type Calculation } from "./sheet";

/** Pseudo-path of ~/.nodio/config.toml opened in the editor (Settings → Edit as Text File). */
export const CONFIG_PATH = "::config";

export type HomeKind = "summary" | "library";
export type SettingsTab = "general" | "appearance" | "editor" | "sheets" | "integrations" | "transcription" | "terminal";

const IDLE_RECORDING: TranscriptionStatus = { state: "idle", started_at: null, elapsed_ms: 0, sources: [], pending_secs: 0 };

export interface ToastAction {
  label: string;
  command?: string;
  run?: () => void | Promise<void>;
}
export interface ToastItem {
  id: number;
  message: string;
  kind: "info" | "error";
  action: ToastAction | null;
}

export interface DialogButton {
  id: string;
  label: string;
  primary?: boolean;
  destructive?: boolean;
}
export interface DialogRequest {
  title: string;
  message?: string;
  buttons: DialogButton[];
  checkbox?: { label: string; checked: boolean };
  /** Preformatted text shown below the message (e.g. a commit message). */
  detail?: string;
  /** An editable text field, multi-line with `rows`; its text comes back as `value`. */
  input?: { value: string; label?: string; rows?: number; /** One line: focused at once, ↩ confirms. */ line?: boolean };
  resolve(result: DialogResult): void;
}
export interface DialogResult {
  button: string | null;
  checked: boolean;
  value?: string;
}

export interface MenuItem {
  label?: string;
  shortcut?: string;
  run?: () => void;
  separator?: boolean;
  destructive?: boolean;
  disabled?: boolean;
  checked?: boolean;
  muted?: boolean;
  /** Shows the label as a dropdown tag of this tone (`tag-…`). */
  tag?: string;
  /** A color swatch of this tone before the label. */
  swatch?: string;
}
export interface MenuRequest {
  x: number;
  y: number;
  items: MenuItem[];
  /** Align the menu's right edge at x (menus under right-side icons). */
  alignRight?: boolean;
  /** Open upwards from y (menus in the sidebar footer). */
  above?: boolean;
}

export function defaultConfig(): Config {
  return {
    workspace: { path: "", recent: [] },
    home: { screen: "summary", note: "", widgets: ["recent", "tasks", "stats", "activity"], beside: [], below: [], temperature_unit: "celsius" },
    ui: {
      theme: "nodio",
      mode: "system",
      sidebar_visible: true,
      sidebar_width: 248,
      note_panel_visible: false,
      note_panel_width: 240,
      preview_visible: true,
      side_by_side: false,
      preview_editing: true,
      preview_split: 0.5,
      library_view: "list",
      strike_done_tasks: true,
      clickable_links: true,
      ui_font_size: 13,
      editor_full_width: false,
      preview_full_width: false,
      home_full_width: false,
      transparency: false,
      presentation: true,
      presentation_steps: true,
    },
    sidebar: { sort: "name", show_other_files: false },
    notes: { autosave: true, rename_from_title: true, update_links: true, daily_folder: "Daily", templates_folder: "Templates" },
    editor: {
      font_family: "mono",
      font_size: 15,
      line_height: 1.6,
      max_line_width: 72,
      line_numbers: false,
      line_wrapping: true,
      spell_check: true,
      smart_markdown: true,
      table_autoformat: true,
      vim: false,
    },
    sheets: { decimal_separator: ".", thousands_separator: ",", currency: "", date_format: "YYYY-MM-DD", inline_formulas: true },
    mcp: { enabled: false, access: "read", port: 7339 },
    transcription: { enabled: false, microphone: true, system_audio: true, folder: "Recordings", language: "" },
    updates: { check_automatically: true },
  };
}

export function defaultState(): WorkspaceState {
  return {
    pinned: [],
    expanded: [],
    last_note: null,
    history: [],
    library_sort: "modified",
    library_desc: true,
    library_folder: null,
    library_tag: null,
    recent_commands: [],
    user_named: [],
    table_groups: {},
    wide_tables: {},
    wide_charts: {},
    sheet_columns: {},
  };
}

const IS_MAC = typeof navigator === "undefined" || /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent);

/** What the shell asks of the spreadsheet view (components/Sheet.svelte). */
export interface SheetHandle {
  focus(): void;
  /** Writes the cell being edited, if any. */
  commit(): void;
  /** Selects the cell row on a source line of the note. */
  revealLine(line: number): void;
  /** Runs an editor command on the sheet; false: not one for a sheet. */
  run(cmd: EditorCommand): boolean;
  /** Runs a calculation on the selected cells. */
  calculate(what: Calculation): void;
}

export class App {
  /** Running inside Tauri (native menu present); false in the browser mock. */
  readonly isTauri: boolean;

  ready = $state(false);
  version = $state("");
  defaultWorkspace = $state("");
  configPath = $state("");
  config = $state<Config>(defaultConfig());
  state = $state<WorkspaceState>(defaultState());
  workspace = $state<WorkspaceInfo | null>(null);
  missingWorkspace = $state<string | null>(null);

  tree = $state.raw<TreeNode | null>(null);
  notes = $state.raw<NoteMeta[]>([]);
  home = $state.raw<HomeData | null>(null);
  /** The home Tasks widget's note filter (a note path; null: every note). Not persisted. */
  homeTaskNote = $state<string | null>(null);
  /** Every task of the workspace, loaded for the note filter (refreshed with the home data). */
  allTasks = $state.raw<TaskItem[] | null>(null);
  git = $state.raw<GitInfo | null>(null);
  /** Per-file git status for the tree colors; loads after the tree, refreshed with `git`. */
  gitFiles = $state.raw<GitFiles | null>(null);
  #gitFilesLoading = false;
  #gitFilesPending = false;
  mcp = $state.raw<McpStatus | null>(null);
  /** The recording being transcribed (SPEC §4.9). */
  transcription = $state.raw<TranscriptionStatus>(IDLE_RECORDING);
  /** The speech model (Settings → Transcription); loaded when needed. */
  transcriptionModel = $state.raw<TranscriptionModel | null>(null);
  themes = $state.raw<string[]>([]);

  view = $state<"home" | "note">("home");
  homeKind = $state<HomeKind>("summary");
  currentPath = $state<string | null>(null);
  dirty = $state(false);
  changedOnDisk = $state(false);
  rendered = $state.raw<Rendered | null>(null);
  cursor = $state<{ line: number; table: number | null }>({ line: 0, table: null });
  readModes = $state<string[]>([]);
  focusMode = $state(false);
  /** Zen mode was turned on; `zen` says whether it applies. */
  private zenOn = $state(false);
  private zenApplied = false;
  /** The open note is shown as slides over the whole window (SPEC §8.10). */
  presenting = $state(false);
  zoomLevel = $state(0);
  windowWidth = $state(typeof window === "undefined" ? 1200 : window.innerWidth);

  palette = $state.raw<PaletteSource | null>(null);
  settingsOpen = $state(false);
  settingsTab = $state<SettingsTab>("general");
  /** /usr/local/bin/nodio links to this app: Uninstall is offered instead of Install. */
  cliInstalled = $state(false);
  /** The kayet text editor is installed: notes offer Open in kayet. */
  kayetInstalled = $state(false);
  dialog = $state.raw<DialogRequest | null>(null);
  toasts = $state<ToastItem[]>([]);
  menu = $state.raw<MenuRequest | null>(null);
  quickLook = $state<string | null>(null);
  /** The older version of the open note being looked at (note panel, History). */
  noteVersion = $state.raw<NoteCommit | null>(null);
  taskListOpen = $state(false);
  aboutOpen = $state(false);
  imageCleanupOpen = $state(false);
  gitPopoverOpen = $state(false);
  /** A Git Sync is running (SPEC §4.5). */
  gitSyncing = $state(false);
  renaming = $state<string | null>(null);
  selected = $state<string | null>(null);

  theme = $state.raw<Theme | null>(null);
  variant = $state<Variant>("light");

  nav = $state<string[]>([]);
  navIndex = $state(-1);

  /** The open note's text as edited, and the text `rendered` was made from (spreadsheet view). */
  bufferText = $state.raw("");
  renderedText = $state.raw("");
  /** The same text with its tables grouped, for the spreadsheet view; "" when none is. */
  renderedGroups = $state.raw("");
  /** The open note asks for the spreadsheet view (`view: spreadsheet`, SPEC §8.11). */
  readonly isSheetNote = $derived(isSpreadsheet(this.bufferText));
  /** The open note is a presentation (`view: slides`, SPEC §8.10). */
  readonly isPresentationNote = $derived(isPresentation(this.bufferText));
  /** Counts opened notes: the spreadsheet view starts afresh with each. */
  openSeq = $state(0);
  sheet: SheetHandle | null = null;

  editor: EditorHandle | null = null;
  preview: PreviewHandle | null = null;
  private savedText = "";
  /** The open note's text as of the last rename check: its file name followed this text's
   *  title or not (SPEC §4.2), so a later title change renames the file along with it. */
  private nameBase = "";
  private diskText: string | null = null;
  private loadedPaths = new Set<string>();
  private editorReadyResolve!: () => void;
  private editorReady = new Promise<void>((r) => (this.editorReadyResolve = r));
  private toastId = 0;
  private themeCache = new Map<string, Theme>();
  private functionsCache: Promise<FunctionInfo[]> | null = null;
  private renderSeq = 0;
  private largeWarned = new Set<string>();

  constructor(isTauri: boolean) {
    this.isTauri = isTauri;
  }

  // ───────────────────────────── derived ─────────────────────────────

  get hasWorkspace(): boolean {
    return this.workspace !== null;
  }
  get hasNote(): boolean {
    return this.view === "note" && this.currentPath !== null;
  }
  get isConfigNote(): boolean {
    return this.currentPath === CONFIG_PATH;
  }
  get inTable(): boolean {
    return this.cursor.table !== null;
  }
  get canGoBack(): boolean {
    return this.navIndex > 0 || (this.view === "home" && this.navIndex >= 0 && this.nav.length > 0);
  }
  get canGoForward(): boolean {
    return this.navIndex < this.nav.length - 1;
  }
  get singleVariant(): boolean {
    return onlyVariant(this.theme) !== null;
  }
  get readMode(): boolean {
    return !!this.currentPath && !this.isConfigNote && this.readModes.includes(this.currentPath);
  }
  /** Editor and preview may show side by side (SPEC §5.4); off: one of the two at a time. */
  get sideBySide(): boolean {
    return this.config.ui.side_by_side && !this.isSheetNote;
  }
  /** The open note shows as a spreadsheet; its Markdown is one toggle (⌘E) away (SPEC §8.11). */
  get sheetShown(): boolean {
    return this.hasNote && this.readMode && this.isSheetNote;
  }
  get previewShown(): boolean {
    return !this.isConfigNote && !this.sheetShown && (this.readMode || (this.sideBySide && this.config.ui.preview_visible && !this.zen));
  }
  get autosave(): boolean {
    return this.config.notes.autosave;
  }
  get currentTitle(): string {
    if (!this.currentPath) return "";
    if (this.isConfigNote) return "config.toml";
    return this.titleOf(this.currentPath);
  }

  titleOf(path: string): string {
    const n = this.notes.find((m) => m.path === path);
    if (n) return n.title;
    const node = this.findNode(path);
    return node ? node.title : stemTitle(path);
  }

  findNode(path: string, node: TreeNode | null = this.tree): TreeNode | null {
    if (!node) return null;
    if (node.path === path) return node;
    for (const c of node.children) {
      if (path === c.path || path.startsWith(c.path + "/")) {
        const f = this.findNode(path, c);
        if (f) return f;
      }
    }
    return null;
  }

  // ───────────────────────────── startup ─────────────────────────────

  async init(): Promise<void> {
    const s = await api.startup();
    this.config = s.config;
    this.state = s.state;
    this.workspace = s.workspace;
    this.missingWorkspace = s.missing_workspace;
    this.version = s.version;
    this.defaultWorkspace = s.default_workspace;
    this.configPath = s.config_path;
    await this.applyTheme();
    this.applyUiFont();
    this.wireEvents();
    this.ready = true;
    if (this.workspace) await this.loadWorkspace(true);
    if (this.config.mcp.enabled) this.refreshMcp();
    // A recording outlives a reload of the window.
    api.transcriptionStatus().then((t) => (this.transcription = t)).catch(() => {});
    await this.handleCliOpen();
    api.listThemes().then((t) => (this.themes = t)).catch(() => {});
  }

  private wireEvents(): void {
    const mq = typeof matchMedia === "function" ? matchMedia("(prefers-color-scheme: dark)") : null;
    mq?.addEventListener("change", () => {
      // Forcing the window's appearance fires this too, so follow what is shown (maybe a palette
      // preview), not the config: re-applying the config would undo the preview.
      const { name, mode } = this.applied;
      if (mode === "system") this.applyTheme(name, mode);
    });
    window.addEventListener("resize", () => (this.windowWidth = window.innerWidth));
    window.addEventListener("focus", () => {
      // kayet may have been installed or removed meanwhile.
      void this.detectKayet();
      if (this.workspace) this.refreshGit();
    });
    window.addEventListener("blur", () => {
      if (this.dirty && this.autosave) this.save();
    });

    const refreshStructure = debounce(() => {
      this.refreshTree();
      this.refreshNotes();
    }, 80);
    const refreshNotes = debounce(() => this.refreshNotes(), 150);
    events.fsChanged((e: FsChanged) => {
      if (e.structure) refreshStructure();
      else refreshNotes();
      if (this.currentPath && !this.isConfigNote && e.paths.includes(this.currentPath)) this.checkDisk();
    });
    const refreshIndex = debounce(() => {
      this.refreshNotes();
      // Titles (and the title sort) of edited notes changed.
      this.refreshTree();
      if (this.view === "home") this.refreshHome();
    }, 150);
    events.indexUpdated(() => refreshIndex());
    // The home screen's Git widget and Activity (git history) follow the repository too.
    const refreshHomeGit = debounce(() => {
      if (this.view === "home") this.refreshHome();
    }, 150);
    events.gitChanged((g) => {
      this.setGit(g);
      this.refreshGitFiles();
      refreshHomeGit();
    });
    events.notice((n: Notice) => this.toast(n.message, { kind: n.kind, action: n.action ? { label: n.action.label, command: n.action.command } : undefined }));
    events.mcpStatus((s) => (this.mcp = s));
    events.mcpWrite((w) => this.onMcpWrite(w));
    events.transcribeStatus((t) => (this.transcription = t));
    events.transcribeModel((m) => {
      this.transcriptionModel = m;
      if (m.state !== "ready") this.config.transcription.enabled = false;
    });
    events.transcribeDone((d) => this.onTranscriptSaved(d.path));
    events.menu((id) => this.runCommand(id));
    events.cliOpen(() => this.handleCliOpen());
    events.cliChanged((on) => (this.cliInstalled = on));
    void this.loadCliStatus();
    void this.detectKayet();
    events.updateAvailable((u) => {
      if (u.kind === "available") void this.offerUpdate(u, false);
    });
    events.fileDrop((d) => this.onFileDrop(d.paths, d.x, d.y));

    try {
      // The close button hides the window (like a native macOS app); ⌘Q quits. Hiding loses
      // nothing — the open note stays in memory — but autosave still saves it now.
      getCurrentWindow().onCloseRequested(async (ev) => {
        ev.preventDefault();
        if (this.dirty && (this.autosave || this.isConfigNote)) await this.save();
        await api.hideWindow();
      });
    } catch {
      /* no window (tests) */
    }
  }

  // ───────────────────────────── workspace ─────────────────────────────

  async chooseWorkspace(): Promise<void> {
    let picked: string | string[] | null = null;
    try {
      picked = await openDialog({ directory: true, multiple: false, title: "Choose a folder for your notes" });
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
    if (typeof picked === "string") await this.openWorkspace(picked);
  }

  async openWorkspace(path: string): Promise<void> {
    if (!(await this.leaveCurrent())) return;
    // The backend writes the config too (recent workspaces) and it is read back after the switch.
    await this.saveConfigNow();
    try {
      const r = await api.openWorkspace(path);
      this.switchedWorkspace(r.info, r.state);
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
      return;
    }
    await this.afterWorkspaceSwitch();
  }

  async createDefaultWorkspace(): Promise<void> {
    if (!(await this.leaveCurrent())) return;
    // The backend writes the config too (recent workspaces) and it is read back after the switch.
    await this.saveConfigNow();
    try {
      const r = await api.createDefaultWorkspace();
      this.switchedWorkspace(r.info, r.state);
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
      return;
    }
    await this.afterWorkspaceSwitch();
  }

  private switchedWorkspace(info: WorkspaceInfo, state: WorkspaceState): void {
    for (const p of this.loadedPaths) this.editor?.forget(p);
    this.loadedPaths.clear();
    this.workspace = info;
    this.state = state;
    this.missingWorkspace = null;
    this.currentPath = null;
    this.dirty = false;
    this.changedOnDisk = false;
    this.rendered = null;
    this.nav = [];
    this.navIndex = -1;
    this.readModes = [];
    this.selected = null;
    this.homeTaskNote = null;
    this.allTasks = null;
    this.view = "home";
  }

  private async afterWorkspaceSwitch(): Promise<void> {
    try {
      this.config = await api.getConfig();
    } catch {
      /* keep */
    }
    await this.loadWorkspace(true);
    if (this.config.mcp.enabled) this.refreshMcp();
  }

  private async loadWorkspace(startup: boolean): Promise<void> {
    await Promise.all([this.refreshTree(), this.refreshNotes()]);
    this.refreshGit();
    if (!startup) return;
    await tick();
    const screen: HomeScreen = this.config.home.screen;
    if (screen === "last_note" && this.state.last_note && this.noteExists(this.state.last_note)) {
      await this.openNote(this.state.last_note);
      return;
    }
    if (screen === "note" && this.config.home.note && this.noteExists(this.config.home.note)) {
      await this.openNote(this.config.home.note, { read: true });
      return;
    }
    await this.showHome(screen === "library" ? "library" : "summary");
  }

  noteExists(path: string): boolean {
    return this.notes.some((n) => n.path === path) || this.findNode(path)?.kind === "note";
  }

  async refreshTree(): Promise<void> {
    if (!this.workspace) return;
    try {
      const tree = await api.listTree();
      // The open note's title follows its buffer, which may be ahead of the index.
      const live = this.currentPath && this.rendered ? this.rendered.title : null;
      this.tree = live && this.currentPath ? withTitle(tree, this.currentPath, live) : tree;
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  async refreshNotes(): Promise<void> {
    if (!this.workspace) return;
    try {
      this.notes = await api.listNotes();
    } catch {
      /* index not ready */
    }
  }

  async refreshHome(): Promise<void> {
    if (!this.workspace) return;
    try {
      const [home, tasks] = await Promise.all([api.homeData(), this.allTasks ? api.listTasks("all") : null]);
      this.home = home;
      if (tasks) this.allTasks = tasks;
      if (this.home.git !== undefined) this.git = this.home.git;
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  async refreshGit(): Promise<void> {
    this.refreshGitFiles();
    try {
      this.setGit(await api.gitStatus());
    } catch {
      this.setGit(null);
    }
  }

  /** The repository's status, also in the home screen's data (its Git widget). */
  private setGit(g: GitInfo | null): void {
    this.git = g;
    if (this.home) this.home = { ...this.home, git: g };
  }

  /** Reloads the tree's git colors; a request made while one runs is run after it. */
  async refreshGitFiles(): Promise<void> {
    if (this.#gitFilesLoading) {
      this.#gitFilesPending = true;
      return;
    }
    this.#gitFilesLoading = true;
    try {
      const root = this.workspace?.path;
      const files = await api.gitFiles().catch(() => null);
      if (root === this.workspace?.path) this.gitFiles = files;
    } finally {
      this.#gitFilesLoading = false;
      if (this.#gitFilesPending) {
        this.#gitFilesPending = false;
        this.refreshGitFiles();
      }
    }
  }

  /**
   * Git Sync (SPEC §4.5): saves the open note, proposes a commit message for the workspace's
   * changes, and after confirmation commits and pushes; a dialog then reports the commit.
   */
  async syncGit(): Promise<void> {
    if (this.gitSyncing || !this.git) return;
    this.gitPopoverOpen = false;
    if (this.dirty && !(await this.saveNow().then(() => !this.dirty))) return;
    let plan;
    try {
      plan = await api.gitSyncPlan();
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
      return;
    }
    if (plan.conflicts.length > 0) {
      await this.ask({
        title: "Can’t sync",
        message: `Resolve the conflicts first:\n${plan.conflicts.join("\n")}`,
        buttons: [{ id: "ok", label: "OK", primary: true }],
      });
      return;
    }
    if (!plan.branch) {
      this.toast("HEAD is detached: check out a branch to sync", { kind: "error" });
      return;
    }
    const n = plan.changes.length;
    if (n === 0 && !plan.pull_from) {
      this.toast("Nothing to sync: everything is committed and pushed");
      return;
    }
    const files = `${n} changed ${n === 1 ? "file" : "files"}`;
    const commits = (k: number) => `${k} ${k === 1 ? "commit" : "commits"}`;
    let what: string;
    if (n > 0) {
      const where = plan.pull_from
        ? `pull from and push to ${plan.pull_from}`
        : plan.push_to
          ? `push to ${plan.push_to}`
          : "commit locally (no remote named origin)";
      what = `Commit ${files} on ${plan.branch} and ${where}.`;
    } else {
      what = plan.ahead > 0 ? `Pull from and push ${commits(plan.ahead)} to ${plan.pull_from}.` : `Pull from ${plan.pull_from}.`;
    }
    const answer = await this.ask({
      title: "Sync with Git?",
      message: what,
      input: n === 0 ? undefined : { value: plan.message, label: "Commit message", rows: Math.min(8, plan.message.split("\n").length) },
      buttons: [
        { id: "cancel", label: "Cancel" },
        { id: "sync", label: n > 0 ? "Commit & Sync" : "Sync", primary: true },
      ],
    });
    if (answer.button !== "sync") return;
    const message = answer.value?.trim() ?? "";
    if (n > 0 && !message) {
      this.toast("The commit message is empty", { kind: "error" });
      return;
    }
    this.gitSyncing = true;
    try {
      const r = await api.gitSync(message);
      const parts: string[] = [];
      if (r.commit) parts.push(`Committed ${r.commit} on ${plan.branch}.`);
      if (r.pulled > 0) parts.push(`Pulled ${commits(r.pulled)} from ${plan.pull_from}.`);
      if (r.pushed_to) parts.push(`Pushed to ${r.pushed_to}.`);
      const error = r.pull_error ?? r.push_error;
      if (!error && parts.length === 0) {
        this.toast(`Already up to date with ${plan.pull_from ?? "the remote"}`);
        return;
      }
      if (r.pull_error) parts.push(r.commit ? "Not pulled or pushed — the commit is kept:" : "Not pulled or pushed:");
      else if (r.push_error) parts.push(r.commit ? "The push failed — the commit is kept:" : "The push failed:");
      await this.ask({
        title: r.pull_error ? "Couldn’t pull" : r.push_error ? (r.commit ? "Committed, not pushed" : "Not pushed") : "Synced",
        message: `${parts.join(" ")}${error ? `\n${error}` : ""}`,
        detail: r.message || undefined,
        buttons: [{ id: "ok", label: "OK", primary: true }],
      });
    } catch (e) {
      await this.ask({
        title: "Sync failed",
        message: errorMessage(e),
        buttons: [{ id: "ok", label: "OK", primary: true }],
      });
    } finally {
      this.gitSyncing = false;
      this.refreshGit();
    }
  }

  /**
   * Discard (SPEC §4.5): after a confirmation, `git reset --hard` — every tracked file goes back
   * to the last commit; untracked files stay. The open note is reloaded from disk.
   */
  async discardGit(): Promise<void> {
    const git = this.git;
    if (this.gitSyncing || !git) return;
    this.gitPopoverOpen = false;
    const n = git.dirty;
    const files = n === 0 ? "All uncommitted changes" : `${n} changed ${n === 1 ? "file" : "files"}`;
    const to = git.last_commit ? `the last commit (“${git.last_commit.subject}”)` : "the last commit";
    const whole = this.workspace && git.root !== this.workspace.path ? ` This applies to the whole repository at ${git.root.replace(/^\/Users\/[^/]+/, "~")}, not only this workspace.` : "";
    const r = await this.ask({
      title: "Discard all changes?",
      message: `${files} will go back to ${to}, including unsaved edits in the open note.${whole} Files never added to git are kept.\n\nThis can’t be undone.`,
      buttons: [
        { id: "discard", label: "Discard Changes", destructive: true },
        { id: "cancel", label: "Cancel", primary: true },
      ],
    });
    if (r.button !== "discard") return;
    // The buffer is thrown away too: written first so nothing saves it back after the reset.
    if (this.dirty && !(await this.save())) return;
    this.gitSyncing = true;
    try {
      await api.gitDiscard();
      this.toast("Changes discarded");
    } catch (e) {
      await this.ask({ title: "Couldn’t discard the changes", message: errorMessage(e), buttons: [{ id: "ok", label: "OK", primary: true }] });
    } finally {
      this.gitSyncing = false;
      this.refreshGit();
      if (this.currentPath && !this.isConfigNote) await this.checkDisk();
    }
  }

  /** A tree entry's git status (tree colors). */
  gitFileStatus(path: string): GitFileStatus | undefined {
    return gitStatusOf(this.gitFiles, path);
  }

  async refreshMcp(): Promise<void> {
    try {
      this.mcp = await api.mcpStatus();
    } catch {
      /* ignore */
    }
  }

  // ───────────────────────────── theme & config ─────────────────────────────

  async loadTheme(name: string): Promise<Theme | null> {
    if (name === BUILTIN_THEME) return builtinTheme();
    const cached = this.themeCache.get(name);
    if (cached) return cached;
    try {
      const t = await api.getTheme(name);
      this.themeCache.set(name, t);
      return t;
    } catch {
      return null;
    }
  }

  /** The theme / mode last applied: the configured ones, or a palette's live preview. */
  private applied: { name: string; mode: Mode } = { name: BUILTIN_THEME, mode: "system" };

  /** Applies a theme / mode (the configured ones by default) without saving. */
  async applyTheme(name: string = this.config.ui.theme, mode: Mode = this.config.ui.mode): Promise<void> {
    this.applied = { name, mode };
    let theme = await this.loadTheme(name);
    if (!theme) {
      if (name !== BUILTIN_THEME && name === this.config.ui.theme) this.toast(`Theme "${name}" not found — using nodio`, { kind: "error" });
      theme = builtinTheme();
    }
    this.theme = theme;
    const variant = resolveVariant(theme, mode, systemPrefersDark());
    this.variant = variant;
    applyColors(resolveColors(theme, variant), variant);
    const forced: Variant | null = onlyVariant(theme) ?? (mode === "system" ? null : mode);
    try {
      await getCurrentWindow().setTheme(forced);
    } catch {
      /* not in a window */
    }
  }

  applyUiFont(): void {
    const root = document.documentElement;
    root.style.setProperty("--ui-font-size", `${this.config.ui.ui_font_size || 13}px`);
    root.classList.toggle("translucent", !!this.config.ui.transparency);
  }

  /** The last config write, awaited before the backend reads or rewrites the config. */
  private configSaved: Promise<void> = Promise.resolve();

  private persistConfig = debounce(() => {
    this.configSaved = api.setConfig($state.snapshot(this.config) as Config).then(
      () => {},
      (e) => this.toast(errorMessage(e), { kind: "error" }),
    );
  }, 150);

  /** Writes a pending config change now (it would otherwise be lost to a config reload). */
  private async saveConfigNow(): Promise<void> {
    this.persistConfig.flush();
    await this.configSaved;
  }

  /** Persists config changes (Settings, layout) and applies their side effects. */
  configChanged(opts: { theme?: boolean } = {}): void {
    this.persistConfig();
    if (opts.theme) this.applyTheme();
    this.applyUiFont();
    this.editor?.setConfig(this.editorConfig());
    this.preview?.setStrikeDone(this.config.ui.strike_done_tasks);
    this.preview?.setEditable(this.config.ui.preview_editing);
    this.preview?.setClickableLinks(this.config.ui.clickable_links);
    if (!this.config.ui.presentation) this.presenting = false;
  }

  private persistState = debounce(async () => {
    if (!this.workspace) return;
    try {
      await api.setState($state.snapshot(this.state) as WorkspaceState);
    } catch {
      /* ignore */
    }
  }, 400);

  stateChanged(): void {
    this.persistState();
  }

  setMode(mode: Mode): void {
    this.config.ui.mode = mode;
    this.configChanged({ theme: true });
  }

  setThemeName(name: string): void {
    this.config.ui.theme = name;
    this.configChanged({ theme: true });
  }

  editorConfig(): EditorConfig {
    const e = $state.snapshot(this.config.editor);
    return { ...e, font_size: Math.round(e.font_size * this.zoomFactor * 10) / 10, autosave: this.config.notes.autosave };
  }

  get zoomFactor(): number {
    return 1 + this.zoomLevel * 0.1;
  }

  zoom(dir: -1 | 0 | 1): void {
    this.zoomLevel = dir === 0 ? 0 : Math.max(-4, Math.min(8, this.zoomLevel + dir));
    this.editor?.setConfig(this.editorConfig());
  }

  // ───────────────────────────── layout ─────────────────────────────

  /** The editor's text spans the pane (wide) or keeps the readable column (narrow). */
  toggleEditorWidth(): void {
    this.config.ui.editor_full_width = !this.config.ui.editor_full_width;
    this.configChanged();
  }

  /** Long lines of the editor wrap at the pane's edge (soft wrap) or scroll sideways. */
  toggleLineWrapping(): void {
    this.config.editor.line_wrapping = !this.config.editor.line_wrapping;
    this.configChanged();
  }

  /** The preview's text spans the pane (wide) or keeps the readable column (narrow). */
  togglePreviewWidth(): void {
    this.config.ui.preview_full_width = !this.config.ui.preview_full_width;
    this.configChanged();
  }

  /** Whether the home summary is on screen (the screen the width toggle applies to). */
  get onHomeSummary(): boolean {
    return this.view === "home" && this.homeKind === "summary";
  }

  /** The home summary spans the main area (wide) or keeps its centered column (narrow). */
  toggleHomeWidth(): void {
    this.config.ui.home_full_width = !this.config.ui.home_full_width;
    this.configChanged();
  }

  toggleSidebar(): void {
    if (this.bare) {
      this.leaveBare();
      this.config.ui.sidebar_visible = true;
    } else this.config.ui.sidebar_visible = !this.config.ui.sidebar_visible;
    this.configChanged();
  }

  /** The note panel shows: turned on, with a note open, outside focus and zen mode (SPEC §5.14). */
  get notePanelShown(): boolean {
    return this.config.ui.note_panel_visible && this.hasNote && !this.isConfigNote && !this.bare;
  }

  /** The window is too narrow for the panel beside the note: it lies over the note instead. */
  get notePanelFloats(): boolean {
    const { sidebar_visible, sidebar_width, note_panel_width } = this.config.ui;
    return this.windowWidth - (sidebar_visible ? sidebar_width : 0) - note_panel_width < 480;
  }

  toggleNotePanel(): void {
    if (this.bare) {
      this.leaveBare();
      this.config.ui.note_panel_visible = true;
    } else this.config.ui.note_panel_visible = !this.config.ui.note_panel_visible;
    this.configChanged();
  }

  /** The line whose section the outline highlights: the cursor's; in read mode, the preview's top. */
  get sectionLine(): number {
    return this.readMode ? this.readLine : this.cursor.line;
  }

  /** Shows a line of the open note in the visible pane(s), without leaving read mode. */
  goToLine(line: number): void {
    if (this.sheetShown) {
      this.sheet?.revealLine(line);
      return;
    }
    if (this.readMode) {
      this.readLine = line;
      this.preview?.scrollToLine(line);
      return;
    }
    this.editor?.revealLine(line);
    if (this.previewShown) {
      this.scrollLock = Date.now() + 120;
      this.preview?.scrollToLine(line);
    }
  }

  /** Toggles a task of the open note listed in the note panel, unless its line changed since. */
  async toggleNoteTask(task: NoteTask): Promise<void> {
    const line = this.editor?.getText().split("\n")[task.line];
    if (line?.trimEnd().endsWith(task.text)) await this.toggleTaskInBuffer(task.line);
    else this.toast("That task changed — not toggled");
  }

  /** The editor can be hidden only while the preview shows, so one of the two always does
   *  (one at a time: always — hiding one shows the other). */
  get canToggleEditor(): boolean {
    return !this.sideBySide || this.readMode || this.config.ui.preview_visible;
  }

  /** The preview can be hidden only while the editor shows (not in read mode); one at a time: always. */
  get canTogglePreview(): boolean {
    return !this.sideBySide || !this.readMode;
  }

  togglePreview(): void {
    if (!this.canTogglePreview) return;
    if (!this.sideBySide) return this.toggleReadMode();
    // Zen mode hid the preview: asking for it leaves the mode.
    const show = this.zen || !this.config.ui.preview_visible;
    this.zenOn = false;
    this.config.ui.preview_visible = show;
    this.configChanged();
    if (this.previewShown) this.renderNow();
  }

  /** Hides / shows the editor: read mode, the preview at full width (SPEC §5.6). */
  toggleReadMode(): void {
    const p = this.currentPath;
    if (!p || this.isConfigNote || !this.canToggleEditor) return;
    this.sheet?.commit();
    this.readModes = this.readModes.includes(p) ? this.readModes.filter((x) => x !== p) : [...this.readModes, p];
    // One at a time: the shown pane picks up where the hidden one was.
    const swap = !this.sideBySide && !this.isSheetNote;
    if (this.sheetShown) {
      this.renderNow();
      tick().then(() => this.sheet?.focus());
      return;
    }
    if (this.readMode) {
      const line = this.editorTopLine;
      this.readLine = swap ? Math.floor(line + 0.5) : this.readLine;
      this.renderNow().then(() => {
        if (swap && p === this.currentPath && this.readMode) this.preview?.scrollToLine(line);
      });
    } else {
      const line = this.previewTopLine;
      tick().then(() => {
        if (swap && p === this.currentPath) this.editor?.scrollToLine(line);
        this.editor?.focus();
      });
    }
  }

  toggleFocusMode(): void {
    this.zenOn = false;
    this.focusMode = !this.focusMode;
  }

  /** Zen mode is for writing: only while a note's editor shows (not home, read mode or a sheet). */
  get canZen(): boolean {
    return this.hasNote && !this.isConfigNote && !this.readMode;
  }

  /** Zen mode (SPEC §5.2): the editor alone, all but the paragraph being edited dimmed. */
  get zen(): boolean {
    return this.zenOn && this.canZen;
  }

  /** The window shows the note alone: focus mode or zen mode. */
  get bare(): boolean {
    return this.focusMode || this.zen;
  }

  toggleZen(): void {
    if (!this.canZen) return;
    this.zenOn = !this.zenOn;
    this.focusMode = false;
    tick().then(() => this.editor?.focus());
  }

  leaveBare(): void {
    this.focusMode = false;
    this.zenOn = false;
  }

  /** Zen mode ends for good once the editor is gone (home, read mode), whatever hid it. */
  syncZen(): void {
    if (!this.canZen) this.zenOn = false;
    const zen = this.zen;
    this.editor?.setZen(zen);
    // The preview beside the editor was hidden and missed the edits.
    if (this.zenApplied && !zen) void tick().then(() => (this.previewShown ? this.renderNow() : undefined));
    this.zenApplied = zen;
  }

  /** Presentations can be created: a workspace is open and presentation mode is on in Settings. */
  get canCreatePresentation(): boolean {
    return this.hasWorkspace && this.config.ui.presentation;
  }

  /** The open note can be shown as slides: presentation mode is on in Settings and the note
   *  is marked as a presentation (and isn't a large note rendered as plain text). */
  get canPresent(): boolean {
    return this.config.ui.presentation && this.hasNote && this.isPresentationNote && !this.isConfigNote && !this.rendered?.large;
  }

  /** Starts presenting the open note (as edited, unsaved changes included) or stops. */
  togglePresentation(): void {
    if (this.presenting) {
      this.stopPresentation();
      return;
    }
    if (!this.canPresent) return;
    this.palette = null;
    this.menu = null;
    this.settingsOpen = false;
    this.aboutOpen = false;
    this.gitPopoverOpen = false;
    this.presenting = true;
  }

  stopPresentation(): void {
    if (!this.presenting) return;
    this.presenting = false;
    if (!this.readMode) tick().then(() => this.editor?.focus());
  }

  async focusSidebar(): Promise<void> {
    this.leaveBare();
    if (!this.config.ui.sidebar_visible) {
      this.config.ui.sidebar_visible = true;
      this.configChanged();
    }
    await tick();
    document.querySelector<HTMLElement>(".tree")?.focus();
  }

  focusEditor(): void {
    if (this.sheetShown) {
      this.sheet?.focus();
      return;
    }
    if (this.readMode && this.currentPath) this.readModes = this.readModes.filter((p) => p !== this.currentPath);
    tick().then(() => this.editor?.focus());
  }

  // ───────────────────────────── editor wiring ─────────────────────────────

  attachEditor(editor: EditorHandle, preview: PreviewHandle | null): void {
    this.editor = editor;
    this.preview = preview;
    preview?.setStrikeDone(this.config.ui.strike_done_tasks);
    preview?.setEditable(this.config.ui.preview_editing);
    preview?.setClickableLinks(this.config.ui.clickable_links);
    this.editorReadyResolve();
  }

  detachEditor(): void {
    this.editor = null;
    this.preview = null;
    this.editorReady = new Promise<void>((r) => (this.editorReadyResolve = r));
  }

  private scrollLock = 0;
  /** The first visible source line of each pane, to carry the position over when they swap. */
  private editorTopLine = 0;
  private previewTopLine = 0;
  /** The preview's first visible line in read mode, whole (the outline follows it). */
  private readLine = $state(0);

  editorHost(): EditorHost {
    return {
      onChange: (text) => this.onEditorChange(text),
      onCursor: (line, table) => {
        if (this.cursor.line !== line) this.cursor.line = line;
        if (this.cursor.table !== table) this.cursor.table = table;
      },
      onScroll: (topLine) => {
        this.editorTopLine = topLine;
        if (!this.previewShown || this.readMode || Date.now() < this.scrollLock) return;
        this.scrollLock = Date.now() + 120;
        this.preview?.scrollToLine(topLine);
      },
      onBlur: () => {
        if (this.dirty && this.autosave) this.save();
      },
      importImage: (source) => {
        if (!this.currentPath || this.isConfigNote) return Promise.reject(new Error("No note is open"));
        return api.importImage(this.currentPath, source);
      },
      pickImage: () => this.pickImage(),
      evalFormula: (text, table, row, formula) => api.evalFormula(text, table, row, formula),
      formatTables: (text, skipLine) => api.formatTables(text, skipLine),
      functions: () => (this.functionsCache ??= api.functions().catch(() => [])),
      tables: () => this.rendered?.tables ?? [],
      linkTargets: () => this.notes,
      notePath: () => (this.currentPath && !this.isConfigNote ? this.currentPath : null),
      notify: (message) => this.toast(message),
    };
  }

  previewHost(): PreviewHost {
    return {
      onToggleTask: (line) => this.toggleTaskInBuffer(line),
      onTableAction: (table, action) => this.tableAction(table, action),
      onCopyTable: (table, as) => this.copyTable(table, as),
      onGroupTable: (table, column) => this.setTableGroup(table, column),
      isTableWide: (table) => {
        const id = this.rendered?.tables.find((t) => t.index === table)?.id;
        return !!(this.currentPath && id && this.state.wide_tables?.[this.currentPath]?.includes(id));
      },
      onWideTable: (table, wide) => this.setTableWide(table, wide),
      isChartWide: (chart) => !!(this.currentPath && this.state.wide_charts?.[this.currentPath]?.includes(`chart${chart}`)),
      onWideChart: (chart, wide) => this.setChartWide(chart, wide),
      onOpenNote: (path) => this.openNote(path),
      onOpenUrl: (url) => api.openUrl(url).catch((e) => this.toast(errorMessage(e), { kind: "error" })),
      sourceLines: (from, to) => {
        if (!this.editor || !this.currentPath || this.isConfigNote) return null;
        const lines = this.editor.getText().split("\n");
        return to <= lines.length ? lines.slice(from, to) : null;
      },
      lineCount: () => {
        if (!this.editor || !this.currentPath || this.isConfigNote) return null;
        return this.editor.getText().split("\n").length;
      },
      onEditLines: (from, to, expected, lines) => this.editLinesInBuffer(from, to, expected, lines),
      onEditCell: (line, row, column, expected, value) => this.editCellInBuffer(line, row, column, expected, value),
      onRevealLine: (line) => {
        if (this.readMode) this.toggleReadMode();
        tick().then(() => {
          this.editor?.revealLine(line);
          this.editor?.focus();
        });
      },
      onScroll: (topLine) => {
        this.previewTopLine = topLine;
        this.readLine = Math.floor(topLine + 0.5);
        if (this.readMode || Date.now() < this.scrollLock) return;
        this.scrollLock = Date.now() + 120;
        this.editor?.scrollToLine(topLine);
      },
      notify: (message) => this.toast(message),
    };
  }

  async pickImage(): Promise<string | null> {
    try {
      const p = await openDialog({
        multiple: false,
        directory: false,
        title: "Insert Image",
        filters: [{ name: "Images", extensions: ["png", "jpg", "jpeg", "gif", "webp", "svg", "heic"] }],
      });
      return typeof p === "string" ? p : null;
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
      return null;
    }
  }

  private onEditorChange(text: string): void {
    if (!this.currentPath) return;
    this.bufferText = text;
    this.dirty = text !== this.savedText;
    if (!this.isConfigNote) this.scheduleRender();
    this.afterPause();
  }

  /** Typing paused: autosave, then rename an Untitled note from its heading (SPEC §4.2). */
  private afterPause = debounce(async () => {
    if (this.autosave && this.dirty) await this.save();
    // Without autosave a named note is renamed on ⌘S only: renaming writes the buffer.
    await this.maybeRenameFromTitle(!this.autosave);
  }, 600);

  private scheduleRender = debounce(() => this.renderNow(), 120);

  async renderNow(): Promise<void> {
    const path = this.currentPath;
    if (!path || this.isConfigNote || !this.editor) return;
    const seq = ++this.renderSeq;
    const text = this.editor.getText();
    try {
      // The sheet needs both: the whole table's totals and those of its groups.
      const groups = this.tableGroups(path);
      const sheet = this.isSheetNote;
      const [r, grouped] = await Promise.all([
        api.renderNote(text, path, sheet ? [] : groups),
        sheet && groups.length ? api.renderNote(text, path, groups) : null,
      ]);
      if (seq !== this.renderSeq || path !== this.currentPath) return;
      this.rendered = r;
      this.renderedText = text;
      this.renderedGroups = grouped?.html ?? "";
      this.showTitle(path, r.title);
      if (r.large && !this.largeWarned.has(path)) {
        this.largeWarned.add(path);
        this.toast("Large note — opened without preview features");
      }
      if (this.previewShown) this.preview?.update(r, path);
    } catch (e) {
      if (seq === this.renderSeq) this.toast(errorMessage(e), { kind: "error" });
    }
  }

  /** Shows a note's title in the sidebar (and lists) as it is typed, before the index has it. */
  private showTitle(path: string, title: string): void {
    if (this.tree && this.findNode(path)?.title !== title) this.tree = withTitle(this.tree, path, title);
    if (this.notes.some((n) => n.path === path && n.title !== title)) {
      this.notes = this.notes.map((n) => (n.path === path ? { ...n, title } : n));
    }
  }

  /** The open note's table groupings as `[table id, column]` pairs (preview-only, SPEC §8.6). */
  tableGroups(path: string): [string, string][] {
    return Object.entries(this.state.table_groups?.[path] ?? {});
  }

  /** Groups table `index` of the open note by a column header in the preview, or ungroups it
   *  (null). Remembered per note in the workspace state; the Markdown never changes. */
  setTableGroup(index: number, column: string | null): void {
    const path = this.currentPath;
    const id = this.rendered?.tables.find((t) => t.index === index)?.id;
    if (!path || !id) return;
    const groups = { ...(this.state.table_groups?.[path] ?? {}) };
    if (column) groups[id] = column;
    else delete groups[id];
    const all = { ...(this.state.table_groups ?? {}) };
    if (Object.keys(groups).length) all[path] = groups;
    else delete all[path];
    this.state.table_groups = all;
    this.stateChanged();
    void this.renderNow();
  }

  /** Shows table `index` of the open note at the preview's full width or in the readable column.
   *  Remembered per note in the workspace state; the Markdown never changes. */
  setTableWide(index: number, wide: boolean): void {
    const path = this.currentPath;
    const id = this.rendered?.tables.find((t) => t.index === index)?.id;
    if (!path || !id) return;
    const ids = (this.state.wide_tables?.[path] ?? []).filter((x) => x !== id);
    if (wide) ids.push(id);
    const all = { ...(this.state.wide_tables ?? {}) };
    if (ids.length) all[path] = ids;
    else delete all[path];
    this.state.wide_tables = all;
    this.stateChanged();
  }

  /** Shows chart `index` (its position among the open note's charts) at the preview's full
   *  width or in the readable column. Remembered per note; the Markdown never changes. */
  setChartWide(index: number, wide: boolean): void {
    const path = this.currentPath;
    if (!path || index < 0) return;
    const key = `chart${index}`;
    const keys = (this.state.wide_charts?.[path] ?? []).filter((x) => x !== key);
    if (wide) keys.push(key);
    const all = { ...(this.state.wide_charts ?? {}) };
    if (keys.length) all[path] = keys;
    else delete all[path];
    this.state.wide_charts = all;
    this.stateChanged();
  }

  // ───────────────────────────── notes ─────────────────────────────

  async openNote(path: string, opts: { read?: boolean; history?: boolean; line?: number; from?: number; to?: number } = {}): Promise<boolean> {
    if (path === this.currentPath && this.view === "note") {
      if (opts.line !== undefined) this.revealLine(opts.line, opts.from, opts.to);
      return true;
    }
    if (!(await this.leaveCurrent())) return false;
    let text: string;
    try {
      text = path === CONFIG_PATH ? await api.readConfigText() : await api.readNote(path);
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
      return false;
    }
    await this.editorReady;
    this.afterPause.cancel();
    this.scheduleRender.cancel();
    this.currentPath = path;
    this.savedText = text;
    this.nameBase = text;
    this.diskText = null;
    this.dirty = false;
    this.changedOnDisk = false;
    this.cursor = { line: 0, table: null };
    this.readLine = 0;
    this.rendered = null;
    this.view = "note";
    // A spreadsheet opens as the sheet; the Markdown shows once asked for.
    const read = opts.read || (isSpreadsheet(text) && !this.loadedPaths.has(path));
    if (read && !this.readModes.includes(path)) this.readModes = [...this.readModes, path];
    this.openSeq++;
    this.editor!.load(path, text);
    this.bufferText = this.editor!.getText();
    this.loadedPaths.add(path);
    this.dirty = this.editor!.getText() !== this.savedText;
    this.preview?.reset();
    if (path !== CONFIG_PATH) {
      this.selected = path;
      this.expandTo(path);
      if (opts.history !== false) this.pushNav(path);
      this.state.last_note = path;
      this.state.history = [path, ...this.state.history.filter((p) => p !== path)].slice(0, 50);
      this.stateChanged();
      await this.renderNow();
    }
    if (opts.line !== undefined) this.revealLine(opts.line, opts.from, opts.to);
    return true;
  }

  private revealLine(line: number, from?: number, to?: number): void {
    if (this.sheetShown) {
      tick().then(() => this.sheet?.revealLine(line));
      return;
    }
    if (this.readMode && this.currentPath) this.readModes = this.readModes.filter((p) => p !== this.currentPath);
    tick().then(() => {
      this.editor?.revealLine(line, from, to);
      this.editor?.focus();
    });
  }

  private pushNav(path: string): void {
    if (this.nav[this.navIndex] === path) return;
    const nav = this.nav.slice(0, this.navIndex + 1);
    nav.push(path);
    while (nav.length > 50) nav.shift();
    this.nav = nav;
    this.navIndex = nav.length - 1;
  }

  async goBack(): Promise<void> {
    if (this.view === "home" && this.navIndex >= 0) {
      await this.openNote(this.nav[this.navIndex], { history: false });
      return;
    }
    if (this.navIndex <= 0) return;
    const i = this.navIndex - 1;
    if (await this.openNote(this.nav[i], { history: false })) this.navIndex = i;
  }

  async goForward(): Promise<void> {
    if (this.navIndex >= this.nav.length - 1) return;
    const i = this.navIndex + 1;
    if (await this.openNote(this.nav[i], { history: false })) this.navIndex = i;
  }

  /** Saves / asks before leaving the open note. False when the user cancelled. */
  async leaveCurrent(): Promise<boolean> {
    if (!this.currentPath) return true;
    this.sheet?.commit();
    this.afterPause.flush();
    if (!this.dirty) return true;
    if (this.autosave && !this.isConfigNote) {
      await this.save();
      return true;
    }
    return this.confirmUnsaved();
  }

  private async confirmUnsaved(): Promise<boolean> {
    const r = await this.ask({
      title: `Save changes to “${this.currentTitle}”?`,
      message: "Your changes will be lost if you don't save them.",
      buttons: [
        { id: "discard", label: "Don't Save", destructive: true },
        { id: "cancel", label: "Cancel" },
        { id: "save", label: "Save", primary: true },
      ],
    });
    if (r.button === "save") return this.save();
    if (r.button === "discard") {
      this.dirty = false;
      return true;
    }
    return false;
  }

  /** Writes the buffer (also with autosave off). False on failure. */
  async save(): Promise<boolean> {
    const path = this.currentPath;
    if (!path || !this.editor) return true;
    const text = this.editor.getText();
    if (text === this.savedText) {
      this.dirty = false;
      return true;
    }
    try {
      if (path === CONFIG_PATH) {
        this.config = await api.writeConfigText(text);
        this.configChanged({ theme: true });
      } else {
        await api.writeNote(path, text);
      }
      if (path !== this.currentPath) return true;
      this.savedText = text;
      this.dirty = this.editor.getText() !== text;
      return true;
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
      return false;
    }
  }

  async saveNow(): Promise<void> {
    this.sheet?.commit();
    this.afterPause.cancel();
    await this.save();
    await this.maybeRenameFromTitle();
  }

  /** Renames the open note after its title while its file name follows it (SPEC §4.2): an
   *  `Untitled…` note, or one named after the title it had. `untitledOnly`: only the former. */
  private async maybeRenameFromTitle(untitledOnly = false): Promise<void> {
    const path = this.currentPath;
    if (!path || path === CONFIG_PATH || !this.editor) return;
    if (!this.config.notes.rename_from_title || this.state.user_named.includes(path)) return;
    const text = this.editor.getText();
    const untitled = isUntitled(path);
    if (untitled ? !/^#\s+(.*\S)/m.test(text) : untitledOnly || text === this.nameBase) return;
    try {
      const next = await api.renameFromTitle(path, text, this.nameBase);
      if (this.currentPath === path || this.currentPath === next) this.nameBase = text;
      if (next && next !== path && this.currentPath === path) {
        this.applyRename(path, next);
        await Promise.all([this.refreshTree(), this.refreshNotes()]);
      }
    } catch {
      /* try again on the next pause */
    }
  }

  /** Updates every reference after a note / folder moved from `from` to `to`. */
  applyRename(from: string, to: string): void {
    const notePaths = new Set<string>([...this.loadedPaths]);
    for (const p of notePaths) {
      const n = remapPath(p, from, to);
      if (n !== p) {
        this.editor?.rename(p, n);
        this.loadedPaths.delete(p);
        this.loadedPaths.add(n);
      }
    }
    const map = (p: string) => remapPath(p, from, to);
    if (this.currentPath) this.currentPath = map(this.currentPath);
    if (this.selected) this.selected = map(this.selected);
    if (this.homeTaskNote) this.homeTaskNote = map(this.homeTaskNote);
    this.nav = this.nav.map(map);
    this.readModes = this.readModes.map(map);
    this.state.pinned = this.state.pinned.map(map);
    this.state.expanded = this.state.expanded.map(map);
    this.state.history = this.state.history.map(map);
    this.state.user_named = this.state.user_named.map(map);
    this.state.table_groups = Object.fromEntries(Object.entries(this.state.table_groups ?? {}).map(([note, g]) => [map(note), g]));
    this.state.wide_tables = Object.fromEntries(Object.entries(this.state.wide_tables ?? {}).map(([note, ids]) => [map(note), ids]));
    this.state.wide_charts = Object.fromEntries(Object.entries(this.state.wide_charts ?? {}).map(([note, keys]) => [map(note), keys]));
    this.state.sheet_columns = Object.fromEntries(Object.entries(this.state.sheet_columns ?? {}).map(([note, t]) => [map(note), t]));
    if (this.state.last_note) this.state.last_note = map(this.state.last_note);
    if (this.config.home.note && remapPath(this.config.home.note, from, to) !== this.config.home.note) {
      this.config.home.note = map(this.config.home.note);
      this.configChanged();
    }
    this.stateChanged();
  }

  private forgetPath(path: string): void {
    for (const p of [...this.loadedPaths]) {
      if (isInside(p, path)) {
        this.editor?.forget(p);
        this.loadedPaths.delete(p);
      }
    }
    const keep = (p: string) => !isInside(p, path);
    this.nav = this.nav.filter(keep);
    this.navIndex = Math.min(this.navIndex, this.nav.length - 1);
    this.state.pinned = this.state.pinned.filter(keep);
    this.state.expanded = this.state.expanded.filter(keep);
    this.state.history = this.state.history.filter(keep);
    if (this.state.last_note && !keep(this.state.last_note)) this.state.last_note = null;
    this.stateChanged();
  }

  private async checkDisk(): Promise<void> {
    const path = this.currentPath;
    if (!path || !this.editor) return;
    let disk: string;
    try {
      disk = await api.readNote(path);
    } catch {
      return;
    }
    if (path !== this.currentPath) return;
    if (disk === this.savedText) return;
    const buf = this.editor.getText();
    if (disk === buf) {
      this.savedText = disk;
      this.dirty = false;
      return;
    }
    if (!this.dirty) {
      this.editor.load(path, disk);
      this.savedText = disk;
      this.dirty = false;
      this.renderNow();
    } else {
      this.diskText = disk;
      this.changedOnDisk = true;
    }
  }

  reloadFromDisk(): void {
    if (!this.currentPath || this.diskText === null || !this.editor) return;
    this.editor.replaceAll(this.diskText);
    this.savedText = this.diskText;
    this.dirty = false;
    this.diskText = null;
    this.changedOnDisk = false;
    this.renderNow();
  }

  keepMine(): void {
    if (this.diskText !== null) this.savedText = this.diskText;
    this.diskText = null;
    this.changedOnDisk = false;
    this.dirty = true;
    if (this.autosave) this.save();
  }

  async closeNote(): Promise<void> {
    if (!(await this.leaveCurrent())) return;
    this.currentPath = null;
    this.rendered = null;
    this.cursor = { line: 0, table: null };
    this.view = "home";
    this.homeKind = this.config.home.screen === "library" ? "library" : "summary";
    this.refreshHome();
  }

  async showHome(kind: HomeKind): Promise<void> {
    if (this.view === "note" && !(await this.leaveCurrent())) return;
    this.currentPath = null;
    this.rendered = null;
    this.cursor = { line: 0, table: null };
    this.view = "home";
    this.homeKind = kind;
    if (kind === "summary") this.refreshHome();
    else this.refreshNotes();
  }

  /** Home (⌘⇧H, sidebar): the configured home screen; "last_note" shows the summary. */
  async goHome(): Promise<void> {
    const screen = this.config.home.screen;
    if (screen === "note" && this.config.home.note && this.noteExists(this.config.home.note)) {
      await this.openNote(this.config.home.note, { read: true });
      return;
    }
    await this.showHome(screen === "library" ? "library" : "summary");
  }

  openConfigFile(): void {
    this.settingsOpen = false;
    this.openNote(CONFIG_PATH);
  }

  /** Folder a new note goes to: the selected folder, the selected / open note's folder, the root. */
  /** Where New Note / New Folder create: inside the selected folder, else next to the selected
   *  note (a top-level note: the top level), else the top level. */
  targetFolder(): string {
    if (this.selected) {
      const node = this.findNode(this.selected);
      if (node?.kind === "folder") return node.path;
      if (node) return folderOf(node.path);
    }
    // Nothing selected (e.g. after a click on the tree's empty space): the top level.
    return "";
  }

  async newNote(dir: string = this.targetFolder()): Promise<void> {
    if (!this.workspace) return;
    if (!(await this.leaveCurrent())) return;
    try {
      const path = await api.createNote(dir);
      await Promise.all([this.refreshTree(), this.refreshNotes()]);
      if (dir) this.expand(dir, true);
      if (await this.openNote(path)) {
        await tick();
        this.editor?.cursorToEndOfLine(0);
        this.editor?.focus();
      }
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  /** New Sheet (SPEC §8.11): a note shown as an empty sheet, ready to type in. */
  async newSpreadsheet(dir: string = this.targetFolder()): Promise<void> {
    if (!this.workspace) return;
    if (!(await this.leaveCurrent())) return;
    try {
      const path = await api.createSpreadsheet(dir);
      await Promise.all([this.refreshTree(), this.refreshNotes()]);
      if (dir) this.expand(dir, true);
      if (await this.openNote(path)) {
        await tick();
        this.sheet?.focus();
      }
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  /** New Slides (SPEC §8.10): a note marked as a presentation, the cursor in its title. */
  async newPresentation(dir: string = this.targetFolder()): Promise<void> {
    if (!this.canCreatePresentation) return;
    if (!(await this.leaveCurrent())) return;
    try {
      const path = await api.createPresentation(dir);
      await Promise.all([this.refreshTree(), this.refreshNotes()]);
      if (dir) this.expand(dir, true);
      if (await this.openNote(path)) {
        await tick();
        const title = this.editor?.getText().split("\n").findIndex((l) => /^#\s*$/.test(l)) ?? -1;
        this.editor?.cursorToEndOfLine(Math.max(0, title));
        this.editor?.focus();
      }
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  /** Turns the open note into a spreadsheet or back: the `view` key of its front matter. */
  toggleSpreadsheet(): void {
    const path = this.currentPath;
    if (!path || this.isConfigNote || !this.editor) return;
    this.sheet?.commit();
    const on = !this.isSheetNote;
    this.readModes = this.readModes.filter((p) => p !== path);
    this.editSheet((text) => withSpreadsheet(text, on));
    if (on) this.readModes = [...this.readModes, path];
    tick().then(() => (on ? this.sheet : this.editor)?.focus());
  }

  /** An edit of the open note as text → text, applied as one undoable change; null: too big. */
  editSheet(edit: (text: string) => string | null): boolean {
    if (!this.editor || !this.currentPath) return false;
    const text = this.editor.getText();
    const next = edit(text);
    if (next === null) {
      this.toast(`A sheet holds at most ${MAX_CELLS.toLocaleString("en-US")} cells`);
      return false;
    }
    const patch = linePatch(text, next);
    if (patch) {
      this.editor.applyPatch(patch);
      this.scheduleRender.cancel();
      void this.renderNow();
    }
    return true;
  }

  /** Remembers the column widths of a sheet of the open note; the Markdown never changes. */
  setSheetColumns(id: string, widths: number[]): void {
    const path = this.currentPath;
    if (!path) return;
    const all = this.state.sheet_columns ?? {};
    this.state.sheet_columns = { ...all, [path]: { ...(all[path] ?? {}), [id]: widths } };
    this.stateChanged();
  }

  /** Today's daily note (SPEC §4.8): opened, or created from the Daily template first. */
  async openDailyNote(): Promise<void> {
    if (!this.workspace) return;
    const now = new Date();
    const time = `${String(now.getHours()).padStart(2, "0")}:${String(now.getMinutes()).padStart(2, "0")}`;
    try {
      const { path, created } = await api.dailyNote(isoDate(now), time);
      if (created) await Promise.all([this.refreshTree(), this.refreshNotes()]);
      if (await this.openNote(path)) {
        await tick();
        // A new daily note: the cursor at its end, ready to write.
        if (created && this.editor) this.editor.revealLine(this.editor.getText().split("\n").length - 1, Infinity);
        this.editor?.focus();
      }
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  /** The templates folder, workspace-relative (`[notes] templates_folder`). */
  templatesFolder(): string {
    return this.config.notes.templates_folder.trim().replace(/^\/+|\/+$/g, "");
  }

  /** The notes of the templates folder (SPEC §4.8), by title. */
  templates(notes: NoteMeta[] = this.notes): NoteMeta[] {
    const folder = this.templatesFolder().toLowerCase();
    if (!folder) return [];
    return notes
      .filter((n) => n.path.toLowerCase().startsWith(folder + "/"))
      .sort((a, b) => naturalCompare(a.path, b.path));
  }

  /** New Note from Template… (SPEC §4.8): a note in the target folder from `template`. */
  async newNoteFromTemplate(template: string, dir: string = this.targetFolder()): Promise<void> {
    if (!this.workspace) return;
    if (!(await this.leaveCurrent())) return;
    // A note made from a template doesn't land in the templates folder itself.
    if (isInside(dir, this.templatesFolder()) && this.templatesFolder()) dir = "";
    const now = new Date();
    const time = `${String(now.getHours()).padStart(2, "0")}:${String(now.getMinutes()).padStart(2, "0")}`;
    try {
      const { path } = await api.createFromTemplate(dir, template, isoDate(now), time);
      await Promise.all([this.refreshTree(), this.refreshNotes()]);
      if (dir) this.expand(dir, true);
      if (await this.openNote(path)) {
        await tick();
        // An empty title (`# {{title}}`): type it, as in a new note.
        if (/^#\s*$/.test(this.editor?.getText().split("\n")[0] ?? "")) this.editor?.cursorToEndOfLine(0);
        this.editor?.focus();
      }
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  async createNoteTitled(title: string, dir = ""): Promise<void> {
    try {
      const path = await api.createNoteTitled(dir, title);
      await Promise.all([this.refreshTree(), this.refreshNotes()]);
      await this.openNote(path);
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  async newFolder(dir: string = this.targetFolder()): Promise<void> {
    if (!this.workspace) return;
    const parent = dir ? this.findNode(dir) : this.tree;
    const taken = new Set((parent?.children ?? []).map((c) => c.name.toLowerCase()));
    let name = "New Folder";
    for (let i = 2; taken.has(name.toLowerCase()); i++) name = `New Folder ${i}`;
    try {
      const path = await api.createFolder(dir, name);
      if (dir) this.expand(dir, true);
      await this.refreshTree();
      if (!this.config.ui.sidebar_visible || this.bare) {
        this.leaveBare();
        this.config.ui.sidebar_visible = true;
        this.configChanged();
      }
      this.selected = path;
      this.renaming = path;
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  startRename(path: string): void {
    if (!this.config.ui.sidebar_visible || this.bare) {
      this.leaveBare();
      this.config.ui.sidebar_visible = true;
      this.configChanged();
    }
    this.expandTo(path);
    this.selected = path;
    this.renaming = path;
  }

  async commitRename(path: string, name: string): Promise<void> {
    this.renaming = null;
    const node = this.findNode(path);
    const trimmed = name.trim();
    const current = node?.kind === "note" ? stem(path) : baseName(path);
    if (!trimmed || trimmed === current) {
      document.querySelector<HTMLElement>(".tree")?.focus();
      return;
    }
    if (path === this.currentPath && this.dirty) await this.save();
    try {
      const next = await api.rename(path, trimmed);
      if (node?.kind === "note" || path.endsWith(".md")) {
        this.state.user_named = [...this.state.user_named.filter((p) => p !== path), next];
      }
      this.applyRename(path, next);
      await Promise.all([this.refreshTree(), this.refreshNotes()]);
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
    document.querySelector<HTMLElement>(".tree")?.focus();
  }

  async moveEntry(path: string, destDir: string): Promise<void> {
    if (folderOf(path) === destDir || isInside(destDir, path)) return;
    if (this.currentPath && isInside(this.currentPath, path) && this.dirty) await this.save();
    try {
      const next = await api.moveEntry(path, destDir);
      this.applyRename(path, next);
      if (destDir) this.expand(destDir, true);
      await Promise.all([this.refreshTree(), this.refreshNotes()]);
      // The note's image paths were rewritten on disk: reload a clean buffer.
      if (this.currentPath && isInside(this.currentPath, next) && this.editor) {
        const disk = await api.readNote(this.currentPath);
        if (disk !== this.editor.getText()) {
          this.editor.load(this.currentPath, disk);
          this.savedText = disk;
          this.dirty = false;
          this.renderNow();
        } else this.savedText = disk;
      }
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  async duplicateEntry(path: string): Promise<void> {
    try {
      if (path === this.currentPath && this.dirty) await this.save();
      const next = await api.duplicate(path);
      await Promise.all([this.refreshTree(), this.refreshNotes()]);
      if (next.endsWith(".md") || next.endsWith(".markdown")) await this.openNote(next);
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  async trashEntry(path: string): Promise<void> {
    const node = this.findNode(path);
    const isFolder = node?.kind === "folder";
    let withImages = false;
    if (isFolder) {
      let count = 0;
      try {
        count = await api.countNotes(path);
      } catch {
        /* unknown */
      }
      const r = await this.ask({
        title: `Move “${baseName(path)}” to Trash?`,
        message: count > 0 ? `The folder and the ${count === 1 ? "note" : `${count} notes`} inside it will be moved to the Trash.` : "The folder will be moved to the Trash.",
        buttons: [
          { id: "cancel", label: "Cancel" },
          { id: "trash", label: "Move to Trash", primary: true },
        ],
      });
      if (r.button !== "trash") return;
    } else {
      let images = 0;
      try {
        images = await api.exclusiveImages(path);
      } catch {
        /* none */
      }
      const r = await this.ask({
        title: `Move “${this.titleOf(path)}” to Trash?`,
        message: "You can restore it from the Trash.",
        checkbox: images > 0 ? { label: `Also move ${images === 1 ? "1 image" : `${images} images`} only this note uses to Trash`, checked: true } : undefined,
        buttons: [
          { id: "cancel", label: "Cancel" },
          { id: "trash", label: "Move to Trash", primary: true },
        ],
      });
      if (r.button !== "trash") return;
      withImages = images > 0 && r.checked;
    }
    const closing = this.currentPath !== null && !this.isConfigNote && isInside(this.currentPath, path);
    try {
      await api.trash(path, withImages);
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
      return;
    }
    if (closing) {
      this.dirty = false;
      this.afterPause.cancel();
      this.currentPath = null;
      this.rendered = null;
      this.view = "home";
      this.homeKind = this.config.home.screen === "library" ? "library" : "summary";
      this.refreshHome();
    }
    this.forgetPath(path);
    if (this.selected && isInside(this.selected, path)) this.selected = null;
    await Promise.all([this.refreshTree(), this.refreshNotes()]);
    if (this.view === "home") this.refreshHome();
    this.toast("Moved to Trash", { action: { label: "Undo", command: "undo_trash" } });
  }

  async undoTrash(): Promise<void> {
    try {
      await api.undoTrash();
      await Promise.all([this.refreshTree(), this.refreshNotes()]);
      if (this.view === "home") this.refreshHome();
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  togglePin(path: string): void {
    const pinned = this.state.pinned.includes(path);
    this.state.pinned = pinned ? this.state.pinned.filter((p) => p !== path) : [...this.state.pinned, path];
    this.stateChanged();
    if (this.view === "home") this.refreshHome();
  }

  reorderPinned(from: string, before: string | null): void {
    const list = this.state.pinned.filter((p) => p !== from);
    const i = before ? list.indexOf(before) : -1;
    if (i < 0) list.push(from);
    else list.splice(i, 0, from);
    this.state.pinned = list;
    this.stateChanged();
  }

  async revealInFinder(path: string): Promise<void> {
    try {
      await api.revealInFinder(path);
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  private async detectKayet(): Promise<void> {
    try {
      this.kayetInstalled = await api.kayetInstalled();
    } catch {
      // Open in kayet stays as it was.
    }
  }

  /** Opens a note in the kayet text editor, saved first so kayet shows what nodio does. */
  async openInKayet(path: string): Promise<void> {
    try {
      if (path === this.currentPath) {
        this.sheet?.commit();
        // An unanswered “Changed on disk” keeps the file as it is: saving would pick a side.
        if (this.dirty && !this.changedOnDisk && !(await this.save())) return;
      }
      await api.openInKayet(path);
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  async copyPath(path: string): Promise<void> {
    try {
      const abs = await api.absolutePath(path);
      await navigator.clipboard.writeText(abs);
      this.toast("Path copied");
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  isExpanded(path: string): boolean {
    return this.state.expanded.includes(path);
  }

  expand(path: string, open: boolean): void {
    const has = this.state.expanded.includes(path);
    if (open === has) return;
    this.state.expanded = open ? [...this.state.expanded, path] : this.state.expanded.filter((p) => p !== path);
    this.stateChanged();
  }

  expandTo(path: string): void {
    const parts = path.split("/");
    let changed = false;
    const exp = [...this.state.expanded];
    for (let i = 1; i < parts.length; i++) {
      const dir = parts.slice(0, i).join("/");
      if (!exp.includes(dir)) {
        exp.push(dir);
        changed = true;
      }
    }
    if (changed) {
      this.state.expanded = exp;
      this.stateChanged();
    }
  }

  // ───────────────────────────── preview interactions ─────────────────────────────

  private async applyAndSave(patch: Patch | null, failMessage: string): Promise<void> {
    if (!patch) {
      this.toast(failMessage);
      return;
    }
    this.editor?.applyPatch(patch);
    this.afterPause.cancel();
    await this.save();
    this.scheduleRender.cancel();
    await this.renderNow();
  }

  /** Checkbox in the preview (SPEC §8.2): one undoable edit, saved immediately. */
  async toggleTaskInBuffer(line: number): Promise<void> {
    if (!this.editor || !this.currentPath) return;
    try {
      const patch = await api.toggleTask(this.editor.getText(), line);
      await this.applyAndSave(patch, "That task changed — not toggled");
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  /** A block edited in the preview (SPEC §8.9): one undoable edit of its lines, saved. */
  async editLinesInBuffer(from: number, to: number, expected: string[], lines: string[]): Promise<void> {
    if (!this.editor || !this.currentPath) return;
    const current = this.editor.getText().split("\n").slice(from, to);
    const same = current.length === expected.length && current.every((l, i) => l === expected[i]);
    try {
      if (same) await this.applyAndSave({ from_line: from, to_line: to, lines }, "");
      else {
        this.toast("That block changed — not edited");
        await this.renderNow();
      }
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  /** A table cell edited in the preview (SPEC §8.9): only its row's line changes, saved. */
  async editCellInBuffer(line: number, row: number, column: number, expected: string, value: string): Promise<void> {
    if (!this.editor || !this.currentPath) return;
    const lines = this.editor.getText().split("\n");
    const updated = lines[line] === expected ? setCellText(expected, column, value, columnAlign(lines[line - row - 1] ?? "", column)) : null;
    try {
      if (updated === null) {
        this.toast("That table changed — not edited");
        await this.renderNow();
      } else if (updated !== expected) {
        await this.applyAndSave({ from_line: line, to_line: line + 1, lines: [updated] }, "");
      }
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  /** Table edits from the preview / palette (SPEC §8.6). */
  async tableAction(table: number, action: TableAction): Promise<void> {
    if (!this.editor || !this.currentPath) return;
    try {
      const patch = await api.tableAction(this.editor.getText(), table, action);
      await this.applyAndSave(patch, "Nothing to change in this table");
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  tableActionAtCursor(action: TableAction): void {
    if (this.cursor.table !== null) this.tableAction(this.cursor.table, action);
  }

  async copyTable(table: number, as: "csv" | "markdown"): Promise<void> {
    if (!this.editor) return;
    try {
      const text = this.editor.getText();
      const out = as === "csv" ? await api.tableCsv(text, table) : await api.tableMarkdown(text, table);
      await navigator.clipboard.writeText(out);
      this.toast(as === "csv" ? "Table copied as CSV" : "Table copied as Markdown");
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  copyTableAtCursor(as: "csv" | "markdown"): void {
    if (this.cursor.table !== null) this.copyTable(this.cursor.table, as);
  }

  /** Home Tasks widget checkbox: through the buffer when the note is open, else on disk. */
  async toggleTaskAnywhere(path: string, line: number, text: string): Promise<void> {
    try {
      if (path === this.currentPath && this.editor) await this.toggleTaskInBuffer(line);
      else await api.toggleTaskOnDisk(path, line, text);
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
    await this.refreshHome();
  }

  editorCommand(cmd: EditorCommand): void {
    if (!this.editor || !this.hasNote) return;
    if (this.sheetShown && this.sheet?.run(cmd)) return;
    if (this.readMode && this.currentPath) this.readModes = this.readModes.filter((p) => p !== this.currentPath);
    tick().then(() => {
      this.editor?.run(cmd);
    });
  }

  insertImage(): void {
    this.editorCommand("insert_image");
  }

  async downloadRemoteImages(): Promise<void> {
    if (!this.editor || !this.currentPath) return;
    try {
      const patch = await api.downloadRemoteImages(this.currentPath, this.editor.getText());
      if (!patch) {
        this.toast("No remote images in this note");
        return;
      }
      await this.applyAndSave(patch, "");
      this.toast("Remote images downloaded");
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  // ───────────────────────────── export ─────────────────────────────

  async exportHtml(): Promise<void> {
    if (!this.editor || !this.currentPath) return;
    try {
      const dest = await saveDialog({ defaultPath: `${this.currentTitle}.html`, filters: [{ name: "HTML", extensions: ["html"] }] });
      if (!dest) return;
      await api.exportHtml(this.editor.getText(), this.currentPath, dest);
      this.toast(`Exported ${baseName(dest)}`);
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  async exportPdf(): Promise<void> {
    if (!this.editor || !this.currentPath) return;
    try {
      const html = await api.exportHtmlString(this.editor.getText(), this.currentPath);
      preparePrint(html);
      await api.printHtml(html);
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  async exportCsv(): Promise<void> {
    if (!this.editor || this.cursor.table === null) return;
    const table = this.cursor.table;
    const id = this.rendered?.tables[table]?.id ?? `table${table + 1}`;
    try {
      const dest = await saveDialog({ defaultPath: `${this.currentTitle} ${id}.csv`, filters: [{ name: "CSV", extensions: ["csv"] }] });
      if (!dest) return;
      await api.exportCsv(this.editor.getText(), table, dest);
      this.toast(`Exported ${baseName(dest)}`);
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  // ───────────────────────────── drops ─────────────────────────────

  async onFileDrop(paths: string[], x: number, y: number): Promise<void> {
    if (!this.workspace || paths.length === 0) return;
    const el = document.elementFromPoint(x, y);
    const target = el?.closest<HTMLElement>("[data-drop-dir]");
    try {
      if (target) {
        const dir = target.dataset.dropDir ?? "";
        const created = await api.importFiles(dir, paths);
        await Promise.all([this.refreshTree(), this.refreshNotes()]);
        if (dir) this.expand(dir, true);
        if (created.length === 1) await this.openNote(created[0]);
        return;
      }
      if (this.hasNote && this.isSheetNote && paths.every(isImagePath)) {
        this.toast("A spreadsheet can't hold images");
        return;
      }
      if (this.hasNote && !this.isConfigNote && el?.closest(".editor-pane") && this.editor && this.currentPath) {
        const images = paths.filter(isImagePath);
        if (images.length === 0) {
          this.toast("Only images can be dropped into a note");
          return;
        }
        const links: string[] = [];
        for (const p of images) links.push(`![](${await api.importImage(this.currentPath, { path: p })})`);
        this.editor.insertAtCursor(links.join("\n"));
        return;
      }
      const dir = this.hasNote && !this.isConfigNote && this.currentPath ? folderOf(this.currentPath) : "";
      const created = await api.importFiles(dir, paths);
      await Promise.all([this.refreshTree(), this.refreshNotes()]);
      if (created.length === 1) await this.openNote(created[0]);
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  // ───────────────────────────── MCP ─────────────────────────────

  private onMcpWrite(w: McpWrite): void {
    const open = w.path === this.currentPath;
    const message = `${w.client || "An agent"} updated ${w.title}`;
    if (open && w.previous !== null) {
      const previous = w.previous;
      this.toast(message, {
        action: {
          label: "Undo",
          run: async () => {
            try {
              await api.writeNote(w.path, previous);
              if (this.currentPath === w.path && this.editor) {
                this.editor.load(w.path, previous);
                this.savedText = previous;
                this.dirty = false;
                this.changedOnDisk = false;
                this.renderNow();
              }
            } catch (e) {
              this.toast(errorMessage(e), { kind: "error" });
            }
          },
        },
      });
    } else this.toast(message);
  }

  async setMcpEnabled(enabled: boolean): Promise<void> {
    this.config.mcp.enabled = enabled;
    try {
      this.mcp = await api.mcpSetEnabled(enabled);
      if (this.mcp.error) this.toast(this.mcp.error, { kind: "error" });
    } catch (e) {
      this.config.mcp.enabled = !enabled;
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  async toggleMcp(): Promise<void> {
    const next = !this.config.mcp.enabled;
    await this.setMcpEnabled(next);
    if (this.config.mcp.enabled === next) this.toast(next ? "MCP server on" : "MCP server off");
  }

  // ───────────────────────────── transcription (SPEC §4.9) ─────────────────────────────

  /** Recording or transcribing what's left of a recording. */
  get recording(): boolean {
    return this.transcription.state !== "idle";
  }

  /** Audio is being recorded (Stop applies). */
  get capturing(): boolean {
    return this.transcription.state === "recording";
  }

  /** Transcription is on: the record button and its commands show. */
  get canTranscribe(): boolean {
    return this.config.transcription.enabled && this.hasWorkspace;
  }

  async startTranscription(): Promise<void> {
    if (this.recording) return;
    try {
      this.transcription = await api.transcriptionStart();
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  async stopTranscription(): Promise<void> {
    if (!this.capturing) return;
    try {
      this.transcription = await api.transcriptionStop();
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  async toggleTranscription(): Promise<void> {
    if (this.capturing) await this.stopTranscription();
    else if (!this.recording) await this.startTranscription();
  }

  /** The transcript of a recording became a note: open it. */
  private async onTranscriptSaved(path: string): Promise<void> {
    await this.refreshTree();
    if (await this.openNote(path)) this.toast("Transcript saved");
  }

  async loadTranscriptionModel(): Promise<void> {
    try {
      this.transcriptionModel = await api.transcriptionModel();
    } catch {
      /* ignore */
    }
  }

  async downloadTranscriptionModel(): Promise<void> {
    try {
      this.transcriptionModel = await api.transcriptionDownloadModel();
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  async cancelTranscriptionDownload(): Promise<void> {
    try {
      await api.transcriptionCancelDownload();
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  async removeTranscriptionModel(): Promise<void> {
    const r = await this.ask({
      title: "Remove the speech model?",
      message: "Transcription is turned off until you download the model again. Your transcripts stay.",
      buttons: [
        { id: "remove", label: "Remove", destructive: true },
        { id: "cancel", label: "Cancel", primary: true },
      ],
    });
    if (r.button !== "remove") return;
    try {
      this.transcriptionModel = await api.transcriptionRemoveModel();
      this.config.transcription.enabled = false;
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  /** Turns transcription on (only with the model downloaded) or off. */
  setTranscriptionEnabled(on: boolean): void {
    if (on && this.transcriptionModel?.state !== "ready") return;
    this.config.transcription.enabled = on;
    this.configChanged();
  }

  // ───────────────────────────── command line ─────────────────────────────

  /** `nodio open [note | folder]` (SPEC §4.7): switch workspace if needed, open the note. */
  async handleCliOpen(): Promise<void> {
    let req: CliOpen | null = null;
    try {
      req = await api.cliPending();
    } catch {
      return;
    }
    if (!req) return;
    if (req.workspace && req.workspace !== this.workspace?.path) {
      await this.openWorkspace(req.workspace);
      if (req.workspace !== this.workspace?.path) return;
    }
    if (req.note) await this.openNote(req.note);
  }

  async loadCliStatus(): Promise<void> {
    try {
      this.cliInstalled = await api.cliStatus();
    } catch {
      // Install stays offered.
    }
  }

  /** Install Command Line Tool… (menu, palette, Settings → Terminal). */
  async installCli(): Promise<void> {
    try {
      const done = await api.installCli();
      if (done === "installed") this.toast("Installed the nodio command. Run “nodio help” in Terminal.");
      else if (done === "alreadyInstalled") this.toast("The nodio command is already installed. Run “nodio help” in Terminal.");
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
    void this.loadCliStatus();
  }

  /** Uninstall Command Line Tool…, offered while it's installed. */
  async uninstallCli(): Promise<void> {
    try {
      const done = await api.uninstallCli();
      if (done === "uninstalled" || done === "notInstalled") this.toast("Removed the nodio command. Install it again in Settings → Terminal or from the nodio menu.");
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
    void this.loadCliStatus();
  }

  // ───────────────────────────── updates ─────────────────────────────

  /** Check for Updates… (menu, palette, About, Settings): also reports "up to date" and failures. */
  async checkForUpdates(): Promise<void> {
    try {
      const r = await api.checkForUpdates();
      if (r.kind === "up-to-date") this.toast(`You're up to date — nodio ${r.current}`);
      else await this.offerUpdate(r, true);
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  private updating = false;

  /**
   * Offers a newer release: Update installs it and restarts, Skip This Version keeps automatic
   * checks from offering it again, Later does nothing (SPEC §5.12).
   */
  async offerUpdate(u: Extract<UpdateChecked, { kind: "available" }>, manual: boolean): Promise<void> {
    // An automatic offer never replaces a dialog that is open; the next check offers it again.
    if (this.updating || (!manual && this.dialog)) return;
    const a = await this.ask({
      title: `nodio ${u.version} is available`,
      message: `You have ${u.current}. nodio restarts to finish updating.`,
      buttons: [
        { id: "skip", label: "Skip This Version" },
        { id: "later", label: "Later" },
        { id: "update", label: "Update", primary: true },
      ],
    });
    if (a.button === "skip") {
      this.config.updates.skipped_version = u.version;
      this.configChanged();
      return;
    }
    if (a.button !== "update") return;
    this.updating = true;
    this.toast(`Downloading nodio ${u.version}…`);
    try {
      const r = await api.installUpdate();
      if (r === "download") await api.openUrl(u.page);
      else if (r === "installed") await this.restartAfterUpdate(u.version);
    } catch (e) {
      const b = await this.ask({
        title: "Couldn't install the update",
        message: `${errorMessage(e)}\n\nYou can download nodio ${u.version} instead.`,
        buttons: [
          { id: "cancel", label: "Cancel" },
          { id: "download", label: "Download", primary: true },
        ],
      });
      if (b.button === "download") await api.openUrl(u.page);
    } finally {
      this.updating = false;
    }
  }

  /** Saves (or asks about) the open note, then restarts into the new version. */
  private async restartAfterUpdate(version: string): Promise<void> {
    if (!(await this.leaveCurrent())) {
      this.toast(`nodio ${version} starts the next time you open nodio`);
      return;
    }
    await api.restartApp();
  }

  // ───────────────────────────── panels ─────────────────────────────

  openAbout(): void {
    this.palette = null;
    this.aboutOpen = true;
  }

  openSettings(tab?: SettingsTab): void {
    this.palette = null;
    if (tab) this.settingsTab = tab;
    this.settingsOpen = true;
  }

  /** The home Tasks widget filtered to one note: its tasks, open first (null: no filter). */
  get homeNoteTasks(): TaskItem[] | null {
    const path = this.homeTaskNote;
    if (!path || !this.allTasks) return null;
    const tasks = this.allTasks.filter((t) => t.path === path);
    return [...tasks.filter((t) => !t.checked), ...tasks.filter((t) => t.checked)];
  }

  /** Filters the home Tasks widget to one note's tasks; null clears the filter. */
  async setHomeTaskNote(path: string | null): Promise<void> {
    if (path && !this.allTasks) await this.loadAllTasks();
    this.homeTaskNote = path;
  }

  private async loadAllTasks(): Promise<void> {
    try {
      this.allTasks = await api.listTasks("all");
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  /** The note filter menu: notes with tasks (most open first), "All Notes" to clear it. */
  async taskFilterMenu(x: number, y: number): Promise<void> {
    await this.loadAllTasks();
    const notes = new Map<string, { title: string; open: number; done: number }>();
    for (const t of this.allTasks ?? []) {
      const n = notes.get(t.path) ?? { title: t.title, open: 0, done: 0 };
      if (t.checked) n.done++;
      else n.open++;
      notes.set(t.path, n);
    }
    const sorted = [...notes].sort(([, a], [, b]) => b.open - a.open || naturalCompare(a.title, b.title));
    const items: MenuItem[] = [{ label: "All Notes", checked: this.homeTaskNote === null, run: () => this.setHomeTaskNote(null) }];
    if (sorted.length) items.push({ separator: true });
    for (const [path, n] of sorted) {
      items.push({
        label: n.title,
        shortcut: n.open ? `${n.open} open` : "all done",
        checked: this.homeTaskNote === path,
        run: () => this.setHomeTaskNote(path),
      });
    }
    this.openMenu({ x, y, items });
  }

  openTaskList(): void {
    this.palette = null;
    this.taskListOpen = true;
  }

  openImageCleanup(): void {
    this.palette = null;
    this.imageCleanupOpen = true;
  }

  togglePalette(kind: PaletteKind): void {
    if (this.palette?.kind === kind) {
      this.closePalette(true);
      return;
    }
    if (this.palette) this.closePalette(true);
    this.menu = null;
    this.palette = buildPalette(this, kind);
  }

  closePalette(cancelled: boolean): void {
    const p = this.palette;
    this.palette = null;
    if (cancelled) p?.onCancel?.();
  }

  openMenu(req: MenuRequest): void {
    this.menu = req;
  }

  // ───────────────────────────── commands ─────────────────────────────

  async runCommand(id: string, remember = false): Promise<void> {
    const cmd = getCommand(id);
    if (!cmd) {
      console.warn(`unknown command ${id}`);
      return;
    }
    if (!isAvailable(cmd, this)) return;
    if (remember) {
      this.state.recent_commands = pushRecent(this.state.recent_commands, id);
      this.stateChanged();
    }
    try {
      await cmd.run(this);
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  /** Esc leaves focus mode, and zen mode unless vim is on: there Esc is part of the typing. */
  private get escapes(): boolean {
    return this.focusMode || (this.zen && !this.config.editor.vim);
  }

  /** Window keydown: shortcuts of the registry, Esc of focus and zen mode. */
  handleKey(e: KeyboardEvent): void {
    if (e.defaultPrevented || e.isComposing) return;
    if (this.dialog) return;
    if (e.key === "Escape" && this.gitPopoverOpen) {
      this.gitPopoverOpen = false;
      e.preventDefault();
      return;
    }
    if (e.key === "Escape" && !this.palette && !this.settingsOpen && !this.aboutOpen && !this.menu && !this.presenting && this.escapes) {
      this.leaveBare();
      e.preventDefault();
      return;
    }
    const cmd = commandForKey(e, this, this.isTauri, IS_MAC);
    if (!cmd) return;
    e.preventDefault();
    this.runCommand(cmd.id);
  }

  // ───────────────────────────── toasts & dialogs ─────────────────────────────

  toast(message: string, opts: { kind?: "info" | "error"; action?: ToastAction; duration?: number } = {}): void {
    const id = ++this.toastId;
    this.toasts = [...this.toasts.slice(-3), { id, message, kind: opts.kind ?? "info", action: opts.action ?? null }];
    setTimeout(() => this.dismissToast(id), opts.duration ?? (opts.action ? 6000 : 4000));
  }

  dismissToast(id: number): void {
    this.toasts = this.toasts.filter((t) => t.id !== id);
  }

  runToastAction(t: ToastItem): void {
    this.dismissToast(t.id);
    if (t.action?.run) t.action.run();
    else if (t.action?.command) this.runCommand(t.action.command);
  }

  ask(opts: Omit<DialogRequest, "resolve">): Promise<DialogResult> {
    return new Promise((resolve) => {
      this.dialog = {
        ...opts,
        resolve: (r) => {
          this.dialog = null;
          resolve(r);
        },
      };
    });
  }

  // ───────────────────────────── sidebar helpers ─────────────────────────────

  /** Sorted children (folders first, natural order) — Rust already sorts; this keeps it stable. */
  sortedChildren(node: TreeNode): TreeNode[] {
    const show = this.config.sidebar.show_other_files;
    const kids = node.children.filter((c) => show || c.kind !== "other");
    if (this.config.sidebar.sort === "modified") return kids;
    return [...kids].sort((a, b) => {
      const fa = a.kind === "folder" ? 0 : 1;
      const fb = b.kind === "folder" ? 0 : 1;
      if (fa !== fb) return fa - fb;
      return naturalCompare(a.kind === "folder" ? a.name : a.title, b.kind === "folder" ? b.name : b.title);
    });
  }

  /** Whether `path` is the open workspace (recent entries are stored as `~/…`). */
  isCurrentWorkspace(path: string): boolean {
    return !!this.workspace && samePath(path, this.workspace.path);
  }

  /** A workspace's display name: the folder name, "nodio" for the default one. */
  workspaceName(path: string): string {
    if (this.defaultWorkspace && samePath(path, this.defaultWorkspace)) return "nodio";
    return baseName(path.replace(/\/+$/, "")) || path;
  }

  /** Removes a workspace from nodio (not the open one); its folder and notes stay on disk. */
  async removeWorkspace(path: string): Promise<void> {
    if (this.isCurrentWorkspace(path)) return;
    try {
      this.config = await api.removeWorkspace(path);
      this.toast(`Removed “${this.workspaceName(path)}” — its notes stay in ${tildePath(path)}`);
    } catch (e) {
      this.toast(errorMessage(e), { kind: "error" });
    }
  }

  workspaceMenu(x: number, y: number): void {
    const items: MenuItem[] = [];
    const recent = this.config.workspace.recent.filter((p) => !this.isCurrentWorkspace(p)).slice(0, 5);
    for (const p of recent) items.push({ label: this.workspaceName(p), shortcut: tildePath(p), run: () => this.openWorkspace(p) });
    if (recent.length) items.push({ separator: true });
    items.push({ label: "Open Workspace…", shortcut: "⌘⇧O", run: () => this.chooseWorkspace() });
    items.push({ label: "Manage Workspaces…", run: () => this.openSettings("general") });
    items.push({ label: "Reveal in Finder", run: () => this.revealInFinder("") });
    this.openMenu({ x, y, items, above: true });
  }

  entryMenu(x: number, y: number, node: TreeNode | null): void {
    const dir = !node ? "" : node.kind === "folder" ? node.path : folderOf(node.path);
    const items: MenuItem[] = [
      { label: "New Note", run: () => this.newNote(dir) },
      { label: "New Sheet", run: () => this.newSpreadsheet(dir) },
      ...(this.canCreatePresentation ? [{ label: "New Slides", run: () => this.newPresentation(dir) }] : []),
      { label: "New Folder", run: () => this.newFolder(dir) },
    ];
    // The daily-notes and recordings folders (or the empty space, when that folder is the root).
    if (!node || node.kind === "folder") {
      const here = (folder: string) => sameFolder(folder, node?.path ?? "");
      if (this.hasWorkspace && here(this.config.notes.daily_folder)) {
        items.push({ label: "New Daily Note", run: () => this.openDailyNote() });
      }
      if (this.canTranscribe && !this.recording && here(this.config.transcription.folder)) {
        items.push({ label: "Start Transcription", run: () => this.startTranscription() });
      }
    }
    if (node && node.path !== "") {
      items.push({ separator: true });
      items.push({ label: "Rename", run: () => this.startRename(node.path) });
      if (node.kind !== "folder") items.push({ label: "Duplicate", run: () => this.duplicateEntry(node.path) });
      if (node.kind === "note") {
        const pinned = this.state.pinned.includes(node.path);
        items.push({ label: pinned ? "Unpin" : "Pin", run: () => this.togglePin(node.path) });
      }
      items.push({ separator: true });
      items.push({ label: "Reveal in Finder", run: () => this.revealInFinder(node.path) });
      if (node.kind === "note" && this.kayetInstalled) items.push({ label: "Open in kayet", run: () => this.openInKayet(node.path) });
      items.push({ label: "Copy Path", run: () => this.copyPath(node.path) });
      items.push({ separator: true });
      items.push({ label: "Move to Trash", destructive: true, run: () => this.trashEntry(node.path) });
    }
    this.openMenu({ x, y, items });
  }
}

/** Whether a configured folder (`"Daily"`, `"/Daily/"`, `""` = the root) is the tree folder `path`. */
function sameFolder(configured: string, path: string): boolean {
  // Case-insensitive like the file system (and the daily-note lookup).
  return configured.replace(/^\/+|\/+$/g, "").toLowerCase() === path.toLowerCase();
}

export let app: App;

export function createApp(isTauri: boolean): App {
  app = new App(isTauri);
  return app;
}

/**
 * PDF export prints the web view itself (app/src/export.rs), so the export document is placed
 * into a print-only container: on screen it is hidden, in print everything else is. It stays
 * until the next export because WebKit renders pages lazily while the print sheet is open.
 */
function preparePrint(html: string): void {
  const doc = new DOMParser().parseFromString(html, "text/html");
  document.getElementById("print-root")?.remove();
  const root = document.createElement("div");
  root.id = "print-root";
  const css = [...doc.querySelectorAll("style")].map((s) => s.textContent ?? "").join("\n");
  const style = document.createElement("style");
  style.textContent =
    "@media screen { #print-root { display: none !important; } }\n" +
    "@media print { body > *:not(#print-root) { display: none !important; } html, body { background: #fff !important; }\n" +
    css.replace(/(^|\})\s*body\s*\{/g, "$1 #print-root {").replace(/:root\s*\{/g, "#print-root {") +
    "\n}";
  root.appendChild(style);
  const main = document.createElement("main");
  main.className = "markdown-body";
  main.innerHTML = doc.querySelector("main")?.innerHTML ?? "";
  root.appendChild(main);
  document.body.appendChild(root);
}
