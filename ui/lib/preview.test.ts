import { describe, expect, it, vi } from "vitest";
import type { Rendered, TableInfo } from "./api";
import { compareCells, matchesFilter, mountPreview, parseLooseNumber } from "./preview";
import type { PreviewHost } from "./editor/types";

function makeHost(): PreviewHost {
  return {
    onToggleTask: vi.fn(),
    onTableAction: vi.fn(),
    onGroupTable: vi.fn(),
    isTableWide: vi.fn(() => false),
    onWideTable: vi.fn(),
    isChartWide: vi.fn(() => false),
    onWideChart: vi.fn(),
    onCopyTable: vi.fn(),
    onOpenNote: vi.fn(),
    onOpenUrl: vi.fn(),
    onRevealLine: vi.fn(),
    sourceLines: vi.fn(() => null),
    lineCount: vi.fn(() => null),
    onEditLines: vi.fn(),
    onEditCell: vi.fn(),
    onScroll: vi.fn(),
    notify: vi.fn(),
  };
}

const TABLE_HTML = `
<div class="nodio-table" data-table="0" data-line="4"><table>
<thead><tr><th data-col="0">Item</th><th data-col="1">Amount</th><th data-col="2">Paid</th></tr></thead>
<tbody>
<tr><td data-row="0" data-col="0">Coffee</td><td data-row="0" data-col="1" class="num">3.5</td><td data-row="0" data-col="2"><input type="checkbox" class="cell-box" data-table="0" data-row="0" data-col="2"></td></tr>
<tr><td data-row="1" data-col="0">Rent</td><td data-row="1" data-col="1" class="num">1,200</td><td data-row="1" data-col="2"></td></tr>
<tr><td data-row="2" data-col="0">Books</td><td data-row="2" data-col="1" class="num">25</td><td data-row="2" data-col="2"></td></tr>
<tr class="summary"><td data-col="0">Total</td><td data-col="1" class="num formula" title="=SUM([Amount])">1,228.5</td><td data-col="2"></td></tr>
</tbody></table></div>`;

const HTML = `
<h1 data-line="0">Title</h1>
<ul><li class="task" data-line="2"><input type="checkbox" class="task-box" data-line="2"> buy milk</li></ul>
${TABLE_HTML}
<p data-line="10"><a href="other.md" data-href="other.md" data-note="notes/other.md">other</a> <a href="https://example.com" data-href="https://example.com">web</a></p>
<div class="nodio-chart-block" data-line="12" data-chart="0"><svg class="nodio-chart" viewBox="0 0 100 50"><rect class="c1 fill" data-tip="Jan: 3" x="0" y="0" width="10" height="10"/></svg></div>`;

const tables: TableInfo[] = [
  { index: 0, id: "table1", start_line: 4, end_line: 9, directive_line: null, headers: ["Item", "Amount", "Paid"], kinds: ["text", "number", "text"], has_summary: true, options: [null, null, null] },
];

const rendered = (html = HTML, t = tables): Rendered => ({ html, title: "Title", headings: [], tables: t, words: 3, large: false, backlinks: [], links: [], tasks: [] });

function setup() {
  const container = document.createElement("div");
  document.body.append(container);
  const host = makeHost();
  const preview = mountPreview(container, host);
  preview.update(rendered(), "notes/a.md");
  return { container, host, preview };
}

const click = (el: Element, init: MouseEventInit = {}) => el.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, ...init }));
const items = (c: HTMLElement) => Array.from(c.querySelectorAll("tbody tr:not(.summary)"), (tr) => tr.querySelector("td")!.textContent);
const visibleItems = (c: HTMLElement) =>
  Array.from(c.querySelectorAll<HTMLTableRowElement>("tbody tr:not(.summary)"))
    .filter((tr) => !tr.hidden)
    .map((tr) => tr.querySelector("td")!.textContent);
const menuItem = (c: HTMLElement, label: string) =>
  Array.from(c.querySelectorAll<HTMLButtonElement>(".nodio-menu-item")).find((b) => b.textContent?.includes(label))!;

