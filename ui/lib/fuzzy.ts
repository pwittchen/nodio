// Palette filtering (SPEC §5.5): substring first, then in-order (subsequence) matches.

export interface FuzzyMatch {
  score: number;
  /** Indices (UTF-16) of the matched characters in the text, ascending. */
  indices: number[];
}

const isWordStart = (text: string, i: number) => i === 0 || /[\s\-_/.([]/.test(text[i - 1]);

/**
 * Matches a query against a text, case-insensitively. Returns null when the query's characters
 * don't occur in order. Higher scores are better: a contiguous substring beats a scattered
 * match, a match at the start / at a word start beats one in the middle, shorter texts win ties.
 */
export function fuzzyMatch(query: string, text: string): FuzzyMatch | null {
  const q = query.trim().toLowerCase();
  if (!q) return { score: 0, indices: [] };
  const t = text.toLowerCase();

  const at = t.indexOf(q);
  if (at >= 0) {
    let score = 1000 - at - t.length * 0.1;
    if (at === 0) score += 300;
    else if (isWordStart(text, at)) score += 150;
    if (t.length === q.length) score += 200;
    return { score, indices: Array.from({ length: q.length }, (_, i) => at + i) };
  }

  // Words of the query each as a substring, in any order ("table sort" → "Sort Table…").
  const words = q.split(/\s+/).filter(Boolean);
  if (words.length > 1) {
    const indices: number[] = [];
    let ok = true;
    for (const w of words) {
      const i = t.indexOf(w);
      if (i < 0) {
        ok = false;
        break;
      }
      for (let k = 0; k < w.length; k++) indices.push(i + k);
    }
    if (ok) {
      const uniq = [...new Set(indices)].sort((a, b) => a - b);
      return { score: 600 - t.length * 0.1, indices: uniq };
    }
  }

  // In-order subsequence, preferring word starts.
  const indices: number[] = [];
  let ti = 0;
  let score = 300;
  const chars = q.replace(/\s+/g, "");
  for (const ch of chars) {
    let found = -1;
    // Prefer the next word-start occurrence when it exists soon.
    for (let i = ti; i < t.length; i++) {
      if (t[i] === ch) {
        found = i;
        break;
      }
    }
    if (found < 0) return null;
    const prev = indices[indices.length - 1];
    if (prev !== undefined && found === prev + 1) score += 8;
    else if (isWordStart(text, found)) score += 6;
    else score -= Math.min(10, found - ti);
    indices.push(found);
    ti = found + 1;
  }
  return { score: score - t.length * 0.1, indices };
}

/** Filters and sorts items by a query; stable for equal scores. Empty query keeps order. */
export function fuzzyFilter<T>(items: T[], query: string, key: (item: T) => string): { item: T; match: FuzzyMatch }[] {
  const out: { item: T; match: FuzzyMatch; i: number }[] = [];
  items.forEach((item, i) => {
    const match = fuzzyMatch(query, key(item));
    if (match) out.push({ item, match, i });
  });
  if (query.trim()) out.sort((a, b) => b.match.score - a.match.score || a.i - b.i);
  return out.map(({ item, match }) => ({ item, match }));
}

/** Splits a text into plain / highlighted runs for the given indices. */
export function highlightRuns(text: string, indices: number[]): { text: string; mark: boolean }[] {
  if (indices.length === 0) return [{ text, mark: false }];
  const set = new Set(indices);
  const runs: { text: string; mark: boolean }[] = [];
  for (let i = 0; i < text.length; i++) {
    const mark = set.has(i);
    const last = runs[runs.length - 1];
    if (last && last.mark === mark) last.text += text[i];
    else runs.push({ text: text[i], mark });
  }
  return runs;
}

/** Converts [from, to) ranges to an index list for highlightRuns. */
export function rangesToIndices(ranges: [number, number][]): number[] {
  const out: number[] = [];
  for (const [a, b] of ranges) for (let i = a; i < b; i++) out.push(i);
  return out;
}
