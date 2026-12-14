// Layout of the summary widgets (SPEC §7.1): rows of columns of stacked widgets. Stored as
// `[home] widgets` (their order, row by row, column by column, top to bottom), `[home] beside`
// (widgets starting a column to the right of the one before them, in the same row) and
// `[home] below` (widgets stacked under the one before them, in the same column).

/** Rows → columns → widgets, top to bottom. */
export type Layout<T extends string> = T[][][];

/** Where a dragged widget lands:
 *  - `beside`: a column of its own left or right of the target's column, in the same row;
 *  - `stack`: above or below the target in its column — in a row of a single column, a row of
 *    its own above or below the target's row instead;
 *  - `row`: a row of its own before the row holding `before` (`null`: after the last row);
 *    `before` is another widget than the dragged one. */
export type Drop<T extends string> =
  | { kind: "beside"; target: T; side: "left" | "right" }
  | { kind: "stack"; target: T; side: "top" | "bottom" }
  | { kind: "row"; before: T | null };

export function toLayout<T extends string>(widgets: readonly T[], beside: readonly string[], below: readonly string[]): Layout<T> {
  const rows: Layout<T> = [];
  for (const w of widgets) {
    const row = rows.at(-1);
    if (row && below.includes(w)) row.at(-1)!.push(w);
    else if (row && beside.includes(w)) row.push([w]);
    else rows.push([[w]]);
  }
  return prune(rows);
}

export function fromLayout<T extends string>(layout: Layout<T>): { widgets: T[]; beside: T[]; below: T[] } {
  const rows = prune(layout);
  return {
    widgets: rows.flat(2),
    beside: rows.flatMap((r) => r.slice(1).map((c) => c[0])),
    below: rows.flatMap((r) => r.flatMap((c) => c.slice(1))),
  };
}

/** Drops emptied columns and rows; a row left with a single column becomes one row per widget
 *  (so that a widget placed beside one of them later doesn't sit beside all of them). */
function prune<T extends string>(layout: Layout<T>): Layout<T> {
  return layout
    .map((r) => r.filter((c) => c.length > 0))
    .flatMap((r) => (r.length === 1 ? r[0].map((w) => [[w]]) : r.length ? [r] : []));
}

function locate<T extends string>(layout: Layout<T>, id: T): [number, number, number] | null {
  for (let r = 0; r < layout.length; r++)
    for (let c = 0; c < layout[r].length; c++) {
      const i = layout[r][c].indexOf(id);
      if (i >= 0) return [r, c, i];
    }
  return null;
}

/** Takes `id` out of its column (an emptied column or row goes too). */
export function removeWidget<T extends string>(layout: Layout<T>, id: T): Layout<T> {
  return prune(layout.map((r) => r.map((c) => c.filter((w) => w !== id))));
}

/** Moves `id` to `drop`. Unchanged when `id` isn't laid out or is the drop's target. */
export function moveWidget<T extends string>(layout: Layout<T>, id: T, drop: Drop<T>): Layout<T> {
  if (!locate(layout, id)) return layout;
  if (drop.kind === "row") {
    if (drop.before === id) return layout;
    const out = removeWidget(layout, id);
    const at = drop.before === null ? out.length : locate(out, drop.before)?.[0];
    if (at === undefined) return layout;
    out.splice(at, 0, [[id]]);
    return out;
  }
  if (drop.target === id) return layout;
  const out = removeWidget(layout, id);
  const to = locate(out, drop.target);
  if (!to) return layout;
  const [r, c, i] = to;
  if (drop.kind === "beside") {
    out[r].splice(drop.side === "left" ? c : c + 1, 0, [id]);
  } else if (out[r].length === 1) {
    // A row of a single column: a row of its own.
    out.splice(drop.side === "top" ? r : r + 1, 0, [[id]]);
  } else {
    out[r][c].splice(drop.side === "top" ? i : i + 1, 0, id);
  }
  return prune(out);
}

/** The drop a pointer at (x, y) over a widget's box means: its left / right quarter places
 *  the dragged widget beside it, the rest above or below it. */
export function dropOnWidget<T extends string>(target: T, rect: { left: number; top: number; width: number; height: number }, x: number, y: number): Exclude<Drop<T>, { kind: "row" }> {
  const fx = (x - rect.left) / rect.width;
  if (fx < 0.25) return { kind: "beside", target, side: "left" };
  if (fx > 0.75) return { kind: "beside", target, side: "right" };
  return { kind: "stack", target, side: y - rect.top < rect.height / 2 ? "top" : "bottom" };
}