describe("helpers", () => {
  it("parses loose numbers", () => {
    expect(parseLooseNumber("1,200")).toBe(1200);
    expect(parseLooseNumber("1.234,5")).toBe(1234.5);
    expect(parseLooseNumber("$12.00")).toBe(12);
    expect(parseLooseNumber("-$3")).toBe(-3);
    expect(parseLooseNumber("42%")).toBe(42);
    expect(parseLooseNumber("1,5")).toBe(1.5);
    expect(parseLooseNumber("abc")).toBeNull();
    expect(parseLooseNumber("2024-01-05")).toBeNull();
  });
  it("compares numerically when both are numbers, empty last", () => {
    expect(compareCells("9", "10")).toBeLessThan(0);
    expect(compareCells("b", "a")).toBeGreaterThan(0);
    expect(compareCells("", "a")).toBeGreaterThan(0);
  });
  it("matches filters", () => {
    expect(matchesFilter("150", ">100")).toBe(true);
    expect(matchesFilter("50", ">100")).toBe(false);
    expect(matchesFilter("Food", "= food")).toBe(true);
    expect(matchesFilter("Food", "!=food")).toBe(false);
    expect(matchesFilter("Seafood", "food")).toBe(true);
    expect(matchesFilter("x", "")).toBe(true);
  });
});

