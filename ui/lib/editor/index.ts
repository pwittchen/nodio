// The note editor (SPEC §6): CodeMirror 6 in Markdown mode with smart Markdown, slash menu, table
// editing, formula assistance, find / replace, spell check, per-note undo history and vim mode.
// Implements the contract in ./types.ts.

import { Compartment, EditorSelection, EditorState, type Extension, Prec, type StateCommand, type Transaction } from "@codemirror/state";
import { EditorView, drawSelection, highlightSpecialChars, keymap, lineNumbers } from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentWithTab, isolateHistory, redo, selectAll, undo } from "@codemirror/commands";
import { syntaxHighlighting } from "@codemirror/language";
import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { languages } from "@codemirror/language-data";
import { autocompletion, completionStatus } from "@codemirror/autocomplete";
import { searchKeymap } from "@codemirror/search";

import type { Patch, TableInfo } from "../api";
import { isSpreadsheet, keepsSheets } from "../sheet";
import type { CreateEditor, EditorCommand, EditorConfig, EditorHandle, EditorHost } from "./types";
import { emojiClose, emojiSource, openEmojiPicker } from "./emoji";
import { linkSource } from "./links";
import { findBar, openFind } from "./find";
import { formulaGhost, formulaSource, tableIndexAt } from "./formula";
import { markSyntax, nodioHighlight } from "./highlight";
import {
  cycleTask,
  diffChange,
  imageInput,
  insertImageMarkdown,
  patchToChange,
  smartMarkdown,
  toggleBold,
  toggleCode,
  toggleItalic,
  toggleStrike,
  toggleHighlight,
} from "./markdown";
import { type SlashId, TABLE_TEMPLATE, chartTemplate, dismissSlash, dismissedSlash, slashAt, slashSource, slashTemplate } from "./slash";
import { spellCheck } from "./spellcheck";
import { enterRow, moveColumnBy, moveRowBy, nextCell, prevCell, tableOp, tableRangeAt } from "./tableedit";
import { hangingIndent } from "./wrapindent";
import { zenParagraph } from "./zen";

/** Notes over this size open as a plain editor (SPEC §6). */
export const LARGE_NOTE_CHARS = 5 * 1024 * 1024;

const MONO_STACK = `ui-monospace, "SF Mono", SFMono-Regular, Menlo, Monaco, monospace`;
const SYSTEM_STACK = `-apple-system, BlinkMacSystemFont, "SF Pro Text", "Helvetica Neue", sans-serif`;

