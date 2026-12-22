import { describe, expect, it } from "vitest";
import {
  adjust, aggregate, derive, keepsSheets, type CellKind,
  arrange, cellName, columnName, deleteLines, deleteRows, findColumn, findSheets, insertLines, isSpreadsheet, linePatch, moveColumn, moveRefs, parseTsv, setCells, shiftRefs, toTsv, withSpreadsheet,
} from "./sheet";

const NOTE = `---
view: spreadsheet
---

<!-- nodio:table id=costs format="Price: 0.00 €; Sum: 0" -->
| Item | Price | Sum           |
| ---- | ----: | ------------- |
| Tea  |     3 | =B1*2         |
| Cake |     5 | =[@Price]+B1  |
`;

describe("front matter", () => {
  it("finds the view", () => {
    expect(isSpreadsheet(NOTE)).toBe(true);
    expect(isSpreadsheet('---\ntitle: x\nview: "Spreadsheet"\n---\n')).toBe(true);
    expect(isSpreadsheet("# x\n\nview: spreadsheet\n")).toBe(false);
    expect(isSpreadsheet("---\nview: spreadsheet\n")).toBe(false);
    expect(isSpreadsheet("---\ntitle: x\n---\nview: spreadsheet\n")).toBe(false);
  });

  it("turns the view on and off again", () => {
    expect(withSpreadsheet("# A\n", true)).toBe("---\nview: spreadsheet\n---\n\n# A\n");
    expect(withSpreadsheet("---\nview: spreadsheet\n---\n\n# A\n", false)).toBe("# A\n");
    expect(withSpreadsheet("---\ntitle: x\n---\n", true)).toBe("---\ntitle: x\nview: spreadsheet\n---\n");
    expect(withSpreadsheet("---\ntitle: x\nview: spreadsheet\n---\n", false)).toBe("---\ntitle: x\n---\n");
  });
});

describe("tables", () => {
  it("finds tables with ids, not those in code", () => {
    const sheets = findSheets(`${NOTE}\n\`\`\`\n| a |\n| - |\n\`\`\`\n\n| x |\n| - |\n`);
    expect(sheets.map((s) => s.id)).toEqual(["costs", "table2"]);
    expect(sheets[0].rows).toHaveLength(2);
    expect(sheets[0].directive).toBe(4);
  });

  it("finds an empty table", () => {
    expect(findSheets("|     |     |\n| --- | --- |\n|     |     |\n")[0].rows).toEqual([["", ""]]);
  });
});

describe("cells", () => {
  it("changes only the row's line", () => {
    const next = setCells(NOTE, 0, [{ row: 0, col: 1, value: "4" }])!;
    expect(linePatch(NOTE, next)).toEqual({ from_line: 7, to_line: 8, lines: ["| Tea  |     4 | =B1*2         |"] });
  });

  it("grows the table", () => {
    const next = findSheets(setCells(NOTE, 0, [{ row: 3, col: 3, value: "a|b" }])!)[0];
    expect(next.header).toEqual(["Item", "Price", "Sum", ""]);
    expect(next.rows).toHaveLength(4);
    expect(next.rows[3]).toEqual(["", "", "", "a\\|b"]);
    expect(next.aligns[1]).toBe("right");
  });

  it("doesn't grow for an emptied cell or past the limit", () => {
    expect(setCells(NOTE, 0, [{ row: 9, col: 9, value: "" }])).toBe(NOTE);
    expect(setCells(NOTE, 0, [{ row: 9999, col: 9, value: "x" }])).toBeNull();
  });

  it("adds a table to a note without one", () => {
    expect(findSheets(setCells("---\nview: spreadsheet\n---\n", 0, [{ row: 0, col: 1, value: "x" }])!)[0].rows).toEqual([["", "x"]]);
  });

  it("renames a column in its formulas and directive", () => {
    const next = setCells(NOTE, 0, [{ row: -1, col: 1, value: "Cost" }])!;
    expect(next).toContain('format="Cost: 0.00 €; Sum: 0"');
    expect(next).toContain("=[@Cost]+B1");
  });
});

