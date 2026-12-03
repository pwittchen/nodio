// GFM table text operations (pure; no CodeMirror): finding a table among lines, parsing it,
// re-aligning it (wide CJK / emoji aware) and structural edits (rows, columns).

export type Align = "none" | "left" | "center" | "right";

export interface ParsedTable {
  /** Leading whitespace of the header row, kept on every row. */
  indent: string;
  header: string[];
  aligns: Align[];
  rows: string[][];
}

/** Whether `line` has a `|` that is not escaped with a backslash. */
function hasPipe(line: string): boolean {
  for (let i = 0; i < line.length; i++) {
    if (line[i] === "\\") i++;
    else if (line[i] === "|") return true;
  }
  return false;
}

/** A line that may be a table row: not blank and with an unescaped pipe. */
export function isTableRow(line: string): boolean {
  return line.trim() !== "" && hasPipe(line);
}

const DELIMITER_CELL = /^\s*:?-+:?\s*$/;

/** The `| --- | :-: |` row under the header. A pipe is required (a bare `---` is a rule). */
export function isDelimiterRow(line: string): boolean {
  if (!hasPipe(line)) return false;
  const cells = splitCells(line);
  return cells.length > 0 && cells.every((c) => DELIMITER_CELL.test(c));
}

/**
 * Pipe positions in `line` (unescaped), as UTF-16 offsets. A pipe inside a code span still
 * splits cells in GFM, so code spans are not special here either.
 */
function pipePositions(line: string): number[] {
  const out: number[] = [];
  for (let i = 0; i < line.length; i++) {
    if (line[i] === "\\") i++;
    else if (line[i] === "|") out.push(i);
  }
  return out;
}

/**
 * Cell boundaries of a row: for each cell, [start, end) of its raw text (between the pipes,
 * untrimmed). Leading and trailing pipes are optional.
 */
function cellSpans(line: string): [number, number][] {
  const pipes = pipePositions(line);
  const indent = line.length - line.trimStart().length;
  const trimmedEnd = line.trimEnd().length;
  const leading = pipes.length > 0 && pipes[0] === indent;
  const trailing = pipes.length > 0 && pipes[pipes.length - 1] === trimmedEnd - 1 && !(leading && pipes.length === 1);
  const bounds: number[] = [leading ? pipes[0] : indent - 1];
  for (const p of pipes.slice(leading ? 1 : 0, trailing ? -1 : undefined)) bounds.push(p);
  bounds.push(trailing ? pipes[pipes.length - 1] : trimmedEnd);
  const spans: [number, number][] = [];
  for (let i = 0; i + 1 < bounds.length; i++) spans.push([bounds[i] + 1, bounds[i + 1]]);
  return spans;
}

/** The trimmed cells of a row. */
export function splitCells(line: string): string[] {
  return cellSpans(line).map(([a, b]) => line.slice(a, b).trim());
}

export function alignOf(cell: string): Align {
  const c = cell.trim();
  const left = c.startsWith(":");
  const right = c.endsWith(":") && c.length > 1;
  if (left && right) return "center";
  if (left) return "left";
  if (right) return "right";
  return "none";
}

/**
 * The table around 0-based `line`: [start, end) where start is the header row. `getLine` reads
 * a 0-based line; `count` is the number of lines. Null when `line` is not inside a table.
 */
export function findTable(getLine: (n: number) => string, count: number, line: number): { start: number; end: number } | null {
  if (line < 0 || line >= count || !isTableRow(getLine(line))) return null;
  let first = line;
  while (first > 0 && isTableRow(getLine(first - 1))) first--;
  let end = line + 1;
  while (end < count && isTableRow(getLine(end))) end++;
  // The header is the line right above the first delimiter row of the block.
  for (let d = first + 1; d < end; d++) {
    if (!isDelimiterRow(getLine(d))) continue;
    const start = d - 1;
    if (line < start) return null;
    // A later delimiter row would start another table (rare); stop there.
    for (let n = d + 2; n < end; n++) {
      if (isDelimiterRow(getLine(n)) && n - 1 > line) return { start, end: n - 1 };
    }
    return { start, end };
  }
  return null;
}

