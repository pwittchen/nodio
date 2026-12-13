import { describe, expect, it } from "vitest";
import { EditorSelection, EditorState, Text, type StateCommand } from "@codemirror/state";
import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { ensureSyntaxTree } from "@codemirror/language";

import { continueList, cycleTask, cycleTaskLine, diffChange, patchToChange, toggleBold, toggleCode, toggleHighlight, toggleStrike } from "./markdown";
import { markSyntax } from "./highlight";
import { enterRow, moveColumnBy, moveRowBy, nextCell, prevCell, tableOp } from "./tableedit";

/** A state from text with `‸` marking the cursor. */
function stateOf(text: string): EditorState {
  const anchor = text.indexOf("‸");
  const doc = text.slice(0, anchor) + text.slice(anchor + 1);
  const state = EditorState.create({
    doc,
    selection: EditorSelection.cursor(anchor),
    extensions: [markdown({ base: markdownLanguage, addKeymap: false })],
  });
  ensureSyntaxTree(state, state.doc.length, 1000);
  return state;
}

function stateSel(doc: string, from: number, to: number): EditorState {
  return EditorState.create({ doc, selection: EditorSelection.range(from, to), extensions: [markdown({ base: markdownLanguage })] });
}

function run(cmd: StateCommand, state: EditorState): { state: EditorState; handled: boolean } {
  let next = state;
  const handled = cmd({ state, dispatch: (tr) => (next = tr.state) });
  return { state: next, handled };
}

/** The doc with `‸` at the cursor. */
const show = (s: EditorState) => {
  const h = s.selection.main.head;
  const d = s.doc.toString();
  return d.slice(0, h) + "‸" + d.slice(h);
};

describe("list continuation", () => {
  it("continues bullets, tasks and quotes", () => {
    expect(show(run(continueList, stateOf("- one‸")).state)).toBe("- one\n- ‸");
    expect(show(run(continueList, stateOf("- [x] done‸")).state)).toBe("- [x] done\n- [ ] ‸");
    expect(show(run(continueList, stateOf("> quote‸")).state)).toBe("> quote\n> ‸");
  });

  it("continues and renumbers numbered lists", () => {
    const s = run(continueList, stateOf("1. a‸\n2. b\n3. c")).state;
    expect(s.doc.toString()).toBe("1. a\n2. \n3. b\n4. c");
  });

  it("ends the list on an empty item", () => {
    expect(show(run(continueList, stateOf("- one\n- ‸")).state)).toBe("- one\n‸");
  });
});

describe("toggles", () => {
  it("wraps and unwraps bold", () => {
    const on = run(toggleBold, stateSel("word", 0, 4)).state;
    expect(on.doc.toString()).toBe("**word**");
    expect(run(toggleBold, on).state.doc.toString()).toBe("word");
  });
  it("wraps strike and code", () => {
    expect(run(toggleStrike, stateSel("x y", 2, 3)).state.doc.toString()).toBe("x ~~y~~");
    const code = run(toggleCode, stateSel("a b", 0, 1)).state;
    expect(code.doc.toString()).toBe("`a` b");
    expect(run(toggleCode, code).state.doc.toString()).toBe("a b");
  });
  it("wraps and unwraps highlight", () => {
    const on = run(toggleHighlight, stateSel("a key idea", 2, 5)).state;
    expect(on.doc.toString()).toBe("a ==key== idea");
    expect(run(toggleHighlight, on).state.doc.toString()).toBe("a key idea");
  });
});

describe("==highlight== syntax", () => {
  const marks = (doc: string) => {
    const tree = markdown({ base: markdownLanguage, extensions: markSyntax }).language.parser.parse(doc);
    const found: string[] = [];
    tree.iterate({ enter: (n) => void (n.name === "Mark" && found.push(doc.slice(n.from, n.to))) });
    return found;
  };
  it("parses marked text and leaves other equals signs alone", () => {
    expect(marks("a ==key words== and **==b==**")).toEqual(["==key words==", "==b=="]);
    expect(marks("a == b, ===c===, `==d==`")).toEqual([]);
  });
});

describe("⌘L task cycle", () => {
  it("cycles a line", () => {
    expect(cycleTaskLine("buy milk")).toBe("- [ ] buy milk");
    expect(cycleTaskLine("- buy milk")).toBe("- [ ] buy milk");
    expect(cycleTaskLine("- [ ] buy milk")).toBe("- [x] buy milk");
    expect(cycleTaskLine("- [x] buy milk")).toBe("- [ ] buy milk");
    expect(cycleTaskLine("  1. step")).toBe("  1. [ ] step");
    expect(cycleTaskLine("")).toBe("- [ ] ");
  });

  it("keeps the cursor in the text", () => {
    const s = run(cycleTask, stateOf("- [ ] bu‸y")).state;
    expect(show(s)).toBe("- [x] bu‸y");
    const empty = run(cycleTask, stateOf("‸")).state;
    expect(show(empty)).toBe("- [ ] ‸");
  });

  it("makes a multi-line selection consistent", () => {
    const s = run(cycleTask, stateSel("- [ ] a\n- [x] b\n\nc", 0, 18)).state;
    expect(s.doc.toString()).toBe("- [x] a\n- [x] b\n\n- [ ] c");
  });
});