describe("preview delegation", () => {
  it("renders into .markdown-body and adds toolbars", () => {
    const { container } = setup();
    expect(container.querySelector(".markdown-body h1")?.textContent).toBe("Title");
    expect(container.querySelectorAll(".nodio-table-tools button")).toHaveLength(7);
    expect(container.querySelectorAll(".nodio-chart-tools button")).toHaveLength(4);
  });

  it("lists backlinks below the content; a click opens the note, never edits", () => {
    const { container, host, preview } = setup();
    expect(container.querySelector(".nodio-backlinks")).toBeNull();
    preview.setEditable(true);
    preview.update(
      {
        ...rendered(),
        backlinks: [
          { path: "Home.md", title: "Home", line: 3, context: "- [ ] see [the plan](notes/a.md) **today**" },
          { path: "x/Log.md", title: "Log", line: 0, context: "[a](../notes/a.md)" },
        ],
      },
      "notes/a.md",
    );
    const section = container.querySelector(".markdown-body > .nodio-backlinks:last-child")!;
    expect(section.querySelector(".nodio-backlinks-title")?.textContent).toBe("Linked from 2 notes");
    const links = Array.from(section.querySelectorAll<HTMLElement>("[data-backlink]"));
    expect(links.map((a) => [a.dataset.backlink, a.querySelector(".nodio-backlink-context")?.textContent])).toEqual([
      ["Home.md", "see the plan today"],
      ["x/Log.md", "a"],
    ]);
    click(links[1]);
    expect(host.onOpenNote).toHaveBeenCalledWith("x/Log.md");
    click(section.querySelector(".nodio-backlinks-title")!);
    expect(container.querySelector(".nodio-block-edit")).toBeNull();
  });

  it("task checkbox click toggles via the host", () => {
    const { container, host } = setup();
    click(container.querySelector(".task-box")!);
    expect(host.onToggleTask).toHaveBeenCalledWith(2);
  });

  it("cell checkbox click → toggle_cell", () => {
    const { container, host } = setup();
    click(container.querySelector(".cell-box")!);
    expect(host.onTableAction).toHaveBeenCalledWith(0, { kind: "toggle_cell", row: 0, column: 2 });
  });

  it("opens notes and URLs", () => {
    const { container, host } = setup();
    const [note, web] = container.querySelectorAll("a");
    click(note);
    click(web);
    expect(host.onOpenNote).toHaveBeenCalledWith("notes/other.md");
    expect(host.onOpenUrl).toHaveBeenCalledWith("https://example.com");
  });

  it("leaves links inert when clickable links are off, and back on", () => {
    const { container, host, preview } = setup();
    preview.setClickableLinks(false);
    const [note, web] = container.querySelectorAll("a");
    const ev = new MouseEvent("click", { bubbles: true, cancelable: true });
    web.dispatchEvent(ev);
    click(note);
    expect(ev.defaultPrevented).toBe(true); // never navigates the web view
    expect(host.onOpenUrl).not.toHaveBeenCalled();
    expect(host.onOpenNote).not.toHaveBeenCalled();
    expect(container.classList.contains("links-off")).toBe(true);
    preview.setClickableLinks(true);
    click(web);
    expect(host.onOpenUrl).toHaveBeenCalledWith("https://example.com");
  });

  it("⌥-click reveals the source line", () => {
    const { container, host } = setup();
    click(container.querySelector("h1")!, { altKey: true });
    expect(host.onRevealLine).toHaveBeenCalledWith(0);
    click(container.querySelector(".task-box")!, { altKey: true });
    expect(host.onRevealLine).toHaveBeenLastCalledWith(2);
    expect(host.onToggleTask).not.toHaveBeenCalled();
  });

  it("toolbar buttons", () => {
    const { container, host } = setup();
    click(container.querySelector('[data-tool="summary"]')!);
    click(container.querySelector('[data-tool="chart"]')!);
    click(container.querySelector('[data-tool="csv"]')!);
    click(container.querySelector('[data-tool="markdown"]')!);
    expect(host.onTableAction).toHaveBeenCalledWith(0, { kind: "toggle_summary" });
    expect(host.onTableAction).toHaveBeenCalledWith(0, { kind: "insert_chart" });
    expect(host.onCopyTable).toHaveBeenCalledWith(0, "csv");
    expect(host.onCopyTable).toHaveBeenCalledWith(0, "markdown");
  });

  it("Add row inserts after the last data row, before the summary", () => {
    const { container, host } = setup();
    click(container.querySelector('[data-tool="add-row"]')!);
    expect(host.onTableAction).toHaveBeenCalledWith(0, { kind: "insert_row", row: 3, below: false });
  });

  it("row tools insert below / delete the hovered data row (editing in the preview on)", () => {
    const { container, host, preview } = setup();
    const hover = (target: Element) => target.dispatchEvent(new MouseEvent("mousemove", { bubbles: true }));
    const tools = () => container.querySelector<HTMLElement>(".nodio-row-tools");
    hover(container.querySelector('td[data-row="1"]')!);
    expect(tools()).toBeNull();

    preview.setEditable(true);
    hover(container.querySelector('td[data-row="1"]')!);
    expect(tools()?.hidden).toBe(false);
    click(tools()!.querySelector('[data-tool="row-add"]')!);
    expect(host.onTableAction).toHaveBeenLastCalledWith(0, { kind: "insert_row", row: 1, below: true });
    expect(tools()).toBeNull();

    hover(container.querySelector('td[data-row="2"]')!);
    click(tools()!.querySelector('[data-tool="row-delete"]')!);
    expect(host.onTableAction).toHaveBeenLastCalledWith(0, { kind: "delete_row", row: 2 });

    // Not on the header or summary rows.
    hover(container.querySelector('tr.summary td')!);
    expect(tools()).toBeNull();
    hover(container.querySelector("th")!);
    expect(tools()).toBeNull();
  });

  it("column menu: calculate and format go to the host", () => {
    const { container, host } = setup();
    click(container.querySelector('th[data-col="1"]')!);
    click(menuItem(container, "Calculate"));
    click(menuItem(container, "Average"));
    expect(host.onTableAction).toHaveBeenCalledWith(0, { kind: "calculate", column: 1, func: "avg" });
    click(container.querySelector('th[data-col="1"]')!);
    click(menuItem(container, "Format"));
    click(menuItem(container, "Percent"));
    expect(host.onTableAction).toHaveBeenCalledWith(0, { kind: "format", column: 1, pattern: "0%" });
    click(container.querySelector('th[data-col="1"]')!);
    click(menuItem(container, "Format"));
    click(menuItem(container, "Automatic"));
    expect(host.onTableAction).toHaveBeenLastCalledWith(0, { kind: "format", column: 1, pattern: null });
  });

  it("view-only sort reorders data rows, keeps the summary last, survives update", () => {
    const { container, preview, host } = setup();
    click(container.querySelector('th[data-col="1"]')!);
    click(menuItem(container, "Sort descending"));
    expect(items(container)).toEqual(["Rent", "Books", "Coffee"]);
    expect(container.querySelector("tbody tr:last-child")?.classList.contains("summary")).toBe(true);
    expect(container.querySelector('th[data-col="1"]')?.classList.contains("sorted-desc")).toBe(true);
    expect(host.onTableAction).not.toHaveBeenCalled();

    preview.update(rendered(), "notes/a.md");
    expect(items(container)).toEqual(["Rent", "Books", "Coffee"]);

    // Different headers: the state is dropped.
    const renamed = HTML.replace(">Amount<", ">Cost<");
    preview.update(rendered(renamed, [{ ...tables[0], headers: ["Item", "Cost", "Paid"] }]), "notes/a.md");
    expect(items(container)).toEqual(["Coffee", "Rent", "Books"]);
  });

  it("view-only filter hides rows, shows a chip, clears", () => {
    const { container, preview } = setup();
    click(container.querySelector('th[data-col="1"]')!);
    click(menuItem(container, "Filter"));
    const input = container.querySelector<HTMLInputElement>(".nodio-filter-input")!;
    input.value = ">10";
    input.form!.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    expect(visibleItems(container)).toEqual(["Rent", "Books"]);
    expect(container.querySelector(".nodio-chip")?.textContent).toContain("Amount: >10");

    preview.update(rendered(), "notes/a.md");
    expect(visibleItems(container)).toEqual(["Rent", "Books"]);

    click(container.querySelector('[data-tool="clear-filter"]')!);
    expect(visibleItems(container)).toEqual(["Coffee", "Rent", "Books"]);
    expect(container.querySelector(".nodio-chip")).toBeNull();
  });

  it("reset clears view-only state", () => {
    const { container, preview } = setup();
    click(container.querySelector('th[data-col="0"]')!);
    click(menuItem(container, "Sort ascending"));
    expect(items(container)).toEqual(["Books", "Coffee", "Rent"]);
    preview.reset();
    expect(items(container)).toEqual(["Coffee", "Rent", "Books"]);
  });

  it("chart tooltip follows [data-tip] marks", () => {
    const { container } = setup();
    const mark = container.querySelector("[data-tip]")!;
    mark.dispatchEvent(new MouseEvent("mousemove", { bubbles: true, clientX: 10, clientY: 10 }));
    const tip = container.querySelector<HTMLElement>(".nodio-chart-tip")!;
    expect(tip.hidden).toBe(false);
    expect(tip.textContent).toBe("Jan: 3");
    container.dispatchEvent(new MouseEvent("mouseleave"));
    expect(tip.hidden).toBe(true);
  });

  it("strike-done class and destroy", () => {
    const { container, preview } = setup();
    preview.setStrikeDone(true);
    expect(container.classList.contains("strike-done")).toBe(true);
    preview.destroy();
    expect(container.querySelector(".markdown-body")).toBeNull();
  });
});

