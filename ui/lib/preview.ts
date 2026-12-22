// The preview pane (SPEC §8): shows the sanitized HTML rendered by Rust and attaches the app's
// own behaviour by event delegation on `data-*` attributes — task / cell checkboxes, links,
// ⌥-click to source, table toolbar and column menu (view-only sort / filter), chart tooltips and
// chart export, scroll sync. Implements `MountPreview` from ./editor/types.ts.

import { OPTION_COLORS, type CalcFunc, type ColumnOption, type Rendered, type TableAction } from "./api";
import { icons } from "./editor/icons";
import { cellSource } from "./editor/table";
import type { MountPreview, PreviewHandle, PreviewHost } from "./editor/types";
import { plainInline } from "./util";

// ───────────────────────────── pure helpers ─────────────────────────────

/**
 * A number from a displayed value: `1,234.5`, `1 234,5`, `$12.00`, `42%`, `−3`; null when the
 * text is not a number. A lone separator followed by exactly three digits is a thousands
 * separator (`1,234` → 1234); otherwise the last of `.` / `,` is the decimal point.
 */
export function parseLooseNumber(text: string): number | null {
  let s = text.trim().replace(/[\u2212\u2012\u2013]/g, "-");
  if (s === "") return null;
  const negative = /^\(.*\)$/.test(s);
  // Currency symbols, units, percent and spaces around the digits.
  s = s.replace(/[\s\u00A0\u2009\u202F'\u2019]/g, "").replace(/^([+-])[^\d.,]+/, "$1").replace(/^[^\d+\-.,]+|[^\d.,]+$/g, "");
  if (!/^[+-]?[\d.,]*\d[\d.,]*$/.test(s)) return null;
  const dot = s.lastIndexOf(".");
  const comma = s.lastIndexOf(",");
  if (dot !== -1 && comma !== -1) {
    const dec = dot > comma ? "." : ",";
    const thou = dec === "." ? "," : ".";
    s = s.split(thou).join("").replace(dec, ".");
  } else if (comma !== -1 || dot !== -1) {
    const sep = comma !== -1 ? "," : ".";
    const parts = s.split(sep);
    const grouped = parts.length > 2 || (parts.length === 2 && parts[1].length === 3 && sep === ",");
    s = grouped && parts.slice(1).every((p) => p.length === 3) ? parts.join("") : parts.length === 2 ? parts.join(".") : s;
  }
  const n = Number(s);
  if (!Number.isFinite(n)) return null;
  return negative ? -n : n;
}

/** Sort order of two cell values: numeric when both are numbers, else natural text order; empty last. */
export function compareCells(a: string, b: string): number {
  if (a === "" || b === "") return a === b ? 0 : a === "" ? 1 : -1;
  const x = parseLooseNumber(a);
  const y = parseLooseNumber(b);
  if (x !== null && y !== null) return x - y;
  return a.localeCompare(b, undefined, { numeric: true, sensitivity: "base" });
}

/**
 * Whether a cell value passes a filter: `>100`, `<= 5`, `= Food`, `!= done` / `<> done`, or a
 * plain value (case-insensitive "contains"). Numbers compare numerically.
 */
export function matchesFilter(value: string, expr: string): boolean {
  const e = expr.trim();
  if (e === "") return true;
  const m = /^(>=|<=|<>|!=|=|>|<)\s*(.*)$/.exec(e);
  if (!m) return value.toLowerCase().includes(e.toLowerCase());
  const op = m[1];
  const rhs = m[2].trim();
  const x = parseLooseNumber(value);
  const y = parseLooseNumber(rhs);
  const cmp = x !== null && y !== null ? x - y : value.localeCompare(rhs, undefined, { sensitivity: "base", numeric: true });
  switch (op) {
    case ">":
      return cmp > 0;
    case "<":
      return cmp < 0;
    case ">=":
      return cmp >= 0;
    case "<=":
      return cmp <= 0;
    case "=":
      return cmp === 0;
    default:
      return cmp !== 0;
  }
}

// ───────────────────────────── view-only table state ─────────────────────────────

interface TableView {
  /** Header signature the state belongs to. */
  sig: string;
  sort: { col: number; desc: boolean } | null;
  filter: { col: number; expr: string } | null;
}

/** The value of a cell for sorting / filtering: checkbox → "true"/"false", bars → their value. */
export function cellValue(td: Element | null): string {
  if (!td) return "";
  const box = td.querySelector<HTMLInputElement>("input.cell-box");
  if (box) return box.checked ? "true" : "false";
  const bar = td.querySelector<HTMLElement>(".cell-bar");
  if (bar?.dataset.value) return bar.dataset.value;
  return (td.textContent ?? "").trim();
}

/** A table's outermost element: a plain table, or the container of a grouped table's groups. */
const TABLE_UNIT = ".nodio-table-groups[data-table], .nodio-table[data-table]:not(.nodio-group)";

function isGrouped(wrap: Element): boolean {
  return wrap.classList.contains("nodio-table-groups");
}

/** Data rows of a table: body rows with cells, not summary rows. */
function dataRows(table: Element): HTMLTableRowElement[] {
  return Array.from(table.querySelectorAll<HTMLTableRowElement>("tr")).filter(
    (tr) => !tr.classList.contains("summary") && tr.querySelector("td") !== null && !tr.closest("thead"),
  );
}

export const CALCS: [CalcFunc, string][] = [
  ["none", "None"],
  ["sum", "Sum"],
  ["avg", "Average"],
  ["min", "Min"],
  ["max", "Max"],
  ["count", "Count"],
  ["counta", "Count non-empty"],
  ["median", "Median"],
  ["checked", "Checked"],
  ["progress", "Progress"],
];

/** Column formats offered in the menu (SPEC §8.5). Currency uses a `$` prefix pattern. */
export const FORMATS: [string | null, string, string][] = [
  [null, "Automatic", ""],
  ["0", "Number", "0"],
  ["0.00", "Number", "0.00"],
  ["0%", "Percent", "0%"],
  ["$0.00", "Currency", "$0.00"],
  ["date:YYYY-MM-DD", "Date", "YYYY-MM-DD"],
  ["bar", "Progress bar", ""],
];

/** The tag class of a dropdown option: its color, else its position in the column's options. */
export function optionTone(options: ColumnOption[], i: number): string {
  const color = options[i]?.color;
  return color ? `tag-${color}` : `tag-${(i % 8) + 1}`;
}

export const capitalize = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

interface MenuItem {
  label: string;
  /** Shows the label as a dropdown tag of this tone (`tag-…`). */
  tag?: string;
  /** A color swatch of this tone before the label. */
  swatch?: string;
  /** A check mark after the label (the current choice). */
  checked?: boolean;
  detail?: string;
  submenu?: () => MenuItem[];
  run?: () => void;
  separator?: boolean;
}

const SCROLL_IGNORE_MS = 100;

function el<K extends keyof HTMLElementTagNameMap>(tag: K, className: string, attrs: Record<string, string> = {}): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  node.className = className;
  for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, v);
  return node;
}

function toolButton(tool: string, label: string, icon: string): HTMLButtonElement {
  const b = el("button", "nodio-tool", { type: "button", "data-tool": tool, title: label, "aria-label": label });
  b.innerHTML = icon;
  return b;
}

// ───────────────────────────── chart export ─────────────────────────────

const STYLE_PROPS = [
  "fill",
  "fill-opacity",
  "stroke",
  "stroke-width",
  "stroke-opacity",
  "stroke-dasharray",
  "stroke-linecap",
  "stroke-linejoin",
  "opacity",
  "font-family",
  "font-size",
  "font-weight",
  "text-anchor",
  "dominant-baseline",
  "visibility",
];

