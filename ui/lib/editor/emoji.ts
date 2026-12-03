// Emoji (SPEC §6): `:shortcode` autocomplete (GitHub / Slack names) that inserts the Unicode
// character, so the note stays plain text that renders anywhere; typing a whole `:name:` converts
// it too. The data (gemoji, ./emojidata.ts) loads on first use. Matching is pure.

import { type Completion, type CompletionContext, type CompletionResult, startCompletion } from "@codemirror/autocomplete";
import { syntaxTree } from "@codemirror/language";
import type { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";

export interface Emoji {
  emoji: string;
  /** Shortcodes without colons, e.g. `+1`, `thumbsup`. */
  codes: string[];
  /** Tags and the description, lowercase words. */
  words: string[];
}

/** Parses the `emoji<TAB>codes<TAB>words` lines of ./emojidata.ts. */
export function parseEmoji(data: string): Emoji[] {
  const out: Emoji[] = [];
  for (const line of data.split("\n")) {
    const [emoji, codes = "", words = ""] = line.split("\t");
    if (!emoji || !codes) continue;
    out.push({ emoji, codes: codes.split(" "), words: words ? words.split(" ") : [] });
  }
  return out;
}

let loaded: Promise<Emoji[]> | null = null;

/** All emoji, loaded once (a separate chunk, so startup doesn't pay for it). */
export function loadEmoji(): Promise<Emoji[]> {
  loaded ??= import("./emojidata").then((m) => parseEmoji(m.EMOJI_DATA));
  return loaded;
}

/** Characters a shortcode is made of. */
const CODE_CHARS = "a-z0-9_+\\-";
/** What may come right before the opening `:` (so `12:30`, `http://` and `a:b` don't open it). */
const BEFORE = `(?:^|[\\s(\\[{"'*_~>])`;
const OPEN_RE = new RegExp(`${BEFORE}:([${CODE_CHARS}]*)$`, "i");
const CLOSED_RE = new RegExp(`${BEFORE}:([${CODE_CHARS}]+):$`, "i");

/**
 * The shortcode query typed after an opening `:` at the end of `before` (the line up to the
 * cursor), or null. Typed on its own it needs two characters and must not start with a digit
 * (so `:)`, `:D` and `:-)` stay emoticons); `explicit` (the Insert Emoji command) allows none.
 */
export function emojiQuery(before: string, explicit = false): string | null {
  const m = OPEN_RE.exec(before);
  if (!m) return null;
  const q = m[1];
  if (explicit) return q;
  if (q.length < 2 || /^\d/.test(q) || q === "--" || q === "++") return null;
  return q;
}

/** Most options listed at once. */
export const EMOJI_LIMIT = 60;

export interface EmojiMatch {
  emoji: string;
  /** The shortcode shown (the best-matching one). */
  code: string;
}

/**
 * Emoji matching `query` (case-insensitive), best first: a shortcode equal to it, a shortcode
 * starting with it, a word of a shortcode (after `_`) starting with it, a tag or description word
 * starting with it, then a shortcode containing it. Ties keep gemoji order. An empty query lists
 * the first `limit`.
 */
export function filterEmoji(query: string, all: Emoji[], limit = EMOJI_LIMIT): EmojiMatch[] {
  const q = query.toLowerCase();
  if (q === "") return all.slice(0, limit).map((e) => ({ emoji: e.emoji, code: e.codes[0] }));
  const ranked: { m: EmojiMatch; r: number; i: number }[] = [];
  all.forEach((e, i) => {
    let r = 5;
    let best = e.codes[0];
    for (const code of e.codes) {
      const cr = code === q ? 0 : code.startsWith(q) ? 1 : code.split("_").some((w) => w.startsWith(q)) ? 2 : code.includes(q) ? 4 : 5;
      if (cr < r) [r, best] = [cr, code];
    }
    if (r > 3 && e.words.some((w) => w.startsWith(q))) [r, best] = [3, e.codes[0]];
    if (r < 5) ranked.push({ m: { emoji: e.emoji, code: best }, r, i });
  });
  return ranked
    .sort((a, b) => a.r - b.r || a.i - b.i)
    .slice(0, limit)
    .map((x) => x.m);
}

/** The emoji with exactly this shortcode, if any. */
export function emojiFor(code: string, all: Emoji[]): string | null {
  const c = code.toLowerCase();
  return all.find((e) => e.codes.includes(c))?.emoji ?? null;
}

// ───────────────────────────── CodeMirror glue ─────────────────────────────

const CODE_NODES = new Set(["InlineCode", "FencedCode", "CodeBlock", "CodeText", "CodeInfo", "URL", "Autolink", "HTMLBlock", "HTMLTag", "Comment"]);

/** Whether `pos` is inside code, a URL or HTML, where `:` means something else. */
export function inCode(state: EditorState, pos: number): boolean {
  for (let n: { name: string; parent: unknown } | null = syntaxTree(state).resolveInner(pos, -1); n; n = n.parent as typeof n) {
    if (CODE_NODES.has(n.name)) return true;
  }
  return false;
}

/** Completion source for `:shortcode`. */
export function emojiSource(enabled: () => boolean) {
  return async (ctx: CompletionContext): Promise<CompletionResult | null> => {
    if (!enabled()) return null;
    const line = ctx.state.doc.lineAt(ctx.pos);
    const query = emojiQuery(line.text.slice(0, ctx.pos - line.from), ctx.explicit);
    if (query === null || inCode(ctx.state, ctx.pos)) return null;
    const all = await loadEmoji();
    if (ctx.aborted) return null;
    const matches = filterEmoji(query, all);
    if (matches.length === 0) return null;
    const from = ctx.pos - query.length - 1;
    const options: Completion[] = matches.map((m, i) => ({
      label: `:${m.code}:`,
      displayLabel: `${m.emoji}  :${m.code}:`,
      type: "emoji",
      boost: 99 - i,
      apply: m.emoji,
    }));
    return { from, to: ctx.pos, options, filter: false };
  };
}

/**
 * Typing the closing `:` of a known `:shortcode:` replaces it with the emoji, as a separate undo
 * step (⌘Z brings the text back).
 */
export function emojiClose(enabled: () => boolean) {
  return EditorView.inputHandler.of((view, from, to, text) => {
    if (text !== ":" || from !== to || !enabled() || view.state.readOnly) return false;
    const line = view.state.doc.lineAt(from);
    const m = CLOSED_RE.exec(line.text.slice(0, from - line.from) + ":");
    if (!m || inCode(view.state, from)) return false;
    const code = m[1];
    void loadEmoji().then((all) => {
      const emoji = emojiFor(code, all);
      if (!emoji) return;
      const start = from - code.length - 1;
      // Still the same text right before the cursor (the data may have loaded later)?
      if (view.state.sliceDoc(start, from + 1) !== `:${code}:` || view.state.selection.main.head !== from + 1) return;
      view.dispatch({
        changes: { from: start, to: from + 1, insert: emoji },
        selection: { anchor: start + emoji.length },
        userEvent: "input.complete", // not joined with the typing: its own undo step
      });
    });
    return false; // the `:` itself is typed normally
  });
}

/** Insert Emoji: opens the list at the cursor (a `:` is typed, with a space when needed). */
export function openEmojiPicker(view: EditorView): void {
  const sel = view.state.selection.main;
  const line = view.state.doc.lineAt(sel.from);
  const prev = line.text.slice(0, sel.from - line.from);
  const insert = OPEN_RE.test(prev + ":") ? ":" : " :";
  view.dispatch({
    changes: { from: sel.from, to: sel.to, insert },
    selection: { anchor: sel.from + insert.length },
    scrollIntoView: true,
    userEvent: "input",
  });
  view.focus();
  startCompletion(view);
}