describe("editing in the preview", () => {
  const SOURCE = ["# Title", "", "Some **bold** text", "", "- a", "- b"];
  const HTML_EDIT = `<h1 data-line="0" data-end="1">Title</h1>
<p data-line="2" data-end="3">Some <strong>bold</strong> text <a href="https://example.com" data-href="https://example.com">web</a></p>
<ul><li data-line="4" data-end="5">a</li><li data-line="5" data-end="6">b</li></ul>`;

  function setupEdit(editable = true) {
    const container = document.createElement("div");
    document.body.append(container);
    const host = { ...makeHost(), sourceLines: vi.fn((from: number, to: number) => SOURCE.slice(from, to)), onEditLines: vi.fn() };
    const preview = mountPreview(container, host);
    preview.update(rendered(HTML_EDIT, []), "notes/a.md");
    preview.setEditable(editable);
    return { container, host, preview };
  }

  it("does nothing on click when turned off", () => {
    const { container, host } = setupEdit(false);
    click(container.querySelector("p")!);
    expect(container.querySelector("textarea")).toBeNull();
    expect(host.sourceLines).not.toHaveBeenCalled();
  });

  it("opens a block's Markdown source and sends the changed lines on ⌘Enter", () => {
    const { container, host } = setupEdit();
    const p = container.querySelector("p")!;
    click(p);
    const box = container.querySelector<HTMLTextAreaElement>("textarea.nodio-block-edit")!;
    expect(box.value).toBe("Some **bold** text");
    expect(p.hidden).toBe(true);
    box.value = "Some **bold** text\nand more";
    box.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", metaKey: true, bubbles: true }));
    expect(host.onEditLines).toHaveBeenCalledWith(2, 3, ["Some **bold** text"], ["Some **bold** text", "and more"]);
    expect(container.querySelector("textarea")).toBeNull();
    expect(p.hidden).toBe(false);
  });

  it("cancels with Escape and sends nothing when unchanged", () => {
    const { container, host } = setupEdit();
    click(container.querySelector("h1")!);
    const box = container.querySelector<HTMLTextAreaElement>("textarea")!;
    expect(box.value).toBe("# Title");
    box.value = "# Changed";
    box.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    expect(host.onEditLines).not.toHaveBeenCalled();
    click(container.querySelectorAll("li")[1]);
    container.querySelector<HTMLTextAreaElement>("textarea")!.blur();
    expect(host.onEditLines).not.toHaveBeenCalled();
  });

  it("edits the block on a link click when clickable links are off", () => {
    const { container, host, preview } = setupEdit();
    preview.setClickableLinks(false);
    click(container.querySelector("a")!);
    expect(host.onOpenUrl).not.toHaveBeenCalled();
    expect(container.querySelector("textarea")).not.toBeNull();
  });

  it("keeps links clickable and waits for the next render after an edit", () => {
    const { container, host, preview } = setupEdit();
    click(container.querySelector("a")!);
    expect(host.onOpenUrl).toHaveBeenCalled();
    expect(container.querySelector("textarea")).toBeNull();
    click(container.querySelectorAll("li")[0]);
    const box = container.querySelector<HTMLTextAreaElement>("textarea")!;
    box.value = "- a\n- new";
    box.blur();
    expect(host.onEditLines).toHaveBeenCalledWith(4, 5, ["- a"], ["- a", "- new"]);
    // Line numbers in the DOM are stale until the edit is rendered.
    click(container.querySelectorAll("li")[1]);
    expect(container.querySelector("textarea")).toBeNull();
    preview.update(rendered(HTML_EDIT, []), "notes/a.md");
    click(container.querySelectorAll("li")[1]);
    expect(container.querySelector("textarea")).not.toBeNull();
  });
});

