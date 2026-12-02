// Spell check (SPEC §6): the web view checks prose; code (blocks and inline), tables, URLs and
// HTML are marked spellcheck="false" so they aren't underlined.

import type { Range } from "@codemirror/state";
import { syntaxTree } from "@codemirror/language";
import { Decoration, type DecorationSet, EditorView, ViewPlugin, type ViewUpdate } from "@codemirror/view";

const BLOCKS = new Set(["FencedCode", "CodeBlock", "Table", "HTMLBlock", "CommentBlock"]);
const INLINE = new Set(["InlineCode", "URL", "Autolink", "HTMLTag", "Comment"]);

const offLine = Decoration.line({ attributes: { spellcheck: "false" } });
const offMark = Decoration.mark({ attributes: { spellcheck: "false" } });

function build(view: EditorView): DecorationSet {
  const ranges: Range<Decoration>[] = [];
  const { doc } = view.state;
  for (const { from, to } of view.visibleRanges) {
    syntaxTree(view.state).iterate({
      from,
      to,
      enter: (node) => {
        if (BLOCKS.has(node.name)) {
          const first = doc.lineAt(Math.max(node.from, from)).number;
          const last = doc.lineAt(Math.min(node.to, to)).number;
          for (let n = first; n <= last; n++) ranges.push(offLine.range(doc.line(n).from));
          return false;
        }
        if (INLINE.has(node.name) && node.to > node.from) {
          ranges.push(offMark.range(node.from, node.to));
          return false;
        }
        return undefined;
      },
    });
  }
  return Decoration.set(ranges, true);
}

/** Marks code, tables, URLs and HTML as not spell checked. */
export const spellExclusions = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;
    constructor(view: EditorView) {
      this.decorations = build(view);
    }
    update(u: ViewUpdate) {
      if (u.docChanged || u.viewportChanged || syntaxTree(u.startState) !== syntaxTree(u.state)) this.decorations = build(u.view);
    }
  },
  { decorations: (v) => v.decorations },
);

/** The content's spellcheck attribute plus the exclusions when on. */
export function spellCheck(on: boolean) {
  return on ? [EditorView.contentAttributes.of({ spellcheck: "true" }), spellExclusions] : [EditorView.contentAttributes.of({ spellcheck: "false" })];
}