/** CSS font-family for `[editor] font_family`: "mono", "system" or a font name. */
export function fontStack(family: string): string {
  const f = family.trim();
  if (f === "" || f.toLowerCase() === "mono") return MONO_STACK;
  if (f.toLowerCase() === "system") return SYSTEM_STACK;
  const name = f.replace(/^(["'])(.*)\1$/, "$2");
  return `${JSON.stringify(name)}, ${MONO_STACK}`;
}

function lookTheme(c: EditorConfig): Extension {
  return EditorView.theme({
    "&": { fontSize: `${c.font_size}px` },
    ".cm-content": {
      fontFamily: fontStack(c.font_family),
      lineHeight: String(c.line_height),
      // The readable column excludes the horizontal padding (see editor.css).
      maxWidth: `calc(${c.max_line_width}ch + var(--nodio-editor-pad-x, 48px) * 2)`,
    },
    ".cm-gutters": { fontFamily: fontStack(c.font_family), lineHeight: String(c.line_height) },
  });
}

/** Commands that write Markdown a spreadsheet note has no use for (SPEC §8.11). */
const NOT_IN_SHEETS: ReadonlySet<EditorCommand> = new Set<EditorCommand>([
  "bold", "italic", "strike", "highlight", "code", "toggle_task", "insert_table", "insert_chart", "insert_image", "insert_emoji",
]);

interface Kept {
  state: EditorState;
  scrollTop: number;
  large: boolean;
}

/** Dropped files would be read into the text. */
const noFileDrops = EditorView.domEventHandlers({
  drop: (e) => {
    if (!e.dataTransfer?.files.length) return false;
    e.preventDefault();
    return true;
  },
});

type VimModule = typeof import("@replit/codemirror-vim");

class NodioEditor implements EditorHandle {
  private readonly view: EditorView;
  private config: EditorConfig;
  private readonly kept = new Map<string, Kept>();
  private path: string | null = null;
  private large = false;
  /** The note is a spreadsheet: its text is edited without the Markdown helpers, and guarded. */
  private sheet = false;
  private guardNotified = 0;

  private readonly vimC = new Compartment();
  private readonly lookC = new Compartment();
  private readonly numbersC = new Compartment();
  private readonly wrapC = new Compartment();
  private readonly spellC = new Compartment();
  private readonly smartC = new Compartment();
  private readonly imagesC = new Compartment();
  private readonly zenC = new Compartment();
  private zen = false;
  private vimModule: VimModule | null = null;
  private vimLoading: Promise<void> | null = null;

  /** Start offset of the table the cursor was in, and whether it was edited there. */
  private tableFrom: number | null = null;
  private tableDirty = false;
  private lastCursor: [number, number | null] | null = null;

  private scrollFrame = 0;
  private ignoreScrollUntil = 0;
  private readonly onScrollEvent = () => this.scrolled();

  constructor(
    private readonly parent: HTMLElement,
    private readonly host: EditorHost,
    config: EditorConfig,
  ) {
    this.config = config;
    parent.classList.add("nodio-editor");
    this.view = new EditorView({ parent, state: this.createState("", false) });
    this.view.scrollDOM.addEventListener("scroll", this.onScrollEvent, { passive: true });
    this.ensureVim();
  }

  // ───────────────────────────── state ─────────────────────────────

  private dynamic(large: boolean) {
    const c = this.config;
    this.parent.classList.toggle("nodio-font-system", c.font_family.trim().toLowerCase() === "system");
    return {
      vim: c.vim && this.vimModule ? this.vimModule.vim() : [],
      look: lookTheme(c),
      // Line numbers would push zen mode's column off center.
      numbers: c.line_numbers && !this.zen ? lineNumbers() : [],
      wrap: c.line_wrapping && !this.sheet ? EditorView.lineWrapping : [],
      spell: spellCheck(c.spell_check && !large && !this.sheet),
      smart: this.smart && !large ? smartMarkdown() : [],
      zen: this.zen ? zenParagraph : [],
      images: this.sheet ? noFileDrops : imageInput((source) => this.host.importImage(source), (m) => this.host.notify(m)),
    };
  }

  private get smart(): boolean {
    return this.config.smart_markdown && !this.sheet;
  }

  /** Follows the note's `view` key; the extensions are swapped once the update is through. */
  private followView(doc: string) {
    const sheet = isSpreadsheet(doc);
    if (sheet === this.sheet) return;
    this.sheet = sheet;
    queueMicrotask(() => this.view.dispatch({ effects: this.reconfigureEffects(this.large) }));
  }

  /** Typing, pasting or deleting in a spreadsheet's text can't take its tables apart. */
  private readonly guard = EditorState.transactionFilter.of((tr) => {
    if (!this.sheet || !tr.docChanged) return tr;
    if (["input.patch", "input.format", "input.reload", "undo", "redo"].some((e) => tr.isUserEvent(e))) return tr;
    if (keepsSheets(tr.startState.doc.toString(), tr.newDoc.toString())) return tr;
    if (Date.now() - this.guardNotified > 4000) {
      this.guardNotified = Date.now();
      this.host.notify("That would break the sheet — change rows and columns in the grid (⌘E)");
    }
    return [];
  });

  private reconfigureEffects(large: boolean) {
    const d = this.dynamic(large);
    return [
      this.vimC.reconfigure(d.vim),
      this.lookC.reconfigure(d.look),
      this.numbersC.reconfigure(d.numbers),
      this.wrapC.reconfigure(d.wrap),
      this.spellC.reconfigure(d.spell),
      this.smartC.reconfigure(d.smart),
      this.imagesC.reconfigure(d.images),
      this.zenC.reconfigure(d.zen),
    ];
  }

  private createState(text: string, large: boolean): EditorState {
    const d = this.dynamic(large);
    const common: Extension[] = [
      this.vimC.of(d.vim),
      history(),
      drawSelection(),
      highlightSpecialChars(),
      this.wrapC.of(d.wrap),
      findBar(),
      this.numbersC.of(d.numbers),
      this.lookC.of(d.look),
      this.spellC.of(d.spell),
      this.smartC.of(d.smart),
      this.zenC.of(d.zen),
      keymap.of([
        { key: "Mod-f", run: (v) => (openFind(v, false), true) },
        { key: "Mod-Alt-f", run: (v) => (openFind(v, true), true) },
        ...searchKeymap,
        ...historyKeymap,
        ...defaultKeymap,
        indentWithTab,
      ]),
      EditorView.updateListener.of((u) => {
        if (u.docChanged) {
          const doc = u.state.doc.toString();
          this.followView(doc);
          this.host.onChange(doc);
        }
        if (u.docChanged || u.selectionSet) this.cursorMoved(u.state, u.transactions);
      }),
      EditorView.domEventHandlers({
        blur: () => {
          this.host.onBlur();
          return false;
        },
      }),
      EditorView.contentAttributes.of({ "aria-label": "Editor" }),
    ];
    if (large) return EditorState.create({ doc: text, extensions: common });
    const extensions: Extension[] = [
      ...common,
      this.guard,
      hangingIndent,
      markdown({ base: markdownLanguage, codeLanguages: languages, addKeymap: false, extensions: markSyntax }),
      syntaxHighlighting(nodioHighlight),
      dismissedSlash,
      // Before the completion keymap (same precedence, earlier wins): remembers a dismissed slash.
      Prec.highest(keymap.of([{ key: "Escape", run: (v) => this.escapeSlash(v) }])),
      autocompletion({
        override: [
          (ctx) => (this.smart ? slashSource({ apply: (v, id, from, to) => this.applySlash(v, id, from, to) })(ctx) : null),
          formulaSource(this.host),
          emojiSource(() => this.smart),
          linkSource(this.host, () => this.smart),
        ],
        icons: false,
        closeOnBlur: true,
        tooltipClass: () => "nodio-complete",
      }),
      // After the completion keymap (so ↵ accepts a completion) but ahead of smart Markdown.
      Prec.highest(
        keymap.of([
          { key: "Tab", run: nextCell, shift: prevCell },
          { key: "Enter", run: enterRow },
          { key: "Alt-ArrowUp", run: moveRowBy(-1) },
          { key: "Alt-ArrowDown", run: moveRowBy(1) },
          { key: "Alt-Shift-ArrowLeft", run: moveColumnBy(-1) },
          { key: "Alt-Shift-ArrowRight", run: moveColumnBy(1) },
        ]),
      ),
      emojiClose(() => this.smart),
      this.imagesC.of(d.images),
      formulaGhost(this.host),
    ];
    return EditorState.create({ doc: text, extensions });
  }

  private ensureVim() {
    if (!this.config.vim || this.vimModule || this.vimLoading) return;
    this.vimLoading = import("@replit/codemirror-vim")
      .then((m) => {
        this.vimModule = m;
        if (this.config.vim) this.view.dispatch({ effects: this.vimC.reconfigure(m.vim()) });
      })
      .catch((e) => this.host.notify(`Couldn't load vim mode: ${String(e)}`))
      .finally(() => (this.vimLoading = null));
  }

  // ───────────────────────────── listeners ─────────────────────────────

  private cursorMoved(state: EditorState, transactions: readonly Transaction[]) {
    const head = state.selection.main.head;
    const line = state.doc.lineAt(head).number - 1;
    const tables: TableInfo[] = this.safeTables();
    const table = tableIndexAt(tables, line);
    if (!this.lastCursor || this.lastCursor[0] !== line || this.lastCursor[1] !== table) {
      this.lastCursor = [line, table];
      this.host.onCursor(line, table);
    }
    if (this.large) return;
    // Re-align a table once the cursor leaves it (SPEC §6).
    const docChanged = transactions.some((tr) => tr.docChanged);
    if (this.tableFrom !== null && docChanged) {
      for (const tr of transactions) if (this.tableFrom !== null) this.tableFrom = tr.changes.mapPos(this.tableFrom, -1);
    }
    const range = tableRangeAt(state, head);
    const from = range ? state.doc.line(range.start + 1).from : null;
    const formatting = transactions.some((tr) => tr.isUserEvent("input.format"));
    if (from !== null && from === this.tableFrom) {
      if (docChanged && !formatting) this.tableDirty = true;
      return;
    }
    if (this.tableFrom !== null && this.tableDirty) this.formatOnLeave(line);
    this.tableFrom = from;
    this.tableDirty = from !== null && docChanged && !formatting;
  }

  private safeTables(): TableInfo[] {
    try {
      return this.host.tables() ?? [];
    } catch {
      return [];
    }
  }

  private formatOnLeave(cursorLine: number) {
    if (!this.config.table_autoformat) return;
    const doc = this.view.state.doc;
    this.host.formatTables(doc.toString(), cursorLine).then(
      (patches) => {
        if (patches.length && this.view.state.doc === doc) this.dispatchPatches(patches, "input.format");
      },
      () => {},
    );
  }

  private scrolled() {
    if (performance.now() < this.ignoreScrollUntil) return;
    if (this.scrollFrame) return;
    this.scrollFrame = requestAnimationFrame(() => {
      this.scrollFrame = 0;
      this.host.onScroll(this.topLine());
    });
  }

  /** Source line (0-based, fractional) at the top of the viewport. */
  private topLine(): number {
    const view = this.view;
    const height = Math.max(0, view.scrollDOM.scrollTop - view.documentPadding.top);
    const block = view.lineBlockAtHeight(height);
    const line = view.state.doc.lineAt(block.from).number - 1;
    const fraction = block.height > 0 ? (height - block.top) / block.height : 0;
    return line + Math.max(0, Math.min(1, fraction));
  }

  private escapeSlash(view: EditorView): boolean {
    if (completionStatus(view.state) !== "active") return false;
    const at = slashAt(view.state);
    if (at) view.dispatch({ effects: dismissSlash.of(at.from) });
    return false; // the completion keymap closes the menu
  }

  // ───────────────────────────── inserting blocks ─────────────────────────────

  /** The id of the nearest table above the cursor (for chart templates). */
  private tableAbove(): string | null {
    const line = this.cursorLine();
    let best: TableInfo | null = null;
    for (const t of this.safeTables()) if (t.end_line <= line && (!best || t.end_line > best.end_line)) best = t;
    return best?.id ?? null;
  }

  /**
   * Inserts a block: on the cursor line when it is empty, else after it with a blank line in
   * between; a blank line is kept before following text. `anchor` / `head` are offsets in `text`.
   */
  private insertBlock(text: string, anchor: number, head = anchor) {
    const state = this.view.state;
    const line = state.doc.lineAt(state.selection.main.head);
    const empty = line.text.trim() === "";
    const prefix = empty ? "" : "\n\n";
    const from = empty ? line.from : line.to;
    const to = empty ? line.to : line.to;
    const next = line.number < state.doc.lines ? state.doc.line(line.number + 1).text : "";
    const suffix = next.trim() !== "" ? "\n" : "";
    const base = from + prefix.length;
    this.view.dispatch({
      changes: { from, to, insert: prefix + text + suffix },
      selection: { anchor: base + anchor, head: base + head },
      scrollIntoView: true,
      userEvent: "input",
    });
    this.view.focus();
  }

  private async insertImage(): Promise<void> {
    try {
      const path = await this.host.pickImage();
      if (!path) return;
      const rel = await this.host.importImage({ path });
      insertImageMarkdown(this.view, rel);
    } catch (e) {
      this.host.notify(`Couldn't insert the image: ${String(e)}`);
    }
  }

  private applySlash(view: EditorView, id: SlashId, from: number, to: number) {
    if (id === "image") {
      view.dispatch({ changes: { from, to }, selection: { anchor: from }, userEvent: "delete" });
      void this.insertImage();
      return;
    }
    if (id === "emoji") {
      view.dispatch({ changes: { from, to }, selection: { anchor: from }, userEvent: "delete" });
      openEmojiPicker(view);
      return;
    }
    const t = slashTemplate(id, this.tableAbove());
    if (!t) return;
    const line = view.state.doc.lineAt(from);
    const multiLine = t.text.includes("\n");
    const next = line.number < view.state.doc.lines ? view.state.doc.line(line.number + 1).text : "";
    const suffix = multiLine && next.trim() !== "" ? "\n" : "";
    view.dispatch({
      changes: { from, to, insert: t.text + suffix },
      selection: { anchor: from + t.anchor, head: from + (t.head ?? t.anchor) },
      scrollIntoView: true,
      userEvent: "input.complete",
    });
  }

  // ───────────────────────────── patches ─────────────────────────────

  private dispatchPatches(patches: Patch[], userEvent = "input.patch") {
    const doc = this.view.state.doc;
    const changes = patches.map((p) => patchToChange(doc, p)).sort((a, b) => a.from - b.from);
    // Its own step in the undo history, however quickly the next one follows.
    this.view.dispatch({ changes, userEvent, annotations: isolateHistory.of("full") });
  }

  // ───────────────────────────── EditorHandle ─────────────────────────────

  load(path: string, text: string): void {
    if (this.path !== null) this.kept.set(this.path, { state: this.view.state, scrollTop: this.view.scrollDOM.scrollTop, large: this.large });
    this.path = path;
    this.sheet = isSpreadsheet(text);
    const large = text.length > LARGE_NOTE_CHARS;
    const kept = this.kept.get(path);
    this.tableFrom = null;
    this.tableDirty = false;
    this.lastCursor = null;
    if (kept && kept.large === large) {
      this.large = large;
      this.view.setState(kept.state);
      this.view.dispatch({ effects: this.reconfigureEffects(large) });
      const change = diffChange(this.view.state.doc.toString(), text);
      if (change) this.view.dispatch({ changes: change, userEvent: "input.reload" });
      this.view.scrollDOM.scrollTop = kept.scrollTop;
    } else {
      this.large = large;
      this.view.setState(this.createState(text, large));
      this.view.scrollDOM.scrollTop = 0;
    }
    this.cursorMoved(this.view.state, []);
    if (large) this.host.notify("This note is very large: it opens as plain text, without preview and smart editing.");
  }

  forget(path: string): void {
    this.kept.delete(path);
  }

  rename(oldPath: string, newPath: string): void {
    const kept = this.kept.get(oldPath);
    if (kept) {
      this.kept.delete(oldPath);
      this.kept.set(newPath, kept);
    }
    if (this.path === oldPath) this.path = newPath;
    // A folder rename moves every note below it.
    const prefix = oldPath.endsWith("/") ? oldPath : oldPath + "/";
    for (const [p, k] of [...this.kept]) {
      if (p.startsWith(prefix)) {
        this.kept.delete(p);
        this.kept.set(newPath.replace(/\/?$/, "/") + p.slice(prefix.length), k);
      }
    }
    if (this.path?.startsWith(prefix)) this.path = newPath.replace(/\/?$/, "/") + this.path.slice(prefix.length);
  }

  getText(): string {
    return this.view.state.doc.toString();
  }

  applyPatch(patch: Patch): void {
    this.dispatchPatches([patch]);
  }

  applyPatches(patches: Patch[]): void {
    if (patches.length) this.dispatchPatches(patches);
  }

  undo(): void {
    undo(this.view);
  }

  redo(): void {
    redo(this.view);
  }

  replaceAll(text: string): void {
    const change = diffChange(this.view.state.doc.toString(), text);
    if (change) this.view.dispatch({ changes: change, userEvent: "input.reload" });
  }

  focus(): void {
    this.view.focus();
  }

  revealLine(line: number, from?: number, to?: number): void {
    const doc = this.view.state.doc;
    const l = doc.line(Math.max(1, Math.min(Math.trunc(line) + 1, doc.lines)));
    const anchor = Math.min(l.from + Math.max(0, from ?? 0), l.to);
    const head = to === undefined ? anchor : Math.min(l.from + Math.max(0, to), l.to);
    this.view.dispatch({
      selection: EditorSelection.single(anchor, head),
      effects: EditorView.scrollIntoView(anchor, { y: "center" }),
      userEvent: "select",
    });
    this.view.focus();
  }

  scrollToLine(line: number): void {
    const view = this.view;
    const doc = view.state.doc;
    const n = Math.max(0, Math.min(Math.floor(line), doc.lines - 1));
    const block = view.lineBlockAt(doc.line(n + 1).from);
    const frac = Math.max(0, Math.min(1, line - n));
    this.ignoreScrollUntil = performance.now() + 100;
    view.scrollDOM.scrollTop = block.top + frac * block.height + view.documentPadding.top;
  }

  cursorLine(): number {
    const state = this.view.state;
    return state.doc.lineAt(state.selection.main.head).number - 1;
  }

  run(command: EditorCommand): void {
    if (this.sheet && NOT_IN_SHEETS.has(command)) return;
    const view = this.view;
    const exec = (cmd: StateCommand) => cmd({ state: view.state, dispatch: (tr) => view.dispatch(tr) });
    const inTable = (cmd: StateCommand) => {
      if (!exec(cmd)) this.host.notify("Put the cursor in a table first.");
    };
    switch (command) {
      case "bold":
        exec(toggleBold);
        break;
      case "italic":
        exec(toggleItalic);
        break;
      case "strike":
        exec(toggleStrike);
        break;
      case "highlight":
        exec(toggleHighlight);
        break;
      case "code":
        exec(toggleCode);
        break;
      case "toggle_task":
        exec(cycleTask);
        break;
      case "find":
        openFind(view, false);
        return;
      case "replace":
        openFind(view, true);
        return;
      case "insert_table":
        this.insertBlock(TABLE_TEMPLATE, 2, 10);
        return;
      case "insert_chart": {
        const text = chartTemplate(this.tableAbove());
        this.insertBlock(text, text.length);
        return;
      }
      case "insert_image":
        void this.insertImage();
        return;
      case "insert_emoji":
        if (!this.large) openEmojiPicker(view);
        return;
      case "insert_row_above":
      case "insert_row_below":
      case "insert_column_left":
      case "insert_column_right":
      case "delete_row":
      case "delete_column":
        inTable(tableOp(command));
        break;
      case "format_table":
        if (!exec(tableOp("format_table"))) {
          // Not in a table: re-align all of them.
          const doc = view.state.doc;
          this.host.formatTables(doc.toString(), null).then(
            (patches) => {
              if (patches.length && view.state.doc === doc) this.dispatchPatches(patches, "input.format");
            },
            (e) => this.host.notify(`Couldn't format the tables: ${String(e)}`),
          );
        }
        break;
      case "select_all":
        selectAll(view);
        break;
    }
    view.focus();
  }

  insertAtCursor(text: string): void {
    const { from, to } = this.view.state.selection.main;
    this.view.dispatch({
      changes: { from, to, insert: text },
      selection: { anchor: from + text.length },
      scrollIntoView: true,
      userEvent: "input",
    });
  }

  setConfig(config: EditorConfig): void {
    this.config = config;
    this.view.dispatch({ effects: this.reconfigureEffects(this.large) });
    this.ensureVim();
  }

  setZen(on: boolean): void {
    if (on === this.zen) return;
    this.zen = on;
    this.view.dispatch({ effects: this.reconfigureEffects(this.large) });
  }

  cursorToEndOfLine(line: number): void {
    const { doc } = this.view.state;
    const end = doc.line(Math.max(1, Math.min(doc.lines, line + 1))).to;
    this.view.dispatch({ selection: { anchor: end }, scrollIntoView: true });
    this.view.focus();
  }

  destroy(): void {
    cancelAnimationFrame(this.scrollFrame);
    this.view.scrollDOM.removeEventListener("scroll", this.onScrollEvent);
    this.view.destroy();
    this.kept.clear();
    this.parent.classList.remove("nodio-editor", "nodio-font-system");
  }

  /** The CodeMirror view (tests). */
  get editorView(): EditorView {
    return this.view;
  }
}

export const createEditor: CreateEditor = (parent: HTMLElement, host: EditorHost, config: EditorConfig): EditorHandle =>
  new NodioEditor(parent, host, config);