describe("editing everything in the preview", () => {
  const SOURCE = ["Intro", "", "---", "", "```chart", "values: 1, 2", "```", "", "<!-- nodio:table id=t -->", "| A | B |", "|---|---|", "| x | 1 |", ""];
  const HTML_ALL = `<p data-line="0" data-end="1">Intro</p>
<hr data-line="2" data-end="3">
<div class="nodio-chart-block" data-line="4" data-end="7" data-chart="0"><svg class="nodio-chart" viewBox="0 0 100 50"><rect class="c1 fill" data-tip="A: 1" x="0" y="0" width="10" height="10"/></svg></div>
<div class="nodio-table" data-table="0" data-line="9"><table><thead><tr><th data-col="0">A</th><th data-col="1">B</th></tr></thead><tbody><tr data-line="11"><td data-row="0" data-col="0">x</td><td data-row="0" data-col="1">1</td></tr></tbody></table></div>`;
  const allTables: TableInfo[] = [
    { index: 0, id: "t", start_line: 9, end_line: 12, directive_line: 8, headers: ["A", "B"], kinds: ["text", "number"], has_summary: false, options: [null, null] },
  ];

  function setupAll(source = SOURCE, html = HTML_ALL) {
    const container = document.createElement("div");
    document.body.append(container);
    const host = {
      ...makeHost(),
      sourceLines: vi.fn((from: number, to: number) => (to <= source.length ? source.slice(from, to) : null)),
      lineCount: vi.fn(() => source.length),
      onEditLines: vi.fn(),
    };
    const preview = mountPreview(container, host);
    preview.update(rendered(html, allTables), "notes/a.md");
    preview.setEditable(true);
    return { container, host, preview };
  }
  const box = (c: HTMLElement) => c.querySelector<HTMLTextAreaElement>("textarea.nodio-block-edit");

  it("edits a chart's fence and a rule", () => {
    const { container, host, preview } = setupAll();
    click(container.querySelector("svg.nodio-chart rect")!);
    expect(box(container)!.value).toBe("```chart\nvalues: 1, 2\n```");
    box(container)!.value = "```chart\nvalues: 3, 4\n```";
    box(container)!.blur();
    expect(host.onEditLines).toHaveBeenCalledWith(4, 7, ["```chart", "values: 1, 2", "```"], ["```chart", "values: 3, 4", "```"]);
    preview.update(rendered(HTML_ALL, allTables), "notes/a.md");
    click(container.querySelector("hr")!);
    expect(box(container)!.value).toBe("---");
  });

  it("edits a whole table, directive included, from its toolbar", () => {
    const { container, host } = setupAll();
    const wrap = container.querySelector<HTMLElement>(".nodio-table")!;
    click(wrap.querySelector('[data-tool="edit-table"]')!);
    expect(box(container)!.value).toBe("<!-- nodio:table id=t -->\n| A | B |\n|---|---|\n| x | 1 |");
    expect(wrap.classList.contains("nodio-edit-hidden")).toBe(true);
    box(container)!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    expect(wrap.classList.contains("nodio-edit-hidden")).toBe(false);
    expect(host.onEditLines).not.toHaveBeenCalled();
  });

  it("adds text at the end of the note as a block of its own", () => {
    const { container, host } = setupAll(["Intro", "last line", ""], `<p data-line="0" data-end="2">Intro\nlast line</p>`);
    click(container.querySelector(".nodio-append")!);
    const b = box(container)!;
    expect(b.value).toBe("");
    b.value = "New paragraph";
    b.blur();
    expect(host.onEditLines).toHaveBeenCalledWith(2, 2, [], ["", "New paragraph"]);
  });

  it("writes into an empty note, and nothing for an empty box", () => {
    const { container, host } = setupAll([""], "");
    expect(container.querySelector(".nodio-append")!.classList.contains("empty")).toBe(true);
    click(container.querySelector(".nodio-append")!);
    box(container)!.blur();
    expect(host.onEditLines).not.toHaveBeenCalled();
    click(container.querySelector(".nodio-append")!);
    box(container)!.value = "# Hello";
    box(container)!.blur();
    expect(host.onEditLines).toHaveBeenCalledWith(0, 0, [], ["# Hello"]);
  });

  it("does nothing at the end of the note when turned off", () => {
    const { container, host, preview } = setupAll();
    preview.setEditable(false);
    click(container.querySelector(".nodio-append")!);
    click(container.querySelector("svg.nodio-chart rect")!);
    expect(box(container)).toBeNull();
    expect(host.sourceLines).not.toHaveBeenCalled();
  });
});

