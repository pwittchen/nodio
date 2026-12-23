// The front matter keys the UI reads itself (SPEC §4.2): `view` says what a note is shown as.

/** Lines of the front matter block at the very start, fences included; 0 without one. */
export function frontMatterLines(lines: string[]): number {
  if (lines[0]?.trimEnd() !== "---") return 0;
  for (let i = 1; i < lines.length; i++) if (/^(?:---|\.\.\.)\s*$/.test(lines[i])) return i + 1;
  return 0;
}

/** The note's `view` in lower case (`spreadsheet`, `slides`, …); null without one. */
export function noteView(text: string): string | null {
  if (!text.startsWith("---")) return null;
  const lines = text.split("\n");
  for (const line of lines.slice(1, Math.max(1, frontMatterLines(lines) - 1))) {
    const m = /^view\s*:\s*(["']?)([\w-]+)\1\s*(?:#.*)?$/.exec(line.trimEnd());
    if (m) return m[2].toLowerCase();
  }
  return null;
}
