// Small pure helpers shared by the shell (paths, sorting, time, the activity grid).

import type { ActivityDay, GitFileStatus, GitFiles, TreeNode } from "./api";

const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });

/** Case-insensitive, natural number order ("Note 2" < "Note 10"). */
export function naturalCompare(a: string, b: string): number {
  return collator.compare(a, b);
}

/** Folder of a relative path ("" for the root). */
export function folderOf(path: string): string {
  const i = path.lastIndexOf("/");
  return i < 0 ? "" : path.slice(0, i);
}

/** Last segment of a path. */
export function baseName(path: string): string {
  const i = path.lastIndexOf("/");
  return i < 0 ? path : path.slice(i + 1);
}

/** `/Users/<name>/…` shortened to `~/…`, for showing paths (macOS home folders). */
export function tildePath(path: string): string {
  return path.replace(/^\/Users\/[^/]+(?=\/|$)/, "~");
}

/** Whether two workspace paths name the same folder, `~/…` and absolute spellings alike. */
export function samePath(a: string, b: string): boolean {
  const norm = (p: string) => tildePath(p).replace(/\/+$/, "");
  return norm(a) === norm(b);
}

/** File name without its extension. */
export function stem(name: string): string {
  const base = baseName(name);
  const i = base.lastIndexOf(".");
  return i <= 0 ? base : base.slice(0, i);
}

/** A note's title when its text gives none: the file name, underscores shown as spaces (SPEC §4.2). */
export function stemTitle(path: string): string {
  return stem(path).replace(/_/g, " ");
}

/** `tree` with note `path` titled `title`: a copy along the path to it, the rest shared. */
export function withTitle(tree: TreeNode, path: string, title: string): TreeNode {
  if (tree.path === path) return tree.title === title ? tree : { ...tree, title };
  const i = tree.children.findIndex((c) => c.path === path || path.startsWith(c.path + "/"));
  if (i < 0) return tree;
  const child = withTitle(tree.children[i], path, title);
  if (child === tree.children[i]) return tree;
  const children = tree.children.slice();
  children[i] = child;
  return { ...tree, children };
}

/** Joins a folder and a name ("" is the root). */
export function joinPath(dir: string, name: string): string {
  return dir ? `${dir}/${name}` : name;
}

/** A note that still has its default "Untitled…" name (SPEC §4.2). */
export function isUntitled(path: string): boolean {
  return /^Untitled( \d+)?$/.test(stem(path));
}

/** Maps a path through a rename / move of `from` → `to` (a note or a folder prefix). */
export function remapPath(path: string, from: string, to: string): string {
  if (path === from) return to;
  if (path.startsWith(from + "/")) return to + path.slice(from.length);
  return path;
}

/** Whether `path` is `dir` itself or inside it. */
export function isInside(path: string, dir: string): boolean {
  return dir === "" || path === dir || path.startsWith(dir + "/");
}

const IMAGE_EXT = /\.(png|jpe?g|gif|webp|svg|heic)$/i;
export function isImagePath(path: string): boolean {
  return IMAGE_EXT.test(path);
}

/** "52,310" */
export function formatCount(n: number): string {
  return n.toLocaleString("en-US");
}

export function plural(n: number, one: string, many = one + "s"): string {
  return `${formatCount(n)} ${n === 1 ? one : many}`;
}

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/** Minutes it takes to read `words` words (200 a minute, as the home stats), at least one. */
export function readingMinutes(words: number): number {
  return Math.max(1, Math.ceil(words / 200));
}

/** Index of the heading whose section holds `line` (-1: before the first heading). */
export function currentHeading(headings: { line: number }[], line: number): number {
  let i = -1;
  while (i + 1 < headings.length && headings[i + 1].line <= line) i++;
  return i;
}

/** "just now", "5m ago", "3h ago", "yesterday", "4d ago", "Mar 4", "Mar 4, 2025". */
export function relativeTime(ms: number, now: number = Date.now()): string {
  const diff = Math.max(0, now - ms);
  const min = 60_000;
  const hour = 60 * min;
  if (diff < min) return "just now";
  if (diff < hour) return `${Math.floor(diff / min)}m ago`;
  const then = new Date(ms);
  const today = new Date(now);
  const startOfToday = new Date(today.getFullYear(), today.getMonth(), today.getDate()).getTime();
  if (ms >= startOfToday) return `${Math.floor(diff / hour)}h ago`;
  const days = Math.ceil((startOfToday - ms) / 86_400_000);
  if (days <= 1) return "yesterday";
  if (days < 7) return `${days}d ago`;
  const label = `${MONTHS[then.getMonth()]} ${then.getDate()}`;
  return then.getFullYear() === today.getFullYear() ? label : `${label}, ${then.getFullYear()}`;
}

/** "Wed, Dec 2, 2026" for an ISO date (YYYY-MM-DD). */
export function longDate(iso: string): string {
  const d = parseIsoDate(iso);
  const wd = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][d.getDay()];
  return `${wd}, ${MONTHS[d.getMonth()]} ${d.getDate()}, ${d.getFullYear()}`;
}

export function parseIsoDate(iso: string): Date {
  const [y, m, d] = iso.split("-").map(Number);
  return new Date(y, m - 1, d);
}

/** The home screen's greeting for an hour of the day (0–23): morning from 5, afternoon from 12,
 *  evening from 18 (and through the night). */
export function greeting(hour: number): string {
  if (hour >= 5 && hour < 12) return "Good morning";
  if (hour >= 12 && hour < 18) return "Good afternoon";
  return "Good evening";
}

export function isoDate(d: Date): string {
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
}

/** Monday-based weekday: 0 = Monday … 6 = Sunday. */
export function weekdayMon(d: Date): number {
  return (d.getDay() + 6) % 7;
}