/**
 * A standalone copy of a chart SVG: computed theme colors (CSS classes c1…c8 and the like map to
 * CSS variables) are inlined on every element, with explicit size and namespace.
 */
export function standaloneSvg(svg: SVGSVGElement): { text: string; width: number; height: number } {
  const clone = svg.cloneNode(true) as SVGSVGElement;
  const src = [svg, ...Array.from(svg.querySelectorAll("*"))];
  const dst = [clone, ...Array.from(clone.querySelectorAll("*"))];
  src.forEach((node, i) => {
    const target = dst[i] as SVGElement | undefined;
    if (!target?.style) return;
    const cs = getComputedStyle(node);
    for (const p of STYLE_PROPS) {
      const v = cs.getPropertyValue(p);
      if (v) target.style.setProperty(p, v);
    }
  });
  const rect = svg.getBoundingClientRect();
  const vb = svg.viewBox?.baseVal;
  const width = Math.round(rect.width || vb?.width || Number(svg.getAttribute("width")) || 600);
  const height = Math.round(rect.height || vb?.height || Number(svg.getAttribute("height")) || 300);
  clone.setAttribute("xmlns", "http://www.w3.org/2000/svg");
  clone.setAttribute("width", String(width));
  clone.setAttribute("height", String(height));
  clone.removeAttribute("class");
  return { text: new XMLSerializer().serializeToString(clone), width, height };
}

async function svgToPng(svg: { text: string; width: number; height: number }, background: string): Promise<Blob> {
  const img = new Image();
  img.src = "data:image/svg+xml;charset=utf-8," + encodeURIComponent(svg.text);
  await img.decode();
  const scale = 2;
  const canvas = document.createElement("canvas");
  canvas.width = svg.width * scale;
  canvas.height = svg.height * scale;
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("no canvas");
  ctx.scale(scale, scale);
  if (background) {
    ctx.fillStyle = background;
    ctx.fillRect(0, 0, svg.width, svg.height);
  }
  ctx.drawImage(img, 0, 0, svg.width, svg.height);
  return new Promise((resolve, reject) => canvas.toBlob((b) => (b ? resolve(b) : reject(new Error("PNG encoding failed"))), "image/png"));
}

function chartName(block: Element): string {
  const title = block.querySelector("svg .title")?.textContent?.trim() ?? "";
  const slug = title
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, "-")
    .replace(/^-|-$/g, "");
  return slug || "chart";
}

// ───────────────────────────── the preview ─────────────────────────────

/** Parts of the preview that keep their own click behaviour and are never edited as text
 *  (tables edit cell by cell, or as a whole from their toolbar). */
const NOT_EDITABLE_TEXT = "input, button, textarea, summary, .nodio-table, .nodio-table-groups, .nodio-tools, .nodio-menu";
/** With clickable links, a click on a link opens it instead of editing. */
const NOT_EDITABLE = `a, ${NOT_EDITABLE_TEXT}`;

interface CellEdit {
  input: HTMLInputElement;
  td: HTMLElement;
  table: number;
  row: number;
  col: number;
  /** The group of a grouped table the cell is in: summary rows repeat in every group. */
  group: string | undefined;
  /** 0-based source line of the row and its text when the edit started. */
  line: number;
  expected: string;
  source: string;
  /** The cell's rendered content, put back when the edit ends. */
  saved: string;
}

interface BlockEdit {
  box: HTMLTextAreaElement;
  /** The element the box stands in for (hidden while editing); null: new text at the end. */
  block: HTMLElement | null;
  from: number;
  to: number;
  /** The source lines when the edit started (checked before applying). */
  expected: string[];
  crlf: boolean;
  /** The text shown in the box at the start. */
  source: string;
}

class Preview implements PreviewHandle {
  private readonly body: HTMLElement;
  private readonly tip: HTMLElement;
  private readonly tail: HTMLElement;
  /** Insert / delete buttons beside the data row under the pointer (editing in the preview on). */
  private readonly rowTools: HTMLElement;
  private menu: HTMLElement | null = null;
  private tipTarget: Element | null = null;
  private readonly views = new Map<number, TableView>();
  private last: { rendered: Rendered; path: string } | null = null;

  private anchors: { line: number; top: number }[] | null = null;
  private ignoreScrollUntil = 0;
  private scrollFrame = 0;
  private resize: ResizeObserver | null = null;

  /** Clicking a link opens it (`[ui] clickable_links`). */
  private links = true;
  /** Editing in the preview (SPEC §8.9): the block whose source is open in a text box. */
  private editable = false;
  private editing: BlockEdit | null = null;
  /** A render that arrived while a block was being edited, shown when the edit ends. */
  private deferred: { rendered: Rendered; path: string } | null = null;
  private cell: CellEdit | null = null;
  /** The cell input is being moved into a fresh render (its blur must not end the edit). */
  private moving = false;
  /** An edit was sent and its render hasn't arrived: line numbers in the DOM may be off. */
  private stale = false;

  private readonly listeners: [EventTarget, string, EventListener, AddEventListenerOptions | boolean | undefined][] = [];

  constructor(
    private readonly container: HTMLElement,
    private readonly host: PreviewHost,
  ) {
    container.classList.add("nodio-preview");
    this.body = el("div", "markdown-body");
    this.tip = el("div", "nodio-chart-tip", { role: "tooltip" });
    this.tip.hidden = true;
    // Below the content: a click adds text at the end of the note (editing in the preview on).
    this.tail = el("div", "nodio-append", { "data-placeholder": "Click to add text" });
    container.append(this.body, this.tail, this.tip);
    this.rowTools = el("div", "nodio-tools nodio-row-tools", { contenteditable: "false" });
    this.rowTools.append(toolButton("row-add", "Insert row below", icons.plus), toolButton("row-delete", "Delete row", icons.trash));
    this.rowTools.hidden = true;

    this.on(container, "click", (e) => this.click(e as MouseEvent));
    this.on(container, "mousemove", (e) => this.hover(e as MouseEvent));
    this.on(container, "mouseleave", () => {
      this.hideTip();
      this.hideRowTools();
    });
    this.on(container, "scroll", () => this.scrolled(), { passive: true });
    // Images change the layout once loaded (load does not bubble: capture).
    this.on(container, "load", () => (this.anchors = null), true);
    this.on(container, "keydown", (e) => this.keydown(e as KeyboardEvent));
    if (typeof ResizeObserver !== "undefined") {
      this.resize = new ResizeObserver(() => (this.anchors = null));
      this.resize.observe(container);
    }
  }

  private on(target: EventTarget, type: string, fn: EventListener, opts?: AddEventListenerOptions | boolean) {
    target.addEventListener(type, fn, opts);
    this.listeners.push([target, type, fn, opts]);
  }

  // ───────────────────────────── rendering ─────────────────────────────

  update(rendered: Rendered, notePath: string): void {
    const cell = this.cell;
    if (cell && this.last?.path !== notePath) this.endCellEdit(false);
    if (this.editing) {
      if (this.last?.path === notePath) {
        this.deferred = { rendered, path: notePath };
        return;
      }
      this.endEdit(false);
    }
    this.stale = false;
    const scrollTop = this.container.scrollTop;
    this.closeMenu();
    this.hideTip();
    this.hideRowTools();
    this.last = { rendered, path: notePath };
    // A cell input being re-rendered may blur on removal: it is moved into the new render below.
    this.moving = !!cell && this.cell === cell;
    this.body.innerHTML = rendered.html;
    this.moving = false;
    this.decorate(rendered);
    // An empty note shows where to click to write.
    this.tail.classList.toggle("empty", !this.body.textContent?.trim() && !this.body.querySelector("img, svg, hr, table"));
    this.showBacklinks(rendered.backlinks ?? []);
    this.container.scrollTop = scrollTop;
    this.anchors = null;
    if (cell && this.cell === cell) this.reattachCell(cell);
  }

