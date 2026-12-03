import { describe, expect, it } from "vitest";
import { chartTemplate, filterSlashItems, slashQuery, slashTemplate } from "./slash";

const labels = (q: string) => filterSlashItems(q).map((i) => i.label);

describe("slashQuery", () => {
  it("opens on / at the start of an otherwise empty line", () => {
    expect(slashQuery("/", 1)).toBe("");
    expect(slashQuery("/tab", 4)).toBe("tab");
    expect(slashQuery("  /h", 4)).toBe("h");
  });
  it("closes on a space, text before, or the cursor elsewhere", () => {
    expect(slashQuery("/ta ", 4)).toBeNull();
    expect(slashQuery("a /b", 4)).toBeNull();
    expect(slashQuery("/tab", 2)).toBeNull();
    expect(slashQuery("/usr/bin", 8)).toBeNull();
  });
});

describe("filterSlashItems", () => {
  it("lists everything for an empty query", () => {
    expect(labels("")).toHaveLength(14);
  });
  it("ranks label prefixes first, then words, keywords, substrings", () => {
    expect(labels("h")[0]).toBe("Heading 1");
    expect(labels("head")).toEqual(["Heading 1", "Heading 2", "Heading 3"]);
    expect(labels("list")).toEqual(["Bullet list", "Numbered list", "Task list"]);
    expect(labels("todo")).toEqual(["Task list"]);
    expect(labels("TAB")).toEqual(["Table"]);
    expect(labels("hr")).toEqual(["Divider"]);
    expect(labels("zzz")).toEqual([]);
  });
});

describe("templates", () => {
  it("places the cursor", () => {
    expect(slashTemplate("h2", null)).toEqual({ text: "## ", anchor: 3, head: undefined });
    const table = slashTemplate("table", null)!;
    expect(table.text.slice(table.anchor, table.head)).toBe("Column 1");
    expect(slashTemplate("code", null)!.anchor).toBe(3);
  });
  it("charts the table above when there is one", () => {
    expect(chartTemplate("expenses")).toBe("```chart\ntype: bar\ndata: expenses\n```");
    expect(chartTemplate(null)).toContain("values: 3, 5, 2");
  });
});
