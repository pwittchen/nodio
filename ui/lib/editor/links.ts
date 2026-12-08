// Links to other notes (SPEC §4.2): typing `[[` lists the workspace's notes; accepting one
// inserts an ordinary relative Markdown link (`[Title](../work/Budget.md)`), so the note stays
// plain Markdown that renders on GitHub.

import type { Completion, CompletionContext, CompletionResult } from "@codemirror/autocomplete";
import { fuzzyMatch } from "../fuzzy";
import { inCode } from "./emoji";

export interface LinkTarget {
  path: string;
  title: string;
}

const MAX = 50;

/** The query after an open `[[` right before the cursor (no `]` or line break since), else null. */
export function linkQuery(before: string): string | null {
  const m = /\[\[([^[\]]{0,80})$/.exec(before);
  return m ? m[1] : null;
}

/** Relative path from the folder of note `from` to workspace path `to`. */
export function relativePath(from: string, to: string): string {
  const dir = from.split("/").slice(0, -1);
  const target = to.split("/");
  let common = 0;
  while (common < dir.length && common < target.length - 1 && dir[common] === target[common]) common++;
  return [...dir.slice(common).map(() => ".."), ...target.slice(common)].join("/");
}

/** A Markdown link from note `from` to note `to`: spaces and parentheses percent-encoded,
 *  brackets in the title escaped. */
export function noteLink(from: string, to: LinkTarget): string {
  const dest = relativePath(from, to.path).replace(/ /g, "%20").replace(/\(/g, "%28").replace(/\)/g, "%29");
  const text = to.title.replace(/([[\]\\])/g, "\\$1");
  return `[${text}](${dest})`;
}

/** Completion source for `[[`: notes by title (then path), the open note left out. */
export function linkSource(host: { linkTargets(): LinkTarget[]; notePath(): string | null }, enabled: () => boolean) {
  return (ctx: CompletionContext): CompletionResult | null => {
    if (!enabled()) return null;
    const from = host.notePath();
    if (!from) return null;
    const line = ctx.state.doc.lineAt(ctx.pos);
    const query = linkQuery(line.text.slice(0, ctx.pos - line.from));
    if (query === null || inCode(ctx.state, ctx.pos)) return null;
    const start = ctx.pos - query.length - 2;
    // `]]` typed (or auto-closed) after the cursor is replaced too.
    const after = line.text.slice(ctx.pos - line.from);
    const end = ctx.pos + (after.startsWith("]]") ? 2 : 0);
    const ranked = host
      .linkTargets()
      .filter((n) => n.path !== from)
      .map((n) => {
        const t = fuzzyMatch(query, n.title);
        const p = t ? null : fuzzyMatch(query, n.path);
        return t || p ? { n, score: t ? t.score + 10_000 : p!.score } : null;
      })
      .filter((x): x is { n: LinkTarget; score: number } => x !== null)
      .sort((a, b) => b.score - a.score || a.n.title.localeCompare(b.n.title))
      .slice(0, MAX);
    if (ranked.length === 0) return null;
    const options: Completion[] = ranked.map(({ n }, i) => {
      const folder = n.path.includes("/") ? n.path.slice(0, n.path.lastIndexOf("/")) : "";
      return {
        label: `[[${query}`,
        displayLabel: n.title,
        detail: folder || undefined,
        type: "note",
        boost: 99 - Math.min(i, 198),
        apply: (view) => {
          const link = noteLink(from, n);
          view.dispatch({
            changes: { from: start, to: Math.max(end, view.state.selection.main.head), insert: link },
            selection: { anchor: start + link.length },
            userEvent: "input.complete",
          });
        },
      };
    });
    return { from: start, to: ctx.pos, options, filter: false };
  };
}
