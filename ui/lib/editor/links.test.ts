import { describe, expect, it } from "vitest";
import { CompletionContext } from "@codemirror/autocomplete";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { ensureSyntaxTree } from "@codemirror/language";
import { linkQuery, linkSource, noteLink, relativePath } from "./links";

describe("linkQuery", () => {
  it("opens after [[ on the same line", () => {
    expect(linkQuery("see [[")).toBe("");
    expect(linkQuery("see [[bud")).toBe("bud");
    expect(linkQuery("[[Budget 20")).toBe("Budget 20");
  });
  it("stays closed without [[ or once closed", () => {
    expect(linkQuery("see [bud")).toBeNull();
    expect(linkQuery("[[x]] and")).toBeNull();
    expect(linkQuery("[[a]b")).toBeNull();
  });
});

describe("noteLink", () => {
  it("links relative to the open note's folder", () => {
    expect(relativePath("Home.md", "work/Budget.md")).toBe("work/Budget.md");
    expect(relativePath("work/a/Plan.md", "work/Budget.md")).toBe("../Budget.md");
    expect(relativePath("trips/Lisbon.md", "work/Budget.md")).toBe("../work/Budget.md");
    expect(relativePath("work/Plan.md", "work/Budget.md")).toBe("Budget.md");
  });
  it("encodes spaces and parentheses, escapes brackets", () => {
    expect(noteLink("Home.md", { path: "work/Money 2026 (draft).md", title: "Money [draft]" })).toBe(
      "[Money \\[draft\\]](work/Money%202026%20%28draft%29.md)",
    );
  });
});

describe("linkSource", () => {
  const targets = [
    { path: "work/Budget.md", title: "Budget 2026" },
    { path: "trips/Lisbon.md", title: "Lisbon" },
    { path: "Notes/Open.md", title: "Open" },
  ];
  const source = linkSource({ linkTargets: () => targets, notePath: () => "Notes/Open.md" }, () => true);

  function complete(doc: string, pos = doc.length) {
    const state = EditorState.create({ doc, extensions: markdown({ base: markdownLanguage }) });
    ensureSyntaxTree(state, state.doc.length, 1000);
    return { state, result: source(new CompletionContext(state, pos, false)) };
  }

  it("lists other notes, best match first", () => {
    const { result } = complete("See [[bud");
    expect(result?.from).toBe(4);
    expect(result?.options.map((o) => o.displayLabel)).toEqual(["Budget 2026"]);
    const all = complete("See [[").result!.options.map((o) => o.displayLabel);
    expect(all).toEqual(["Budget 2026", "Lisbon"]); // not the open note
  });

  it("inserts a relative Markdown link, replacing [[query and a closing ]]", () => {
    const { state, result } = complete("See [[lis]] now", 9);
    const view = new EditorView({ state });
    const apply = result!.options[0].apply as (v: EditorView, c: unknown, from: number, to: number) => void;
    apply(view, result!.options[0], result!.from, 9);
    expect(view.state.doc.toString()).toBe("See [Lisbon](../trips/Lisbon.md) now");
    expect(view.state.selection.main.head).toBe("See [Lisbon](../trips/Lisbon.md)".length);
    view.destroy();
  });

  it("stays out of code", () => {
    expect(complete("`[[bud`", 6).result).toBeNull();
    expect(complete("```\n[[bud").result).toBeNull();
  });
});
