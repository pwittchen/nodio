// Presentation mode (SPEC §8.10): a note with `view: slides` in its front matter shown
// slide by slide, slides divided by `---` lines.
//
// The note is rendered once, whole, so tables, charts and formulas that refer to each other
// across slides keep working; its top-level blocks are then grouped into slides by their
// source line (`data-line`).

import { noteView } from "./frontmatter";

const FENCE = /^ {0,3}(`{3,}|~{3,})/;
const SEPARATOR = /^ {0,3}-{3,}[ \t]*\r?$/;
const FRONT_MATTER_OPEN = /^---[ \t]*\r?$/;
const FRONT_MATTER_CLOSE = /^(?:---|\.\.\.)[ \t]*\r?$/;
/** What a separator line is rendered as: an HTML comment ends the block above it (no setext
 *  heading, no list running on into the next slide) and renders as nothing. */
const BREAK = "<!---->";

/** Whether the note is a presentation: `view: slides` in its front matter. */
export function isPresentation(text: string): boolean {
  return noteView(text) === "slides";
}

/** Source lines [from, to) of a slide (0-based, separator lines excluded). */
export interface SlideRange {
  from: number;
  to: number;
}

export interface Deck {
  /** The note with its separator lines replaced (same number of lines): what is rendered. */
  text: string;
  /** The slides, in order; never empty. */
  slides: SlideRange[];
}

/** The line after a YAML front matter block at the very start of the note (rendered as
 *  nothing, never a slide), or 0 when there is none. */
function frontMatterEnd(lines: string[]): number {
  if (lines.length < 3 || !FRONT_MATTER_OPEN.test(lines[0]) || !lines[1].trim()) return 0;
  for (let i = 1; i < lines.length; i++) if (FRONT_MATTER_CLOSE.test(lines[i])) return i + 1;
  return 0;
}

/**
 * Splits a note into slides at lines of `---` (three or more dashes, up to three spaces of
 * indent), except inside fenced code blocks and a leading front matter block. Slides with
 * nothing but whitespace are dropped; there is always at least one.
 */
export function splitSlides(text: string): Deck {
  const lines = text.split("\n");
  const start = frontMatterEnd(lines);
  const slides: SlideRange[] = [];
  let from = start;
  let fence: string | null = null;
  const flush = (to: number) => {
    if (lines.slice(from, to).some((l) => l.trim())) slides.push({ from, to });
  };
  for (let i = start; i < lines.length; i++) {
    const line = lines[i];
    const open = FENCE.exec(line)?.[1];
    if (fence) {
      // A fence closes with at least as many of the same characters and nothing after them.
      if (open && open[0] === fence[0] && open.length >= fence.length && !line.trim().slice(open.length).trim()) fence = null;
    } else if (open) {
      fence = open;
    } else if (SEPARATOR.test(line)) {
      flush(i);
      lines[i] = BREAK;
      from = i + 1;
    }
  }
  flush(lines.length);
  if (slides.length === 0) slides.push({ from: start, to: lines.length });
  return { text: lines.join("\n"), slides };
}

/**
 * The rendered note's HTML cut into the deck's slides: each top-level block goes to the slide
 * holding its source line; anything without one stays with the block before it.
 */
export function slideHtml(html: string, slides: SlideRange[]): string[] {
  const template = document.createElement("template");
  template.innerHTML = html;
  const parts = slides.map(() => "");
  let current = 0;
  for (const node of Array.from(template.content.children)) {
    // Lists carry no line of their own: their first item's.
    const anchor = node.hasAttribute("data-line") ? node : node.querySelector("[data-line]");
    const line = Number(anchor?.getAttribute("data-line") ?? NaN);
    if (Number.isFinite(line)) {
      // The last slide starting at or before the line (lines between slides go to the one above).
      let i = 0;
      while (i + 1 < slides.length && slides[i + 1].from <= line) i++;
      current = i;
    }
    parts[current] += node.outerHTML;
  }
  return parts;
}

/**
 * The steps a rendered slide is revealed in, each a group of elements shown together: every
 * top-level block and every list item (nested ones too), with consecutive headings as one step.
 */
export function revealSteps(body: HTMLElement): HTMLElement[][] {
  const steps: HTMLElement[][] = [];
  const addItems = (list: Element) => {
    for (const item of Array.from(list.children) as HTMLElement[]) {
      steps.push([item]);
      for (const nested of Array.from(item.children)) if (nested.matches("ul, ol")) addItems(nested);
    }
  };
  let afterHeading = false;
  for (const block of Array.from(body.children) as HTMLElement[]) {
    const heading = block.matches("h1, h2, h3, h4, h5, h6");
    if (heading && afterHeading) steps[steps.length - 1].push(block);
    else if (block.matches("ul, ol")) addItems(block);
    else steps.push([block]);
    afterHeading = heading;
  }
  return steps;
}
