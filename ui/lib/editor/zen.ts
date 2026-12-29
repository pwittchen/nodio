// Zen mode (SPEC §5.2): marks the paragraph being edited, so editor.css can dim the rest.

import { RangeSetBuilder, type Text } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, ViewPlugin, type ViewUpdate } from "@codemirror/view";

const activeLine = Decoration.line({ class: "cm-zen-active" });

/** Lines looked at around the cursor, so a huge text without blank lines isn't walked through
 *  on every cursor move. */
const MAX_PARAGRAPH_LINES = 1000;

/** The paragraph (run of non-blank lines, 1-based) around `pos`; a blank line stands alone. */
export function paragraphAt(doc: Text, pos: number): { first: number; last: number } {
  const line = doc.lineAt(pos).number;
  const blank = (n: number) => doc.line(n).text.trim() === "";
  let first = line;
  let last = line;
  if (blank(line)) return { first, last };
  const top = Math.max(1, line - MAX_PARAGRAPH_LINES);
  const bottom = Math.min(doc.lines, line + MAX_PARAGRAPH_LINES);
  while (first > top && !blank(first - 1)) first--;
  while (last < bottom && !blank(last + 1)) last++;
  return { first, last };
}

function decorate(view: EditorView): DecorationSet {
  const { doc, selection } = view.state;
  // A selection over several paragraphs keeps all of them lit.
  const { first } = paragraphAt(doc, selection.main.from);
  const { last } = paragraphAt(doc, selection.main.to);
  const builder = new RangeSetBuilder<Decoration>();
  let next = first;
  for (const { from, to } of view.visibleRanges) {
    const end = Math.min(last, doc.lineAt(to).number);
    for (let n = Math.max(next, doc.lineAt(from).number); n <= end; n++) {
      const pos = doc.line(n).from;
      builder.add(pos, pos, activeLine);
      next = n + 1;
    }
  }
  return builder.finish();
}

export const zenParagraph = [
  EditorView.editorAttributes.of({ class: "cm-zen" }),
  ViewPlugin.fromClass(
    class {
      decorations: DecorationSet;
      constructor(view: EditorView) {
        this.decorations = decorate(view);
      }
      update(u: ViewUpdate) {
        if (u.docChanged || u.selectionSet || u.viewportChanged) this.decorations = decorate(u.view);
      }
    },
    { decorations: (v) => v.decorations },
  ),
];