describe("rows and columns", () => {
  it("inserts a row; formulas follow their cells", () => {
    const s = findSheets(insertLines(NOTE, 0, "row", 0, 1)!)[0];
    expect(s.rows.map((r) => r[2])).toEqual(["", "=B2*2", "=[@Price]+B2"]);
  });

  it("deletes a column with its format", () => {
    const next = deleteLines(NOTE, 0, "col", 1, 1);
    expect(next).toContain('format="Sum: 0"');
    expect(findSheets(next)[0].rows[0]).toEqual(["Tea", "=#REF!*2"]);
  });

  it("keeps the last column", () => {
    expect(findSheets(deleteLines(NOTE, 0, "col", 0, 3))[0].header).toEqual(["Sum"]);
  });

  it("moves formats keyed by a column letter", () => {
    const text = '<!-- nodio:table format="B: 0.00" -->\n| | |\n| --- | --- |\n| 1 | 2 |\n';
    expect(insertLines(text, 0, "col", 0, 1)).toContain('format="C: 0.00"');
  });
});

describe("references", () => {
  it("names cells", () => {
    expect([0, 25, 26, 701, 702].map(columnName)).toEqual(["A", "Z", "AA", "ZZ", "AAA"]);
    expect(cellName(1, 1)).toBe("B2");
  });

  it("shifts copied formulas", () => {
    expect(shiftRefs("=A1+$A1+A$1+$A$1", 1, 1)).toBe("=B2+$A2+B$1+$A$1");
    expect(shiftRefs('=SUM(A1:B2)&"A1"&[A1]+t2!A1', 1, 0)).toBe('=SUM(A2:B3)&"A1"&[A1]+t2!A2');
    expect(shiftRefs("=SUM(B:B)*@C+1.5", 0, 1)).toBe("=SUM(C:C)*@D+1.5");
    expect(shiftRefs("=IF(TRUE, A1, 2)", -1, 0)).toBe("=IF(TRUE, #REF!, 2)");
    expect(shiftRefs("A1", 1, 1)).toBe("A1");
  });

  it("follows inserted and deleted lines", () => {
    expect(moveRefs("=SUM(A2:A5)+A1+t2!A5", "row", 2, 1)).toBe("=SUM(A2:A6)+A1+t2!A5");
    expect(moveRefs("=SUM(A2:A5)", "row", 4, -1)).toBe("=SUM(A2:A4)");
    expect(moveRefs("=SUM(A2:A3)", "row", 1, -2)).toBe("=SUM(#REF!)");
    expect(moveRefs("=SUM(B)+$C$1", "col", 1, 1)).toBe("=SUM(C)+$D$1");
  });
});

describe("clipboard", () => {
  it("round-trips tabs, quotes and lines", () => {
    const rows = [["a", 'say "hi"'], ["", "x\ty"], ["1\n2", ""]];
    expect(parseTsv(toTsv(rows))).toEqual(rows);
    expect(parseTsv("1\t2\r\n3\t4\r\n")).toEqual([["1", "2"], ["3", "4"]]);
    expect(parseTsv("")).toEqual([[""]]);
  });
});

describe("calculations", () => {
  const grid = ["1 2 x", "3 4 .", ". . ."].map((l) => l.split(" "));
  const kind = (r: number, c: number): CellKind => {
    const v = grid[r]?.[c] ?? ".";
    return v === "." ? "empty" : v === "x" ? "text" : "number";
  };

  it("puts totals under columns, beside a row, at a single cell", () => {
    expect(aggregate("SUM", { r0: 0, r1: 1, c0: 0, c1: 2 }, kind)).toEqual([
      { row: 2, col: 0, value: "=SUM(A1:A2)" },
      { row: 2, col: 1, value: "=SUM(B1:B2)" },
    ]);
    expect(aggregate("AVG", { r0: 1, r1: 1, c0: 0, c1: 1 }, kind)).toEqual([{ row: 1, col: 2, value: "=AVG(A2:B2)" }]);
    expect(aggregate("SUM", { r0: 2, r1: 2, c0: 1, c1: 1 }, kind)).toEqual([{ row: 2, col: 1, value: "=SUM(B1:B2)" }]);
    expect(aggregate("SUM", { r0: 0, r1: 0, c0: 0, c1: 0 }, kind)).toEqual([{ row: 2, col: 0, value: "=SUM(A1:A2)" }]);
    expect(aggregate("SUM", { r0: 2, r1: 2, c0: 5, c1: 5 }, kind)).toBeNull();
  });

  it("never overwrites", () => {
    expect(aggregate("SUM", { r0: 0, r1: 0, c0: 0, c1: 1 }, kind)).toEqual([{ row: 0, col: 3, value: "=SUM(A1:B1)" }]);
  });

  it("derives a column", () => {
    const values = (w: "share" | "running" | "change") => derive(w, 0, 2, 0, kind)!.map((c) => c.value);
    expect(values("share")).toEqual(["% of Total", "=A1/SUM($A$1:$A$2)", "=A2/SUM($A$1:$A$2)"]);
    expect(values("running")).toEqual(["Running Total", "=SUM(A$1:A1)", "=SUM(A$1:A2)"]);
    expect(values("change")).toEqual(["Difference", "", "=A2-A1"]);
  });

  it("adjusts numbers and formulas", () => {
    expect(adjust("1,200.50", 1.1, ".", ",")).toBe("1320.55");
    expect(adjust("1,5", 2, ",", " ")).toBe("3");
    expect(adjust("=A1+B1", 2, ".", ",")).toBe("=(A1+B1)*2");
    expect(adjust("1.005", null, ".", ",")).toBe("1.01");
    expect(adjust("5 €", 2, ".", ",")).toBeNull();
  });
});

