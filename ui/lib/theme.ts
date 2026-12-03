// Theming (SPEC §10): the built-in "nodio" palette, theme files with light / dark variants,
// derived tokens (chart-1…8, positive / negative / warning, bg-elevated), dropdown tag colors (tag-<name>) and applying them as
// CSS custom properties on :root.

import type { Mode, Theme } from "./api";

export type Variant = "light" | "dark";

export const BUILTIN_THEME = "nodio";

/** Every token the shell sets on :root (cleared before applying another theme). */
export const TOKENS = [
  "bg",
  "bg-sidebar",
  "bg-elevated",
  "text",
  "text-muted",
  "border",
  "accent",
  "selection",
  "caret",
  "hl-keyword",
  "hl-string",
  "hl-number",
  "hl-title",
  "hl-comment",
  "positive",
  "negative",
  "warning",
  "chart-1",
  "chart-2",
  "chart-3",
  "chart-4",
  "chart-5",
  "chart-6",
  "chart-7",
  "chart-8",
  "tag-gray",
  "tag-brown",
  "tag-orange",
  "tag-yellow",
  "tag-green",
  "tag-blue",
  "tag-purple",
  "tag-pink",
  "tag-red",
  "git-added",
  "git-modified",
  "git-conflict",
] as const;

export const BUILTIN: Record<Variant, Record<string, string>> = {
  light: {
    bg: "#ffffff",
    "bg-sidebar": "#f7f7f8",
    "bg-elevated": "#ffffff",
    text: "#1d1d1f",
    "text-muted": "#8a8a8e",
    border: "#e6e6e8",
    accent: "#0891b2",
    selection: "#0891b233",
    caret: "#0891b2",
    "hl-keyword": "#a0469e",
    "hl-string": "#3e7d4f",
    "hl-number": "#b0602a",
    "hl-title": "#3b5bb5",
    "hl-comment": "#8a8a8e",
    positive: "#15803d",
    negative: "#dc2626",
    warning: "#b45309",
    "chart-1": "#0e7490",
    "chart-2": "#4f46e5",
    "chart-3": "#b45309",
    "chart-4": "#e11d48",
    "chart-5": "#047857",
    "chart-6": "#7c3aed",
    "chart-7": "#c2410c",
    "chart-8": "#475569",
    "tag-gray": "#6b7280",
    "tag-brown": "#8b5e3c",
    "tag-orange": "#c2410c",
    "tag-yellow": "#a16207",
    "tag-green": "#15803d",
    "tag-blue": "#1d4ed8",
    "tag-purple": "#7c3aed",
    "tag-pink": "#db2777",
    "tag-red": "#dc2626",
    "git-added": "#1a8a3a",
    "git-modified": "#1f6fd1",
    "git-conflict": "#d1242f",
  },
  dark: {
    bg: "#161618",
    "bg-sidebar": "#1c1c1f",
    "bg-elevated": "#232326",
    text: "#ededef",
    "text-muted": "#8a8a8f",
    border: "#2a2a2e",
    accent: "#22d3ee",
    selection: "#22d3ee33",
    caret: "#22d3ee",
    "hl-keyword": "#c792ea",
    "hl-string": "#9ccc8c",
    "hl-number": "#e3a26f",
    "hl-title": "#8fb2f5",
    "hl-comment": "#8a8a8f",
    positive: "#4ade80",
    negative: "#f87171",
    warning: "#fbbf24",
    "chart-1": "#22d3ee",
    "chart-2": "#818cf8",
    "chart-3": "#fbbf24",
    "chart-4": "#fb7185",
    "chart-5": "#34d399",
    "chart-6": "#a78bfa",
    "chart-7": "#fb923c",
    "chart-8": "#94a3b8",
    "tag-gray": "#a1a1aa",
    "tag-brown": "#c8a07a",
    "tag-orange": "#fb923c",
    "tag-yellow": "#facc15",
    "tag-green": "#4ade80",
    "tag-blue": "#60a5fa",
    "tag-purple": "#a78bfa",
    "tag-pink": "#f472b6",
    "tag-red": "#f87171",
    "git-added": "#5fd97a",
    "git-modified": "#5ea8ff",
    "git-conflict": "#ff5a5f",
  },
};

const HEX = /^#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$/;

export function isHex(v: string): boolean {
  return HEX.test(v);
}

/** #rgb / #rrggbb / #rrggbbaa → [r, g, b] (alpha dropped). */
export function hexToRgb(hex: string): [number, number, number] {
  let h = hex.slice(1);
  if (h.length === 3) h = h.split("").map((c) => c + c).join("");
  return [parseInt(h.slice(0, 2), 16), parseInt(h.slice(2, 4), 16), parseInt(h.slice(4, 6), 16)];
}

export function rgbToHex([r, g, b]: [number, number, number]): string {
  const p = (n: number) => Math.round(Math.max(0, Math.min(255, n))).toString(16).padStart(2, "0");
  return `#${p(r)}${p(g)}${p(b)}`;
}

