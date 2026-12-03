import { describe, expect, it } from "vitest";
import {
  cellContentRange,
  cellSource,
  columnAlign,
  escapeCell,
  setCellText,
  cellIndexAt,
  deleteColumn,
  deleteRow,
  displayWidth,
  findTable,
  formatTable,
  formatTableLines,
  insertColumn,
  insertRow,
  isDelimiterRow,
  moveColumn,
  moveRow,
  parseTable,
  splitCells,
} from "./table";

const lines = (s: string) => s.split("\n");

describe("splitCells", () => {
  it("handles leading / trailing pipes and trims", () => {
    expect(splitCells("| a | b |")).toEqual(["a", "b"]);
    expect(splitCells("a | b")).toEqual(["a", "b"]);
    expect(splitCells("  |a|b|")).toEqual(["a", "b"]);
    expect(splitCells("| a |  |")).toEqual(["a", ""]);
  });
  it("keeps escaped pipes in the cell", () => {
    expect(splitCells("| a \\| b | c |")).toEqual(["a \\| b", "c"]);
  });
});

describe("isDelimiterRow", () => {
  it("accepts alignment rows", () => {
    expect(isDelimiterRow("| --- | :-: | ---: | :--- |")).toBe(true);
    expect(isDelimiterRow("---|---")).toBe(true);
  });
  it("rejects rules and text", () => {
    expect(isDelimiterRow("---")).toBe(false);
    expect(isDelimiterRow("| a | b |")).toBe(false);
  });
});

describe("findTable", () => {
  const doc = lines("Intro\n\n| A | B |\n| - | - |\n| 1 | 2 |\n| 3 | 4 |\n\nAfter");
  const get = (n: number) => doc[n];
  it("finds the range around a row", () => {
    expect(findTable(get, doc.length, 4)).toEqual({ start: 2, end: 6 });
    expect(findTable(get, doc.length, 2)).toEqual({ start: 2, end: 6 });
  });
  it("is null outside", () => {
    expect(findTable(get, doc.length, 0)).toBeNull();
    expect(findTable(get, doc.length, 7)).toBeNull();
  });
  it("needs a delimiter row", () => {
    const d = lines("a | b\nc | d");
    expect(findTable((n) => d[n], d.length, 0)).toBeNull();
  });
});

describe("parseTable / formatTable", () => {
  it("parses header, alignments and rows (padding short rows)", () => {
    const t = parseTable(lines("| A | B | C |\n|:--|:-:|--:|\n| 1 | 2 |"))!;
    expect(t.header).toEqual(["A", "B", "C"]);
    expect(t.aligns).toEqual(["left", "center", "right"]);
    expect(t.rows).toEqual([["1", "2", ""]]);
  });

  it("never drops extra cells", () => {
    const t = parseTable(lines("| A |\n|---|\n| 1 | 2 |"))!;
    expect(t.header).toEqual(["A", ""]);
    expect(t.rows[0]).toEqual(["1", "2"]);
  });

  it("aligns columns and preserves alignment colons", () => {
    const out = formatTableLines(lines("|Name|Amount|Mid|\n|:---|---:|:-:|\n|Coffee|3.5|x|\n|Rent|1200|yy|"));
    expect(out).toEqual([
      "| Name   | Amount | Mid |",
      "| :----- | -----: | :-: |",
      "| Coffee |    3.5 |  x  |",
      "| Rent   |   1200 | yy  |",
    ]);
  });

  it("keeps the indentation", () => {
    expect(formatTableLines(["  |a|b|", "  |-|-|"])).toEqual(["  | a   | b   |", "  | --- | --- |"]);
  });

  it("pads wide characters by display width", () => {
    const out = formatTableLines(lines("| A | B |\n|---|---|\n| 日本 | x |\n| 🎉 | y |\n| abcd | z |"));
    expect(out).toEqual([
      "| A    | B   |",
      "| ---- | --- |",
      "| 日本 | x   |",
      "| 🎉   | y   |",
      "| abcd | z   |",
    ]);
  });

  it("is idempotent", () => {
    const once = formatTableLines(lines("|a|b|\n|:-:|-:|\n|1|22|"));
    expect(formatTableLines(once)).toEqual(once);
  });

  it("returns non-tables unchanged", () => {
    expect(formatTableLines(["hello", "world"])).toEqual(["hello", "world"]);
  });
});

