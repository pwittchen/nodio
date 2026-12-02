// Table editing in the editor (SPEC §6): Tab / ⇧Tab / Enter navigation, row and column moves,
// palette commands (insert / delete row / column, format). Text operations live in table.ts.

import type { EditorState, StateCommand } from "@codemirror/state";
import { syntaxTree } from "@codemirror/language";

import * as T from "./table";

export interface TableContext {
  /** 0-based first line (header) and the line after the last row. */
  start: number;
  end: number;
  lines: string[];
  /** Cursor line within the table (0 header, 1 delimiter, 2… data rows). */
  row: number;
  /** Cursor cell index. */
  col: number;
  /** Document offsets of the table text (without the final newline). */
  from: number;
  to: number;
}

const CODE_NODES = new Set(["FencedCode", "CodeBlock", "HTMLBlock", "CommentBlock"]);

/** Whether `pos` is inside a code block (where pipes are just text). */
export function inCode(state: EditorState, pos: number): boolean {
  for (let node: ReturnType<ReturnType<typeof syntaxTree>["resolveInner"]> | null = syntaxTree(state).resolveInner(pos, 1); node; node = node.parent) {
    if (CODE_NODES.has(node.name)) return true;
  }
  return false;
}

/** Line range [start, end) (0-based) of the table at `pos`, or null. */
export function tableRangeAt(state: EditorState, pos: number): { start: number; end: number } | null {
  const doc = state.doc;
  const line = doc.lineAt(pos).number - 1;
  const range = T.findTable((n) => doc.line(n + 1).text, doc.lines, line);
  if (!range || inCode(state, doc.line(range.start + 1).from)) return null;
  return range;
}

/** The table under the main cursor, or null. */
export function tableContext(state: EditorState): TableContext | null {
  const head = state.selection.main.head;
  const range = tableRangeAt(state, head);
  if (!range) return null;
  const doc = state.doc;
  const lines: string[] = [];
  for (let n = range.start; n < range.end; n++) lines.push(doc.line(n + 1).text);
  const cur = doc.lineAt(head);
  const row = cur.number - 1 - range.start;
  return {
    ...range,
    lines,
    row,
    col: T.cellIndexAt(cur.text, head - cur.from),
    from: doc.line(range.start + 1).from,
    to: doc.line(range.end).to,
  };
}

interface Target {
  /** Line within the new table text. */
  row: number;
  col: number;
  /** Select the cell's content (else the cursor goes to its end). */
  select?: boolean;
}

/** Replaces the table text and places the cursor in a cell. */
function replaceTable(state: EditorState, dispatch: Parameters<StateCommand>[0]["dispatch"], ctx: TableContext, lines: string[], target: Target, userEvent = "input") {
  const text = lines.join("\n");
  let offset = 0;
  for (let i = 0; i < target.row && i < lines.length; i++) offset += lines[i].length + 1;
  const rowText = lines[Math.min(target.row, lines.length - 1)] ?? "";
  const cell = T.cellContentRange(rowText, Math.min(target.col, Math.max(0, T.cellCount(rowText) - 1))) ?? { from: 0, to: 0 };
  const anchor = ctx.from + offset + (target.select ? cell.from : cell.to);
  const head = ctx.from + offset + cell.to;
  const old = state.sliceDoc(ctx.from, ctx.to);
  dispatch(
    state.update({
      changes: old === text ? undefined : { from: ctx.from, to: ctx.to, insert: text },
      selection: { anchor, head },
      scrollIntoView: true,
      userEvent,
    }),
  );
}

function parse(ctx: TableContext): T.ParsedTable | null {
  return T.parseTable(ctx.lines);
}

/** Data row index of a table line (null for header / delimiter). */
const dataRow = (row: number): number | null => (row >= 2 ? row - 2 : null);

/** Table line of a data row index. */
const lineOfRow = (r: number) => r + 2;

/** Tab: next cell; in the last cell a new row is added. */
export const nextCell: StateCommand = ({ state, dispatch }) => {
  const ctx = tableContext(state);
  if (!ctx) return false;
  const t = parse(ctx);
  if (!t) return false;
  const cols = T.columnCount(t);
  let { row, col } = ctx;
  if (row === 1) {
    row = 2;
    col = 0;
  } else if (col + 1 < cols) {
    col++;
  } else {
    row = row === 0 ? 2 : row + 1;
    col = 0;
  }
  if (row >= ctx.lines.length) {
    const lines = T.formatTable(T.insertRow(t, t.rows.length));
    replaceTable(state, dispatch, ctx, lines, { row, col: 0 });
    return true;
  }
  replaceTable(state, dispatch, ctx, ctx.lines, { row, col, select: true }, "select");
  return true;
};

/** ⇧Tab: previous cell. */
export const prevCell: StateCommand = ({ state, dispatch }) => {
  const ctx = tableContext(state);
  if (!ctx) return false;
  const t = parse(ctx);
  if (!t) return false;
  let { row, col } = ctx;
  if (row === 1) {
    row = 0;
    col = T.columnCount(t) - 1;
  } else if (col > 0) {
    col--;
  } else if (row === 0) {
    return true;
  } else {
    row = row === 2 ? 0 : row - 1;
    col = T.columnCount(t) - 1;
  }
  replaceTable(state, dispatch, ctx, ctx.lines, { row, col, select: true }, "select");
  return true;
};