/** `a` mixed with `amount` (0–1) of `b`. */
export function mix(a: string, b: string, amount: number): string {
  const x = hexToRgb(a);
  const y = hexToRgb(b);
  return rgbToHex([0, 1, 2].map((i) => x[i] + (y[i] - x[i]) * amount) as [number, number, number]);
}

/** Squared RGB distance, to skip near-duplicate chart colors. */
function distance(a: string, b: string): number {
  const x = hexToRgb(a);
  const y = hexToRgb(b);
  return (x[0] - y[0]) ** 2 + (x[1] - y[1]) ** 2 + (x[2] - y[2]) ** 2;
}

/** Saturation-ish: max − min channel. Greys can't tell series apart. */
function chroma(hex: string): number {
  const c = hexToRgb(hex);
  return Math.max(...c) - Math.min(...c);
}

/** The only variant a theme defines, or null when it has both (or neither). */
export function onlyVariant(theme: Theme | null): Variant | null {
  if (!theme) return null;
  const light = !!theme.light && Object.keys(theme.light).length > 0;
  const dark = !!theme.dark && Object.keys(theme.dark).length > 0;
  if (light === dark) return null;
  return dark ? "dark" : "light";
}

/** The variant to show for a theme, mode and the system appearance. */
export function resolveVariant(theme: Theme | null, mode: Mode, systemDark: boolean): Variant {
  const only = onlyVariant(theme);
  if (only) return only;
  if (mode === "system") return systemDark ? "dark" : "light";
  return mode;
}

/**
 * Derives up to 8 distinct chart colors from a theme section: accent and the highlight colors
 * first (skipping greys and near-duplicates), then the built-in chart colors of the variant.
 */
export function deriveChartColors(colors: Record<string, string>, variant: Variant): string[] {
  const out: string[] = [];
  const push = (c: string | undefined, strict: boolean) => {
    if (!c || !isHex(c) || out.length >= 8) return;
    const hex = rgbToHex(hexToRgb(c));
    if (strict && chroma(hex) < 40) return;
    if (out.some((o) => distance(o, hex) < 2500)) return;
    out.push(hex);
  };
  for (const key of ["accent", "hl-title", "hl-string", "hl-number", "hl-keyword", "positive", "negative", "warning"]) {
    push(colors[key], true);
  }
  for (let i = 1; i <= 8; i++) push(BUILTIN[variant][`chart-${i}`], false);
  // Built-ins might all be near some theme color; pad with them regardless.
  for (let i = 1; out.length < 8; i++) out.push(BUILTIN[variant][`chart-${i}`]);
  return out;
}

/**
 * The full token set for a theme variant: the theme's own (valid hex) colors over the built-in
 * palette, with chart / status / elevated colors derived when the theme doesn't set them.
 */
export function resolveColors(theme: Theme | null, variant: Variant): Record<string, string> {
  const base = BUILTIN[variant];
  if (!theme || theme.name === BUILTIN_THEME) return { ...base };
  const section = (theme[variant] && Object.keys(theme[variant]!).length > 0 ? theme[variant] : theme[variant === "dark" ? "light" : "dark"]) ?? {};
  const own: Record<string, string> = {};
  for (const [k, v] of Object.entries(section)) if (isHex(v)) own[k] = v;

  const out: Record<string, string> = { ...base, ...own };
  if (!own.caret && own.accent) out.caret = own.accent;
  if (!own["hl-comment"] && own["text-muted"]) out["hl-comment"] = own["text-muted"];
  if (!own["bg-elevated"] && own.bg) out["bg-elevated"] = variant === "dark" && own.text ? mix(own.bg, own.text, 0.06) : own.bg;
  if (!own["bg-sidebar"] && own.bg) out["bg-sidebar"] = own.bg;
  if (!own.selection && own.accent) out.selection = rgbToHex(hexToRgb(own.accent)) + "33";
  const charts = deriveChartColors(own, variant);
  for (let i = 1; i <= 8; i++) if (!own[`chart-${i}`]) out[`chart-${i}`] = charts[i - 1];
  return out;
}

/** Sets the tokens on :root and data-theme for the variant. */
export function applyColors(colors: Record<string, string>, variant: Variant, root: HTMLElement = document.documentElement): void {
  for (const t of TOKENS) root.style.removeProperty(`--${t}`);
  for (const t of TOKENS) if (colors[t]) root.style.setProperty(`--${t}`, colors[t]);
  root.dataset.theme = variant;
  root.style.colorScheme = variant;
}

/** Built-in theme object, so the palette can treat "nodio" like any other theme. */
export function builtinTheme(): Theme {
  return { name: BUILTIN_THEME, light: { ...BUILTIN.light }, dark: { ...BUILTIN.dark } };
}

export function systemPrefersDark(): boolean {
  return typeof matchMedia === "function" && matchMedia("(prefers-color-scheme: dark)").matches;
}