describe("editing table cells in the preview", () => {
  const SOURCE = ["| Item | Amount |", "|---|--:|", "| Coffee | 3.5 |", "| Rent | 1200 |", "| Total | =SUM([Amount]) |"];
  const HTML_TABLE = `<div class="nodio-table" data-table="0" data-line="0"><table>
<thead><tr><th data-col="0">Item</th><th data-col="1">Amount</th></tr></thead>
<tbody>
<tr data-line="2"><td data-row="0" data-col="0">Coffee</td><td data-row="0" data-col="1" class="num">3.5</td></tr>
<tr data-line="3"><td data-row="1" data-col="0">Rent</td><td data-row="1" data-col="1" class="num">1,200</td></tr>
<tr class="summary" data-line="4"><td data-row="2" data-col="0">Total</td><td data-row="2" data-col="1" class="num formula" title="=SUM([Amount])">1,203.5</td></tr>
</tbody></table></div>`;

  function setupCells(editable = true) {
    const container = document.createElement("div");
    document.body.append(container);
    const host = { ...makeHost(), sourceLines: vi.fn((from: number, to: number) => SOURCE.slice(from, to)), onEditCell: vi.fn() };
    const preview = mountPreview(container, host);
    preview.update(rendered(HTML_TABLE, []), "notes/a.md");
    preview.setEditable(editable);
    return { container, host, preview };
  }
  const td = (c: HTMLElement, row: number, col: number) => c.querySelector<HTMLElement>(`td[data-row="${row}"][data-col="${col}"]`)!;
  const key = (el: Element, k: string, init: KeyboardEventInit = {}) => el.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true, ...init }));

  it("leaves cells alone with editing in the preview turned off", () => {
    const { container, host } = setupCells(false);
    click(td(container, 0, 0));
    expect(container.querySelector("input.nodio-cell-edit")).toBeNull();
    expect(host.sourceLines).not.toHaveBeenCalled();
  });

  it("edits cells of a grouped table and keeps a group's summary cell across a re-render", () => {
    const group = (g: number, rows: string) =>
      `<div class="nodio-table nodio-group" data-table="0" data-group="${g}"><table><thead><tr><th data-col="0">Item</th><th data-col="1">Amount</th></tr></thead><tbody>${rows}` +
      `<tr class="summary" data-line="4"><td data-row="2" data-col="0">Total</td><td data-row="2" data-col="1" class="num formula">${g}</td></tr></tbody></table></div>`;
    const grouped = `<div class="nodio-table-groups" data-table="0" data-line="0" data-group-col="0">${group(0, '<tr data-line="2"><td data-row="0" data-col="0">Coffee</td><td data-row="0" data-col="1">3.5</td></tr>')}${group(1, '<tr data-line="3"><td data-row="1" data-col="0">Rent</td><td data-row="1" data-col="1">1,200</td></tr>')}</div>`;
    const { container, host, preview } = setupCells();
    preview.update(rendered(grouped, []), "notes/a.md");
    const summary = () => container.querySelector<HTMLElement>('[data-group="1"] td[data-row="2"][data-col="1"]')!;
    click(summary());
    const input = container.querySelector<HTMLInputElement>("input.nodio-cell-edit")!;
    expect(input.value).toBe("=SUM([Amount])");
    preview.update(rendered(grouped, []), "notes/a.md");
    expect(input.closest("td")).toBe(summary());
    input.value = "=MAX([Amount])";
    key(input, "Enter");
    expect(host.onEditCell).toHaveBeenCalledWith(4, 2, 1, "| Total | =SUM([Amount]) |", "=MAX([Amount])");
  });

  it("edits a cell's source, formulas included, and writes it on Enter", () => {
    const { container, host } = setupCells();
    click(td(container, 2, 1));
    const input = container.querySelector<HTMLInputElement>("input.nodio-cell-edit")!;
    expect(input.value).toBe("=SUM([Amount])");
    input.value = "=AVERAGE([Amount])";
    key(input, "Enter");
    expect(host.onEditCell).toHaveBeenCalledWith(4, 2, 1, "| Total | =SUM([Amount]) |", "=AVERAGE([Amount])");
    expect(container.querySelector("input.nodio-cell-edit")).toBeNull();
    expect(td(container, 2, 1).textContent).toBe("1,203.5");
  });

  it("cancels with Escape and moves to the next cell with Tab", () => {
    const { container, host } = setupCells();
    click(td(container, 0, 0));
    let input = container.querySelector<HTMLInputElement>("input.nodio-cell-edit")!;
    input.value = "Tea";
    key(input, "Escape");
    expect(host.onEditCell).not.toHaveBeenCalled();
    expect(td(container, 0, 0).textContent).toBe("Coffee");

    click(td(container, 0, 1));
    input = container.querySelector<HTMLInputElement>("input.nodio-cell-edit")!;
    input.value = "4";
    key(input, "Tab");
    expect(host.onEditCell).toHaveBeenCalledWith(2, 0, 1, "| Coffee | 3.5 |", "4");
    input = container.querySelector<HTMLInputElement>("input.nodio-cell-edit")!;
    expect(input.closest("td")).toBe(td(container, 1, 0));
    expect(input.value).toBe("Rent");
    key(input, "Tab", { shiftKey: true });
    expect(container.querySelector("input.nodio-cell-edit")!.closest("td")).toBe(td(container, 0, 1));
  });

  it("keeps the cell being edited across a re-render", () => {
    const { container, preview } = setupCells();
    click(td(container, 1, 0));
    const input = container.querySelector<HTMLInputElement>("input.nodio-cell-edit")!;
    input.value = "Rent!";
    preview.update(rendered(HTML_TABLE, []), "notes/a.md");
    const again = container.querySelector<HTMLInputElement>("input.nodio-cell-edit")!;
    expect(again).toBe(input);
    expect(again.closest("td")).toBe(td(container, 1, 0));
    expect(again.value).toBe("Rent!");
  });
});

