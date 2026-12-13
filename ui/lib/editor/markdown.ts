// Smart Markdown editing (SPEC §6): list continuation with renumbering, emphasis / strike / highlight / code
// toggles, ⌘L task cycling, URL paste → link, image paste and drop.

import { EditorSelection, type EditorState, type Extension, Prec, type StateCommand, type Text } from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import { deleteMarkupBackward, insertNewlineContinueMarkupCommand, pasteURLAsLink } from "@codemirror/lang-markdown";

import type { Patch } from "../api";

// ───────────────────────────── emphasis toggles ─────────────────────────────

/** Length of the run of `ch` (at most 3) ending at `pos` (backward) or starting at it. */
function markerRun(state: EditorState, pos: number, ch: string, backward: boolean): number {
  let n = 0;
  while (n < 3) {
    const at = backward ? pos - n - 1 : pos + n;
    if (at < 0 || at >= state.doc.length || state.sliceDoc(at, at + 1) !== ch) break;
    n++;
  }
  return n;
}

/** Whether a run of `run` markers carries the emphasis of `size` (1 italic, 2 bold; 3 is both). */
const carries = (run: number, size: number) => run === size || run === 3;

/**
 * Wraps each selection in `size` emphasis markers, or unwraps it when it is already wrapped
 * (markers just outside the selection or at its edges). An empty selection gets a marker pair
 * with the cursor inside.
 */
function toggleEmphasis(size: number): StateCommand {
  return ({ state, dispatch }) => {
    const change = state.changeByRange((range) => {
      for (const ch of ["*", "_"]) {
        const marker = ch.repeat(size);
        const before = markerRun(state, range.from, ch, true);
        const after = markerRun(state, range.to, ch, false);
        if (carries(before, size) && carries(after, size)) {
          return {
            changes: [
              { from: range.from - size, to: range.from },
              { from: range.to, to: range.to + size },
            ],
            range: EditorSelection.range(range.anchor - size, range.head - size),
          };
        }
        const text = state.sliceDoc(range.from, range.to);
        if (
          text.length > 2 * size &&
          carries(markerRun(state, range.from, ch, false), size) &&
          carries(markerRun(state, range.to, ch, true), size) &&
          text.startsWith(marker) &&
          text.endsWith(marker)
        ) {
          return {
            changes: [
              { from: range.from, to: range.from + size },
              { from: range.to - size, to: range.to },
            ],
            range: EditorSelection.range(range.from, range.to - 2 * size),
          };
        }
      }
      const marker = "*".repeat(size);
      return {
        changes: [
          { from: range.from, insert: marker },
          { from: range.to, insert: marker },
        ],
        range: EditorSelection.range(range.from + size, range.to + size),
      };
    });
    dispatch(state.update(change, { scrollIntoView: true, userEvent: "input" }));
    return true;
  };
}

/** Wraps / unwraps each selection in a fixed marker (`~~` strike, `==` highlight, `` ` `` code). */
function toggleWrap(marker: string): StateCommand {
  const n = marker.length;
  return ({ state, dispatch }) => {
    const change = state.changeByRange((range) => {
      const outside =
        range.from >= n &&
        state.sliceDoc(range.from - n, range.from) === marker &&
        state.sliceDoc(range.to, range.to + n) === marker;
      if (outside) {
        return {
          changes: [
            { from: range.from - n, to: range.from },
            { from: range.to, to: range.to + n },
          ],
          range: EditorSelection.range(range.anchor - n, range.head - n),
        };
      }
      const text = state.sliceDoc(range.from, range.to);
      if (text.length >= 2 * n && text.startsWith(marker) && text.endsWith(marker)) {
        return {
          changes: [
            { from: range.from, to: range.from + n },
            { from: range.to - n, to: range.to },
          ],
          range: EditorSelection.range(range.from, range.to - 2 * n),
        };
      }
      return {
        changes: [
          { from: range.from, insert: marker },
          { from: range.to, insert: marker },
        ],
        range: EditorSelection.range(range.from + n, range.to + n),
      };
    });
    dispatch(state.update(change, { scrollIntoView: true, userEvent: "input" }));
    return true;
  };
}

export const toggleBold = toggleEmphasis(2);
export const toggleItalic = toggleEmphasis(1);
export const toggleStrike = toggleWrap("~~");
export const toggleHighlight = toggleWrap("==");
export const toggleCode = toggleWrap("`");

