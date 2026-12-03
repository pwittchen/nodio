// Slash menu (SPEC §6): `/` at the start of an empty line opens a small inline menu of blocks to
// insert. Built on the autocomplete tooltip (palette look in editor.css); the filtering is pure.

import type { Completion, CompletionContext, CompletionResult } from "@codemirror/autocomplete";
import { StateEffect, StateField, type EditorState } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";

export type SlashId =
  | "h1"
  | "h2"
  | "h3"
  | "bullet"
  | "numbered"
  | "task"
  | "quote"
  | "code"
  | "divider"
  | "table"
  | "chart"
  | "image"
  | "callout"
  | "emoji";

export interface SlashItem {
  id: SlashId;
  label: string;
  /** Extra words it is found by. */
  keywords: string[];
  /** Short Markdown hint shown on the right. */
  hint: string;
}

export const SLASH_ITEMS: SlashItem[] = [
  { id: "h1", label: "Heading 1", keywords: ["h1", "title"], hint: "#" },
  { id: "h2", label: "Heading 2", keywords: ["h2", "subtitle"], hint: "##" },
  { id: "h3", label: "Heading 3", keywords: ["h3"], hint: "###" },
  { id: "bullet", label: "Bullet list", keywords: ["ul", "unordered", "list"], hint: "-" },
  { id: "numbered", label: "Numbered list", keywords: ["ol", "ordered", "list"], hint: "1." },
  { id: "task", label: "Task list", keywords: ["todo", "checkbox", "check"], hint: "- [ ]" },
  { id: "quote", label: "Quote", keywords: ["blockquote"], hint: ">" },
  { id: "code", label: "Code block", keywords: ["fence", "snippet", "pre"], hint: "```" },
  { id: "divider", label: "Divider", keywords: ["hr", "rule", "line", "separator"], hint: "---" },
  { id: "table", label: "Table", keywords: ["grid", "sheet", "spreadsheet"], hint: "| |" },
  { id: "chart", label: "Chart", keywords: ["graph", "plot", "bar"], hint: "```chart" },
  { id: "image", label: "Image…", keywords: ["picture", "photo", "img"], hint: "![]()" },
  { id: "callout", label: "Callout", keywords: ["note", "admonition", "tip", "warning"], hint: "> [!NOTE]" },
  { id: "emoji", label: "Emoji…", keywords: ["smiley", "icon", "symbol"], hint: ":smile:" },
];

/**
 * The query typed after `/` when the line is just optional indentation, `/` and a query without
 * spaces, with the cursor at its end; null otherwise (the menu is closed).
 */
export function slashQuery(lineText: string, cursorColumn: number): string | null {
  const m = /^(\s*)\/([^\s/]*)$/.exec(lineText);
  if (!m || cursorColumn !== lineText.length) return null;
  return m[2];
}

/**
 * Items matching `query` (case-insensitive), best first: label prefix, then a word of the label
 * starting with it, then a keyword prefix, then a substring of the label. Order within a rank
 * follows the menu order. An empty query lists everything.
 */
export function filterSlashItems(query: string, items: SlashItem[] = SLASH_ITEMS): SlashItem[] {
  const q = query.trim().toLowerCase();
  if (q === "") return [...items];
  const rank = (item: SlashItem): number => {
    const label = item.label.toLowerCase();
    if (label.startsWith(q)) return 0;
    if (label.split(/[\s…]+/).some((w) => w.startsWith(q))) return 1;
    if (item.keywords.some((k) => k.startsWith(q))) return 2;
    if (label.replace(/\s+/g, "").includes(q)) return 3;
    return -1;
  };
  return items
    .map((item, i) => ({ item, i, r: rank(item) }))
    .filter((x) => x.r >= 0)
    .sort((a, b) => a.r - b.r || a.i - b.i)
    .map((x) => x.item);
}

export interface SlashTemplate {
  /** Text replacing the `/query`. */
  text: string;
  /** Selection within `text` (anchor, head offsets). */
  anchor: number;
  head?: number;
}

export const TABLE_TEMPLATE = ["| Column 1 | Column 2 |", "| -------- | -------- |", "|          |          |", "|          |          |"].join("\n");

/** A ```chart block: on the data of `tableId` when given, else a small inline example. */
export function chartTemplate(tableId: string | null): string {
  const body = tableId ? ["type: bar", `data: ${tableId}`] : ["type: bar", "title: Chart", "labels: A, B, C", "values: 3, 5, 2"];
  return ["```chart", ...body, "```"].join("\n");
}

/** Block text for an item, replacing the `/query` (after any indentation). The image and emoji
 * items are handled by the caller. */
export function slashTemplate(id: SlashId, tableId: string | null): SlashTemplate | null {
  const at = (text: string, anchor = text.length, head?: number): SlashTemplate => ({ text, anchor, head });
  switch (id) {
    case "h1":
      return at("# ");
    case "h2":
      return at("## ");
    case "h3":
      return at("### ");
    case "bullet":
      return at("- ");
    case "numbered":
      return at("1. ");
    case "task":
      return at("- [ ] ");
    case "quote":
      return at("> ");
    case "code":
      return at("```\n\n```", 3);
    case "divider":
      return at("---\n");
    case "table":
      return at(TABLE_TEMPLATE, 2, 10);
    case "chart": {
      const text = chartTemplate(tableId);
      return at(text, text.length);
    }
    case "callout":
      return at("> [!NOTE]\n> ");
    case "image":
    case "emoji":
      return null;
  }
}

// ───────────────────────────── CodeMirror glue ─────────────────────────────

/** Esc on an open slash menu: remembers that slash so typing on doesn't reopen it. */
export const dismissSlash = StateEffect.define<number>();

export const dismissedSlash = StateField.define<number | null>({
  create: () => null,
  update(value, tr) {
    for (const e of tr.effects) if (e.is(dismissSlash)) return e.value;
    if (value === null) return null;
    return tr.docChanged ? tr.changes.mapPos(value, 1) : value;
  },
});

/** Position of the `/` of an open slash query at the cursor, or null. */
export function slashAt(state: EditorState): { from: number; query: string; indent: string } | null {
  const sel = state.selection.main;
  if (!sel.empty) return null;
  const line = state.doc.lineAt(sel.head);
  const query = slashQuery(line.text, sel.head - line.from);
  if (query === null) return null;
  const indent = /^\s*/.exec(line.text)?.[0] ?? "";
  return { from: line.from + indent.length, query, indent };
}

export interface SlashActions {
  /** Runs an item: replaces [from, to) with the block. */
  apply(view: EditorView, id: SlashId, from: number, to: number): void;
}

/** Completion source for the slash menu. */
export function slashSource(actions: SlashActions) {
  return (ctx: CompletionContext): CompletionResult | null => {
    const at = slashAt(ctx.state);
    if (!at) return null;
    if (ctx.state.field(dismissedSlash, false) === at.from) return null;
    const options: Completion[] = filterSlashItems(at.query).map((item, i) => ({
      label: item.label,
      detail: item.hint,
      type: "slash",
      boost: 100 - i,
      apply: (view: EditorView, _c: Completion, from: number, to: number) => actions.apply(view, item.id, from, to),
    }));
    if (options.length === 0) return null;
    return { from: at.from, to: ctx.pos, options, filter: false };
  };
}