describe("full-width tables", () => {
  it("toggles a table to the full width and back, and restores it on render", () => {
    const container = document.createElement("div");
    document.body.append(container);
    let wide = false;
    const host = { ...makeHost(), isTableWide: vi.fn(() => wide), onWideTable: vi.fn((_t: number, w: boolean) => (wide = w)) };
    const preview = mountPreview(container, host);
    preview.update(rendered(), "notes/a.md");
    const wrap = () => container.querySelector<HTMLElement>(".nodio-table")!;
    const button = () => wrap().querySelector<HTMLElement>('[data-tool="wide"]')!;
    expect(wrap().classList.contains("wide")).toBe(false);
    expect(button().getAttribute("aria-label")).toBe("Full width");
    click(button());
    expect(host.onWideTable).toHaveBeenCalledWith(0, true);
    expect(wrap().classList.contains("wide")).toBe(true);
    expect(button().getAttribute("aria-label")).toBe("Narrow table");
    preview.update(rendered(), "notes/a.md");
    expect(wrap().classList.contains("wide")).toBe(true);
    click(button());
    expect(host.onWideTable).toHaveBeenLastCalledWith(0, false);
    expect(wrap().classList.contains("wide")).toBe(false);
  });
});

describe("full-width charts", () => {
  it("toggles a chart to the full width and back, and restores it on render", () => {
    const container = document.createElement("div");
    document.body.append(container);
    let wide = false;
    const host = { ...makeHost(), isChartWide: vi.fn(() => wide), onWideChart: vi.fn((_c: number, w: boolean) => (wide = w)) };
    const preview = mountPreview(container, host);
    preview.update(rendered(), "notes/a.md");
    const block = () => container.querySelector<HTMLElement>(".nodio-chart-block")!;
    const button = () => block().querySelector<HTMLElement>('[data-tool="wide-chart"]')!;
    expect(block().classList.contains("wide")).toBe(false);
    expect(button().getAttribute("aria-label")).toBe("Full width");
    click(button());
    expect(host.onWideChart).toHaveBeenCalledWith(0, true);
    expect(block().classList.contains("wide")).toBe(true);
    expect(button().getAttribute("aria-label")).toBe("Narrow chart");
    preview.update(rendered(), "notes/a.md");
    expect(block().classList.contains("wide")).toBe(true);
    click(button());
    expect(host.onWideChart).toHaveBeenLastCalledWith(0, false);
    expect(block().classList.contains("wide")).toBe(false);
  });
});