/** Parses the lines of a table (header, delimiter, rows); null when it is not one. */
export function parseTable(lines: string[]): ParsedTable | null {
  if (lines.length < 2 || !isDelimiterRow(lines[1]) || !isTableRow(lines[0])) return null;
  const indent = /^\s*/.exec(lines[0])?.[0] ?? "";
  const header = splitCells(lines[0]);
  const delim = splitCells(lines[1]);
  const rows = lines.slice(2).map(splitCells);
  // Nothing is dropped: the column count is the widest row.
  const cols = Math.max(header.length, delim.length, ...rows.map((r) => r.length));
  const pad = (cells: string[]) => [...cells, ...Array<string>(cols - cells.length).fill("")];
  const aligns = pad(delim).map((c) => (c === "" ? "none" : alignOf(c)));
  return { indent, header: pad(header), aligns, rows: rows.map(pad) };
}

/** Number of columns of a parsed table. */
export const columnCount = (t: ParsedTable): number => t.header.length;

// ───────────────────────────── display width ─────────────────────────────

const segmenter: Intl.Segmenter | null =
  typeof Intl !== "undefined" && "Segmenter" in Intl ? new Intl.Segmenter(undefined, { granularity: "grapheme" }) : null;

const ZERO_WIDTH = /^[\p{Mn}\p{Me}\p{Cf}\u200B-\u200F\uFE00-\uFE0F]$/u;
const EMOJI = /\p{Emoji_Presentation}|\p{Extended_Pictographic}\uFE0F/u;

/** East Asian Wide / Fullwidth code points (a compact approximation of UAX #11). */
function isWide(cp: number): boolean {
  return (
    (cp >= 0x1100 && cp <= 0x115f) ||
    (cp >= 0x2e80 && cp <= 0x303e) ||
    (cp >= 0x3041 && cp <= 0x33ff) ||
    (cp >= 0x3400 && cp <= 0x4dbf) ||
    (cp >= 0x4e00 && cp <= 0x9fff) ||
    (cp >= 0xa000 && cp <= 0xa4cf) ||
    (cp >= 0xa960 && cp <= 0xa97f) ||
    (cp >= 0xac00 && cp <= 0xd7a3) ||
    (cp >= 0xf900 && cp <= 0xfaff) ||
    (cp >= 0xfe10 && cp <= 0xfe19) ||
    (cp >= 0xfe30 && cp <= 0xfe6f) ||
    (cp >= 0xff00 && cp <= 0xff60) ||
    (cp >= 0xffe0 && cp <= 0xffe6) ||
    (cp >= 0x1f300 && cp <= 0x1f64f) ||
    (cp >= 0x1f900 && cp <= 0x1f9ff) ||
    (cp >= 0x20000 && cp <= 0x3fffd)
  );
}

function charWidth(ch: string): number {
  if (ZERO_WIDTH.test(ch)) return 0;
  return isWide(ch.codePointAt(0) ?? 0) ? 2 : 1;
}

/** Columns `text` takes in a monospace font: wide CJK and emoji count 2, combining marks 0. */
export function displayWidth(text: string): number {
  // Fast path: printable ASCII.
  if (/^[\x20-\x7e]*$/.test(text)) return text.length;
  let width = 0;
  const graphemes = segmenter ? Array.from(segmenter.segment(text), (s) => s.segment) : Array.from(text);
  for (const g of graphemes) {
    if (EMOJI.test(g)) {
      width += 2;
      continue;
    }
    let w = 0;
    for (const ch of g) w += charWidth(ch);
    // A grapheme is at least one column unless it is only invisible characters.
    width += w;
  }
  return width;
}

// ───────────────────────────── formatting ─────────────────────────────

