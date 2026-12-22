<script lang="ts">
  // The spreadsheet view of a note (SPEC §8.11): its tables as a grid that fills the pane. Values
  // come from the same render as the preview; every edit is a text edit of the Markdown table.
  import { onMount, tick } from "svelte";
  import { api, type FunctionInfo, type TableAction } from "../lib/api";
  import type { EditorCommand } from "../lib/editor/types";
  import { displayWidth } from "../lib/editor/table";
  import { CALCS, FORMATS, parseLooseNumber } from "../lib/preview";
  import {
    CALCULATIONS, MAX_CELLS, adjust, aggregate, cellName, columnName, deleteLines, derive, findSheets, insertLines, parseTsv, setCells, shiftRefs, toTsv,
    type Axis, type Calculation, type CellChange, type CellKind, type Range,
  } from "../lib/sheet";
  import { app, type MenuItem } from "../lib/stores.svelte";

  interface Cell {
    row: number; // 0-based data row, -1: the header row
    col: number;
  }

  // ───────────────────────────── the table and its computed values ─────────────────────────────

  let index = $state(0);
  const sheets = $derived(findSheets(app.bufferText));
  const sheet = $derived(sheets[index] ?? sheets[0]);
  const rows = $derived(sheet?.rows ?? []);
  const header = $derived(sheet?.header ?? []);
  $effect(() => {
    if (index > 0 && index >= sheets.length) index = Math.max(0, sheets.length - 1);
  });

  interface Shown {
    raw: string;
    html: string;
    text: string;
    align: string;
    title: string;
  }

  /** The rendered table: each cell with the source it was computed from. */
  const shown = $derived.by(() => {
    const cells = new Map<string, Shown>();
    const summary = new Set<number>();
    const from = app.rendered && findSheets(app.renderedText)[index];
    const info = from && app.rendered!.tables.find((t) => t.start_line === from.start);
    if (!from || !info) return { info: null, cells, summary };
    const doc = new DOMParser().parseFromString(app.rendered!.html, "text/html");
    const wrap = doc.querySelector(`.nodio-table[data-table="${info.index}"]`);
    for (const el of wrap?.querySelectorAll<HTMLElement>("[data-col]:is(th, td)") ?? []) {
      const row = el.tagName === "TH" ? -1 : Number(el.dataset.row);
      const col = Number(el.dataset.col);
      if (el.closest("tr.summary")) summary.add(row);
      cells.set(`${row},${col}`, {
        raw: (row < 0 ? from.header[col] : from.rows[row]?.[col]) ?? "",
        html: el.innerHTML,
        text: el.textContent ?? "",
        align: el.classList.contains("num") ? "right" : el.classList.contains("check") || el.querySelector(".cell-box") ? "center" : "",
        title: el.querySelector<HTMLElement>(".sheet-error")?.title ?? "",
      });
    }
    return { info, cells, summary };
  });

  const rawAt = (row: number, col: number): string => (row < 0 ? header[col] : rows[row]?.[col]) ?? "";
  /** A cell's source as it is typed: without the backslash the table needs before a pipe. */
  const sourceAt = (row: number, col: number): string => rawAt(row, col).replace(/\\\|/g, "|");

  const plain = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;");
  const EMPTY: Shown = { raw: "", html: "", text: "", align: "", title: "" };

  /** What a cell shows: its computed value, or its source until that is there. */
  function look(row: number, col: number): Shown {
    const raw = rawAt(row, col);
    if (!raw) return EMPTY;
    const s = shown.cells.get(`${row},${col}`);
    if (s && s.raw === raw) return s;
    const text = raw.replace(/\\\|/g, "|");
    return { raw, html: plain(text), text, align: "", title: "" };
  }

  function alignOf(col: number, cell: Shown): string {
    const own = sheet?.aligns[col];
    return own && own !== "none" ? own : cell.align;
  }

  // ───────────────────────────── geometry ─────────────────────────────

  const DEFAULT_WIDTH = 104;
  const zoom = $derived(app.zoomFactor);
  const H = $derived(Math.round(26 * zoom));
  const headW = $derived(Math.round(52 * zoom));

  let scroller: HTMLElement | undefined = $state();
  let scrollTop = $state(0);
  let viewH = $state(600);
  let viewW = $state(1000);

  // The active cell (where a selection starts, what typing changes) and the selection's other end.
  let anchor = $state<Cell>({ row: 0, col: 0 });
  let head = $state<Cell>({ row: 0, col: 0 });
  const sel = $derived<Range>({
    r0: Math.min(anchor.row, head.row),
    r1: Math.max(anchor.row, head.row),
    c0: Math.min(anchor.col, head.col),
    c1: Math.max(anchor.col, head.col),
  });
  const single = $derived(sel.r0 === sel.r1 && sel.c0 === sel.c1);

  // Empty cells go on past the table, like a sheet of paper; typing in one grows the table.
  const rowCount = $derived(Math.min(MAX_CELLS, Math.max(100, rows.length + 50, sel.r1 + 20)));
  const colCount = $derived(Math.max(26, header.length + 5, sel.c1 + 3));

  /** Widths that fit the content when the sheet opens; they don't jump while typing. */
  let fitted = $state<number[]>([]);
  let fittedFor = -1;
  $effect(() => {
    if (fittedFor === index || !shown.info) return;
    fittedFor = index;
    fitted = header.map((_, c) => Math.max(DEFAULT_WIDTH, fit(c)));
  });
  function fit(col: number): number {
    let chars = 0;
    for (let r = -1; r < Math.min(rows.length, 300); r++) chars = Math.max(chars, displayWidth(look(r, col).text));
    return Math.max(48, Math.min(340, Math.round(chars * 7.4 + 20)));
  }

  let resizing = $state<{ col: number; width: number } | null>(null);
  const stored = $derived((app.currentPath && sheet && app.state.sheet_columns?.[app.currentPath]?.[sheet.id]) || []);
  const lefts = $derived.by(() => {
    const out = [headW];
    for (let c = 0; c < colCount; c++) {
      const w = resizing?.col === c ? resizing.width : stored[c] || fitted[c] || DEFAULT_WIDTH;
      out.push(out[c] + Math.round(w * zoom));
    }
    return out;
  });
  const widthOf = (col: number) => lefts[col + 1] - lefts[col];
  const totalW = $derived(lefts[colCount]);

  const first = $derived(Math.max(0, Math.floor(scrollTop / H) - 6));
  const last = $derived(Math.min(rowCount, Math.ceil((scrollTop + viewH) / H) + 6));
  const visibleRows = $derived(Array.from({ length: Math.max(0, last - first) }, (_, i) => first + i));
  const cols = $derived(Array.from({ length: colCount }, (_, c) => c));

  /** Top of a row in the canvas; the header row stays under the column letters. */
  const topOf = (row: number) => (row < 0 ? scrollTop + H : (row + 2) * H);

  function reveal(cell: Cell) {
    const el = scroller;
    if (!el) return;
    if (cell.row >= 0) {
      const top = cell.row * H;
      if (top < el.scrollTop) el.scrollTop = top;
      else if (top + 3 * H > el.scrollTop + el.clientHeight) el.scrollTop = top + 3 * H - el.clientHeight;
    }
    const left = lefts[cell.col] - headW;
    if (left < el.scrollLeft) el.scrollLeft = left;
    else if (lefts[cell.col + 1] > el.scrollLeft + el.clientWidth) el.scrollLeft = Math.min(left, lefts[cell.col + 1] - el.clientWidth);
  }

  // ───────────────────────────── selection ─────────────────────────────

  /** Tab moves right; Enter then goes back under the column Tab started in. */
  let tabCol: number | null = null;

  function select(cell: Cell, extend = false) {
    const to = { row: Math.max(-1, Math.min(MAX_CELLS - 1, cell.row)), col: Math.max(0, cell.col) };
    head = to;
    if (!extend) anchor = to;
    void tick().then(() => {
      reveal(to);
      idle();
    });
  }

  function selectRange(from: Cell, to: Cell) {
    anchor = from;
    head = to;
    void tick().then(idle);
  }

  /** The next cell in a direction where filled cells start or end (⌘ + arrow). */
  function jump(from: Cell, dr: number, dc: number): Cell {
    const filled = (r: number, c: number) => rawAt(r, c) !== "";
    const lastRow = Math.max(rows.length - 1, 0);
    const lastCol = Math.max(header.length - 1, 0);
    const inside = (r: number, c: number) => r >= -1 && c >= 0 && r <= lastRow && c <= lastCol;
    let { row, col } = from;
    if (!inside(row + dr, col + dc)) return from;
    const run = filled(row, col) && filled(row + dr, col + dc);
    do {
      row += dr;
      col += dc;
    } while (inside(row + dr, col + dc) && (run ? filled(row + dr, col + dc) : !filled(row, col)));
    return { row, col };
  }

  const stats = $derived.by(() => {
    if (single) return "";
    let count = 0;
    const nums: number[] = [];
    for (let r = sel.r0; r <= Math.min(sel.r1, rows.length - 1); r++) {
      for (let c = sel.c0; c <= Math.min(sel.c1, header.length - 1); c++) {
        const cell = look(r, c);
        if (!cell.raw) continue;
        count++;
        const n = parseLooseNumber(cell.text);
        if (n !== null) nums.push(n);
      }
    }
    if (!count) return "";
    if (!nums.length) return `Count ${count}`;
    const sum = nums.reduce((a, b) => a + b, 0);
    return `Sum ${number(sum)}   Average ${number(sum / nums.length)}   Count ${count}`;
  });

  function number(n: number): string {
    const { decimal_separator: d, thousands_separator: t } = app.config.sheets;
    return n.toLocaleString("en-US", { maximumFractionDigits: 2 }).replace(/[.,]/g, (ch) => (ch === "." ? d : t));
  }

  // ───────────────────────────── editing a cell ─────────────────────────────

  // One input is always focused: idle it holds a selected space (so typing, dead keys and the
  // clipboard work as in any field) and is invisible; editing it lies over the cell.
  let input: HTMLInputElement | undefined = $state();
  let bar: HTMLInputElement | undefined = $state();
  let editing = $state<{ cell: Cell; typed: boolean } | null>(null);
  let draft = $state("");
  let caret = $state(0);
  /** The reference last inserted by clicking a cell: the next click or drag replaces it. */
  let point: { from: number; to: number; cell: Cell } | null = null;

  function idle() {
    if (editing || !input) return;
    input.value = " ";
    if (document.activeElement === input) input.select();
  }

  function focus() {
    input?.focus({ preventScroll: true });
    idle();
  }

  function startEdit(typed?: string, inBar = false) {
    const cell = { ...anchor };
    editing = { cell, typed: typed !== undefined };
    draft = typed ?? sourceAt(cell.row, cell.col);
    point = null;
    head = cell;
    caret = draft.length;
    if (!inBar && input) {
      if (input.value !== draft) input.value = draft;
      input.focus({ preventScroll: true });
      input.setSelectionRange(draft.length, draft.length);
    }
    reveal(cell);
  }

  $effect(() => {
    if (editing && input && input.value !== draft) input.value = draft;
  });

  function stopEdit() {
    editing = null;
    point = null;
    idle();
  }

  function commit() {
    if (!editing) return;
    const { cell } = editing;
    const value = draft.trim();
    stopEdit();
    if (value !== sourceAt(cell.row, cell.col)) apply([{ ...cell, value }]);
  }

  function move(dr: number, dc: number) {
    const from = anchor;
    if (dc) tabCol ??= from.col;
    const col = dr && tabCol !== null ? tabCol : from.col + dc;
    if (dr) tabCol = null;
    select({ row: from.row + dr, col });
  }

  function apply(changes: CellChange[]): boolean {
    return app.editSheet((text) => setCells(text, index, changes));
  }

  function onInput(e: Event) {
    const el = e.currentTarget as HTMLInputElement;
    if (!editing) startEdit(el.value.replace(/^ (?=.)/, ""));
    draft = el.value;
    caret = el.selectionStart ?? draft.length;
    point = null;
    choice = 0;
  }

  function onBlur(e: FocusEvent) {
    if (e.relatedTarget !== input && e.relatedTarget !== bar) commit();
  }

  // ───────────────────────────── formula help ─────────────────────────────

  let functions = $state.raw<FunctionInfo[]>([]);
  let choice = $state(0);

  /** Completions at the caret of a formula: `[Column]` names after `[`, else functions. */
  const suggestions = $derived.by(() => {
    if (!editing || !draft.startsWith("=")) return [];
    const before = draft.slice(0, caret);
    if ((before.match(/"/g)?.length ?? 0) % 2) return [];
    const bracket = /\[@?([^\]]*)$/.exec(before);
    if (bracket) {
      const q = bracket[1].toLowerCase();
      return header
        .filter((h) => h && h.toLowerCase().startsWith(q))
        .slice(0, 8)
        .map((h) => ({ label: h, detail: "column", insert: `${h}]`, from: caret - bracket[1].length }));
    }
    const word = /(?:^|[^\p{L}\p{N}_.!@$\]])(\p{L}+)$/u.exec(before)?.[1];
    if (!word) return [];
    return functions
      .filter((f) => f.name.startsWith(word.toUpperCase()))
      .slice(0, 8)
      .map((f) => ({ label: f.name, detail: f.signature, insert: `${f.name}(`, from: caret - word.length }));
  });

  function complete(i: number) {
    const s = suggestions[i];
    if (s) insert(s.insert, s.from, caret);
  }

  /** Replaces part of the draft, in whichever of the two fields has the focus. */
  function insert(text: string, from: number, to: number) {
    draft = draft.slice(0, from) + text + draft.slice(to);
    caret = from + text.length;
    choice = 0;
    const el = document.activeElement === bar ? bar : input;
    void tick().then(() => el?.setSelectionRange(caret, caret));
  }

  /** While a formula is typed, a click on a cell puts its reference at the caret. */
  function pointAt(cell: Cell, extend: boolean): boolean {
    if (!editing || !draft.startsWith("=")) return false;
    const at = point ?? { from: caret, to: caret, cell };
    if (!point && !/[=(,;+\-*/^&<>:]\s*$/.test(draft.slice(0, caret))) return false;
    const start = extend ? at.cell : cell;
    let ref = cellName(cell.row, cell.col);
    if (cell.row < 0) ref = header[cell.col] ? `[${header[cell.col]}]` : ref;
    else if (extend && start.row >= 0 && (start.row !== cell.row || start.col !== cell.col)) {
      ref = `${cellName(Math.min(start.row, cell.row), Math.min(start.col, cell.col))}:${cellName(Math.max(start.row, cell.row), Math.max(start.col, cell.col))}`;
    }
    insert(ref, at.from, at.to);
    point = { from: at.from, to: at.from + ref.length, cell: start };
    return true;
  }

  // ───────────────────────────── keyboard ─────────────────────────────

  const ARROWS: Record<string, [number, number]> = { ArrowUp: [-1, 0], ArrowDown: [1, 0], ArrowLeft: [0, -1], ArrowRight: [0, 1] };

  function onEditKey(e: KeyboardEvent, inBar: boolean) {
    const arrow = ARROWS[e.key];
    const quick = !!editing?.typed && !inBar && !draft.startsWith("=");
    if (suggestions.length && (e.key === "ArrowUp" || e.key === "ArrowDown")) {
      choice = (choice + (e.key === "ArrowDown" ? 1 : -1) + suggestions.length) % suggestions.length;
    } else if (suggestions.length && e.key === "Tab" && !e.shiftKey) complete(choice);
    else if (e.key === "Enter" || e.key === "Tab" || (arrow && quick && !e.metaKey && !e.altKey && !e.shiftKey)) {
      const [dr, dc] = arrow ?? (e.key === "Enter" ? [e.shiftKey ? -1 : 1, 0] : [0, e.shiftKey ? -1 : 1]);
      focus();
      commit();
      if (arrow) tabCol = null;
      move(dr, dc);
      if (arrow) tabCol = null;
    } else if (e.key === "Escape") {
      stopEdit();
      focus();
    } else return;
    e.preventDefault();
  }

  function onKey(e: KeyboardEvent) {
    if (e.isComposing) return;
    if (editing) return onEditKey(e, false);
    const arrow = ARROWS[e.key];
    const key = e.key.toLowerCase();
    if (e.metaKey || e.ctrlKey) {
      if (e.altKey) return;
      if (arrow) {
        tabCol = null;
        select(jump(e.shiftKey ? head : anchor, ...arrow), e.shiftKey);
      } else if (key === "z") e.shiftKey ? app.editor?.redo() : app.editor?.undo();
      else if (e.shiftKey) return;
      else if (key === "a") selectRange({ row: 0, col: 0 }, { row: Math.max(0, rows.length - 1), col: Math.max(0, header.length - 1) });
      else if (key === "d") fill(single && sel.r0 > 0 ? { ...sel, r0: sel.r0 - 1 } : sel, 1);
      else return;
      e.preventDefault();
      return;
    }
    if (e.altKey && e.code === "Equal") {
      e.preventDefault();
      void calculate("sum");
      return;
    }
    if (arrow) {
      if (e.altKey) return;
      tabCol = null;
      const from = e.shiftKey ? head : anchor;
      select({ row: from.row + arrow[0], col: from.col + arrow[1] }, e.shiftKey);
    } else if (e.key === "Enter" && e.shiftKey) move(-1, 0);
    else if (e.key === "Enter" && tabCol !== null) move(1, 0);
    else if (e.key === "Enter" || e.key === "F2") openCell();
    else if (e.key === "Tab") move(0, e.shiftKey ? -1 : 1);
    else if (e.key === "Backspace" || e.key === "Delete") clear();
    else if (e.key === "Home") select({ row: head.row, col: 0 }, e.shiftKey);
    else if (e.key === "End") select({ row: head.row, col: Math.max(0, header.length - 1) }, e.shiftKey);
    else if (e.key === "PageDown" || e.key === "PageUp") {
      const page = Math.max(1, Math.floor(viewH / H) - 3) * (e.key === "PageDown" ? 1 : -1);
      select({ row: Math.max(0, head.row + page), col: head.col }, e.shiftKey);
    } else if (e.key === " " && isCheckbox(anchor)) toggle(anchor);
    else if (e.key === "Escape" && !single) select(anchor);
    else return;
    e.preventDefault();
  }

  // ───────────────────────────── what cells do ─────────────────────────────

  const isCheckbox = (c: Cell) => c.row >= 0 && /^\[[ xX]\]$/.test(rawAt(c.row, c.col));
  const toggle = (c: Cell) => apply([{ ...c, value: rawAt(c.row, c.col) === "[ ]" ? "[x]" : "[ ]" }]);

  /** Enter or a double click: a dropdown cell offers its options, any other is edited. */
  function openCell() {
    const cell = { ...anchor };
    const options = shown.info?.options[cell.col];
    const raw = rawAt(cell.row, cell.col);
    if (!options?.length || cell.row < 0 || cell.row >= rows.length || shown.summary.has(cell.row) || raw.startsWith("=")) return startEdit();
    const el = scroller?.querySelector(`[data-cell="${cell.row},${cell.col}"]`)?.getBoundingClientRect();
    app.openMenu({
      x: el?.left ?? 0,
      y: el?.bottom ?? 0,
      items: [
        ...options.map((o) => ({ label: o.name, checked: o.name === raw, run: () => void apply([{ ...cell, value: o.name }]) })),
        { separator: true },
        { label: "Clear", disabled: !raw, run: () => void apply([{ ...cell, value: "" }]) },
      ],
    });
  }

  function clear() {
    const changes: CellChange[] = [];
    for (let row = sel.r0; row <= Math.min(sel.r1, rows.length - 1); row++) {
      for (let col = sel.c0; col <= Math.min(sel.c1, header.length - 1); col++) if (rawAt(row, col)) changes.push({ row, col, value: "" });
    }
    if (changes.length) apply(changes);
  }

  /** Repeats the first `size` rows (or columns) of a range over the rest of it. */
  function fill(range: Range, size: number, axis: Axis = "row") {
    const changes: CellChange[] = [];
    for (let row = range.r0; row <= range.r1; row++) {
      for (let col = range.c0; col <= range.c1; col++) {
        const fromRow = axis === "row" ? range.r0 + ((row - range.r0) % size) : row;
        const fromCol = axis === "col" ? range.c0 + ((col - range.c0) % size) : col;
        if (fromRow === row && fromCol === col) continue;
        changes.push({ row, col, value: shiftRefs(sourceAt(fromRow, fromCol), row - fromRow, col - fromCol) });
      }
    }
    if (changes.length) apply(changes);
  }

  // ───────────────────────────── calculations ─────────────────────────────

  function kindOf(row: number, col: number): CellKind {
    const cell = look(row, col);
    if (!cell.raw) return "empty";
    return parseLooseNumber(cell.text) === null ? "text" : "number";
  }

  /** The selection within the table, its summary rows left out (their totals would count twice). */
  function dataRange(): Range {
    let r1 = Math.max(sel.r0, Math.min(sel.r1, rows.length - 1));
    while (r1 > sel.r0 && shown.summary.has(r1)) r1--;
    return { r0: Math.max(0, sel.r0), r1: Math.max(0, r1), c0: sel.c0, c1: Math.max(sel.c0, Math.min(sel.c1, header.length - 1)) };
  }

  async function calculate(what: Calculation) {
    commit();
    const range = dataRange();
    const op = CALCULATIONS.find((x) => x?.id === what);
    const nothing = () => app.toast("Select cells with numbers first");
    if (op && "fn" in op) {
      const changes = aggregate(op.fn, range, kindOf);
      if (!changes) return nothing();
      if (apply(changes)) selectResult(changes);
    } else if (what === "share" || what === "running" || what === "change") {
      // A single cell stands for its column.
      const whole = single ? { ...range, r0: 0, r1: Math.max(0, rows.length - 1) } : range;
      while (single && whole.r1 > 0 && shown.summary.has(whole.r1)) whole.r1--;
      const changes = derive(what, whole.r0, whole.r1, range.c0, kindOf);
      if (!changes) return nothing();
      const at = range.c0 + 1;
      // Never over something: a filled column at the right moves over.
      const taken = at < header.length && (!!header[at] || rows.some((r) => r[at]));
      const done = app.editSheet((text) => {
        const roomy = taken ? insertLines(text, index, "col", at, 1) : text;
        return roomy && setCells(roomy, index, changes);
      });
      if (!done) return;
      if (taken) spliceWidths(at, 0, 1);
      selectResult(changes.slice(1));
      if (what === "share") await app.tableAction(shown.info?.index ?? index, { kind: "format", column: at, pattern: "0.0%" });
    } else {
      let factor: number | null = null;
      if (what !== "round") {
        const percent = what === "percent";
        const r = await app.ask({
          title: percent ? "Increase or decrease the selected numbers by" : "Multiply the selected numbers by",
          input: { value: "", line: true, label: percent ? "Percent, e.g. 23 or -10" : "Factor, e.g. 1.5" },
          buttons: [{ id: "cancel", label: "Cancel" }, { id: "ok", label: "Apply", primary: true }],
        });
        if (r.button !== "ok") return;
        const n = Number((r.value ?? "").trim().replace(/%$/, "").replace(",", ".").trim() || NaN);
        if (!Number.isFinite(n)) return app.toast("That's not a number");
        factor = percent ? Number((1 + n / 100).toPrecision(12)) : n;
      }
      const { decimal_separator: d, thousands_separator: t } = app.config.sheets;
      const changes: CellChange[] = [];
      let skipped = 0;
      for (let row = range.r0; row <= range.r1; row++) {
        for (let col = range.c0; col <= range.c1; col++) {
          if (kindOf(row, col) !== "number") continue;
          const value = adjust(sourceAt(row, col), factor, d, t);
          if (value === null) skipped++;
          else changes.push({ row, col, value });
        }
      }
      if (changes.length) apply(changes);
      else if (!skipped) return nothing();
      if (skipped) app.toast(`${skipped} ${skipped === 1 ? "cell" : "cells"} with a unit left as written`);
    }
  }

  function selectResult(changes: CellChange[]) {
    const a = changes[0];
    const b = changes[changes.length - 1];
    selectRange({ row: a.row, col: a.col }, { row: b.row, col: b.col });
    void tick().then(() => reveal(a));
  }

  const calcItems = (): MenuItem[] =>
    CALCULATIONS.map((x) => (x ? { label: x.label, shortcut: x.id === "sum" ? "⌥=" : undefined, run: () => void calculate(x.id) } : { separator: true }));

  /** The menu item that opens the calculations in place of the current menu. */
  const calcEntry = (x: number, y: number): MenuItem => ({ label: "Calculate…", run: () => app.openMenu({ x, y, items: calcItems() }) });

  // ───────────────────────────── clipboard ─────────────────────────────

  /** The cells last copied here, as source: pasted back, formulas move along. */
  let copied: { text: string; cells: string[][]; row: number; col: number; cut: boolean } | null = null;

  function onCopy(e: ClipboardEvent, cut = false) {
    if (editing) return;
    e.preventDefault();
    const r1 = Math.max(sel.r0, Math.min(sel.r1, rows.length - 1));
    const c1 = Math.max(sel.c0, Math.min(sel.c1, header.length - 1));
    const cells: string[][] = [];
    const values: string[][] = [];
    for (let r = sel.r0; r <= r1; r++) {
      const range = Array.from({ length: c1 - sel.c0 + 1 }, (_, i) => sel.c0 + i);
      cells.push(range.map((c) => sourceAt(r, c)));
      values.push(range.map((c) => (rawAt(r, c).startsWith("=") ? look(r, c).text : sourceAt(r, c))));
    }
    const text = toTsv(values);
    e.clipboardData?.setData("text/plain", text);
    copied = { text, cells, row: sel.r0, col: sel.c0, cut };
    if (cut) clear();
  }

  function onPaste(e: ClipboardEvent) {
    if (editing) return;
    e.preventDefault();
    const text = e.clipboardData?.getData("text/plain") ?? "";
    if (!text) return;
    const own = copied && copied.text === text.replace(/\r\n?/g, "\n") ? copied : null;
    const cells = own?.cells ?? parseTsv(text);
    const h = cells.length;
    const w = Math.max(...cells.map((r) => r.length));
    // A selection that is a multiple of what was copied is filled with it.
    const selH = sel.r1 - sel.r0 + 1;
    const selW = sel.c1 - sel.c0 + 1;
    const outH = selH % h === 0 ? selH : h;
    const outW = selW % w === 0 ? selW : w;
    if (outH * outW > MAX_CELLS) return void app.toast(`A sheet holds at most ${MAX_CELLS.toLocaleString("en-US")} cells`);
    const changes: CellChange[] = [];
    for (let r = 0; r < outH; r++) {
      for (let c = 0; c < outW; c++) {
        const row = sel.r0 + r;
        const col = sel.c0 + c;
        const value = cells[r % h][c % w] ?? "";
        const moved = own && !own.cut ? shiftRefs(value, row - own.row - (r % h), col - own.col - (c % w)) : value;
        changes.push({ row, col, value: moved });
      }
    }
    const from = { row: sel.r0, col: sel.c0 };
    if (apply(changes)) selectRange(from, { row: from.row + outH - 1, col: from.col + outW - 1 });
    if (own?.cut) copied = null;
  }

  // ───────────────────────────── rows & columns ─────────────────────────────

  function insertAt(axis: Axis, at: number, count: number) {
    if (!app.editSheet((text) => insertLines(text, index, axis, at, count)) || axis === "row") return;
    if (at < header.length) spliceWidths(at, 0, count);
  }

  function removeAt(axis: Axis, at: number, count: number) {
    app.editSheet((text) => deleteLines(text, index, axis, at, count));
    if (axis === "col") spliceWidths(at, count, 0);
    select(axis === "row" ? { row: at, col: sel.c0 } : { row: sel.r0, col: at });
  }

  function spliceWidths(at: number, gone: number, added: number) {
    const change = (list: number[]) => {
      const next = Array.from({ length: Math.max(list.length, at) }, (_, i) => list[i] ?? 0);
      next.splice(at, gone, ...Array<number>(added).fill(0));
      return next;
    };
    fitted = change(fitted);
    if (stored.length && sheet) app.setSheetColumns(sheet.id, change(stored));
  }

  function setWidth(col: number, width: number) {
    if (!sheet) return;
    app.setSheetColumns(sheet.id, Array.from({ length: Math.max(stored.length, col + 1) }, (_, c) => (c === col ? width : (stored[c] ?? 0))));
  }

  const act = (action: TableAction) => () => {
    if (shown.info) void app.tableAction(shown.info.index, action);
  };

  function lineItems(axis: Axis): MenuItem[] {
    const [from, to, noun, before, after] =
      axis === "row" ? [Math.max(0, sel.r0), sel.r1, "Row", "Above", "Below"] : [sel.c0, sel.c1, "Column", "Left", "Right"];
    const n = Math.max(1, to - from + 1);
    const label = n > 1 ? `${n} ${noun}s` : noun;
    const inside = axis === "row" ? sel.r1 >= 0 && from < rows.length : from < header.length;
    return [
      { label: `Insert ${label} ${before}`, disabled: !inside, run: () => insertAt(axis, from, n) },
      { label: `Insert ${label} ${after}`, disabled: !inside, run: () => insertAt(axis, to + 1, n) },
      { label: `Delete ${label}`, destructive: true, disabled: !inside || (axis === "col" && header.length <= n), run: () => removeAt(axis, from, n) },
    ];
  }

  function columnMenu(x: number, y: number, col: number) {
    const off = !shown.info || col >= header.length;
    const sub = (items: MenuItem[]) => () => app.openMenu({ x, y, items });
    app.openMenu({
      x,
      y,
      items: [
        calcEntry(x, y),
        { separator: true },
        ...lineItems("col"),
        { separator: true },
        { label: "Sort Ascending", disabled: off, run: act({ kind: "sort", column: col, desc: false }) },
        { label: "Sort Descending", disabled: off, run: act({ kind: "sort", column: col, desc: true }) },
        { separator: true },
        {
          label: "Format…",
          disabled: off,
          run: sub(FORMATS.map(([pattern, label, detail]) => ({ label: detail && detail !== pattern?.replace("date:", "") ? label : `${label}${detail ? `  ${detail}` : ""}`, run: act({ kind: "format", column: col, pattern }) }))),
        },
        { label: "Summary Row…", disabled: off, run: sub(CALCS.map(([func, label]) => ({ label, run: act({ kind: "calculate", column: col, func }) }))) },
      ],
    });
  }

  // ───────────────────────────── mouse ─────────────────────────────

  function cellFrom(target: EventTarget | null): Cell | null {
    const at = (target as Element | null)?.closest?.<HTMLElement>("[data-cell]")?.dataset.cell?.split(",").map(Number);
    return at ? { row: at[0], col: at[1] } : null;
  }

  function lineFrom(target: EventTarget | null): { axis: Axis; at: number } | null {
    const el = (target as Element | null)?.closest?.<HTMLElement>("[data-head]");
    return el ? { axis: el.dataset.head as Axis, at: Number(el.dataset.at) } : null;
  }

  /** Selects whole rows / columns `from`–`to` of the table. */
  function selectLines(axis: Axis, from: number, to: number) {
    if (axis === "row") selectRange({ row: from, col: 0 }, { row: to, col: Math.max(0, header.length - 1) });
    else selectRange({ row: 0, col: from }, { row: Math.max(0, rows.length - 1), col: to });
  }

  function drag(onMove: (target: Element | null, e: MouseEvent) => void, onUp?: () => void) {
    const moved = (e: MouseEvent) => onMove(document.elementFromPoint(e.clientX, e.clientY), e);
    const up = () => {
      window.removeEventListener("mousemove", moved);
      window.removeEventListener("mouseup", up);
      onUp?.();
    };
    window.addEventListener("mousemove", moved);
    window.addEventListener("mouseup", up);
  }

  /** Where the fill handle is dragged to. */
  let filling = $state<Range | null>(null);

  function onMouseDown(e: MouseEvent) {
    const target = e.target as Element;
    if (target === input && editing) return; // the caret in the cell's text
    if (target === scroller) return; // the scroll bars
    e.preventDefault(); // the focus stays where it is
    if (e.button !== 0) return;

    const edge = target.closest<HTMLElement>("[data-resize]");
    if (edge) {
      const col = Number(edge.dataset.resize);
      const startX = e.clientX;
      const width = widthOf(col) / zoom;
      drag(
        (_t, m) => (resizing = { col, width: Math.max(32, Math.round(width + (m.clientX - startX) / zoom)) }),
        () => {
          if (resizing) setWidth(col, resizing.width);
          resizing = null;
        },
      );
      return;
    }

    const cell = cellFrom(target);
    if (cell && pointAt(cell, e.shiftKey)) {
      drag((t) => {
        const to = cellFrom(t);
        if (to && to.row >= 0) pointAt(to, true);
      });
      return;
    }
    focus();
    commit();
    tabCol = null;

    if (target.closest(".fill")) {
      const from = { ...sel };
      drag(
        (t) => {
          const to = cellFrom(t);
          if (!to) return;
          const down = to.row - from.r1;
          const right = to.col - from.c1;
          filling = down <= 0 && right <= 0 ? null : down >= right ? { ...from, r1: to.row } : { ...from, c1: to.col };
        },
        () => {
          const to = filling;
          filling = null;
          if (!to) return;
          const axis = to.r1 > from.r1 ? "row" : "col";
          fill(to, axis === "row" ? from.r1 - from.r0 + 1 : from.c1 - from.c0 + 1, axis);
          selectRange({ row: to.r0, col: to.c0 }, { row: to.r1, col: to.c1 });
        },
      );
      return;
    }
    const line = lineFrom(target);
    if (line) {
      const from = e.shiftKey ? (line.axis === "row" ? anchor.row : anchor.col) : line.at;
      selectLines(line.axis, from, line.at);
      drag((t) => {
        const to = lineFrom(t);
        if (to?.axis === line.axis) selectLines(line.axis, from, to.at);
      });
      return;
    }
    if (!cell || target.closest("a") && e.metaKey) return;
    select(cell, e.shiftKey);
    drag((t) => {
      const to = cellFrom(t);
      if (to && (to.row !== head.row || to.col !== head.col)) select(to, true);
    });
  }

  function onClick(e: MouseEvent) {
    const target = e.target as Element;
    const link = target.closest<HTMLAnchorElement>("a");
    if (link) {
      // A click selects the cell; ⌘-click follows the link.
      e.preventDefault();
      if (!e.metaKey) return;
      if (link.dataset.note) void app.openNote(link.dataset.note);
      else if (/^(https?|mailto):/.test(link.href)) api.openUrl(link.href).catch(() => {});
      return;
    }
    const cell = cellFrom(target);
    if (cell && target.matches(".cell-box")) {
      e.preventDefault();
      toggle(cell);
    }
  }

  function onDblClick(e: MouseEvent) {
    const edge = (e.target as Element).closest<HTMLElement>("[data-resize]");
    if (edge) setWidth(Number(edge.dataset.resize), fit(Number(edge.dataset.resize)));
    else if (cellFrom(e.target) && !editing && !(e.target as Element).matches(".cell-box")) openCell();
  }

  function onContextMenu(e: MouseEvent) {
    if (editing && e.target === input) return;
    e.preventDefault();
    commit();
    const line = lineFrom(e.target);
    const cell = cellFrom(e.target);
    if (line?.axis === "col") {
      if (line.at < sel.c0 || line.at > sel.c1) selectLines("col", line.at, line.at);
      columnMenu(e.clientX, e.clientY, line.at);
    } else if (line) {
      if (line.at < sel.r0 || line.at > sel.r1) selectLines("row", line.at, line.at);
      app.openMenu({ x: e.clientX, y: e.clientY, items: [calcEntry(e.clientX, e.clientY), { separator: true }, ...lineItems("row")] });
    } else if (cell) {
      if (cell.row < sel.r0 || cell.row > sel.r1 || cell.col < sel.c0 || cell.col > sel.c1) select(cell);
      app.openMenu({
        x: e.clientX,
        y: e.clientY,
        items: [calcEntry(e.clientX, e.clientY), { separator: true }, ...lineItems("row"), { separator: true }, ...lineItems("col"), { separator: true }, { label: "Clear", run: clear }],
      });
    }
  }

  // ───────────────────────────── shell ─────────────────────────────

  function run(cmd: EditorCommand): boolean {
    const row = Math.max(0, sel.r0);
    if (cmd === "insert_row_above") insertAt("row", row, 1);
    else if (cmd === "insert_row_below") insertAt("row", sel.r1 + 1, 1);
    else if (cmd === "insert_column_left") insertAt("col", sel.c0, 1);
    else if (cmd === "insert_column_right") insertAt("col", sel.c1 + 1, 1);
    else if (cmd === "delete_row") removeAt("row", row, Math.max(1, sel.r1 - row + 1));
    else if (cmd === "delete_column") removeAt("col", sel.c0, sel.c1 - sel.c0 + 1);
    else if (cmd === "format_table") act({ kind: "format_table" })();
    else return false;
    return true;
  }

  onMount(() => {
    const handle = {
      focus,
      commit,
      run,
      calculate: (what: Calculation) => void calculate(what),
      revealLine: (line: number) => {
        const i = sheets.findIndex((s) => line >= s.start && line < s.end);
        if (i < 0) return;
        index = i;
        const row = line - sheets[i].start;
        select({ row: row < 2 ? -1 : row - 2, col: 0 });
        focus();
      },
    };
    app.sheet = handle;
    void app.editorHost().functions().then((f) => (functions = f));
    return () => {
      if (app.sheet !== handle) return;
      app.sheet = null;
      app.cursor = { line: app.editor?.cursorLine() ?? 0, table: null };
    };
  });

  // Table commands of the palette and the menu bar act on the shown sheet.
  $effect(() => {
    const table = shown.info?.index ?? null;
    const line = (sheet?.start ?? 0) + (head.row < 0 ? 0 : Math.min(head.row, Math.max(0, rows.length - 1)) + 2);
    if (app.cursor.table !== table || app.cursor.line !== line) app.cursor = { line, table };
  });

  // A closed menu, palette or dialog leaves the focus nowhere: back to the grid.
  $effect(() => {
    if (app.menu || app.palette || app.dialog || app.settingsOpen) return;
    void tick().then(() => {
      if (document.activeElement === document.body) focus();
    });
  });

  const inRow = (r: number) => r >= sel.r0 && r <= sel.r1;
  const inCol = (c: number) => c >= sel.c0 && c <= sel.c1;
  const box = (r: Range) =>
    `left:${lefts[r.c0]}px;width:${lefts[r.c1 + 1] - lefts[r.c0]}px;top:${topOf(Math.max(0, r.r0))}px;height:${(r.r1 - Math.max(0, r.r0) + 1) * H}px`;
  const active = $derived(editing?.cell ?? anchor);
  const inputWidth = $derived(editing ? Math.max(widthOf(active.col), Math.min(displayWidth(draft) * 8 * zoom + 24, viewW - headW)) : widthOf(active.col));
</script>

{#snippet cellView(row: number, col: number)}
  {@const cell = look(row, col)}
  <div
    class="cell"
    class:head={row < 0}
    class:sel={row < 0 && inRow(-1) && inCol(col)}
    role={row < 0 ? "columnheader" : "gridcell"}
    aria-colindex={col + 1}
    data-cell="{row},{col}"
    title={cell.title || (cell.raw.startsWith("=") ? cell.raw : undefined)}
    style:width="{widthOf(col)}px"
    style:text-align={alignOf(col, cell) || undefined}
  >{@html cell.html}</div>
{/snippet}

<div class="nodio-sheet" data-testid="sheet" style:--h="{H}px" style:font-size="{13 * zoom}px">
  <div class="bar">
    <span class="name" data-testid="sheet-cell">{single ? cellName(active.row, active.col) : `${cellName(sel.r0, sel.c0)}:${cellName(sel.r1, sel.c1)}`}</span>
    <button
      class="sigma"
      title="Calculate"
      aria-label="Calculate"
      onclick={(e) => {
        const r = e.currentTarget.getBoundingClientRect();
        app.openMenu({ x: r.left, y: r.bottom + 4, items: calcItems() });
      }}>Σ</button>
    <input
      bind:this={bar}
      class="source"
      aria-label="Cell content"
      spellcheck="false"
      autocomplete="off"
      value={editing ? draft : sourceAt(anchor.row, anchor.col)}
      onfocus={() => !editing && startEdit(undefined, true)}
      oninput={onInput}
      onkeydown={(e) => !e.isComposing && onEditKey(e, true)}
      onkeyup={(e) => (caret = e.currentTarget.selectionStart ?? caret)}
      onmouseup={(e) => (caret = e.currentTarget.selectionStart ?? caret)}
      onblur={onBlur}
    />
    {#if stats}<span class="stats" data-testid="sheet-stats">{stats}</span>{/if}
  </div>

  <!-- svelte-ignore a11y_no_noninteractive_element_interactions, a11y_interactive_supports_focus, a11y_click_events_have_key_events -->
  <div
    class="scroller"
    role="grid"
    aria-label="Spreadsheet"
    aria-rowcount={rows.length + 1}
    aria-colcount={header.length}
    bind:this={scroller}
    bind:clientHeight={viewH}
    bind:clientWidth={viewW}
    onscroll={(e) => (scrollTop = e.currentTarget.scrollTop)}
    onmousedown={onMouseDown}
    onclick={onClick}
    ondblclick={onDblClick}
    oncontextmenu={onContextMenu}
  >
    <div class="canvas" style:width="{totalW}px" style:height="{(rowCount + 2) * H}px">
      <div class="top">
        <div class="line letters">
          <div class="corner" style:width="{headW}px"></div>
          {#each cols as c (c)}
            <div class="letter" class:on={inCol(c)} data-head="col" data-at={c} style:width="{widthOf(c)}px">
              {columnName(c)}<span class="resize" data-resize={c}></span>
            </div>
          {/each}
        </div>
        <div class="line" role="row">
          <div class="corner names" style:width="{headW}px" title="Column names: formulas use them as [Name]">Name</div>
          {#each cols as c (c)}{@render cellView(-1, c)}{/each}
        </div>
      </div>

      {#each visibleRows as r (r)}
        <div class="line row" class:summary={shown.summary.has(r)} role="row" aria-rowindex={r + 2} style:top="{topOf(r)}px">
          <div class="number" class:on={inRow(r)} data-head="row" data-at={r} style:width="{headW}px">{r + 1}</div>
          {#each cols as c (c)}{@render cellView(r, c)}{/each}
        </div>
      {/each}

      {#if sel.r1 >= 0}
        <div class="selection" class:many={!single} style={box(sel)}>
          {#if !editing}<span class="fill" title="Drag to fill"></span>{/if}
        </div>
      {/if}
      {#if filling}<div class="selection filling" style={box(filling)}></div>{/if}

      <input
        bind:this={input}
        class="edit"
        class:idle={!editing}
        class:over={active.row < 0}
        aria-label="Cell {cellName(active.row, active.col)}"
        spellcheck="false"
        autocomplete="off"
        style:left="{lefts[active.col]}px"
        style:top="{topOf(active.row)}px"
        style:width="{inputWidth}px"
        oninput={onInput}
        onkeydown={onKey}
        onkeyup={(e) => editing && (caret = e.currentTarget.selectionStart ?? caret)}
        onmouseup={(e) => editing && (caret = e.currentTarget.selectionStart ?? caret)}
        onfocus={idle}
        onblur={onBlur}
        oncopy={(e) => onCopy(e)}
        oncut={(e) => onCopy(e, true)}
        onpaste={onPaste}
      />
      {#if suggestions.length}
        <ul class="suggest" role="listbox" style:left="{lefts[active.col]}px" style:top="{topOf(active.row) + H + 3}px">
          {#each suggestions as s, i (s.label)}
            <li role="option" aria-selected={i === choice} class:on={i === choice} onmousedown={(e) => { e.preventDefault(); e.stopPropagation(); complete(i); }}>
              <span>{s.label}</span><span class="detail">{s.detail}</span>
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  </div>

  {#if sheets.length > 1}
    <div class="tabs" role="tablist">
      {#each sheets as s, i (i)}
        <button role="tab" aria-selected={i === index} class:on={i === index} onclick={() => { index = i; select({ row: 0, col: 0 }); focus(); }}>{s.id}</button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .nodio-sheet {
    flex: 1 1 0;
    min-width: 0;
    display: flex;
    flex-direction: column;
    background: var(--bg);
    font-family: var(--font-ui);
    --line: color-mix(in srgb, var(--border) 70%, transparent);
    --head: color-mix(in srgb, var(--text) 3%, var(--bg));
    --head-on: color-mix(in srgb, var(--accent) 14%, var(--bg));
  }

  .bar {
    display: flex;
    align-items: center;
    flex: none;
    height: 32px;
    border-bottom: 1px solid var(--border);
  }

  .name {
    flex: none;
    min-width: 72px;
    padding: 0 12px;
    text-align: center;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
    border-right: 1px solid var(--border);
  }

  .sigma {
    flex: none;
    width: 28px;
    height: 24px;
    margin-left: 4px;
    font-size: 1.1em;
    color: var(--text-muted);
    border-radius: var(--radius);
  }

  .sigma:hover {
    color: var(--text);
    background: var(--hover);
  }

  .source {
    flex: 1;
    min-width: 0;
    height: 100%;
    padding: 0 10px;
    font: inherit;
    font-family: var(--font-mono);
    font-size: 0.92em;
    color: var(--text);
    background: none;
    border: none;
    outline: none;
  }

  .stats {
    flex: none;
    padding: 0 12px;
    font-size: 0.92em;
    color: var(--text-muted);
    white-space: pre;
    font-variant-numeric: tabular-nums;
  }

  .scroller {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow: auto;
    overscroll-behavior: none;
    cursor: default;
  }

  .canvas {
    position: relative;
  }

  .top {
    position: sticky;
    top: 0;
    z-index: 3;
    box-shadow: 0 1px 0 var(--border);
  }

  .line {
    display: flex;
    height: var(--h);
  }

  .row {
    position: absolute;
    left: 0;
  }

  .cell,
  .letter,
  .number,
  .corner {
    flex: none;
    height: var(--h);
    line-height: calc(var(--h) - 1px);
    border-right: 1px solid var(--line);
    border-bottom: 1px solid var(--line);
    overflow: hidden;
    white-space: nowrap;
  }

  .cell {
    padding: 0 7px;
    text-overflow: ellipsis;
    font-variant-numeric: tabular-nums;
  }

  .cell.head {
    font-weight: 600;
    background: var(--bg);
  }

  .cell.head.sel {
    background: var(--head-on);
  }

  .summary .cell {
    font-weight: 500;
    background: color-mix(in srgb, var(--text) 3%, transparent);
  }

  .cell :global(img) {
    height: calc(var(--h) - 6px);
    vertical-align: middle;
  }

  .cell :global(a) {
    color: var(--accent);
    text-decoration: none;
  }

  .cell :global(.cell-bar) {
    width: 3em;
  }

  .cell :global(.nodio-tag) {
    line-height: 1.5;
    vertical-align: middle;
  }

  .cell :global(.cell-box) {
    margin: 0;
    vertical-align: middle;
  }

  .letter,
  .number,
  .corner {
    position: relative;
    text-align: center;
    font-size: 0.86em;
    color: var(--text-muted);
    background: var(--head);
  }

  .number,
  .corner {
    position: sticky;
    left: 0;
    z-index: 2;
    font-variant-numeric: tabular-nums;
  }

  .names {
    font-size: 0.78em;
  }

  .letter.on,
  .number.on {
    color: var(--text);
    background: var(--head-on);
  }

  .resize {
    position: absolute;
    top: 0;
    right: 0;
    bottom: 0;
    width: 6px;
    cursor: col-resize;
  }

  .resize:hover {
    background: color-mix(in srgb, var(--accent) 45%, transparent);
  }

  .selection {
    position: absolute;
    z-index: 1;
    pointer-events: none;
    box-shadow: inset 0 0 0 1.5px var(--accent);
  }

  .selection.many {
    background: color-mix(in srgb, var(--accent) 9%, transparent);
  }

  .selection.filling {
    box-shadow: none;
    outline: 1px dashed var(--accent);
    outline-offset: -1px;
  }

  .fill {
    position: absolute;
    right: -3px;
    bottom: -3px;
    width: 7px;
    height: 7px;
    background: var(--accent);
    box-shadow: 0 0 0 1px var(--bg);
    pointer-events: auto;
    cursor: crosshair;
  }

  .edit {
    position: absolute;
    z-index: 2;
    height: var(--h);
    padding: 0 7px;
    font: inherit;
    color: var(--text);
    caret-color: var(--caret);
    background: var(--bg);
    border: none;
    border-radius: 0;
    outline: 2px solid var(--accent);
    outline-offset: -1px;
    box-shadow: var(--shadow);
  }

  .edit.over {
    z-index: 4;
  }

  .edit.idle {
    opacity: 0;
    pointer-events: none;
  }

  .suggest {
    position: absolute;
    z-index: 5;
    min-width: 220px;
    margin: 0;
    padding: 4px;
    list-style: none;
    background: var(--bg-elevated);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    box-shadow: var(--shadow);
  }

  .suggest li {
    display: flex;
    justify-content: space-between;
    gap: 16px;
    padding: 3px 8px;
    border-radius: 4px;
    white-space: nowrap;
  }

  .suggest li.on {
    background: var(--pill);
  }

  .detail {
    color: var(--text-muted);
    font-size: 0.9em;
  }

  .tabs {
    display: flex;
    flex: none;
    gap: 2px;
    height: 32px;
    padding: 3px 8px;
    overflow-x: auto;
    border-top: 1px solid var(--border);
  }

  .tabs button {
    flex: none;
    padding: 0 10px;
    color: var(--text-muted);
    border-radius: var(--radius);
  }

  .tabs button:hover {
    background: var(--hover);
  }

  .tabs button.on {
    color: var(--text);
    background: var(--pill);
  }
</style>