describe("dropdown columns", () => {
  const SELECT_HTML = `
<div class="nodio-table" data-table="0" data-line="1"><table>
<thead><tr><th data-col="0">Task</th><th data-col="1">Status</th></tr></thead>
<tbody>
<tr data-line="3"><td data-row="0" data-col="0">a</td><td class="select" data-row="0" data-col="1"><span class="nodio-tag tag-2">Doing</span></td></tr>
<tr data-line="4"><td data-row="1" data-col="0">b</td><td class="select" data-row="1" data-col="1"></td></tr>
</tbody></table></div>`;
  const selectTables: TableInfo[] = [
    { index: 0, id: "table1", start_line: 1, end_line: 5, directive_line: 0, headers: ["Task", "Status"], kinds: ["text", "text"], has_summary: false, options: [null, [{ name: "Todo", color: null }, { name: "Doing", color: null }, { name: "Done", color: "green" }]] },
  ];

  function mount() {
    const container = document.createElement("div");
    document.body.append(container);
    const host = makeHost();
    const preview = mountPreview(container, host);
    preview.update(rendered(SELECT_HTML, selectTables), "notes/a.md");
    preview.setEditable(true);
    const cell = (row: number) => container.querySelector<HTMLElement>(`td[data-row="${row}"][data-col="1"]`)!;
    const labels = () => Array.from(container.querySelectorAll(".nodio-options .nodio-menu-item"), (b) => (b.textContent ?? "").trim());
    return { container, host, preview, cell, labels };
  }

  it("lists the options, marks the current one and picks another", () => {
    const { container, host, cell, labels } = mount();
    click(cell(0));
    expect(labels()).toEqual(["Todo", "Doing", "Done", "Clear"]);
    expect(container.querySelector('.nodio-options [aria-selected="true"]')?.textContent).toBe("Doing");
    click(container.querySelectorAll<HTMLElement>(".nodio-options .nodio-menu-item")[2]);
    expect(host.onTableAction).toHaveBeenCalledWith(0, { kind: "select_option", row: 0, column: 1, value: "Done" });
    expect(container.querySelector(".nodio-options")).toBeNull();
  });

  it("filters by what is typed and adds a new option on Enter", () => {
    const { container, host, cell, labels } = mount();
    click(cell(1));
    expect(labels()).toEqual(["Todo", "Doing", "Done"]);
    const input = container.querySelector<HTMLInputElement>(".nodio-options input")!;
    input.value = "do";
    input.dispatchEvent(new Event("input"));
    expect(labels()).toEqual(["Todo", "Doing", "Done", "Add do"]);
    input.value = "Blocked";
    input.dispatchEvent(new Event("input"));
    expect(labels()).toEqual(["Add Blocked"]);
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    expect(host.onTableAction).toHaveBeenCalledWith(0, { kind: "select_option", row: 1, column: 1, value: "Blocked" });
  });

  it("offers to turn a column into a dropdown and to edit its options", () => {
    const { container, host } = mount();
    click(container.querySelector('th[data-col="0"]')!);
    const menuItem = (text: string) => Array.from(container.querySelectorAll<HTMLElement>(".nodio-menu-item")).find((b) => b.textContent?.trim() === text)!;
    click(menuItem("Turn into dropdown"));
    expect(host.onTableAction).toHaveBeenCalledWith(0, { kind: "column_options", column: 0, options: [] });
    click(container.querySelector('th[data-col="1"]')!);
    click(menuItem("Dropdown"));
    click(menuItem("Edit options…"));
    const input = container.querySelector<HTMLInputElement>(".nodio-filter input")!;
    expect(input.value).toBe("Todo, Doing, Done=green");
    input.value = "Todo, Done=green, ";
    input.form!.dispatchEvent(new Event("submit", { cancelable: true }));
    expect(host.onTableAction).toHaveBeenLastCalledWith(0, { kind: "column_options", column: 1, options: ["Todo", "Done=green"] });
  });

  it("shows option colors and sets one from the column menu", () => {
    const { container, host, cell } = mount();
    click(cell(1));
    const tones = Array.from(container.querySelectorAll(".nodio-options .nodio-tag"), (t) => t.className);
    expect(tones).toEqual(["nodio-tag tag-1", "nodio-tag tag-2", "nodio-tag tag-green"]);
    const menuItem = (text: string) => Array.from(container.querySelectorAll<HTMLElement>(".nodio-menu-item")).find((b) => b.textContent?.trim() === text)!;
    click(container.querySelector('th[data-col="1"]')!);
    click(menuItem("Dropdown"));
    click(menuItem("Done"));
    expect(container.querySelector(".nodio-menu-item .nodio-swatch.tag-green")?.closest("button")?.querySelector(".nodio-menu-check")).not.toBeNull();
    click(menuItem("Red"));
    expect(host.onTableAction).toHaveBeenCalledWith(0, { kind: "option_color", column: 1, option: "Done", color: "red" });
    // Back goes up one level at a time.
    click(container.querySelector('th[data-col="1"]')!);
    click(menuItem("Dropdown"));
    click(menuItem("Doing"));
    click(container.querySelector<HTMLElement>("[data-back]")!);
    expect(menuItem("Edit options…")).toBeTruthy();
    click(container.querySelector<HTMLElement>("[data-back]")!);
    expect(menuItem("Calculate")).toBeTruthy();
  });
});
