// Formula assistance in table cells starting with `=` (SPEC §6): autocomplete of functions,
// column headers (`[Name]`) and table ids (`id!`), and a muted ghost value at the end of the line.

import type { Completion, CompletionContext, CompletionResult } from "@codemirror/autocomplete";
import { type EditorState, type Extension, StateEffect, StateField } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, ViewPlugin, type ViewUpdate, WidgetType } from "@codemirror/view";

import type { FormulaResult, FunctionInfo, TableInfo } from "../api";
import * as T from "./table";
import { tableContext } from "./tableedit";

export interface FormulaHost {
  functions(): Promise<FunctionInfo[]>;
  tables(): TableInfo[];
  evalFormula(text: string, table: number | null, row: number | null, formula: string): Promise<FormulaResult>;
}

/** The formula cell under the cursor: its text (with `=`), offsets and table position. */
export interface FormulaCell {
  formula: string;
  /** Document offsets of the cell content. */
  from: number;
  to: number;
  /** 0-based document line. */
  line: number;
  /** Header cells of the table. */
  headers: string[];
  /** 0-based line of the table's header row. */
  tableStart: number;
  /** Data row index (null for the header row). */
  row: number | null;
}

export function formulaCellAt(state: EditorState): FormulaCell | null {
  const ctx = tableContext(state);
  if (!ctx || ctx.row === 1) return null;
  const line = state.doc.line(ctx.start + ctx.row + 1);
  const range = T.cellContentRange(line.text, ctx.col);
  if (!range) return null;
  const formula = line.text.slice(range.from, range.to);
  if (!formula.startsWith("=")) return null;
  const head = state.selection.main.head - line.from;
  if (head < range.from + 1 || head > range.to) return null;
  return {
    formula,
    from: line.from + range.from,
    to: line.from + range.to,
    line: line.number - 1,
    headers: T.splitCells(ctx.lines[0]),
    tableStart: ctx.start,
    row: ctx.row >= 2 ? ctx.row - 2 : null,
  };
}

/** The rendered table (by index) whose line range contains 0-based `line`. */
export function tableIndexAt(tables: TableInfo[], line: number): number | null {
  for (const t of tables) if (line >= t.start_line && line < t.end_line) return t.index;
  return null;
}

/** Data row for a line of a rendered table: line − start_line − 2 (null in the header). */
export function rowIndexAt(tables: TableInfo[], line: number): number | null {
  const t = tables.find((x) => line >= x.start_line && line < x.end_line);
  if (!t) return null;
  const r = line - t.start_line - 2;
  return r >= 0 ? r : null;
}

// ───────────────────────────── autocomplete ─────────────────────────────

export function formulaSource(host: FormulaHost) {
  let cache: Promise<FunctionInfo[]> | null = null;
  const functions = () => {
    cache ??= host.functions().catch(() => {
      cache = null;
      return [] as FunctionInfo[];
    });
    return cache;
  };
  return async (ctx: CompletionContext): Promise<CompletionResult | null> => {
    const cell = formulaCellAt(ctx.state);
    if (!cell || ctx.pos < cell.from + 1) return null;
    const before = ctx.state.sliceDoc(cell.from, ctx.pos);
    // [Header — optionally after a table id: expenses![Amount]
    const bracket = /(?:([\p{L}\p{N}_-]+)!)?\[([^\]]*)$/u.exec(before);
    if (bracket) {
      const from = ctx.pos - bracket[2].length - 1;
      let headers = cell.headers;
      if (bracket[1]) {
        const t = host.tables().find((x) => x.id === bracket[1]);
        headers = t ? t.headers : [];
      }
      const options: Completion[] = headers
        .filter((h) => h.trim() !== "")
        .map((h) => ({ label: `[${h}]`, type: "property", detail: "column" }));
      return options.length ? { from, options, validFor: /^\[[^\]]*$/ } : null;
    }
    const word = /[\p{L}_][\p{L}\p{N}_.]*$/u.exec(before);
    if (!word && !ctx.explicit) return null;
    const from = word ? ctx.pos - word[0].length : ctx.pos;
    const fns = await functions();
    if (ctx.aborted) return null;
    const options: Completion[] = [
      ...fns.map((f) => ({
        label: f.name,
        type: "function",
        detail: f.signature,
        info: f.help,
        apply: `${f.name}(`,
        boost: 1,
      })),
      ...host.tables().map((t) => ({ label: `${t.id}!`, type: "variable", detail: "table" })),
    ];
    return { from, options, validFor: /^[\p{L}_][\p{L}\p{N}_.]*!?$/u };
  };
}

