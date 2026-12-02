// Display shortcuts ("⌘⇧P") ↔ keyboard events. Matching uses KeyboardEvent.code so ⌥
// combinations (which change event.key on macOS) still match.

export interface ParsedShortcut {
  meta: boolean;
  shift: boolean;
  alt: boolean;
  ctrl: boolean;
  /** KeyboardEvent.code values that trigger it. */
  codes: string[];
  /** "+" accepts Shift either way (⌘= and ⌘⇧= both zoom in). */
  anyShift: boolean;
}

const SPECIAL: Record<string, string[]> = {
  "\\": ["Backslash"],
  "[": ["BracketLeft"],
  "]": ["BracketRight"],
  ",": ["Comma"],
  ".": ["Period"],
  "/": ["Slash"],
  "+": ["Equal", "NumpadAdd"],
  "=": ["Equal"],
  "-": ["Minus", "NumpadSubtract"],
  "⌫": ["Backspace"],
  "↵": ["Enter", "NumpadEnter"],
  "⎋": ["Escape"],
  "↑": ["ArrowUp"],
  "↓": ["ArrowDown"],
  "←": ["ArrowLeft"],
  "→": ["ArrowRight"],
  Space: ["Space"],
};

export function parseShortcut(s: string): ParsedShortcut | null {
  let meta = false;
  let shift = false;
  let alt = false;
  let ctrl = false;
  let i = 0;
  for (; i < s.length; i++) {
    const c = s[i];
    if (c === "⌘") meta = true;
    else if (c === "⇧") shift = true;
    else if (c === "⌥") alt = true;
    else if (c === "⌃") ctrl = true;
    else break;
  }
  const key = s.slice(i);
  if (!key) return null;
  let codes: string[];
  if (SPECIAL[key]) codes = SPECIAL[key];
  else if (/^[A-Za-z]$/.test(key)) codes = [`Key${key.toUpperCase()}`];
  else if (/^[0-9]$/.test(key)) codes = [`Digit${key}`, `Numpad${key}`];
  else return null;
  return { meta, shift, alt, ctrl, codes, anyShift: key === "+" };
}

/** Whether the event is the shortcut. On non-Mac platforms Ctrl stands in for ⌘. */
export function matchesShortcut(e: KeyboardEvent, shortcut: string | ParsedShortcut, isMac = true): boolean {
  const p = typeof shortcut === "string" ? parseShortcut(shortcut) : shortcut;
  if (!p) return false;
  const meta = isMac ? e.metaKey : e.ctrlKey || e.metaKey;
  const ctrl = isMac ? e.ctrlKey : false;
  if (meta !== p.meta || e.altKey !== p.alt || ctrl !== p.ctrl) return false;
  if (!p.anyShift && e.shiftKey !== p.shift) return false;
  return p.codes.includes(e.code);
}