function pad(text: string, width: number, align: Align): string {
  const extra = Math.max(0, width - displayWidth(text));
  if (align === "right") return " ".repeat(extra) + text;
  if (align === "center") {
    const left = Math.floor(extra / 2);
    return " ".repeat(left) + text + " ".repeat(extra - left);
  }
  return text + " ".repeat(extra);
}

function delimiter(width: number, align: Align): string {
  switch (align) {
    case "left":
      return ":" + "-".repeat(width - 1);
    case "right":
      return "-".repeat(width - 1) + ":";
    case "center":
      return ":" + "-".repeat(width - 2) + ":";
    default:
      return "-".repeat(width);
  }
}

/** Column widths (display columns, at least 3 so the delimiter keeps its dashes). */
export function columnWidths(t: ParsedTable): number[] {
  return t.header.map((h, c) => Math.max(3, displayWidth(h), ...t.rows.map((r) => displayWidth(r[c] ?? ""))));
}

/** The table as aligned lines: `| a   | b |`, delimiter colons preserved. */
export function formatTable(t: ParsedTable): string[] {
  const widths = columnWidths(t);
  const row = (cells: string[]) => `${t.indent}| ${cells.map((c, i) => pad(c, widths[i], t.aligns[i])).join(" | ")} |`;
  return [
    row(t.header),
    `${t.indent}| ${widths.map((w, i) => delimiter(w, t.aligns[i])).join(" | ")} |`,
    ...t.rows.map(row),
  ];
}

/** Formats table lines; lines that are not a table are returned unchanged. */
export function formatTableLines(lines: string[]): string[] {
  const t = parseTable(lines);
  return t ? formatTable(t) : lines;
}

// ───────────────────────────── structural edits ─────────────────────────────

const clone = (t: ParsedTable): ParsedTable => ({
  indent: t.indent,
  header: [...t.header],
  aligns: [...t.aligns],
  rows: t.rows.map((r) => [...r]),
});

/** Inserts an empty data row at `at` (0 … rows.length). */
export function insertRow(t: ParsedTable, at: number): ParsedTable {
  const out = clone(t);
  out.rows.splice(Math.max(0, Math.min(at, out.rows.length)), 0, out.header.map(() => ""));
  return out;
}

export function deleteRow(t: ParsedTable, at: number): ParsedTable {
  const out = clone(t);
  if (at >= 0 && at < out.rows.length) out.rows.splice(at, 1);
  return out;
}

/** Moves data row `from` to index `to` (both clamped). */
export function moveRow(t: ParsedTable, from: number, to: number): ParsedTable {
  const out = clone(t);
  if (from < 0 || from >= out.rows.length) return out;
  const [row] = out.rows.splice(from, 1);
  out.rows.splice(Math.max(0, Math.min(to, out.rows.length)), 0, row);
  return out;
}

/** Inserts an empty column at `at` (0 … columns). */
export function insertColumn(t: ParsedTable, at: number, header = ""): ParsedTable {
  const out = clone(t);
  const i = Math.max(0, Math.min(at, out.header.length));
  out.header.splice(i, 0, header);
  out.aligns.splice(i, 0, "none");
  for (const r of out.rows) r.splice(i, 0, "");
  return out;
}

/** Deletes column `at`; the last remaining column is kept. */
export function deleteColumn(t: ParsedTable, at: number): ParsedTable {
  const out = clone(t);
  if (out.header.length <= 1 || at < 0 || at >= out.header.length) return out;
  out.header.splice(at, 1);
  out.aligns.splice(at, 1);
  for (const r of out.rows) r.splice(at, 1);
  return out;
}

export function moveColumn(t: ParsedTable, from: number, to: number): ParsedTable {
  const out = clone(t);
  const n = out.header.length;
  if (from < 0 || from >= n) return out;
  const dest = Math.max(0, Math.min(to, n - 1));
  const move = <T>(a: T[]) => {
    const [x] = a.splice(from, 1);
    a.splice(dest, 0, x);
  };
  move(out.header);
  move(out.aligns);
  for (const r of out.rows) move(r);
  return out;
}