describe("the sheet's text", () => {
  it("lets cells and rows change", () => {
    expect(keepsSheets(NOTE, NOTE.replace("Tea", "Coffee"))).toBe(true);
    expect(keepsSheets(NOTE, NOTE.replace(/\| Tea.*\n/, ""))).toBe(true);
    expect(keepsSheets(NOTE, `${NOTE}\n| a |`)).toBe(true);
  });

  it("refuses what takes the sheet apart", () => {
    expect(keepsSheets(NOTE, "")).toBe(false);
    expect(keepsSheets(NOTE, NOTE.replace("view", "vew"))).toBe(false);
    expect(keepsSheets(NOTE, NOTE.replace("| ---- |", "| x |"))).toBe(false);
    expect(keepsSheets(NOTE, NOTE.replace("| Tea", "\n| Tea"))).toBe(false);
  });
});

describe("sorted, filtered and grouped lines", () => {
  const data = [["b", "2"], ["a", "10"], ["b", ""], ["a", "1"], ["Total", "13"]];
  const value = (r: number, c: number) => data[r][c];
  const lines = (view: Partial<Parameters<typeof arrange>[2]>, groups: Parameters<typeof arrange>[3] = null, kept: number[] = []) =>
    arrange(5, new Set([4]), { sort: null, filter: null, ...view }, groups, value, kept).map((l) => (l.kind === "row" ? l.row : l.kind === "group" ? `#${l.group}:${l.count}` : `+${l.group}:${l.row}`));
  const byName = [{ label: "a", rows: [1, 3] }, { label: "b", rows: [0, 2] }];

  it("sorts by value, empty cells and summary rows last", () => {
    expect(lines({ sort: { col: 1, name: "", desc: false } })).toEqual([3, 0, 1, 2, 4]);
    expect(lines({ sort: { col: 1, name: "", desc: true } })).toEqual([1, 0, 3, 2, 4]);
  });

  it("filters, but keeps the rows being edited", () => {
    const filter = { col: 1, name: "", expr: ">1" };
    expect(lines({ filter })).toEqual([0, 1, 4]);
    expect(lines({ filter }, null, [3])).toEqual([0, 1, 3, 4]);
  });

  it("gives every group its heading and summary; empty groups are hidden", () => {
    expect(lines({}, byName)).toEqual(["#0:2", 1, 3, "+0:4", "#1:2", 0, 2, "+1:4", 4]);
    expect(lines({ filter: { col: 1, name: "", expr: "=2" } }, byName)).toEqual(["#1:1", 0, "+1:4", 4]);
  });

  it("finds a view's column after columns moved", () => {
    expect(findColumn({ col: 1, name: "B" }, ["A", "X", "B"])).toBe(2);
    expect(findColumn({ col: 1, name: "B" }, ["A", "Renamed"])).toBe(1);
    expect(findColumn({ col: 1, name: "B" }, ["A"])).toBeNull();
    expect(moveColumn({ col: 1, name: "B" }, 0, 2)?.col).toBe(3);
    expect(moveColumn({ col: 1, name: "B" }, 1, -1)).toBeNull();
  });

  it("deletes rows that aren't next to each other", () => {
    expect(findSheets(deleteRows("| A |\n| - |\n| 1 |\n| 2 |\n| 3 |\n", 0, [0, 2]))[0].rows).toEqual([["2"]]);
  });
});