/**
 * Lays the activity days (oldest first) out as week columns of 7 cells (Monday on top),
 * padding the first week before the first day and the last week after the last day with null.
 */
export function activityGrid(days: ActivityDay[]): (ActivityDay | null)[][] {
  if (days.length === 0) return [];
  const cells: (ActivityDay | null)[] = [];
  const lead = weekdayMon(parseIsoDate(days[0].date));
  for (let i = 0; i < lead; i++) cells.push(null);
  cells.push(...days);
  while (cells.length % 7 !== 0) cells.push(null);
  const weeks: (ActivityDay | null)[][] = [];
  for (let i = 0; i < cells.length; i += 7) weeks.push(cells.slice(i, i + 7));
  return weeks;
}

/** Intensity 0–4 of a day relative to the busiest day. */
export function activityLevel(count: number, max: number): number {
  if (count <= 0 || max <= 0) return 0;
  return Math.min(4, Math.max(1, Math.ceil((count / max) * 4)));
}

/**
 * Month labels for the week columns: on the column holding the 1st of a month (and on the first
 * column, for the month the grid starts in).
 */
export function activityMonths(weeks: (ActivityDay | null)[][]): (string | null)[] {
  let last = -1;
  const labels = weeks.map((week, i) => {
    const firstOfMonth = week.find((d) => d !== null && d.date.endsWith("-01"));
    const pick = firstOfMonth ?? (i === 0 ? week.find((d) => d !== null) : undefined);
    if (!pick) return null;
    const m = parseIsoDate(pick.date).getMonth();
    if (m === last) return null;
    last = m;
    return MONTHS[m];
  });
  // A label is wider than one column: the first column's month (it may start mid-month) is
  // left out when the next month begins right after it, as on GitHub.
  for (let i = 0; i + 1 < labels.length; i++) if (labels[i] && labels[i + 1]) labels[i] = null;
  return labels;
}

export interface Debounced<A extends unknown[]> {
  (...args: A): void;
  cancel(): void;
  /** Runs a pending call now. */
  flush(): void;
  pending(): boolean;
}

export function debounce<A extends unknown[]>(fn: (...args: A) => void, ms: number): Debounced<A> {
  let timer: ReturnType<typeof setTimeout> | null = null;
  let lastArgs: A | null = null;
  const d = ((...args: A) => {
    lastArgs = args;
    if (timer) clearTimeout(timer);
    timer = setTimeout(() => {
      timer = null;
      const a = lastArgs!;
      lastArgs = null;
      fn(...a);
    }, ms);
  }) as Debounced<A>;
  d.cancel = () => {
    if (timer) clearTimeout(timer);
    timer = null;
    lastArgs = null;
  };
  d.flush = () => {
    if (!timer) return;
    clearTimeout(timer);
    timer = null;
    const a = lastArgs!;
    lastArgs = null;
    fn(...a);
  };
  d.pending = () => timer !== null;
  return d;
}

export function errorMessage(e: unknown): string {
  if (e instanceof Error) return e.message;
  if (typeof e === "string") return e;
  if (e && typeof e === "object" && "message" in e) return String((e as { message: unknown }).message);
  return String(e);
}

export function prefersReducedMotion(): boolean {
  return typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
}

/** Svelte transition: fade in while sliding down 8px; instant out (SPEC §5.1). */
export function panelIn(_node: Element, { y = -8, duration = 140 }: { y?: number; duration?: number } = {}) {
  if (prefersReducedMotion()) return { duration: 0 };
  return {
    duration,
    easing: (t: number) => 1 - Math.pow(1 - t, 3),
    css: (t: number) => `opacity:${t};transform:translateY(${(1 - t) * y}px)`,
  };
}

export function fadeIn(_node: Element, { duration = 120 }: { duration?: number } = {}) {
  if (prefersReducedMotion()) return { duration: 0 };
  return { duration, css: (t: number) => `opacity:${t}` };
}

/** Inline Markdown as plain text (task texts in lists): `**a**`, `` `b` ``, `[c](d)` → a b c. */
export function plainInline(s: string): string {
  return s
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/(\*\*|__|~~|==|`)(.+?)\1/g, "$2")
    .replace(/(^|[^\w*])[*_]([^*_]+)[*_](?=$|[^\w*])/g, "$1$2");
}

/** A tree entry's git status: its own, or that of an untracked / ignored folder holding it. */
export function gitStatusOf(git: GitFiles | null, path: string): GitFileStatus | undefined {
  if (!git) return undefined;
  const own = git.paths[path];
  if (own) return own;
  for (let i = path.lastIndexOf("/"); i > 0; i = path.lastIndexOf("/", i - 1)) {
    const tree = git.trees[path.slice(0, i)];
    if (tree) return tree;
  }
  return undefined;
}

/** A recording's length as a clock: `0:07`, `12:34`, `1:02:03`. */
export function formatClock(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(total / 3600);
  const m = Math.floor(total / 60) % 60;
  const sec = String(total % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${sec}` : `${m}:${sec}`;
}

/** How long a recording has run at `now`: counted from its start while recording, fixed after. */
export function recordingElapsed(t: { state: string; started_at: number | null; elapsed_ms: number }, now: number): number {
  if (t.state === "recording" && t.started_at !== null) return Math.max(t.elapsed_ms, now - t.started_at);
  return t.elapsed_ms;
}

/** A size in bytes for people: `812 KB`, `1.6 GB`. */
export function formatBytes(n: number): string {
  if (n < 1000) return `${n} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let v = n / 1000;
  let i = 0;
  while (v >= 1000 && i < units.length - 1) {
    v /= 1000;
    i++;
  }
  return `${v >= 10 || i === 0 ? Math.round(v) : v.toFixed(1)} ${units[i]}`;
}