// ───────────────────────────── ⌘L task cycle ─────────────────────────────

const LIST_ITEM = /^(\s*(?:>\s?)*\s*)([-*+]|\d{1,9}[.)])(\s+)(\[[ xX]\]\s)?/;

/**
 * The next state of one line for ⌘L: text → `- [ ] text`, `- text` → `- [ ] text`,
 * `- [ ] ` → `- [x] `, `- [x] ` → `- [ ] `. `target` forces checked (true) / unchecked (false)
 * for task lines (used to make a multi-line selection consistent).
 */
export function cycleTaskLine(line: string, target?: boolean): string {
  const m = LIST_ITEM.exec(line);
  if (m) {
    const [whole, lead, marker, space, box] = m;
    const rest = line.slice(whole.length);
    if (box) {
      const checked = box[1] !== " ";
      const next = target === undefined ? !checked : target;
      return `${lead}${marker}${space}[${next ? "x" : " "}] ${rest}`;
    }
    return `${lead}${marker}${space}[ ] ${rest}`;
  }
  const indent = /^\s*/.exec(line)?.[0] ?? "";
  return `${indent}- [ ] ${line.slice(indent.length)}`;
}

/** Whether a line is a task item and checked (null: not a task). */
function taskState(line: string): boolean | null {
  const m = LIST_ITEM.exec(line);
  if (!m || !m[4]) return null;
  return m[4][1] !== " ";
}

/** ⌘L on the selected lines (blank lines in a multi-line selection are skipped). */
export const cycleTask: StateCommand = ({ state, dispatch }) => {
  const lines = new Set<number>();
  for (const r of state.selection.ranges) {
    const a = state.doc.lineAt(r.from).number;
    const b = state.doc.lineAt(r.to).number;
    for (let n = a; n <= b; n++) lines.add(n);
  }
  const numbers = [...lines].sort((x, y) => x - y);
  const multi = numbers.length > 1;
  const used = numbers.filter((n) => !multi || state.doc.line(n).text.trim() !== "");
  // A multi-line selection follows its first task line: all checked or all unchecked.
  let target: boolean | undefined;
  if (used.length > 1) {
    const first = used.map((n) => taskState(state.doc.line(n).text)).find((s) => s !== null);
    if (first !== undefined && first !== null) target = !first;
  }
  const changes = used.flatMap((n) => {
    const line = state.doc.line(n);
    const next = used.length > 1 && taskState(line.text) === null ? cycleTaskLine(line.text) : cycleTaskLine(line.text, target);
    // Only the marker changes, so cursors in the text stay put.
    const d = diffChange(line.text, next);
    return d ? [{ from: line.from + d.from, to: line.from + d.to, insert: d.insert }] : [];
  });
  if (changes.length === 0) return false;
  const set = state.changes(changes);
  // A cursor at the start of the marker (or an empty line) goes after the new box.
  const selection = state.selection.map(set, 1);
  dispatch(state.update({ changes: set, selection, scrollIntoView: true, userEvent: "input" }));
  return true;
};

// ───────────────────────────── list continuation ─────────────────────────────

/** Enter continues lists, numbered lists (renumbered), tasks and quotes; an empty item ends the list. */
export const continueList = insertNewlineContinueMarkupCommand({ nonTightLists: false });

// ───────────────────────────── images ─────────────────────────────

const imageTypes: Record<string, string> = {
  "image/png": "png",
  "image/jpeg": "jpg",
  "image/gif": "gif",
  "image/webp": "webp",
  "image/svg+xml": "svg",
  "image/tiff": "tiff",
  "image/heic": "heic",
};

/** Extension of an image MIME type nodio can save, or null. */
export function imageExtension(type: string): string | null {
  return imageTypes[type] ?? null;
}

/** Link target for a relative path: wrapped in <…> when it contains spaces or parentheses. */
export function linkTarget(path: string): string {
  return /[\s()<>]/.test(path) ? `<${path}>` : path;
}

/** Saves an image; resolves to the Markdown-relative path to insert. */
export type ImageImporter = (source: { path: string } | { bytes: number[]; ext: string }) => Promise<string>;

/** Inserts `![](path)` at [from, to) with the cursor between the brackets. */
export function insertImageMarkdown(view: EditorView, path: string, from?: number, to?: number): void {
  const sel = view.state.selection.main;
  const a = Math.min(from ?? sel.from, view.state.doc.length);
  const b = Math.min(to ?? (from ?? sel.to), view.state.doc.length);
  const insert = `![](${linkTarget(path)})`;
  view.dispatch({
    changes: { from: a, to: b, insert },
    selection: { anchor: a + 2 },
    userEvent: "input.paste",
    scrollIntoView: true,
  });
  view.focus();
}