describe("displayWidth", () => {
  it("counts ASCII, CJK, emoji and combining marks", () => {
    expect(displayWidth("abc")).toBe(3);
    expect(displayWidth("日本語")).toBe(6);
    expect(displayWidth("한국")).toBe(4);
    expect(displayWidth("🎉")).toBe(2);
    expect(displayWidth("👍🏽")).toBe(2);
    expect(displayWidth("é")).toBe(1);
    expect(displayWidth("Ｆｕｌｌ")).toBe(8);
  });
});

describe("structural edits", () => {
  const base = parseTable(lines("| A | B |\n|:--|--:|\n| 1 | 2 |\n| 3 | 4 |"))!;

  it("inserts and deletes rows", () => {
    expect(insertRow(base, 1).rows).toEqual([["1", "2"], ["", ""], ["3", "4"]]);
    expect(insertRow(base, 99).rows.length).toBe(3);
    expect(deleteRow(base, 0).rows).toEqual([["3", "4"]]);
    expect(base.rows.length).toBe(2); // not mutated
  });

  it("moves rows", () => {
    expect(moveRow(base, 0, 1).rows).toEqual([["3", "4"], ["1", "2"]]);
  });

  it("inserts, deletes and moves columns with their alignment", () => {
    const ins = insertColumn(base, 1);
    expect(ins.header).toEqual(["A", "", "B"]);
    expect(ins.aligns).toEqual(["left", "none", "right"]);
    expect(ins.rows[0]).toEqual(["1", "", "2"]);
    const del = deleteColumn(base, 0);
    expect(del.header).toEqual(["B"]);
    expect(del.aligns).toEqual(["right"]);
    expect(deleteColumn(del, 0).header).toEqual(["B"]); // last column stays
    const mv = moveColumn(base, 0, 1);
    expect(mv.header).toEqual(["B", "A"]);
    expect(mv.aligns).toEqual(["right", "left"]);
    expect(formatTable(mv)).toEqual(["|   B | A   |", "| --: | :-- |", "|   2 | 1   |", "|   4 | 3   |"]);
  });
});

describe("cursor helpers", () => {
  const row = "| ab | cd |  |";
  it("finds the cell under a column", () => {
    expect(cellIndexAt(row, 0)).toBe(0);
    expect(cellIndexAt(row, 3)).toBe(0);
    expect(cellIndexAt(row, 6)).toBe(1);
    expect(cellIndexAt(row, 12)).toBe(2);
  });
  it("gives content ranges", () => {
    expect(cellContentRange(row, 0)).toEqual({ from: 2, to: 4 });
    expect(cellContentRange(row, 1)).toEqual({ from: 7, to: 9 });
    expect(cellContentRange(row, 2)).toEqual({ from: 12, to: 12 });
    expect(cellContentRange(row, 3)).toBeNull();
  });
});

describe("single cells", () => {
  it("reads a cell's raw source, also in quotes and with escaped pipes", () => {
    expect(cellSource("| Jan | =[@A]*2 | a \\| b |", 1)).toBe("=[@A]*2");
    expect(cellSource("| Jan | =[@A]*2 | a \\| b |", 2)).toBe("a \\| b");
    expect(cellSource("> | x | y |", 1)).toBe("y");
    expect(cellSource("| x |", 3)).toBeNull();
  });

  it("reads column alignment from the delimiter row", () => {
    expect(columnAlign("|---|--:|:-:|", 1)).toBe("right");
    expect(columnAlign("|---|--:|:-:|", 2)).toBe("center");
    expect(columnAlign("|---|--:|:-:|", 0)).toBe("none");
  });

  it("sets a cell keeping its width when the value fits", () => {
    expect(setCellText("| Jan   | 1200 |", 0, "Feb", "none")).toBe("| Feb   | 1200 |");
    expect(setCellText("| Jan   | 1200 |", 1, "5", "right")).toBe("| Jan   |    5 |");
    expect(setCellText("| Jan   | 1200 |", 1, "123456", "right")).toBe("| Jan   | 123456 |");
    expect(setCellText("| a | b |\r", 1, "c", "none")).toBe("| a | c |\r");
  });

  it("escapes pipes, handles quotes and rows without outer pipes", () => {
    expect(setCellText("| a | b |", 1, "x|y", "none")).toBe("| a | x\\|y |");
    expect(setCellText("> | a | b |", 0, "z", "none")).toBe("> | z | b |");
    expect(setCellText("a | b", 0, "zz", "none")).toBe("zz | b");
    expect(setCellText("a | b", 1, "c", "none")).toBe("a | c");
    expect(setCellText("| a |", 2, "c", "none")).toBeNull();
    expect(escapeCell(" a\\|b | c\n")).toBe("a\\|b \\| c");
  });
});
