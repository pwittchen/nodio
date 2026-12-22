// The spreadsheet view of a note (SPEC §8.11), without UI: the `view: spreadsheet` front matter
// key, the note's tables as sheets, edits of cells / rows / columns as text → text functions, and
// cell references in formulas (shifted when copied, kept pointing at their cells when rows and
// columns are inserted or deleted). Rows are 0-based data rows; row -1 is the header row.

import { type ParsedTable, escapeCell, formatTable, isDelimiterRow, isTableRow, parseTable, setCellText, splitCells } from "./editor/table";
import type { Patch } from "./api";
import { compareCells, matchesFilter } from "./preview";

/** The formula engine's limit per table (crates/nodio-sheet). */
export const MAX_CELLS = 10_000;

// ───────────────────────────── front matter ─────────────────────────────

/** Lines of the front matter block at the very start, fences included; 0 without one. */
function frontMatterLines(lines: string[]): number {
  if (lines[0]?.trimEnd() !== "---") return 0;
  for (let i = 1; i < lines.length; i++) if (/^(?:---|\.\.\.)\s*$/.test(lines[i])) return i + 1;
  return 0;
}

const VIEW_KEY = /^view\s*:/;

/** Whether the note asks for the spreadsheet view: `view: spreadsheet` in its front matter. */
export function isSpreadsheet(text: string): boolean {
  if (!text.startsWith("---")) return false;
  const lines = text.split("\n");
  return lines.slice(1, Math.max(1, frontMatterLines(lines) - 1)).some((l) => /^view\s*:\s*(["']?)spreadsheet\1\s*(?:#.*)?$/i.test(l));
}

/** The note with the spreadsheet view turned on or off; the rest of the front matter stays. */
export function withSpreadsheet(text: string, on: boolean): string {
  const lines = text.split("\n");
  const fm = frontMatterLines(lines);
  if (!fm) return on ? `---\nview: spreadsheet\n---\n\n${text}` : text;
  const keys = lines.slice(1, fm - 1);
  const at = keys.findIndex((l) => VIEW_KEY.test(l));
  if (on) keys.splice(at < 0 ? keys.length : at, at < 0 ? 0 : 1, "view: spreadsheet");
  else if (at >= 0) keys.splice(at, 1);
  const rest = lines.slice(fm);
  if (keys.every((l) => !l.trim())) {
    if (rest[0]?.trim() === "") rest.shift();
    return rest.join("\n");
  }
  return [lines[0], ...keys, lines[fm - 1], ...rest].join("\n");
}

// ───────────────────────────── tables of the note ─────────────────────────────

export interface Sheet extends ParsedTable {
  /** Header row line and the line after the last row (0-based). */
  start: number;
  end: number;
  /** Line of the `<!-- nodio:table … -->` directive above the table. */
  directive: number | null;
  /** The directive's id, else `tableN`. */
  id: string;
}

/** The note's tables, top to bottom (code blocks, front matter and quoted tables left out). */
export function findSheets(text: string): Sheet[] {
  const lines = text.split("\n");
  const out: Sheet[] = [];
  let fence: string | null = null;
  for (let i = frontMatterLines(lines); i < lines.length; i++) {
    const mark = /^ {0,3}(`{3,}|~{3,})/.exec(lines[i])?.[1];
    if (fence !== null) {
      if (mark?.startsWith(fence) && lines[i].trim() === mark) fence = null;
      continue;
    }
    if (mark) {
      fence = mark;
      continue;
    }
    if (/^(?: {4}|\t| *>)/.test(lines[i]) || !isTableRow(lines[i]) || !isDelimiterRow(lines[i + 1] ?? "")) continue;
    if (splitCells(lines[i]).length !== splitCells(lines[i + 1]).length) continue;
    let end = i + 2;
    while (end < lines.length && isTableRow(lines[end])) end++;
    const table = parseTable(lines.slice(i, end));
    if (!table) continue;
    let d = i - 1;
    while (d >= 0 && !lines[d].trim()) d--;
    const directive = d >= 0 && /^\s*<!--\s*nodio:table(?:\s.*)?-->\s*$/.test(lines[d]) ? d : null;
    const id = directive === null ? undefined : /\sid=["']?([\p{L}\p{N}_-]+)/u.exec(lines[directive])?.[1];
    out.push({ ...table, start: i, end, directive, id: id ?? `table${out.length + 1}` });
    i = end - 1;
  }
  return out;
}

/** The one replacement of whole lines that turns `before` into `after`; null when equal. */
export function linePatch(before: string, after: string): Patch | null {
  if (before === after) return null;
  const a = before.split("\n");
  const b = after.split("\n");
  let from = 0;
  while (from < a.length && from < b.length && a[from] === b[from]) from++;
  let tail = 0;
  while (tail < a.length - from && tail < b.length - from && a[a.length - 1 - tail] === b[b.length - 1 - tail]) tail++;
  return { from_line: from, to_line: a.length - tail, lines: b.slice(from, b.length - tail) };
}

const emptyTable = (cols: number): ParsedTable => ({ indent: "", header: Array(cols).fill(""), aligns: Array(cols).fill("none"), rows: [] });

/** The note with sheet `index` replaced (a note without tables gets it at its end). */
function putSheet(text: string, index: number, table: ParsedTable): string {
  const sheet = findSheets(text)[index];
  if (!sheet) {
    const body = text.replace(/\s+$/, "");
    return `${body}${body ? "\n\n" : ""}${formatTable(table).join("\n")}\n`;
  }
  const lines = text.split("\n");
  lines.splice(sheet.start, sheet.end - sheet.start, ...formatTable(table));
  return lines.join("\n");
}

// ───────────────────────────── cells ─────────────────────────────

export interface CellChange {
  row: number;
  col: number;
  value: string;
}

/**
 * The note with cells of sheet `index` set. Inside the table only the changed rows' lines change;
 * a cell beyond its edge grows the table. A renamed column is renamed in the table's `[Name]`
 * references and its directive too. Null when the table would exceed the engine's cell limit.
 */
export function setCells(text: string, index: number, changes: CellChange[]): string | null {
  const sheet: ParsedTable & Partial<Sheet> = findSheets(text)[index] ?? emptyTable(1);
  // Emptying a cell beyond the edge is no reason to grow.
  const rows = sheet.rows.length;
  const cols = sheet.header.length;
  const list = changes.filter((c) => c.value.trim() !== "" || (c.row < rows && c.col < cols));
  if (!list.length) return text;
  const needRows = Math.max(rows, ...list.map((c) => c.row + 1));
  const needCols = Math.max(cols, ...list.map((c) => c.col + 1));
  const grows = needRows > rows || needCols > cols;
  if (grows && needRows * needCols > MAX_CELLS) return null;

  if (!grows && sheet.start !== undefined) {
    const lines = text.split("\n");
    const inLines = list.every((c) => {
      const line = sheet.start! + (c.row < 0 ? 0 : c.row + 2);
      const next = setCellText(lines[line], c.col, c.value, sheet.aligns[c.col]);
      if (next === null) return false; // a row written without all of its cells
      lines[line] = next;
      return true;
    });
    if (inLines) return renameHeaders(lines.join("\n"), index, sheet.header);
  }
  const header = [...sheet.header, ...Array<string>(needCols - cols).fill("")];
  const next: ParsedTable = {
    indent: sheet.indent,
    header,
    aligns: [...sheet.aligns, ...Array<"none">(needCols - cols).fill("none")],
    rows: Array.from({ length: needRows }, (_, r) => header.map((_h, c) => sheet.rows[r]?.[c] ?? "")),
  };
  for (const c of list) (c.row < 0 ? next.header : next.rows[c.row])[c.col] = escapeCell(c.value);
  return renameHeaders(putSheet(text, index, next), index, sheet.header);
}

/** Columns named differently than in `before`: their references and directive entries follow. */
function renameHeaders(text: string, index: number, before: string[]): string {
  const sheet = findSheets(text)[index];
  if (!sheet) return text;
  const key = (s: string) => s.trim().toLowerCase();
  const renamed = new Map<string, string>();
  before.forEach((old, c) => {
    const now = sheet.header[c] ?? "";
    const unique = (list: string[], name: string) => list.filter((h) => key(h) === key(name)).length === 1;
    if (old && now && old !== now && !/[[\]]/.test(now) && unique(before, old) && unique(sheet.header, now)) renamed.set(key(old), now);
  });
  if (!renamed.size) return text;
  const lines = text.split("\n");
  for (let l = sheet.start + 2; l < sheet.end; l++) {
    if (!lines[l].includes("[")) continue;
    splitCells(lines[l]).forEach((cell, c) => {
      if (!cell.startsWith("=")) return;
      const next = cell.replace(/"[^"]*"|([\p{L}\p{N}_-]+!)?\[(@?)([^\]]*)\]/gu, (m, table: string | undefined, at: string | undefined, name: string | undefined) => {
        const to = name === undefined || table ? undefined : renamed.get(key(name));
        return to === undefined ? m : `[${at ?? ""}${to}]`;
      });
      if (next !== cell) lines[l] = setCellText(lines[l], c, next, sheet.aligns[c]) ?? lines[l];
    });
  }
  if (sheet.directive !== null) lines[sheet.directive] = mapDirective(lines[sheet.directive], (name) => renamed.get(key(name)) ?? name);
  return lines.join("\n");
}

/** Maps the column names of the directive's `format` and `options`; null drops the entry. */
function mapDirective(line: string, map: (name: string) => string | null): string {
  return line.replace(/\s+(format|options)=(["'])(.*?)\2/g, (_m, attr: string, quote: string, value: string) => {
    const entries = value.split(";").flatMap((entry) => {
      const colon = entry.indexOf(":");
      if (colon < 0) return [entry.trim()];
      const name = map(entry.slice(0, colon).trim());
      return name === null ? [] : [`${name}:${entry.slice(colon + 1)}`];
    });
    return entries.length ? ` ${attr}=${quote}${entries.join("; ")}${quote}` : "";
  });
}

// ───────────────────────────── rows & columns ─────────────────────────────

export type Axis = "row" | "col";

/** The note with `count` empty rows / columns inserted before `at` in sheet `index`. */
export function insertLines(text: string, index: number, axis: Axis, at: number, count: number): string | null {
  return changeLines(text, index, axis, at, count);
}

/** The note without `count` rows / columns from `at` (one column always stays). */
export function deleteLines(text: string, index: number, axis: Axis, at: number, count: number): string {
  return changeLines(text, index, axis, at, -count) ?? text;
}

function changeLines(text: string, index: number, axis: Axis, at: number, delta: number): string | null {
  const sheet = findSheets(text)[index];
  if (!sheet) return text;
  const size = axis === "row" ? sheet.rows.length : sheet.header.length;
  if (at >= size) return text;
  const gone = Math.min(Math.max(0, -delta), size - at, axis === "col" ? sheet.header.length - 1 : size);
  const added = Math.max(0, delta);
  if (!gone && !added) return text;
  const cells = (sheet.rows.length + (axis === "row" ? added : 0)) * (sheet.header.length + (axis === "col" ? added : 0));
  if (added && cells > MAX_CELLS) return null;
  const splice = <T>(list: T[], fill: T) => list.splice(at, gone, ...Array<T>(added).fill(fill));
  const move = (cell: string) => (cell.startsWith("=") ? moveRefs(cell, axis, at, added || -gone) : cell);
  const table: ParsedTable = { indent: sheet.indent, header: [...sheet.header], aligns: [...sheet.aligns], rows: sheet.rows.map((r) => r.map(move)) };
  if (axis === "row") {
    table.rows.splice(at, gone, ...Array.from({ length: added }, () => sheet.header.map(() => "")));
  } else {
    splice(table.header, "");
    splice(table.aligns, "none");
    for (const r of table.rows) splice(r, "");
  }
  let out = putSheet(text, index, table);
  if (axis === "col" && sheet.directive !== null) {
    // Nameless columns are keyed by their letter; a deleted column's entries go with it.
    const named = new Set(sheet.header.map((h) => h.toLowerCase()).filter(Boolean));
    const removed = new Set(sheet.header.slice(at, at + gone).map((h) => h.toLowerCase()).filter(Boolean));
    const lines = out.split("\n");
    lines[sheet.directive] = mapDirective(lines[sheet.directive], (name) => {
      if (removed.has(name.toLowerCase())) return null;
      if (named.has(name.toLowerCase()) || !/^[a-z]{1,3}$/i.test(name)) return name;
      const col = moved(columnIndex(name), at, added || -gone);
      return col === null ? null : columnName(col);
    });
    out = lines.join("\n");
  }
  return out;
}

/** Where index `i` is after lines were inserted (delta > 0) or deleted at `at`; null: deleted. */
function moved(i: number, at: number, delta: number): number | null {
  if (i < at) return i;
  if (delta < 0 && i < at - delta) return null;
  return i + delta;
}

/** The note without the given rows of sheet `index`, wherever they are. */
export function deleteRows(text: string, index: number, rows: number[]): string {
  return [...new Set(rows)].sort((a, b) => b - a).reduce((t, row) => deleteLines(t, index, "row", row, 1), text);
}

// ───────────────────────────── what the grid shows ─────────────────────────────

/** A column a view refers to; its name finds it again when columns were moved around. */
export interface ColumnRef {
  col: number;
  name: string;
}

/** View-only sort and filter of a sheet; the Markdown never changes. */
export interface SheetView {
  sort: (ColumnRef & { desc: boolean }) | null;
  filter: (ColumnRef & { expr: string }) | null;
}

/** Data rows sharing a value of the column the sheet is grouped by. */
export interface RowGroup {
  /** `""`: the rows without a value. */
  label: string;
  rows: number[];
}

/** A line of the grid: a row of the table, a group's heading, or a group's own summary row. */
export type GridLine = { kind: "row"; row: number } | { kind: "group"; group: number; count: number } | { kind: "sub"; group: number; row: number };

/**
 * The lines of a sorted, filtered or grouped sheet, top to bottom. Sort and filter apply inside
 * every group, a group left empty is hidden, summary rows stay last. Rows in `kept` show whatever
 * the filter says (a row being edited doesn't vanish under the cursor).
 */
export function arrange(count: number, summary: Set<number>, view: SheetView, groups: RowGroup[] | null, value: (row: number, col: number) => string, kept: number[] = []): GridLine[] {
  const { sort, filter } = view;
  const pick = (rows: number[]): GridLine[] => {
    const out = filter ? rows.filter((r) => kept.includes(r) || matchesFilter(value(r, filter.col), filter.expr)) : [...rows];
    if (sort) {
      const keys = new Map(out.map((r) => [r, value(r, sort.col)]));
      out.sort((a, b) => {
        const [x, y] = [keys.get(a)!, keys.get(b)!];
        const c = compareCells(x, y);
        // Empty values stay last in both directions.
        return (sort.desc && x !== "" && y !== "" ? -c : c) || a - b;
      });
    }
    return out.map((row) => ({ kind: "row", row }));
  };
  const all = Array.from({ length: count }, (_, r) => r);
  const totals = all.filter((r) => summary.has(r));
  const lines = groups
    ? groups.flatMap((g, group): GridLine[] => {
        const rows = pick(g.rows.filter((r) => r < count));
        if (!rows.length) return [];
        return [{ kind: "group", group, count: rows.length }, ...rows, ...totals.map((row): GridLine => ({ kind: "sub", group, row }))];
      })
    : pick(all.filter((r) => !summary.has(r)));
  return [...lines, ...totals.map((row): GridLine => ({ kind: "row", row }))];
}

/** Where a view's column is now: at its place, else wherever its name went; null: gone. */
export function findColumn(ref: ColumnRef, header: string[]): number | null {
  if (header[ref.col] === ref.name) return ref.col;
  const at = ref.name ? header.indexOf(ref.name) : -1;
  if (at >= 0) return at;
  return ref.col < header.length ? ref.col : null; // renamed
}

/** A view's column after `delta` columns were inserted (> 0) or deleted (< 0) at `at`. */
export function moveColumn<T extends ColumnRef>(ref: T | null, at: number, delta: number): T | null {
  const col = ref && moved(ref.col, at, delta);
  return ref && col !== null ? { ...ref, col } : null;
}

// ───────────────────────────── references ─────────────────────────────

/** 0 → A, 25 → Z, 26 → AA. */
export function columnName(col: number): string {
  let s = "";
  for (let c = col; c >= 0; c = Math.floor(c / 26) - 1) s = String.fromCharCode(65 + (c % 26)) + s;
  return s;
}

function columnIndex(letters: string): number {
  return [...letters.toUpperCase()].reduce((n, ch) => n * 26 + ch.charCodeAt(0) - 64, 0) - 1;
}

/** `B2` as formulas write it (data rows count from 1); the header cell is its column's name. */
export function cellName(row: number, col: number): string {
  return row < 0 ? columnName(col) : `${columnName(col)}${row + 1}`;
}

interface Ref {
  absCol: boolean;
  col: number;
  absRow: boolean;
  /** Null: a whole column (`B`). */
  row: number | null;
}

function parseRef(s: string): Ref | null {
  const m = /^(\$?)([A-Za-z]{1,3})(?:(\$?)(\d+))?$/.exec(s);
  return m && { absCol: !!m[1], col: columnIndex(m[2]), absRow: !!m[3], row: m[4] === undefined ? null : Number(m[4]) - 1 };
}

const writeRef = (r: Ref) => `${r.absCol ? "$" : ""}${columnName(r.col)}${r.row === null ? "" : `${r.absRow ? "$" : ""}${r.row + 1}`}`;

// Text and `[Header]`s are skipped; then `table!` (optional), a name or reference, `:end`
// (optional) and what tells a function or a table name from a reference.
const TOKEN = /"[^"]*"|\[[^\]]*\]|([\p{L}\p{N}_]+!)?(\$?[\p{L}_][\p{L}\p{N}_.]*(?:\$\d+)?)(?:\s*:\s*(\$?[\p{L}_][\p{L}\p{N}_]*(?:\$\d+)?))?(\s*[(!])?|\d[\d.]*/gu;

function mapRefs(formula: string, map: (from: Ref, to: Ref | null, table: boolean) => string | null): string {
  return formula.replace(TOKEN, (m, table: string | undefined, a: string | undefined, b: string | undefined, call: string | undefined) => {
    const from = a && !call ? parseRef(a) : null;
    const to = b ? parseRef(b) : null;
    if (!from || (b && !to)) return m;
    const next = map(from, to, !!table);
    return next === null ? m : `${table ?? ""}${next}`;
  });
}

/** A formula copied `rows` down and `cols` right: relative references move along, `$` ones stay. */
export function shiftRefs(formula: string, rows: number, cols: number): string {
  if (!formula.startsWith("=")) return formula;
  const shift = (r: Ref): Ref | null => {
    const col = r.absCol ? r.col : r.col + cols;
    const row = r.row === null || r.absRow ? r.row : r.row + rows;
    return col < 0 || (row !== null && row < 0) ? null : { ...r, col, row };
  };
  return mapRefs(formula, (from, to) => {
    const a = shift(from);
    const b = to && shift(to);
    return !a || (to && !b) ? "#REF!" : b ? `${writeRef(a)}:${writeRef(b)}` : writeRef(a);
  });
}

/**
 * A formula after rows / columns were inserted (delta > 0) or deleted (delta < 0) at `at` in its
 * own table: references keep pointing at the same cells, ranges grow and shrink.
 */
export function moveRefs(formula: string, axis: Axis, at: number, delta: number): string {
  const pos = (r: Ref) => (axis === "row" ? r.row : r.col);
  const put = (r: Ref, i: number): Ref => (axis === "row" ? { ...r, row: i } : { ...r, col: i });
  return mapRefs(formula, (from, to, table) => {
    const a = pos(from);
    if (table || a === null) return null;
    const b = to && pos(to);
    if (!to || b === null) {
      const next = moved(a, at, delta);
      return next === null ? "#REF!" : writeRef(put(from, next));
    }
    // A deleted end moves to the nearest cell left inside the range.
    const first = moved(a, at, delta) ?? at;
    const last = moved(b, at, delta) ?? at - 1;
    return last < first && b >= a ? "#REF!" : `${writeRef(put(from, first))}:${writeRef(put(to, last))}`;
  });
}

// ───────────────────────────── clipboard ─────────────────────────────

/** Cells as the clipboard's tab-separated text, as spreadsheets write it. */
export function toTsv(rows: string[][]): string {
  return rows.map((r) => r.map((c) => (/[\t\n"]/.test(c) ? `"${c.replace(/"/g, '""')}"` : c)).join("\t")).join("\n");
}

/** Tab-separated text from the clipboard; a cell starting with `"` may hold tabs and lines. */
export function parseTsv(text: string): string[][] {
  const src = text.replace(/\r\n?/g, "\n").replace(/\n$/, "");
  const rows: string[][] = [[]];
  let i = 0;
  for (;;) {
    const quoted = /^"((?:[^"]|"")*)"(?=[\t\n]|$)/.exec(src.slice(i));
    const plain = quoted ? null : /^[^\t\n]*/.exec(src.slice(i))![0];
    rows[rows.length - 1].push(quoted ? quoted[1].replace(/""/g, '"') : plain!);
    i += quoted ? quoted[0].length : plain!.length;
    if (i >= src.length) return rows;
    if (src[i] === "\n") rows.push([]);
    i++;
  }
}