async function fileBytes(file: File): Promise<number[]> {
  return Array.from(new Uint8Array(await file.arrayBuffer()));
}

async function importFiles(view: EditorView, files: File[], importer: ImageImporter, notify: (m: string) => void, pos?: number) {
  for (const file of files) {
    const ext = imageExtension(file.type);
    if (!ext) continue;
    try {
      const path = (file as File & { path?: string }).path;
      const rel = await importer(path ? { path } : { bytes: await fileBytes(file), ext });
      insertImageMarkdown(view, rel, pos, pos);
      pos = undefined; // the rest go after the first, at the cursor
    } catch (e) {
      notify(`Couldn't import the image: ${String(e)}`);
    }
  }
}

/** Paste (⌘V with image data) and drop of image files import them and insert `![](…)`. */
export function imageInput(importer: ImageImporter, notify: (m: string) => void): Extension {
  return EditorView.domEventHandlers({
    paste: (event, view) => {
      const files = Array.from(event.clipboardData?.files ?? []).filter((f) => imageExtension(f.type));
      if (files.length === 0) return false;
      event.preventDefault();
      void importFiles(view, files, importer, notify);
      return true;
    },
    drop: (event, view) => {
      const files = Array.from(event.dataTransfer?.files ?? []).filter((f) => imageExtension(f.type));
      if (files.length === 0) return false;
      event.preventDefault();
      const pos = view.posAtCoords({ x: event.clientX, y: event.clientY }) ?? undefined;
      void importFiles(view, files, importer, notify, pos);
      return true;
    },
  });
}

// ───────────────────────────── extension ─────────────────────────────

/** Smart Markdown: the keys and the URL paste. Off with `[editor] smart_markdown = false`. */
export function smartMarkdown(): Extension {
  return [
    Prec.high(
      keymap.of([
        { key: "Enter", run: continueList },
        { key: "Backspace", run: deleteMarkupBackward },
        { key: "Mod-b", run: toggleBold },
        { key: "Mod-i", run: toggleItalic },
        { key: "Mod-Shift-x", run: toggleStrike },
        { key: "Mod-Shift-m", run: toggleHighlight },
        { key: "Mod-Shift-c", run: toggleCode },
        { key: "Mod-l", run: cycleTask },
      ]),
    ),
    pasteURLAsLink,
  ];
}

// ───────────────────────────── patches ─────────────────────────────

/**
 * A line patch from Rust as a CodeMirror change against `doc`: replaces 0-based lines
 * [from_line, to_line) with `lines`. A trailing newline in the document is an empty last line
 * for CodeMirror, which matches Rust's `str::lines` counting.
 */
export function patchToChange(doc: Text, patch: Patch): { from: number; to: number; insert: string } {
  const count = doc.lines;
  const a = Math.max(0, Math.min(patch.from_line, count));
  const b = Math.max(a, Math.min(patch.to_line, count));
  const lineStart = (n: number) => (n < count ? doc.line(n + 1).from : doc.length);
  let from = lineStart(a);
  const to = lineStart(b);
  if (b < count || to < doc.length) {
    return { from, to, insert: patch.lines.map((l) => l + "\n").join("") };
  }
  // Through the end of the document (whose last line has no newline).
  if (a === count) {
    // Appending after the last line.
    const sep = doc.length > 0 ? "\n" : "";
    return { from, to, insert: patch.lines.length ? sep + patch.lines.join("\n") : "" };
  }
  if (patch.lines.length === 0 && a > 0) from = doc.line(a).to; // drop the newline before
  return { from, to, insert: patch.lines.join("\n") };
}

/** Minimal change turning `old` into `text` (only the differing middle). */
export function diffChange(old: string, text: string): { from: number; to: number; insert: string } | null {
  if (old === text) return null;
  const max = Math.min(old.length, text.length);
  let start = 0;
  while (start < max && old.charCodeAt(start) === text.charCodeAt(start)) start++;
  let end = 0;
  while (end < max - start && old.charCodeAt(old.length - 1 - end) === text.charCodeAt(text.length - 1 - end)) end++;
  return { from: start, to: old.length - end, insert: text.slice(start, text.length - end) };
}