/**
 * Enter: the same cell one row down; past the last row a row is added. Enter on an empty last
 * row removes it and leaves the table (a blank line below).
 */
export const enterRow: StateCommand = ({ state, dispatch }) => {
  const ctx = tableContext(state);
  if (!ctx) return false;
  const t = parse(ctx);
  if (!t) return false;
  const r = dataRow(ctx.row);
  const last = ctx.lines.length - 1;
  if (r !== null && ctx.row === last && t.rows[r].every((c) => c === "") && t.rows.length > 1) {
    const kept = T.formatTable(T.deleteRow(t, r));
    const text = kept.join("\n") + "\n";
    dispatch(
      state.update({
        changes: { from: ctx.from, to: ctx.to, insert: text },
        selection: { anchor: ctx.from + text.length },
        scrollIntoView: true,
        userEvent: "input",
      }),
    );
    return true;
  }
  const next = ctx.row === 0 ? 2 : ctx.row + 1;
  if (next >= ctx.lines.length) {
    replaceTable(state, dispatch, ctx, T.formatTable(T.insertRow(t, t.rows.length)), { row: next, col: ctx.col });
    return true;
  }
  replaceTable(state, dispatch, ctx, ctx.lines, { row: next, col: ctx.col }, "select");
  return true;
};

/** ⌥↑ / ⌥↓: swap the data row with its neighbour (lines swapped as they are). */
export function moveRowBy(delta: -1 | 1): StateCommand {
  return ({ state, dispatch }) => {
    const ctx = tableContext(state);
    if (!ctx) return false;
    const r = dataRow(ctx.row);
    if (r === null) return true;
    const to = r + delta;
    const rows = ctx.lines.length - 2;
    if (to < 0 || to >= rows) return true;
    const lines = [...ctx.lines];
    const a = lineOfRow(r);
    const b = lineOfRow(to);
    [lines[a], lines[b]] = [lines[b], lines[a]];
    // Keep the cursor's column within the moved line.
    const head = state.selection.main.head;
    const column = head - state.doc.lineAt(head).from;
    let offset = 0;
    for (let i = 0; i < b; i++) offset += lines[i].length + 1;
    dispatch(
      state.update({
        changes: { from: ctx.from, to: ctx.to, insert: lines.join("\n") },
        selection: { anchor: ctx.from + offset + Math.min(column, lines[b].length) },
        scrollIntoView: true,
        userEvent: "move.line",
      }),
    );
    return true;
  };
}

/** ⌥⇧← / ⌥⇧→: move the column (the table is re-aligned). */
export function moveColumnBy(delta: -1 | 1): StateCommand {
  return ({ state, dispatch }) => {
    const ctx = tableContext(state);
    if (!ctx) return false;
    const t = parse(ctx);
    if (!t) return true;
    const to = ctx.col + delta;
    if (to < 0 || to >= T.columnCount(t)) return true;
    replaceTable(state, dispatch, ctx, T.formatTable(T.moveColumn(t, ctx.col, to)), { row: ctx.row, col: to }, "move.column");
    return true;
  };
}

export type TableOp = "insert_row_above" | "insert_row_below" | "insert_column_left" | "insert_column_right" | "delete_row" | "delete_column" | "format_table";

/** Palette / menu table commands on the table under the cursor (false when not in a table). */
export function tableOp(op: TableOp): StateCommand {
  return ({ state, dispatch }) => {
    const ctx = tableContext(state);
    if (!ctx) return false;
    const t = parse(ctx);
    if (!t) return false;
    const r = dataRow(ctx.row);
    const { col } = ctx;
    switch (op) {
      case "insert_row_above": {
        const at = r ?? 0;
        replaceTable(state, dispatch, ctx, T.formatTable(T.insertRow(t, at)), { row: lineOfRow(at), col });
        break;
      }
      case "insert_row_below": {
        const at = r === null ? 0 : r + 1;
        replaceTable(state, dispatch, ctx, T.formatTable(T.insertRow(t, at)), { row: lineOfRow(at), col });
        break;
      }
      case "delete_row": {
        if (r === null) return true;
        const next = T.deleteRow(t, r);
        const row = next.rows.length === 0 ? 0 : lineOfRow(Math.min(r, next.rows.length - 1));
        replaceTable(state, dispatch, ctx, T.formatTable(next), { row, col });
        break;
      }
      case "insert_column_left":
        replaceTable(state, dispatch, ctx, T.formatTable(T.insertColumn(t, col)), { row: ctx.row === 1 ? 0 : ctx.row, col });
        break;
      case "insert_column_right":
        replaceTable(state, dispatch, ctx, T.formatTable(T.insertColumn(t, col + 1)), { row: ctx.row === 1 ? 0 : ctx.row, col: col + 1 });
        break;
      case "delete_column": {
        const next = T.deleteColumn(t, col);
        replaceTable(state, dispatch, ctx, T.formatTable(next), { row: ctx.row === 1 ? 0 : ctx.row, col: Math.min(col, T.columnCount(next) - 1) });
        break;
      }
      case "format_table":
        replaceTable(state, dispatch, ctx, T.formatTable(t), { row: ctx.row === 1 ? 0 : ctx.row, col }, "input.format");
        break;
    }
    return true;
  };
}