describe("table keys", () => {
  const table = "| A | B |\n| - | - |\n| 1 | 2 |";

  it("Tab moves to the next cell and adds a row at the end", () => {
    const s1 = run(nextCell, stateOf("| A‸ | B |\n| - | - |\n| 1 | 2 |")).state;
    expect(s1.sliceDoc(s1.selection.main.from, s1.selection.main.to)).toBe("B");
    const end = run(nextCell, stateOf(table + "‸")).state;
    expect(end.doc.toString()).toBe("| A   | B   |\n| --- | --- |\n| 1   | 2   |\n|     |     |");
    expect(end.doc.lineAt(end.selection.main.head).number).toBe(4);
  });

  it("⇧Tab moves back, skipping the delimiter row", () => {
    const s = run(prevCell, stateOf("| A | B |\n| - | - |\n| ‸1 | 2 |")).state;
    expect(s.sliceDoc(s.selection.main.from, s.selection.main.to)).toBe("B");
  });

  it("Enter inserts a row below the current one", () => {
    const mid = run(enterRow, stateOf("| A | B |\n| - | - |\n| 1‸ | 2 |\n| 3 | 4 |")).state;
    expect(mid.doc.toString()).toBe("| A   | B   |\n| --- | --- |\n| 1   | 2   |\n|     |     |\n| 3   | 4   |");
    expect(mid.doc.lineAt(mid.selection.main.head).number).toBe(4);
    const head = run(enterRow, stateOf("| A | B‸|\n| - | - |\n| 1 | 2 |")).state;
    expect(head.doc.toString()).toBe("| A   | B   |\n| --- | --- |\n|     |     |\n| 1   | 2   |");
    expect(head.doc.lineAt(head.selection.main.head).number).toBe(3);
    const end = run(enterRow, stateOf(table + "‸")).state;
    expect(end.doc.lines).toBe(4);
  });

  it("Enter on an empty last row leaves the table", () => {
    const s = run(enterRow, stateOf("| A | B |\n| - | - |\n| 1 | 2 |\n|  ‸|  |")).state;
    expect(s.doc.toString()).toBe("| A   | B   |\n| --- | --- |\n| 1   | 2   |\n");
    expect(s.selection.main.head).toBe(s.doc.length);
  });

  it("is not handled outside tables or in code blocks", () => {
    expect(run(nextCell, stateOf("plain‸")).handled).toBe(false);
    expect(run(nextCell, stateOf("```\n| A | B |\n| - | - |\n| 1 ‸| 2 |\n```")).handled).toBe(false);
  });

  it("⌥↑ / ⌥↓ move data rows", () => {
    const s = run(moveRowBy(1), stateOf("| A |\n| - |\n| 1‸ |\n| 2 |")).state;
    expect(s.doc.toString()).toBe("| A |\n| - |\n| 2 |\n| 1 |");
    expect(s.doc.lineAt(s.selection.main.head).number).toBe(4);
    // The header doesn't move.
    expect(run(moveRowBy(1), stateOf("| A‸ |\n| - |\n| 1 |")).state.doc.toString()).toBe("| A |\n| - |\n| 1 |");
  });

  it("⌥⇧→ moves a column", () => {
    const s = run(moveColumnBy(1), stateOf("| A‸ | B |\n|:-|-:|\n| 1 | 2 |")).state;
    expect(s.doc.toString()).toBe("|   B | A   |\n| --: | :-- |\n|   2 | 1   |");
  });

  it("palette ops insert / delete rows and columns", () => {
    const ins = run(tableOp("insert_row_above"), stateOf("| A |\n| - |\n| 1‸ |")).state;
    expect(ins.doc.toString()).toBe("| A   |\n| --- |\n|     |\n| 1   |");
    const col = run(tableOp("insert_column_right"), stateOf("| A‸ |\n| - |\n| 1 |")).state;
    expect(col.doc.toString()).toBe("| A   |     |\n| --- | --- |\n| 1   |     |");
    const del = run(tableOp("delete_column"), stateOf("| A | B‸ |\n| - | - |\n| 1 | 2 |")).state;
    expect(del.doc.toString()).toBe("| A   |\n| --- |\n| 1   |");
    const delRow = run(tableOp("delete_row"), stateOf("| A |\n| - |\n| 1‸ |\n| 2 |")).state;
    expect(delRow.doc.toString()).toBe("| A   |\n| --- |\n| 2   |");
  });
});

describe("patches", () => {
  const apply = (text: string, p: { from_line: number; to_line: number; lines: string[] }) => {
    const c = patchToChange(Text.of(text.split("\n")), p);
    return text.slice(0, c.from) + c.insert + text.slice(c.to);
  };
  it("replaces, inserts, deletes and appends lines", () => {
    expect(apply("a\nb\nc", { from_line: 1, to_line: 2, lines: ["B"] })).toBe("a\nB\nc");
    expect(apply("a\nb\nc", { from_line: 1, to_line: 1, lines: ["x"] })).toBe("a\nx\nb\nc");
    expect(apply("a\nb\nc", { from_line: 2, to_line: 3, lines: ["C", "D"] })).toBe("a\nb\nC\nD");
    expect(apply("a\nb\nc", { from_line: 2, to_line: 3, lines: [] })).toBe("a\nb");
    expect(apply("a\nb\nc", { from_line: 3, to_line: 3, lines: ["d"] })).toBe("a\nb\nc\nd");
    expect(apply("a\nb\n", { from_line: 2, to_line: 2, lines: ["c"] })).toBe("a\nb\nc\n");
    expect(apply("a\nb\n", { from_line: 0, to_line: 1, lines: [] })).toBe("b\n");
  });
  it("diffs only the middle", () => {
    expect(diffChange("hello world", "hello brave world")).toEqual({ from: 6, to: 6, insert: "brave " });
    expect(diffChange("same", "same")).toBeNull();
  });
});