// ───────────────────────────── calculations ─────────────────────────────

/** The calculations of the Σ button, the context menu, the palette and the Sheet menu; null: a line. */
export const CALCULATIONS = [
  { id: "sum", label: "Sum", fn: "SUM" },
  { id: "average", label: "Average", fn: "AVG" },
  { id: "min", label: "Min", fn: "MIN" },
  { id: "max", label: "Max", fn: "MAX" },
  { id: "median", label: "Median", fn: "MEDIAN" },
  { id: "product", label: "Product", fn: "PRODUCT" },
  { id: "count", label: "Count Numbers", fn: "COUNT" },
  { id: "counta", label: "Count Non-Empty", fn: "COUNTA" },
  null,
  { id: "share", label: "Percent of Total" },
  { id: "running", label: "Running Total" },
  { id: "change", label: "Difference from Previous" },
  null,
  { id: "percent", label: "Increase / Decrease by %…" },
  { id: "multiply", label: "Multiply by…" },
  { id: "round", label: "Round to 2 Decimals" },
] as const;

export type Calculation = NonNullable<(typeof CALCULATIONS)[number]>["id"];

export interface Range {
  r0: number;
  r1: number;
  c0: number;
  c1: number;
}

/** What a calculation sees of a cell. */
export type CellKind = "empty" | "number" | "text";