// ───────────────────────────── ghost value ─────────────────────────────

interface Ghost {
  /** Document offset (end of the line). */
  pos: number;
  display: string;
  error: string | null;
}

const setGhost = StateEffect.define<Ghost | null>();

class GhostWidget extends WidgetType {
  constructor(
    readonly display: string,
    readonly error: string | null,
  ) {
    super();
  }
  eq(other: GhostWidget) {
    return other.display === this.display && other.error === this.error;
  }
  toDOM() {
    const span = document.createElement("span");
    span.className = this.error ? "cm-formula-ghost cm-formula-ghost-error" : "cm-formula-ghost";
    span.textContent = `= ${this.display}`;
    if (this.error) span.title = this.error;
    span.setAttribute("aria-hidden", "true");
    return span;
  }
  ignoreEvent() {
    return true;
  }
}

const ghostField = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(deco, tr) {
    for (const e of tr.effects) {
      if (e.is(setGhost)) {
        if (!e.value) return Decoration.none;
        const pos = Math.min(e.value.pos, tr.state.doc.length);
        return Decoration.set([Decoration.widget({ widget: new GhostWidget(e.value.display, e.value.error), side: 1 }).range(pos)]);
      }
    }
    return tr.docChanged ? deco.map(tr.changes) : deco;
  },
  provide: (f) => EditorView.decorations.from(f),
});

const GHOST_DELAY_MS = 150;

class GhostUpdater {
  private timer: ReturnType<typeof setTimeout> | undefined;
  private seq = 0;
  private shown = false;

  constructor(
    private readonly view: EditorView,
    private readonly host: FormulaHost,
  ) {
    this.schedule();
  }

  update(u: ViewUpdate) {
    if (u.docChanged || u.selectionSet) this.schedule();
  }

  private schedule() {
    clearTimeout(this.timer);
    const cell = formulaCellAt(this.view.state);
    if (!cell) {
      this.seq++;
      if (this.shown) this.clear();
      return;
    }
    this.timer = setTimeout(() => void this.evaluate(), GHOST_DELAY_MS);
  }

  private clear() {
    this.shown = false;
    // Not from inside an update: dispatch on the next tick.
    queueMicrotask(() => {
      try {
        this.view.dispatch({ effects: setGhost.of(null) });
      } catch {
        // The view was destroyed meanwhile.
      }
    });
  }

  private async evaluate() {
    const state = this.view.state;
    const cell = formulaCellAt(state);
    if (!cell) return;
    const seq = ++this.seq;
    const tables = this.host.tables();
    const table = tableIndexAt(tables, cell.line);
    const row = table === null ? null : rowIndexAt(tables, cell.line);
    let result: FormulaResult;
    try {
      result = await this.host.evalFormula(state.doc.toString(), table, row, cell.formula);
    } catch {
      return;
    }
    if (seq !== this.seq || this.view.state.doc !== state.doc) return;
    this.shown = true;
    const pos = state.doc.line(cell.line + 1).to;
    this.view.dispatch({ effects: setGhost.of({ pos, display: result.display, error: result.error }) });
  }

  destroy() {
    clearTimeout(this.timer);
    this.seq++;
  }
}

/** The ghost value of the formula under the cursor. */
export function formulaGhost(host: FormulaHost): Extension {
  return [ghostField, ViewPlugin.define((view) => new GhostUpdater(view, host))];
}
