import { describe, expect, it } from "vitest";
import { fuzzyFilter, fuzzyMatch, highlightRuns, rangesToIndices } from "./fuzzy";

describe("fuzzyMatch", () => {
  it("matches substrings case-insensitively with contiguous indices", () => {
    const m = fuzzyMatch("prev", "Toggle Preview");
    expect(m).not.toBeNull();
    expect(m!.indices).toEqual([7, 8, 9, 10]);
  });

  it("matches characters in order", () => {
    const m = fuzzyMatch("tgp", "Toggle Preview");
    expect(m).not.toBeNull();
    expect(m!.indices).toEqual([0, 2, 7]);
  });

  it("rejects out-of-order characters", () => {
    expect(fuzzyMatch("pt", "Toggle")).toBeNull();
    expect(fuzzyMatch("xyz", "Toggle Preview")).toBeNull();
  });

  it("matches words in any order", () => {
    expect(fuzzyMatch("table sort", "Sort Table by Column…")).not.toBeNull();
  });

  it("an empty query matches everything", () => {
    expect(fuzzyMatch("  ", "anything")).toEqual({ score: 0, indices: [] });
  });

  it("ranks prefix > word start > middle > scattered", () => {
    const prefix = fuzzyMatch("new", "New Note")!.score;
    const word = fuzzyMatch("note", "New Note")!.score;
    const middle = fuzzyMatch("ote", "New Note")!.score;
    const scattered = fuzzyMatch("nn", "New Note")!.score;
    expect(prefix).toBeGreaterThan(word);
    expect(word).toBeGreaterThan(middle);
    expect(middle).toBeGreaterThan(scattered);
  });
});

describe("fuzzyFilter", () => {
  const items = ["Toggle Sidebar", "Toggle Preview", "Go to Heading…", "Settings…"];
  it("keeps the order for an empty query", () => {
    expect(fuzzyFilter(items, "", (s) => s).map((r) => r.item)).toEqual(items);
  });
  it("filters and sorts by score", () => {
    expect(fuzzyFilter(items, "set", (s) => s).map((r) => r.item)[0]).toBe("Settings…");
    expect(fuzzyFilter(items, "toggle", (s) => s).map((r) => r.item)).toEqual(["Toggle Sidebar", "Toggle Preview"]);
  });
});

describe("highlightRuns", () => {
  it("splits text into marked runs", () => {
    expect(highlightRuns("abcdef", [1, 2, 4])).toEqual([
      { text: "a", mark: false },
      { text: "bc", mark: true },
      { text: "d", mark: false },
      { text: "e", mark: true },
      { text: "f", mark: false },
    ]);
  });
  it("converts ranges", () => {
    expect(rangesToIndices([[1, 3], [5, 6]])).toEqual([1, 2, 5]);
  });
});