// ───────────────────────────── cursor helpers ─────────────────────────────

/** Index of the cell containing UTF-16 column `ch` of a row (clamped to the cells). */
export function cellIndexAt(line: string, ch: number): number {
  const spans = cellSpans(line);
  for (let i = 0; i < spans.length; i++) if (ch <= spans[i][1]) return i;
  return Math.max(0, spans.length - 1);
}

/**
 * Range of cell `index`'s content (trimmed) within the row. An empty cell gives an empty range
 * one space after its left pipe (or at its start). Null when the row has no such cell.
 */
export function cellContentRange(line: string, index: number): { from: number; to: number } | null {
  const span = cellSpans(line)[index];
  if (!span) return null;
  const [a, b] = span;
  const raw = line.slice(a, b);
  const lead = raw.length - raw.trimStart().length;
  const content = raw.trim();
  if (content === "") {
    const at = Math.min(a + 1, b);
    return { from: at, to: at };
  }
  return { from: a + lead, to: a + lead + content.length };
}

/** Number of cells in a row. */
export const cellCount = (line: string): number => cellSpans(line).length;

// ───────────────────────────── single cells (editing in the preview) ─────────────────────────────

/** Blockquote markers in front of a table line (`> `, `> > `); indentation stays with the row. */
function quotePrefix(line: string): string {
  return /^(?:[ \t]*>)*/.exec(line)?.[0] ?? "";
}

/** The raw (trimmed) source of cell `column` of a row line; null when the row has no such cell. */
export function cellSource(line: string, column: number): string | null {
  const rest = line.slice(quotePrefix(line).length);
  return splitCells(rest.replace(/\r$/, ""))[column] ?? null;
}

/** The alignment of `column` from the delimiter row (`| --- | --: |`). */
export function columnAlign(delimiter: string, column: number): Align {
  const cell = splitCells(delimiter.slice(quotePrefix(delimiter).length))[column];
  return cell === undefined ? "none" : alignOf(cell);
}

/** Cell text as it can be written into a row: one line, trimmed, pipes escaped. */
export function escapeCell(value: string): string {
  const v = value.replace(/[\r\n]+/g, " ").trim();
  let out = "";
  for (let i = 0; i < v.length; i++) {
    if (v[i] === "\\" && i + 1 < v.length) {
      out += v[i] + v[i + 1];
      i++;
    } else out += v[i] === "|" ? "\\|" : v[i];
  }
  return out;
}

/**
 * Row `line` with cell `column` set to `value` (escaped), the rest of the line byte for byte.
 * The cell keeps its width when the value fits (padding per `align`), so an aligned table stays
 * aligned; a longer value widens just this cell. Null when the row has no such cell.
 */
export function setCellText(line: string, column: number, value: string, align: Align): string | null {
  const prefix = quotePrefix(line);
  const rest = line.slice(prefix.length);
  const span = cellSpans(rest.replace(/\r$/, ""))[column];
  if (!span) return null;
  const [a, b] = span;
  const v = escapeCell(value);
  if (rest.slice(a, b).trim() === v) return line;
  const pad = Math.max(0, displayWidth(rest.slice(a, b)) - displayWidth(v) - 2);
  let cell: string;
  if (rest[b] !== "|") cell = ` ${v}`; // last cell without a trailing pipe: no trailing spaces
  else if (align === "right") cell = `${" ".repeat(pad + 1)}${v} `;
  else if (align === "center") cell = `${" ".repeat(Math.floor(pad / 2) + 1)}${v}${" ".repeat(Math.ceil(pad / 2) + 1)}`;
  else cell = ` ${v}${" ".repeat(pad + 1)}`;
  // First cell of a row without a leading pipe: keep the row's indentation.
  if (rest[a - 1] !== "|") cell = cell.trimStart();
  return prefix + rest.slice(0, a) + cell + rest.slice(b);
}