const rangeName = (r0: number, c0: number, r1: number, c1: number) => (r0 === r1 && c0 === c1 ? cellName(r0, c0) : `${cellName(r0, c0)}:${cellName(r1, c1)}`);

/**
 * AutoSum: `fn` over a selection, written to empty cells only. Rows of cells get a result under
 * each column, a single row one at its right; a single cell takes the numbers above it, else at
 * its left. Null when there is nothing to calculate.
 */
export function aggregate(fn: string, range: Range, kind: (row: number, col: number) => CellKind): CellChange[] | null {
  const counts = (k: CellKind) => k === "number" || (fn === "COUNTA" && k === "text");
  const { r0, c0, r1, c1 } = range;
  const formula = (a: number, b: number, c: number, d: number) => `=${fn}(${rangeName(a, b, c, d)})`;
  if (r0 === r1 && c0 === c1) {
    let row = r0;
    // On a filled cell: the first empty one below it takes the result.
    while (kind(row, c0) !== "empty") row++;
    const run = (at: (i: number) => CellKind, from: number): [number, number] | null => {
      let end = from;
      while (end >= 0 && at(end) === "empty") end--;
      let start = end;
      while (start >= 0 && counts(at(start))) start--;
      return start < end ? [start + 1, end] : null;
    };
    const up = run((r) => kind(r, c0), row - 1);
    if (up) return [{ row, col: c0, value: formula(up[0], c0, up[1], c0) }];
    const left = run((c) => kind(row, c), c0 - 1);
    return left && [{ row, col: c0, value: formula(row, left[0], row, left[1]) }];
  }
  if (r0 === r1) {
    const cols = span(c0, c1).filter((c) => counts(kind(r0, c)));
    if (!cols.length) return null;
    const last = cols[cols.length - 1];
    let col = last + 1;
    while (kind(r0, col) !== "empty") col++;
    return [{ row: r0, col, value: formula(r0, cols[0], r0, last) }];
  }
  const cols = span(c0, c1).filter((c) => span(r0, r1).some((r) => counts(kind(r, c))));
  if (!cols.length) return null;
  const last = Math.max(...cols.map((c) => Math.max(...span(r0, r1).filter((r) => counts(kind(r, c))))));
  let row = last + 1;
  while (cols.some((c) => kind(row, c) !== "empty")) row++;
  return cols.map((c) => ({ row, col: c, value: formula(r0, c, last, c) }));
}

