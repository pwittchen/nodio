import { describe, expect, it } from "vitest";
import { dropOnWidget, fromLayout, moveWidget, removeWidget, toLayout, type Layout } from "./homeLayout";

type W = string;

describe("home widget layout", () => {
  it("reads rows of columns of stacked widgets from the config and writes them back", () => {
    const layout = toLayout(["recent", "today", "weather", "tasks", "stats"], ["today"], ["weather"]);
    expect(layout).toEqual([[["recent"], ["today", "weather"]], [["tasks"]], [["stats"]]]);
    expect(fromLayout(layout)).toEqual({
      widgets: ["recent", "today", "weather", "tasks", "stats"],
      beside: ["today"],
      below: ["weather"],
    });
    // Nothing to sit beside or below: a row of its own.
    expect(toLayout(["weather", "recent"], ["weather"], ["recent"])).toEqual([[["weather"]], [["recent"]]]);
    // A stack in a row of a single column is one row per widget.
    expect(toLayout(["a", "b"], [], ["b"])).toEqual([[["a"]], [["b"]]]);
  });

  it("places a widget beside another one or in a row of its own", () => {
    const rows: Layout<W> = [[["recent"]], [["tasks"]], [["stats"]], [["activity"]]];
    expect(moveWidget(rows, "stats", { kind: "beside", target: "recent", side: "right" })).toEqual([[["recent"], ["stats"]], [["tasks"]], [["activity"]]]);
    expect(moveWidget(rows, "stats", { kind: "beside", target: "recent", side: "left" })).toEqual([[["stats"], ["recent"]], [["tasks"]], [["activity"]]]);
    expect(moveWidget(rows, "activity", { kind: "stack", target: "recent", side: "top" })).toEqual([[["activity"]], [["recent"]], [["tasks"]], [["stats"]]]);
    expect(moveWidget(rows, "recent", { kind: "stack", target: "stats", side: "bottom" })).toEqual([[["tasks"]], [["stats"]], [["recent"]], [["activity"]]]);
    expect(moveWidget(rows, "recent", { kind: "stack", target: "recent", side: "bottom" })).toBe(rows);
  });

  it("stacks several widgets in a column beside a taller one", () => {
    let l: Layout<W> = [[["recent"], ["today"]], [["weather"]], [["stats"]]];
    l = moveWidget(l, "weather", { kind: "stack", target: "today", side: "bottom" });
    expect(l).toEqual([[["recent"], ["today", "weather"]], [["stats"]]]);
    l = moveWidget(l, "stats", { kind: "stack", target: "weather", side: "top" });
    expect(l).toEqual([[["recent"], ["today", "stats", "weather"]]]);
    expect(fromLayout(l)).toEqual({ widgets: ["recent", "today", "stats", "weather"], beside: ["today"], below: ["stats", "weather"] });
    // Beside a stacked widget: a new column next to its whole column.
    l = moveWidget(l, "weather", { kind: "beside", target: "stats", side: "right" });
    expect(l).toEqual([[["recent"], ["today", "stats"], ["weather"]]]);
  });

  it("splits a column left alone in its row into rows", () => {
    const l: Layout<W> = [[["recent"], ["today", "weather"]], [["stats"]]];
    expect(moveWidget(l, "recent", { kind: "row", before: null })).toEqual([[["today"]], [["weather"]], [["stats"]], [["recent"]]]);
    expect(removeWidget(l, "recent")).toEqual([[["today"]], [["weather"]], [["stats"]]]);
  });

  it("moves a widget into a row of its own between rows", () => {
    const l: Layout<W> = [[["recent"], ["today"]], [["stats"]], [["activity"]]];
    expect(moveWidget(l, "today", { kind: "row", before: "recent" })).toEqual([[["today"]], [["recent"]], [["stats"]], [["activity"]]]);
    expect(moveWidget(l, "recent", { kind: "row", before: "activity" })).toEqual([[["today"]], [["stats"]], [["recent"]], [["activity"]]]);
    expect(moveWidget(l, "stats", { kind: "row", before: "activity" })).toEqual(l);
    expect(moveWidget(l, "stats", { kind: "row", before: "stats" })).toBe(l);
  });

  it("removes a widget and its emptied column and row", () => {
    expect(removeWidget([[["recent"], ["today"], ["weather"]]], "today")).toEqual([[["recent"], ["weather"]]]);
    expect(removeWidget([[["recent"]], [["tasks"]]], "recent")).toEqual([[["tasks"]]]);
  });

  it("picks the drop from the pointer's place over a widget", () => {
    const r = { left: 0, top: 0, width: 400, height: 200 };
    expect(dropOnWidget("a", r, 20, 100)).toEqual({ kind: "beside", target: "a", side: "left" });
    expect(dropOnWidget("a", r, 390, 10)).toEqual({ kind: "beside", target: "a", side: "right" });
    expect(dropOnWidget("a", r, 200, 40)).toEqual({ kind: "stack", target: "a", side: "top" });
    expect(dropOnWidget("a", r, 200, 160)).toEqual({ kind: "stack", target: "a", side: "bottom" });
  });
});
