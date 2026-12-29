import { describe, expect, it, vi } from "vitest";
import { createEditor, fontStack } from "./index";
import type { EditorConfig, EditorHost } from "./types";

// happy-dom dispatches `selectionchange` synchronously while CodeMirror writes the DOM selection
// (browsers queue it), and its selection model doesn't round-trip; the tests drive the selection
// through the API, so DOM selection events are dropped.
const dispatch = document.dispatchEvent.bind(document);
document.dispatchEvent = (e: Event) => (e.type === "selectionchange" ? true : dispatch(e));

const config: EditorConfig = {
  font_family: "mono",
  font_size: 15,
  line_height: 1.6,
  max_line_width: 72,
  line_numbers: false,
  line_wrapping: true,
  spell_check: true,
  smart_markdown: true,
  table_autoformat: true,
  vim: false,
  autosave: true,
};

function makeHost(): EditorHost & { changes: string[] } {
  const changes: string[] = [];
  return {
    changes,
    onChange: (t) => changes.push(t),
    onCursor: vi.fn(),
    onScroll: vi.fn(),
    onBlur: vi.fn(),
    importImage: vi.fn(async () => ".img/a.png"),
    pickImage: vi.fn(async () => "/abs/a.png"),
    evalFormula: vi.fn(async () => ({ display: "3", error: null })),
    formatTables: vi.fn(async () => []),
    functions: vi.fn(async () => []),
    tables: () => [],
    linkTargets: () => [
      { path: "work/Budget.md", title: "Budget 2026" },
      { path: "Notes/Open.md", title: "Open" },
    ],
    notePath: () => "Notes/Open.md",
    notify: vi.fn(),
  };
}

function setup() {
  const parent = document.createElement("div");
  document.body.append(parent);
  const host = makeHost();
  const ed = createEditor(parent, host, config);
  return { parent, host, ed };
}

describe("createEditor", () => {
  it("marks only the edited paragraph in zen mode, in every note", () => {
    const { parent, ed } = setup();
    const active = () => [...parent.querySelectorAll(".cm-zen .cm-zen-active")].map((l) => l.textContent);
    ed.load("a.md", "# Title\n\none\ntwo\n\nthree");
    expect(active()).toEqual([]);
    ed.setZen(true);
    expect(active()).toEqual(["# Title"]);
    ed.revealLine(3);
    expect(active()).toEqual(["one", "two"]);
    ed.load("b.md", "other");
    expect(active()).toEqual(["other"]);
    ed.setZen(false);
    ed.load("a.md", "# Title\n\none\ntwo\n\nthree");
    expect(parent.querySelector(".cm-zen")).toBeNull();
    ed.destroy();
  });

  it("loads, edits and reports changes", () => {
    const { ed, host } = setup();
    ed.load("a.md", "# Title\n- one");
    expect(ed.getText()).toBe("# Title\n- one");
    ed.revealLine(1);
    expect(ed.cursorLine()).toBe(1);
    ed.insertAtCursor("!");
    expect(host.changes.at(-1)).toBe("# Title\n!- one");
    ed.destroy();
  });

  it("keeps per-note state and replaces changed text undoably", () => {
    const { ed } = setup();
    ed.load("a.md", "alpha");
    ed.revealLine(0, 5);
    ed.insertAtCursor(" one");
    ed.load("b.md", "beta");
    expect(ed.getText()).toBe("beta");
    ed.load("a.md", "alpha one");
    expect(ed.getText()).toBe("alpha one");
    ed.load("b.md", "beta");
    ed.load("a.md", "changed on disk");
    expect(ed.getText()).toBe("changed on disk");
    ed.destroy();
  });

  it("applies patches as one transaction", () => {
    const { ed } = setup();
    ed.load("a.md", "a\nb\nc\nd");
    ed.applyPatches([
      { from_line: 3, to_line: 4, lines: ["D"] },
      { from_line: 0, to_line: 1, lines: ["A", "A2"] },
    ]);
    expect(ed.getText()).toBe("A\nA2\nb\nc\nD");
    ed.destroy();
  });

  it("runs commands", () => {
    const { ed } = setup();
    ed.load("a.md", "buy milk");
    ed.revealLine(0, 3);
    ed.run("toggle_task");
    expect(ed.getText()).toBe("- [ ] buy milk");
    ed.run("toggle_task");
    expect(ed.getText()).toBe("- [x] buy milk");
    ed.load("t.md", "");
    ed.run("insert_table");
    expect(ed.getText()).toBe("| Column 1 | Column 2 |\n| -------- | -------- |\n|          |          |\n|          |          |");
    ed.revealLine(2, 2);
    ed.run("insert_column_right");
    expect(ed.getText().split("\n")[0]).toBe("| Column 1 |     | Column 2 |");
    ed.destroy();
  });

  it("re-aligns a table after the cursor leaves it", async () => {
    const { ed, host } = setup();
    ed.load("a.md", "| A | B |\n| - | - |\n| 1 | 2 |\n\ntext");
    ed.revealLine(2, 3);
    ed.insertAtCursor("0");
    expect(host.formatTables).not.toHaveBeenCalled();
    ed.revealLine(4);
    expect(host.formatTables).toHaveBeenCalledWith(ed.getText(), 4);
    ed.destroy();
  });

  it("maps font families", () => {
    expect(fontStack("mono")).toContain("SF Mono");
    expect(fontStack("system")).toContain("-apple-system");
    expect(fontStack("Iosevka")).toMatch(/^"Iosevka", ui-monospace/);
  });
});