const span = (from: number, to: number) => Array.from({ length: to - from + 1 }, (_, i) => from + i);

const DERIVED = { share: "% of Total", running: "Running Total", change: "Difference" };

/** A column computed from the numbers of `col` in rows `r0`–`r1`, for the column at its right. */
export function derive(what: keyof typeof DERIVED, r0: number, r1: number, col: number, kind: (row: number, col: number) => CellKind): CellChange[] | null {
  const rows = span(r0, r1).filter((r) => kind(r, col) === "number");
  if (!rows.length) return null;
  const letter = columnName(col);
  const [first, last] = [rows[0] + 1, rows[rows.length - 1] + 1];
  const cells = rows.map((r, i) => {
    const at = cellName(r, col);
    const share = `=${at}/SUM($${letter}$${first}:$${letter}$${last})`;
    const change = i ? `=${at}-${cellName(rows[i - 1], col)}` : "";
    return { row: r, col: col + 1, value: what === "share" ? share : what === "running" ? `=SUM(${letter}$${first}:${at})` : change };
  });
  return [{ row: -1, col: col + 1, value: DERIVED[what] }, ...cells];
}

/** A cell's source multiplied by `factor`, or rounded (null); null when it isn't a plain number. */
export function adjust(source: string, factor: number | null, decimal: string, thousands: string): string | null {
  const s = source.trim();
  if (s.startsWith("=")) {
    const inner = s.slice(1).trim();
    return factor === null ? `=ROUND(${inner}, 2)` : `=(${inner})*${factor}`;
  }
  let plain = s.replace(/[\s\u00a0\u202f']/g, "");
  if (thousands.trim()) plain = plain.split(thousands).join("");
  plain = plain.replace(decimal, ".");
  if (!/^[+-]?\d+(?:\.\d+)?$/.test(plain)) return null;
  const n = factor === null ? Math.round((Number(plain) + Number.EPSILON) * 100) / 100 : Number((Number(plain) * factor).toPrecision(12));
  return String(n).replace(".", decimal);
}

// ───────────────────────────── the sheet's text ─────────────────────────────

/** Whether a text edit of a spreadsheet note leaves its sheets whole: still a spreadsheet, no
 *  table gone, no rows cut off from their table. */
export function keepsSheets(before: string, after: string): boolean {
  if (!isSpreadsheet(after)) return false;
  const count = (text: string) => {
    const sheets = findSheets(text);
    const rows = sheets.reduce((n, s) => n + s.end - s.start, 0);
    return { sheets: sheets.length, rows, stray: text.split("\n").filter(isTableRow).length - rows };
  };
  const a = count(before);
  const b = count(after);
  return b.sheets >= a.sheets && !(b.stray > a.stray && b.rows < a.rows);
}