  /** "Linked from" (SPEC §4.2): the notes linking to this one, below its content. */
  private showBacklinks(links: Rendered["backlinks"]) {
    if (links.length === 0) return;
    const section = el("section", "nodio-backlinks", { "aria-label": "Linked from" });
    const title = el("div", "nodio-backlinks-title");
    title.textContent = `Linked from ${links.length === 1 ? "1 note" : `${links.length} notes`}`;
    const list = el("ul", "nodio-backlinks-list");
    for (const b of links) {
      const a = el("a", "nodio-backlink", { href: "#", "data-backlink": b.path, title: b.path });
      const name = el("span", "nodio-backlink-title");
      name.textContent = b.title;
      const context = el("span", "nodio-backlink-context");
      context.textContent = plainInline(b.context.replace(/^\s*(?:[-*+]\s+(?:\[[ xX]\]\s+)?|\d+[.)]\s+|#{1,6}\s+|>\s*)/, ""));
      a.append(name, context);
      const li = el("li", "");
      li.append(a);
      list.append(li);
    }
    section.append(title, list);
    this.body.append(section);
  }

  private headerSig(table: Element, index: number, rendered: Rendered): string {
    const info = rendered.tables?.find((t) => t.index === index);
    const headers = info ? info.headers : Array.from(table.querySelectorAll("thead th, tr:first-child th"), (th) => (th.textContent ?? "").trim());
    return headers.join("\u0001");
  }

  /** Adds the hover toolbars and reapplies view-only sort / filter state. */
  private decorate(rendered: Rendered) {
    const seen = new Set<number>();
    for (const wrap of this.body.querySelectorAll<HTMLElement>(TABLE_UNIT)) {
      const index = Number(wrap.dataset.table);
      seen.add(index);
      const tools = el("div", "nodio-tools nodio-table-tools", { contenteditable: "false" });
      tools.append(
        toolButton("edit-table", "Edit as Markdown", icons.pencil),
        toolButton("add-row", "Add row", icons.plus),
        toolButton("summary", "Summary row", icons.sigma),
        toolButton("chart", "Insert chart", icons.chart),
        toolButton("csv", "Copy as CSV", icons.csv),
        toolButton("markdown", "Copy as Markdown", icons.markdown),
        toolButton("wide", "", ""),
      );
      wrap.prepend(tools);
      this.setWide(wrap, this.host.isTableWide(index));
      for (const th of wrap.querySelectorAll<HTMLElement>("th[data-col]")) {
        th.tabIndex = 0;
        th.setAttribute("aria-haspopup", "menu");
      }
      let view = this.views.get(index) ?? null;
      if (view && view.sig !== this.headerSig(wrap, index, rendered)) {
        this.views.delete(index);
        view = null;
      }
      if (view || isGrouped(wrap)) this.applyView(wrap, view);
    }
    for (const index of [...this.views.keys()]) if (!seen.has(index)) this.views.delete(index);

    this.chartBlocks().forEach((block, index) => {
      if (!block.classList.contains("nodio-chart-block") || !block.querySelector("svg")) return;
      const tools = el("div", "nodio-tools nodio-chart-tools", { contenteditable: "false" });
      tools.append(
        toolButton("copy-png", "Copy as PNG", icons.image),
        toolButton("save-png", "Save as PNG…", icons.download),
        toolButton("copy-svg", "Copy SVG", icons.code),
        toolButton("wide-chart", "", ""),
      );
      block.prepend(tools);
      this.setWide(block, this.host.isChartWide(index));
    });
  }

  /** The note's chart blocks (rendered or failed) in document order: a chart's position here
   *  is its index for view state. */
  private chartBlocks(): HTMLElement[] {
    return Array.from(this.body.querySelectorAll<HTMLElement>(".nodio-chart-block, .nodio-chart-error"));
  }

  /** The table's outermost element: the table, or the container of its groups. */
  /** A table or chart at the preview's full width or in the readable column, and its toggle button. */
  private setWide(wrap: HTMLElement, wide: boolean) {
    wrap.classList.toggle("wide", wide);
    const button = wrap.querySelector<HTMLElement>(':scope > .nodio-tools :is([data-tool="wide"], [data-tool="wide-chart"])');
    if (!button) return;
    const chart = button.dataset.tool === "wide-chart";
    const label = wide ? (chart ? "Narrow chart" : "Narrow table") : "Full width";
    button.title = label;
    button.setAttribute("aria-label", label);
    button.setAttribute("aria-pressed", String(wide));
    button.innerHTML = wide ? icons.narrow : icons.widen;
  }

  private tableWrap(index: number): HTMLElement | null {
    return Array.from(this.body.querySelectorAll<HTMLElement>(TABLE_UNIT)).find((w) => w.dataset.table === String(index)) ?? null;
  }

  private columnName(wrap: Element, col: number): string {
    return (wrap.querySelector(`th[data-col="${col}"]`)?.textContent ?? "").trim() || `Column ${col + 1}`;
  }

  /** Applies sort / filter to the table's DOM (rows reordered / hidden; summary rows stay last),
   *  in every group of a grouped table, and shows the chips (grouping, filter, sort). */
  private applyView(wrap: HTMLElement, view: TableView | null) {
    const parts = isGrouped(wrap) ? Array.from(wrap.querySelectorAll<HTMLElement>(".nodio-group")) : [wrap];
    for (const part of parts) {
      const rows = dataRows(part);
      for (const th of part.querySelectorAll("th[data-col]")) th.classList.remove("sorted-asc", "sorted-desc");
      if (view?.sort) {
        const { col, desc } = view.sort;
        const keyed = rows.map((tr, i) => ({ tr, i, v: cellValue(tr.querySelector(`td[data-col="${col}"]`)) }));
        keyed.sort((a, b) => {
          // Empty values stay last in both directions.
          if (a.v === "" || b.v === "") return compareCells(a.v, b.v) || a.i - b.i;
          const c = compareCells(a.v, b.v);
          return (desc ? -c : c) || a.i - b.i;
        });
        for (const { tr } of keyed) {
          const parent = tr.parentElement;
          if (!parent) continue;
          const summary = Array.from(parent.children).find((c) => c.classList.contains("summary")) ?? null;
          parent.insertBefore(tr, summary);
        }
        part.querySelector(`th[data-col="${col}"]`)?.classList.add(desc ? "sorted-desc" : "sorted-asc");
      }
      for (const tr of rows) {
        tr.hidden = view?.filter ? !matchesFilter(cellValue(tr.querySelector(`td[data-col="${view.filter.col}"]`)), view.filter.expr) : false;
      }
      // A group with no row left after filtering is hidden as a whole.
      if (part !== wrap) part.hidden = rows.length > 0 && rows.every((tr) => tr.hidden);
    }
    wrap.querySelector(":scope > .nodio-table-chips")?.remove();
    const groupCol = isGrouped(wrap) ? Number(wrap.dataset.groupCol) : null;
    if (view?.sort || view?.filter || groupCol !== null) {
      const chips = el("div", "nodio-table-chips", { contenteditable: "false" });
      if (groupCol !== null) chips.append(this.chip(`Grouped by ${this.columnName(wrap, groupCol)}`, "ungroup", "Ungroup"));
      if (view?.filter) {
        chips.append(this.chip(`${this.columnName(wrap, view.filter.col)}: ${view.filter.expr}`, "clear-filter", "Clear filter"));
      }
      if (view?.sort) {
        chips.append(this.chip(`${this.columnName(wrap, view.sort.col)} ${view.sort.desc ? "↓" : "↑"}`, "clear-sort", "Clear sort"));
      }
      const first = wrap.querySelector(":scope > table, :scope > .nodio-group");
      wrap.insertBefore(chips, first);
    }
    this.anchors = null;
  }

  private chip(text: string, tool: string, label: string): HTMLElement {
    const chip = el("span", "nodio-chip");
    const span = el("span", "nodio-chip-label");
    span.textContent = text;
    const x = el("button", "nodio-chip-clear", { type: "button", "data-tool": tool, title: label, "aria-label": label });
    x.innerHTML = icons.close;
    chip.append(span, x);
    return chip;
  }

  private setView(index: number, change: (v: TableView) => void) {
    const wrap = this.tableWrap(index);
    if (!wrap || !this.last) return;
    const sig = this.headerSig(wrap, index, this.last.rendered);
    const view = this.views.get(index) ?? { sig, sort: null, filter: null };
    change(view);
    if (!view.sort && !view.filter) this.views.delete(index);
    else this.views.set(index, view);
    // Restore the source order first (clearing a sort), then apply.
    if (this.last) {
      const top = this.container.scrollTop;
      this.body.innerHTML = this.last.rendered.html;
      this.decorate(this.last.rendered);
      this.container.scrollTop = top;
    }
  }

  // ───────────────────────────── events ─────────────────────────────

  private click(e: MouseEvent) {
    const target = e.target as Element | null;
    if (!target || !(target instanceof Element)) return;
    if (this.menu?.contains(target)) return;

    // Backlinks open the linking note; the section is never edited.
    const backlinks = target.closest<HTMLElement>(".nodio-backlinks");
    if (backlinks) {
      const link = target.closest<HTMLElement>("[data-backlink]");
      if (link?.dataset.backlink) {
        e.preventDefault();
        this.host.onOpenNote(link.dataset.backlink);
      }
      return;
    }

    const tool = target.closest<HTMLElement>("[data-tool]");
    if (tool && this.body.contains(tool)) {
      e.preventDefault();
      this.runTool(tool);
      return;
    }

    // ⌥-click: reveal the block's source line in the editor.
    if (e.altKey) {
      const block = target.closest<HTMLElement>("[data-line]");
      if (block && this.body.contains(block)) {
        e.preventDefault();
        this.host.onRevealLine(Number(block.dataset.line));
        return;
      }
    }

    if (target instanceof HTMLInputElement && target.classList.contains("task-box")) {
      // The checkbox's state comes from the next render.
      e.preventDefault();
      const line = Number(target.dataset.line ?? target.closest<HTMLElement>("[data-line]")?.dataset.line);
      if (Number.isFinite(line)) this.host.onToggleTask(line);
      return;
    }

    if (target instanceof HTMLInputElement && target.classList.contains("cell-box")) {
      e.preventDefault();
      const td = target.closest<HTMLElement>("td");
      const table = Number(target.dataset.table ?? target.closest<HTMLElement>(".nodio-table")?.dataset.table);
      const row = Number(target.dataset.row ?? td?.dataset.row);
      const column = Number(target.dataset.col ?? td?.dataset.col);
      if ([table, row, column].every(Number.isFinite)) this.host.onTableAction(table, { kind: "toggle_cell", row, column });
      return;
    }

    const link = target.closest<HTMLAnchorElement>("a");
    if (link && this.body.contains(link)) {
      e.preventDefault(); // never navigates the web view
      if (this.links) {
        this.openLink(link);
        return;
      }
    }

    const th = target.closest<HTMLElement>("th[data-col]");
    if (th && this.body.contains(th)) {
      const wrap = th.closest<HTMLElement>(".nodio-table[data-table]");
      if (wrap) {
        e.preventDefault();
        this.openColumnMenu(th, Number(wrap.dataset.table), Number(th.dataset.col));
      }
      return;
    }

    if (!this.editable) return;

    if (this.tail.contains(target)) {
      e.preventDefault();
      this.startAppend();
      return;
    }

    // Dropdown cells (SPEC §8.6) pick their value from a menu.
    const select = target.closest<HTMLElement>("td.select[data-row][data-col]");
    if (select && this.body.contains(select) && (window.getSelection()?.isCollapsed ?? true)) {
      e.preventDefault();
      this.openOptionMenu(select);
      return;
    }

    // Table cells are edited in place (SPEC §8.9), grouped tables included.
    const td = target.closest<HTMLElement>("td[data-row][data-col]");
    if (td && this.body.contains(td) && (window.getSelection()?.isCollapsed ?? true)) {
      if (td.contains(this.cell?.input ?? null)) return;
      e.preventDefault();
      this.startCellEdit(td);
      return;
    }

    const block = target.closest<HTMLElement>("[data-end]");
    // A drag that selected text (to copy it) is not a click to edit.
    const selected = !(window.getSelection()?.isCollapsed ?? true);
    if (block && this.body.contains(block) && !selected && !target.closest(this.links ? NOT_EDITABLE : NOT_EDITABLE_TEXT)) {
      e.preventDefault();
      this.startEdit(block, Number(block.dataset.line), Number(block.dataset.end));
    }
  }

  // ───────────────────────────── editing in the preview ─────────────────────────────

  /** Replaces a block (text, a chart, a whole table…) with a text box holding its Markdown
   *  source lines [from, to). */
  private startEdit(block: HTMLElement, from: number, to: number) {
    if (this.cell) this.endCellEdit(true);
    if (this.editing) this.endEdit(true);
    if (this.stale) return;
    if (!Number.isFinite(from) || !Number.isFinite(to) || to <= from) return;
    const expected = this.host.sourceLines(from, to);
    if (!expected) return;
    const crlf = expected.length > 0 && expected.every((l) => l.endsWith("\r"));
    const source = (crlf ? expected.map((l) => l.slice(0, -1)) : expected).join("\n");
    this.openBox({ block, from, to, expected, crlf, source }, "Edit block");
  }

  /** An empty text box below the content: its text is added as a new block at the end. */
  private startAppend() {
    if (this.cell) this.endCellEdit(true);
    if (this.editing) this.endEdit(true);
    if (this.stale) return;
    const count = this.host.lineCount();
    const lines = count === null ? null : this.host.sourceLines(0, count);
    if (!lines) return;
    // Before the final newline (the last, empty line), if the note ends with one.
    const at = lines.length > 0 && lines[lines.length - 1].replace("\r", "") === "" ? lines.length - 1 : lines.length;
    const crlf = lines.length > 1 && lines[0].endsWith("\r");
    this.openBox({ block: null, from: at, to: at, expected: [], crlf, source: "" }, "Add text");
  }

  private openBox(at: Omit<BlockEdit, "box">, label: string) {
    const box = el("textarea", "nodio-block-edit", { "aria-label": label, spellcheck: "true" });
    box.value = at.source;
    box.rows = 1;
    const edit: BlockEdit = { box, ...at };
    this.editing = edit;
    box.addEventListener("input", () => this.fit(box));
    box.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        this.endEdit(false);
      } else if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
        e.preventDefault();
        e.stopPropagation();
        this.endEdit(true);
      }
    });
    box.addEventListener("blur", () => {
      if (this.editing === edit) this.endEdit(true);
    });
    if (at.block) {
      at.block.hidden = true;
      at.block.classList.add("nodio-edit-hidden");
      at.block.before(box);
    } else this.body.append(box);
    this.fit(box);
    box.focus({ preventScroll: true });
    box.setSelectionRange(box.value.length, box.value.length);
    this.anchors = null;
  }

  /** Puts a text input with the cell's source (value or `=formula`) into a table cell. */
  private startCellEdit(td: HTMLElement) {
    if (this.editing) this.endEdit(true);
    if (this.cell) this.endCellEdit(true);
    if (this.stale || !td.isConnected) return;
    const table = Number(td.closest<HTMLElement>("[data-table]")?.dataset.table);
    const row = Number(td.dataset.row);
    const col = Number(td.dataset.col);
    const line = Number(td.closest<HTMLElement>("tr[data-line]")?.dataset.line);
    if (![table, row, col, line].every(Number.isFinite)) return;
    const expected = this.host.sourceLines(line, line + 1)?.[0];
    if (expected === undefined) return;
    const source = cellSource(expected, col);
    if (source === null) return;
    const input = el("input", "nodio-cell-edit", { type: "text", "aria-label": "Edit cell", spellcheck: "false" });
    input.value = source;
    // Width comes from the column, not from the input's default size.
    input.size = 1;
    const group = td.closest<HTMLElement>(".nodio-group[data-group]")?.dataset.group;
    const edit: CellEdit = { input, td, table, row, col, group, line, expected, source, saved: td.innerHTML };
    this.cell = edit;
    input.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        this.endCellEdit(false);
      } else if (e.key === "Enter" && !e.isComposing) {
        e.preventDefault();
        e.stopPropagation();
        this.endCellEdit(true);
      } else if (e.key === "Tab") {
        e.preventDefault();
        e.stopPropagation();
        this.endCellEdit(true, e.shiftKey ? -1 : 1);
      }
    });
    input.addEventListener("blur", () => {
      if (this.cell === edit && !this.moving) this.endCellEdit(true);
    });
    this.hideTip();
    td.classList.add("editing");
    td.replaceChildren(input);
    input.focus({ preventScroll: true });
    input.setSelectionRange(input.value.length, input.value.length);
  }

  /** A render arrived while a cell is edited: move the input into the same cell of it. */
  private reattachCell(edit: CellEdit) {
    const td = this.cellAt(edit.table, edit.row, edit.col, edit.group);
    if (!td) {
      this.cell = null;
      return;
    }
    const { selectionStart, selectionEnd } = edit.input;
    edit.saved = td.innerHTML;
    edit.td = td;
    this.moving = true;
    td.classList.add("editing");
    td.replaceChildren(edit.input);
    edit.input.focus({ preventScroll: true });
    edit.input.setSelectionRange(selectionStart, selectionEnd);
    this.moving = false;
  }

  /** A cell of a table; in a grouped table the one in `group` first (summary rows repeat in
   *  every group), else wherever the row is now (an edit can move a data row to another group). */
  private cellAt(table: number, row: number, col: number, group?: string): HTMLElement | null {
    const cell = `td[data-row="${row}"][data-col="${col}"]`;
    return (
      (group === undefined ? null : this.body.querySelector<HTMLElement>(`.nodio-group[data-table="${table}"][data-group="${group}"] ${cell}`)) ??
      this.body.querySelector<HTMLElement>(`[data-table="${table}"] ${cell}`)
    );
  }

  /** Ends a cell edit; `commit` writes a changed value, `move` then edits the next / previous cell. */
  private endCellEdit(commit: boolean, move: 1 | -1 | 0 = 0) {
    const edit = this.cell;
    if (!edit) return;
    this.cell = null;
    const value = edit.input.value;
    // The cell's place in its table, to find the neighbour after the edit.
    const unit = edit.td.closest<HTMLElement>(TABLE_UNIT);
    const cells = unit ? Array.from(unit.querySelectorAll<HTMLElement>("td[data-row][data-col]")).filter((x) => !x.closest("tr")?.hidden) : [];
    const at = cells.indexOf(edit.td);
    const next = move && at >= 0 ? cells[at + move] : undefined;
    const target = next
      ? { row: Number(next.dataset.row), col: Number(next.dataset.col), group: next.closest<HTMLElement>(".nodio-group[data-group]")?.dataset.group }
      : null;
    this.moving = true;
    edit.td.classList.remove("editing");
    edit.td.innerHTML = edit.saved;
    this.moving = false;
    if (commit && value !== edit.source) this.host.onEditCell(edit.line, edit.row, edit.col, edit.expected, value);
    if (target) {
      const td = this.cellAt(edit.table, target.row, target.col, target.group);
      if (td) this.startCellEdit(td);
    }
  }

  private fit(box: HTMLTextAreaElement) {
    box.style.height = "auto";
    box.style.height = `${box.scrollHeight}px`;
  }

  /** Closes the text box; `commit` sends the changed source as an edit of the block's lines. */
  private endEdit(commit: boolean) {
    const edit = this.editing;
    if (!edit) return;
    this.editing = null;
    const value = edit.box.value;
    edit.box.remove();
    if (edit.block) {
      edit.block.hidden = false;
      edit.block.classList.remove("nodio-edit-hidden");
    }
    this.anchors = null;
    const deferred = this.deferred;
    this.deferred = null;
    if (deferred) this.update(deferred.rendered, deferred.path);
    if (commit && value !== edit.source) {
      let lines = value === "" ? [] : value.split("\n");
      // New text at the end is a block of its own: a blank line after the text above it.
      if (!edit.block && lines.length > 0) {
        if (value.trim() === "") return;
        const above = edit.from > 0 ? this.host.sourceLines(edit.from - 1, edit.from)?.[0] : undefined;
        if (above !== undefined && above.trim() !== "") lines = ["", ...lines];
      }
      if (edit.crlf) lines = lines.map((l) => `${l}\r`);
      this.stale = true;
      this.host.onEditLines(edit.from, edit.to, edit.expected, lines);
    }
  }

  private keydown(e: KeyboardEvent) {
    const target = e.target as HTMLElement | null;
    if (!target || this.menu?.contains(target)) return;
    if ((e.key === "Enter" || e.key === " ") && target.matches?.("th[data-col]")) {
      const wrap = target.closest<HTMLElement>(".nodio-table[data-table]");
      if (wrap) {
        e.preventDefault();
        this.openColumnMenu(target, Number(wrap.dataset.table), Number(target.dataset.col));
      }
    }
  }

  private openLink(link: HTMLAnchorElement) {
    const note = link.dataset.note;
    if (note) {
      this.host.onOpenNote(note);
      return;
    }
    const href = link.dataset.href ?? link.getAttribute("href") ?? "";
    if (href.startsWith("#")) {
      const id = decodeURIComponent(href.slice(1));
      const dest = Array.from(this.body.querySelectorAll<HTMLElement>("[id]")).find((x) => x.id === id);
      dest?.scrollIntoView({ block: "start" });
    } else if (/^(https?:|mailto:)/i.test(href)) {
      this.host.onOpenUrl(href);
    }
  }

  private runTool(tool: HTMLElement) {
    const name = tool.dataset.tool;
    const wrap = tool.closest<HTMLElement>(".nodio-table-groups[data-table], .nodio-table[data-table]");
    const index = wrap ? Number(wrap.dataset.table) : NaN;
    const action = (a: TableAction) => this.host.onTableAction(index, a);
    switch (name) {
      case "edit-table": {
        // The whole table as Markdown, its directive included (SPEC §8.9).
        const info = this.last?.rendered.tables?.find((t) => t.index === index);
        if (wrap && info) this.startEdit(wrap, info.directive_line ?? info.start_line, info.end_line);
        break;
      }
      case "summary":
        action({ kind: "toggle_summary" });
        break;
      case "add-row": {
        // After the last data row (before summary rows); the first row of an empty table.
        const rows = wrap ? Array.from(wrap.querySelectorAll<HTMLElement>("tr:not(.summary) > td[data-row]"), (td) => Number(td.dataset.row)) : [];
        action({ kind: "insert_row", row: rows.length ? Math.max(...rows) + 1 : 0, below: false });
        break;
      }
      case "row-add":
      case "row-delete": {
        const row = Number(this.rowTools.dataset.row);
        this.hideRowTools();
        if (Number.isFinite(row)) action(name === "row-add" ? { kind: "insert_row", row, below: true } : { kind: "delete_row", row });
        break;
      }
      case "chart":
        action({ kind: "insert_chart" });
        break;
      case "csv":
        this.host.onCopyTable(index, "csv");
        break;
      case "wide":
        if (wrap) {
          const wide = !wrap.classList.contains("wide");
          this.setWide(wrap, wide);
          this.anchors = null;
          this.host.onWideTable(index, wide);
        }
        break;
      case "markdown":
        this.host.onCopyTable(index, "markdown");
        break;
      case "clear-filter":
        this.setView(index, (v) => (v.filter = null));
        break;
      case "clear-sort":
        this.setView(index, (v) => (v.sort = null));
        break;
      case "ungroup":
        this.host.onGroupTable(index, null);
        break;
      case "copy-png":
      case "save-png":
      case "copy-svg": {
        const block = tool.closest<HTMLElement>(".nodio-chart-block");
        if (block) void this.exportChart(block, name);
        break;
      }
      case "wide-chart": {
        const block = tool.closest<HTMLElement>(".nodio-chart-block");
        if (block) {
          const wide = !block.classList.contains("wide");
          this.setWide(block, wide);
          this.anchors = null;
          this.host.onWideChart(this.chartBlocks().indexOf(block), wide);
        }
        break;
      }
    }
  }

  // ───────────────────────────── charts ─────────────────────────────

  private hover(e: MouseEvent) {
    this.rowHover(e);
    const target = e.target instanceof Element ? e.target.closest("[data-tip]") : null;
    const inChart = target?.closest(".nodio-chart, .nodio-spark");
    if (!target || !inChart) {
      this.hideTip();
      return;
    }
    if (target !== this.tipTarget) {
      this.tipTarget?.classList.remove("is-hover");
      this.tipTarget = target;
      target.classList.add("is-hover");
      this.tip.textContent = target.getAttribute("data-tip") ?? "";
    }
    this.tip.hidden = false;
    const pad = 12;
    const w = this.tip.offsetWidth;
    const h = this.tip.offsetHeight;
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    let x = e.clientX + pad;
    let y = e.clientY + pad;
    if (x + w > vw - 4) x = e.clientX - pad - w;
    if (y + h > vh - 4) y = e.clientY - pad - h;
    this.tip.style.left = `${Math.max(4, x)}px`;
    this.tip.style.top = `${Math.max(4, y)}px`;
  }

  /** Shows the row tools beside the hovered data row, at the right end of its visible part. */
  private rowHover(e: MouseEvent) {
    const target = e.target instanceof Element ? e.target : null;
    if (!this.editable || !target || this.rowTools.contains(target)) return;
    const wrap = target.closest<HTMLElement>(TABLE_UNIT);
    if (!wrap || !this.body.contains(wrap)) {
      this.hideRowTools();
      return;
    }
    const tr = target.closest("tr");
    const td = tr?.querySelector<HTMLElement>(":scope > td[data-row]");
    // Outside a row but still in the table's block (the gap to the tools): keep them.
    if (!tr) return;
    if (!td || tr.classList.contains("summary")) {
      this.hideRowTools();
      return;
    }
    if (this.rowTools.parentElement !== wrap) wrap.append(this.rowTools);
    this.rowTools.dataset.row = td.dataset.row;
    this.rowTools.hidden = false;
    const box = wrap.getBoundingClientRect();
    const row = tr.getBoundingClientRect();
    const table = tr.closest("table")?.getBoundingClientRect() ?? row;
    const pane = this.container.getBoundingClientRect();
    const w = this.rowTools.offsetWidth;
    const right = Math.min(row.right, table.right) + 4;
    const left = Math.min(right, pane.right - w - 4) - box.left;
    this.rowTools.style.left = `${left}px`;
    this.rowTools.style.top = `${row.top - box.top + (row.height - this.rowTools.offsetHeight) / 2}px`;
  }

  private hideRowTools() {
    this.rowTools.hidden = true;
    this.rowTools.remove();
  }

  private hideTip() {
    this.tipTarget?.classList.remove("is-hover");
    this.tipTarget = null;
    this.tip.hidden = true;
  }

  private background(): string {
    const root = getComputedStyle(document.documentElement).getPropertyValue("--bg").trim();
    return root || getComputedStyle(this.container).backgroundColor || "#ffffff";
  }

  private async exportChart(block: HTMLElement, how: "copy-png" | "save-png" | "copy-svg") {
    const svg = block.querySelector<SVGSVGElement>("svg.nodio-chart") ?? block.querySelector<SVGSVGElement>("svg");
    if (!svg) return;
    try {
      const standalone = standaloneSvg(svg);
      if (how === "copy-svg") {
        await navigator.clipboard.writeText(standalone.text);
        this.host.notify("Chart copied as SVG");
        return;
      }
      const png = svgToPng(standalone, this.background());
      if (how === "copy-png") {
        // Safari wants the clipboard write started within the click: hand it the promise.
        await navigator.clipboard.write([new ClipboardItem({ "image/png": png })]);
        this.host.notify("Chart copied as PNG");
        return;
      }
      const url = URL.createObjectURL(await png);
      const a = el("a", "", { href: url, download: `${chartName(block)}.png` });
      document.body.append(a);
      a.click();
      a.remove();
      setTimeout(() => URL.revokeObjectURL(url), 10_000);
    } catch (e) {
      this.host.notify(`Couldn't export the chart: ${String(e)}`);
    }
  }

  // ───────────────────────────── column menu ─────────────────────────────

  private openColumnMenu(th: HTMLElement, index: number, col: number) {
    this.closeMenu();
    const view = this.views.get(index);
    const act = (a: TableAction) => () => this.host.onTableAction(index, a);
    const unit = this.tableWrap(index);
    const groupCol = unit && isGrouped(unit) ? Number(unit.dataset.groupCol) : null;
    const name = (th.textContent ?? "").trim() || `Column ${col + 1}`;
    // The header as the engine knows it (inline formatting stripped), to match on render.
    const info = this.last?.rendered.tables?.find((t) => t.index === index);
    const header = info?.headers[col] ?? name;
    const options = info?.options?.[col] ?? null;
    const root = (): MenuItem[] => [
      {
        label: "Calculate",
        submenu: () => CALCS.map(([func, label]) => ({ label, run: act({ kind: "calculate", column: col, func }) })),
      },
      {
        label: "Format",
        submenu: () => FORMATS.map(([pattern, label, detail]) => ({ label, detail, run: act({ kind: "format", column: col, pattern }) })),
      },
      options
        ? {
            label: "Dropdown",
            submenu: () => [
              { label: "Edit options…", run: () => this.showOptionsInput(index, col, options) },
              ...(options.length
                ? [
                    { label: "", separator: true },
                    ...options.map((o, i) => ({
                      label: o.name,
                      tag: optionTone(options, i),
                      submenu: () => [
                        { label: "Default", detail: "by position", swatch: `tag-${(i % 8) + 1}`, checked: !o.color, run: act({ kind: "option_color", column: col, option: o.name, color: null }) },
                        ...OPTION_COLORS.map((c) => ({
                          label: capitalize(c),
                          swatch: `tag-${c}`,
                          checked: o.color === c,
                          run: act({ kind: "option_color", column: col, option: o.name, color: c }),
                        })),
                      ],
                    })),
                    { label: "", separator: true },
                  ]
                : []),
              { label: "Remove dropdown", run: act({ kind: "column_options", column: col, options: null }) },
            ],
          }
        : { label: "Turn into dropdown", run: act({ kind: "column_options", column: col, options: [] }) },
      { label: "", separator: true },
      { label: "Sort ascending", run: () => this.setView(index, (v) => (v.sort = { col, desc: false })) },
      { label: "Sort descending", run: () => this.setView(index, (v) => (v.sort = { col, desc: true })) },
      ...(view?.sort ? [{ label: "Clear sort", run: () => this.setView(index, (v) => (v.sort = null)) }] : []),
      { label: "Filter…", run: () => this.showFilterInput(index, col) },
      ...(view?.filter ? [{ label: "Clear filter", run: () => this.setView(index, (v) => (v.filter = null)) }] : []),
      { label: "", separator: true },
      ...(groupCol === col ? [] : [{ label: `Group by ${name}`, run: () => this.host.onGroupTable(index, header) }]),
      ...(groupCol !== null ? [{ label: "Ungroup", run: () => this.host.onGroupTable(index, null) }] : []),
    ];
    const menu = el("div", "nodio-menu", { role: "menu" });
    this.menu = menu;
    this.container.append(menu);
    const rect = th.getBoundingClientRect();
    menu.style.left = `${Math.round(rect.left)}px`;
    menu.style.top = `${Math.round(rect.bottom + 4)}px`;
    this.renderMenu(root(), null, null);
    menu.addEventListener("keydown", (e) => this.menuKey(e));
    // Close on a click elsewhere (registered after this click finished).
    setTimeout(() => {
      if (this.menu === menu) document.addEventListener("mousedown", this.outside, true);
    });
  }

  private readonly outside = (e: Event) => {
    if (this.menu && !this.menu.contains(e.target as Node)) this.closeMenu();
  };

  /** Shows `items`; a submenu has a `title` and goes back to its parent level with `back`. */
  private renderMenu(items: MenuItem[], title: string | null, back: (() => void) | null) {
    const menu = this.menu;
    if (!menu) return;
    menu.replaceChildren();
    if (title !== null && back) {
      const header = el("button", "nodio-menu-item nodio-menu-back", { type: "button", role: "menuitem", "data-back": "" });
      header.innerHTML = icons.chevronLeft;
      header.append(document.createTextNode(title));
      header.addEventListener("click", back);
      menu.append(header);
    }
    for (const item of items) {
      if (item.separator) {
        menu.append(el("div", "nodio-menu-separator", { role: "separator" }));
        continue;
      }
      const b = el("button", "nodio-menu-item", { type: "button", role: "menuitem" });
      const label = el("span", "nodio-menu-label");
      if (item.tag) {
        const t = el("span", `nodio-tag ${item.tag}`);
        t.textContent = item.label;
        label.append(t);
      } else label.textContent = item.label;
      if (item.swatch) b.append(el("span", `nodio-swatch ${item.swatch}`));
      b.append(label);
      if (item.detail) {
        const d = el("span", "nodio-menu-detail");
        d.textContent = item.detail;
        b.append(d);
      }
      if (item.checked) {
        const check = el("span", "nodio-menu-check");
        check.innerHTML = icons.check;
        b.append(check);
      }
      if (item.submenu) {
        b.dataset.submenu = "";
        const chevron = el("span", "nodio-menu-chevron");
        chevron.innerHTML = icons.chevronRight;
        b.append(chevron);
        const sub = item.submenu;
        b.addEventListener("click", () => this.renderMenu(sub(), item.label, () => this.renderMenu(items, title, back)));
      } else {
        b.addEventListener("click", () => {
          this.closeMenu();
          item.run?.();
        });
      }
      menu.append(b);
    }
    menu.querySelector<HTMLElement>(title !== null ? ".nodio-menu-item:not([data-back])" : ".nodio-menu-item")?.focus();
  }

  private menuKey(e: KeyboardEvent) {
    const menu = this.menu;
    if (!menu) return;
    const items = Array.from(menu.querySelectorAll<HTMLElement>(".nodio-menu-item"));
    const i = items.indexOf(document.activeElement as HTMLElement);
    if (e.key === "Escape") {
      e.preventDefault();
      this.closeMenu();
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const n = items.length;
      if (n) items[(i + (e.key === "ArrowDown" ? 1 : n - 1) + (i < 0 && e.key === "ArrowUp" ? 1 : 0)) % n].focus();
    } else if (e.key === "ArrowRight" && i >= 0 && "submenu" in items[i].dataset) {
      e.preventDefault();
      items[i].click();
    } else if (e.key === "ArrowLeft") {
      const back = menu.querySelector<HTMLElement>("[data-back]");
      if (back) {
        e.preventDefault();
        back.click();
      }
    }
  }

  private showFilterInput(index: number, col: number) {
    const wrap = this.tableWrap(index);
    if (!wrap) return;
    const filter = this.views.get(index)?.filter;
    this.promptInput(wrap.querySelector(`th[data-col="${col}"]`) ?? wrap, {
      label: `Filter ${this.columnName(wrap, col)}`,
      placeholder: "Value or condition, e.g. >100",
      value: filter?.col === col ? filter.expr : "",
      submit: (text) => {
        const expr = text.trim();
        this.setView(index, (v) => (v.filter = expr ? { col, expr } : null));
      },
    });
  }

  /** The options of a dropdown column as an editable, comma-separated list. */
  private showOptionsInput(index: number, col: number, options: ColumnOption[]) {
    const wrap = this.tableWrap(index);
    if (!wrap) return;
    this.promptInput(wrap.querySelector(`th[data-col="${col}"]`) ?? wrap, {
      label: `Options of ${this.columnName(wrap, col)}`,
      placeholder: "Options, separated by commas (Done=green)",
      value: options.map((o) => (o.color ? `${o.name}=${o.color}` : o.name)).join(", "),
      submit: (text) => {
        const list = text
          .split(",")
          .map((o) => o.trim())
          .filter(Boolean);
        // Emptying the list makes it a plain column again.
        this.host.onTableAction(index, { kind: "column_options", column: col, options: list.length ? list : null });
      },
    });
  }

  /** A one-line text field in a popover under `anchor`; Enter submits, Esc / a click elsewhere cancels. */
  private promptInput(anchor: Element, opts: { label: string; placeholder: string; value: string; submit: (text: string) => void }) {
    this.closeMenu();
    const menu = el("div", "nodio-menu nodio-filter", { role: "dialog", "aria-label": opts.label });
    const form = el("form", "");
    const input = el("input", "nodio-filter-input", {
      type: "text",
      placeholder: opts.placeholder,
      "aria-label": opts.label,
      autocomplete: "off",
      autocapitalize: "off",
      autocorrect: "off",
      spellcheck: "false",
    });
    input.value = opts.value;
    form.append(input);
    menu.append(form);
    this.showPopover(menu, anchor);
    form.addEventListener("submit", (e) => {
      e.preventDefault();
      this.closeMenu();
      opts.submit(input.value);
    });
    input.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        e.preventDefault();
        this.closeMenu();
      }
    });
    input.focus();
  }

  /** Shows `menu` under `anchor` and closes it on a click elsewhere (registered after this click). */
  private showPopover(menu: HTMLElement, anchor: Element) {
    this.menu = menu;
    this.container.append(menu);
    const rect = anchor.getBoundingClientRect();
    menu.style.left = `${Math.round(rect.left)}px`;
    menu.style.top = `${Math.round(rect.bottom + 4)}px`;
    setTimeout(() => {
      if (this.menu === menu) document.addEventListener("mousedown", this.outside, true);
    });
  }

  /**
   * The dropdown of a dropdown cell (SPEC §8.6): its column's options as tags, filtered by what
   * is typed; Enter picks the first match or adds the typed text as a new option.
   */
  private openOptionMenu(td: HTMLElement) {
    if (this.editing) this.endEdit(true);
    if (this.cell) this.endCellEdit(true);
    const index = Number(td.closest<HTMLElement>("[data-table]")?.dataset.table);
    const row = Number(td.dataset.row);
    const column = Number(td.dataset.col);
    const options = this.last?.rendered.tables?.find((t) => t.index === index)?.options?.[column];
    if (![index, row, column].every(Number.isFinite) || !options) return;
    const current = (td.textContent ?? "").trim();
    const pick = (value: string) => {
      this.closeMenu();
      if (value === current) return;
      this.host.onTableAction(index, { kind: "select_option", row, column, value });
    };
    this.closeMenu();
    const menu = el("div", "nodio-menu nodio-options", { role: "dialog", "aria-label": `Choose ${this.columnName(td.closest(TABLE_UNIT) ?? td, column)}` });
    const input = el("input", "nodio-filter-input", {
      type: "text",
      placeholder: "Find or add an option",
      "aria-label": "Find or add an option",
      autocomplete: "off",
      autocapitalize: "off",
      autocorrect: "off",
      spellcheck: "false",
    });
    const list = el("div", "nodio-options-list", { role: "listbox" });
    menu.append(input, list);
    const tag = (value: string, tone: string) => {
      const t = el("span", `nodio-tag ${tone}`);
      t.textContent = value;
      return t;
    };
    const item = (label: Node[], run: () => void, selected = false) => {
      const b = el("button", "nodio-menu-item", { type: "button", role: "option", "aria-selected": String(selected) });
      const l = el("span", "nodio-menu-label");
      l.append(...label);
      b.append(l);
      if (selected) {
        const check = el("span", "nodio-menu-check");
        check.innerHTML = icons.check;
        b.append(check);
      }
      b.addEventListener("click", run);
      return b;
    };
    const render = () => {
      const q = input.value.trim().toLowerCase();
      const items: HTMLElement[] = [];
      options.forEach((o, i) => {
        if (!q || o.name.toLowerCase().includes(q)) items.push(item([tag(o.name, optionTone(options, i))], () => pick(o.name), o.name === current));
      });
      const typed = input.value.trim();
      if (typed && !options.some((o) => o.name.toLowerCase() === typed.toLowerCase())) {
        items.push(item([document.createTextNode("Add "), tag(typed, `tag-${(options.length % 8) + 1}`)], () => pick(typed)));
      }
      if (current && !q) {
        if (items.length) items.push(el("div", "nodio-menu-separator", { role: "separator" }));
        items.push(item([document.createTextNode("Clear")], () => pick("")));
      }
      if (!items.length) {
        const empty = el("div", "nodio-options-empty");
        empty.textContent = "Type to add an option";
        items.push(empty);
      }
      list.replaceChildren(...items);
    };
    input.addEventListener("input", render);
    input.addEventListener("keydown", (e) => {
      if (e.key !== "Enter" || e.isComposing) return;
      e.preventDefault();
      const typed = input.value.trim();
      const exact = options.find((o) => o.name.toLowerCase() === typed.toLowerCase());
      if (exact !== undefined) pick(exact.name);
      else if (typed) {
        const match = options.filter((o) => o.name.toLowerCase().includes(typed.toLowerCase()));
        pick(match.length === 1 ? match[0].name : typed);
      }
    });
    menu.addEventListener("keydown", (e) => this.menuKey(e));
    render();
    this.showPopover(menu, td);
    input.focus();
  }

  private closeMenu() {
    document.removeEventListener("mousedown", this.outside, true);
    this.menu?.remove();
    this.menu = null;
  }

  // ───────────────────────────── scroll sync ─────────────────────────────

  /** Source-line anchors: blocks' top offsets in the scroll content, lines and tops increasing. */
  private measure(): { line: number; top: number }[] {
    if (this.anchors) return this.anchors;
    const base = this.container.getBoundingClientRect().top - this.container.scrollTop;
    const raw = Array.from(this.body.querySelectorAll<HTMLElement>("[data-line]"))
      .filter((x) => !x.closest("[hidden]"))
      .map((x) => ({ line: Number(x.dataset.line), top: x.getBoundingClientRect().top - base }))
      .filter((a) => Number.isFinite(a.line));
    const out: { line: number; top: number }[] = [];
    for (const a of raw) {
      const prev = out[out.length - 1];
      if (!prev || (a.line > prev.line && a.top >= prev.top)) out.push(a);
    }
    this.anchors = out;
    return out;
  }

  private scrolled() {
    if (this.menu) this.closeMenu();
    this.hideTip();
    if (performance.now() < this.ignoreScrollUntil) return;
    if (this.scrollFrame) return;
    this.scrollFrame = requestAnimationFrame(() => {
      this.scrollFrame = 0;
      this.host.onScroll(this.topLine());
    });
  }

  /** Source line (fractional) at the top of the viewport. */
  private topLine(): number {
    const a = this.measure();
    if (a.length === 0) return 0;
    const y = this.container.scrollTop;
    let i = -1;
    while (i + 1 < a.length && a[i + 1].top <= y) i++;
    if (i < 0) return a[0].top > 0 ? (a[0].line * Math.max(0, y)) / a[0].top : a[0].line;
    const cur = a[i];
    const next = a[i + 1];
    if (!next || next.top <= cur.top) return cur.line;
    return cur.line + ((next.line - cur.line) * (y - cur.top)) / (next.top - cur.top);
  }

  scrollToLine(line: number): void {
    const a = this.measure();
    if (a.length === 0) return;
    let i = -1;
    while (i + 1 < a.length && a[i + 1].line <= line) i++;
    let top: number;
    if (i < 0) {
      top = a[0].line > 0 ? (a[0].top * Math.max(0, line)) / a[0].line : 0;
    } else {
      const cur = a[i];
      const next = a[i + 1];
      top = next && next.line > cur.line ? cur.top + ((next.top - cur.top) * (line - cur.line)) / (next.line - cur.line) : cur.top;
    }
    this.ignoreScrollUntil = performance.now() + SCROLL_IGNORE_MS;
    this.container.scrollTop = Math.max(0, top);
  }

  // ───────────────────────────── handle ─────────────────────────────

  reset(): void {
    this.views.clear();
    if (this.last) this.update(this.last.rendered, this.last.path);
  }

  setStrikeDone(strike: boolean): void {
    this.container.classList.toggle("strike-done", strike);
  }

  setClickableLinks(clickable: boolean): void {
    this.links = clickable;
    this.container.classList.toggle("links-off", !clickable);
  }

  setEditable(editable: boolean): void {
    this.editable = editable;
    this.container.classList.toggle("editable", editable);
    if (!editable) {
      this.hideRowTools();
      this.endEdit(true);
      this.endCellEdit(true);
    }
  }

  destroy(): void {
    this.endEdit(true);
    this.endCellEdit(true);
    this.closeMenu();
    cancelAnimationFrame(this.scrollFrame);
    for (const [t, type, fn, opts] of this.listeners) t.removeEventListener(type, fn, opts);
    this.listeners.length = 0;
    this.resize?.disconnect();
    this.body.remove();
    this.tail.remove();
    this.tip.remove();
    this.container.classList.remove("nodio-preview", "strike-done", "editable", "links-off");
  }
}

export const mountPreview: MountPreview = (container: HTMLElement, host: PreviewHost): PreviewHandle => new Preview(container, host);
