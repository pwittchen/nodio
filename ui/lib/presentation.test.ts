import { describe, expect, it } from "vitest";
import { isPresentation, revealSteps, slideHtml, splitSlides } from "./presentation";

describe("isPresentation", () => {
  it("reads view: slides from the front matter only", () => {
    expect(isPresentation("---\nview: slides\n---\n\n# A\n")).toBe(true);
    expect(isPresentation('---\r\ntitle: x\r\nview: "Slides" # talk\r\n---\r\n')).toBe(true);
    expect(isPresentation("# A\n\n---\n\nview: slides\n")).toBe(false);
    expect(isPresentation("---\nview: slides\n")).toBe(false);
    expect(isPresentation("---\nview: spreadsheet\n---\n")).toBe(false);
    expect(isPresentation("---\ntitle: x\n---\nview: slides\n")).toBe(false);
  });
});

describe("splitSlides", () => {
  it("splits at --- lines, replacing them with a comment that keeps the line count", () => {
    const deck = splitSlides("# One\n\n---\n\n# Two\n---\n# Three");
    expect(deck.slides).toEqual([
      { from: 0, to: 2 },
      { from: 3, to: 5 },
      { from: 6, to: 7 },
    ]);
    expect(deck.text).toBe("# One\n\n<!---->\n\n# Two\n<!---->\n# Three");
  });

  it("accepts longer rules, up to three spaces of indent, trailing spaces and CRLF", () => {
    expect(splitSlides("a\r\n -----  \r\nb").slides).toEqual([
      { from: 0, to: 1 },
      { from: 2, to: 3 },
    ]);
    expect(splitSlides("a\n    ---\nb").slides).toEqual([{ from: 0, to: 3 }]);
  });

  it("ignores --- inside fenced code blocks", () => {
    const text = "```yaml\n---\nkey: 1\n```\n---\n~~~~\n---\n~~~\n---\n~~~~\nb";
    const deck = splitSlides(text);
    expect(deck.slides).toEqual([
      { from: 0, to: 4 },
      { from: 5, to: 11 },
    ]);
    expect(deck.text.split("\n")[1]).toBe("---");
  });

  it("skips a leading front matter block", () => {
    const deck = splitSlides("---\ntitle: Talk\n---\n# One\n---\n# Two");
    expect(deck.slides).toEqual([
      { from: 3, to: 4 },
      { from: 5, to: 6 },
    ]);
    expect(deck.text.startsWith("---\ntitle: Talk\n---\n")).toBe(true);
  });

  it("drops empty slides but always keeps one", () => {
    expect(splitSlides("---\n\na\n---\n\n---\nb\n---\n").slides).toEqual([
      { from: 1, to: 3 },
      { from: 6, to: 7 },
    ]);
    expect(splitSlides("").slides).toEqual([{ from: 0, to: 1 }]);
  });

  it("keeps a note without separators as a single slide", () => {
    expect(splitSlides("# Title\n\ntext").slides).toEqual([{ from: 0, to: 3 }]);
  });
});

describe("slideHtml", () => {
  const slides = [
    { from: 0, to: 3 },
    { from: 4, to: 9 },
  ];

  it("puts every block in the slide holding its source line", () => {
    const html = '<h1 data-line="0">a</h1>\n<p data-line="2">b</p>\n<h2 data-line="4">c</h2>\n<p data-line="6">d</p>';
    expect(slideHtml(html, slides)).toEqual(['<h1 data-line="0">a</h1><p data-line="2">b</p>', '<h2 data-line="4">c</h2><p data-line="6">d</p>']);
  });

  it("places lists by their first item and keeps blocks without a line with the one before", () => {
    const html = '<p data-line="0">a</p><ul><li data-line="5">b</li></ul><section class="x">c</section>';
    expect(slideHtml(html, slides)).toEqual(['<p data-line="0">a</p>', '<ul><li data-line="5">b</li></ul><section class="x">c</section>']);
  });
});

describe("revealSteps", () => {
  const steps = (html: string) => {
    const body = document.createElement("div");
    body.innerHTML = html;
    return revealSteps(body).map((group) => group.map((el) => el.firstChild?.textContent ?? el.tagName));
  };

  it("makes every block a step", () => {
    expect(steps("<p>a</p><pre>b</pre><blockquote>c</blockquote>")).toEqual([["a"], ["b"], ["c"]]);
  });

  it("makes every list item a step, nested ones too", () => {
    const html = "<p>a</p><ul><li>b<ul><li>c</li></ul></li><li>d</li></ul><ol><li>e</li></ol>";
    expect(steps(html)).toEqual([["a"], ["b"], ["c"], ["d"], ["e"]]);
  });

  it("keeps consecutive headings together", () => {
    expect(steps("<h1>a</h1><h2>b</h2><p>c</p><h2>d</h2><p>e</p>")).toEqual([["a", "b"], ["c"], ["d"], ["e"]]);
  });

  it("finds nothing in an empty slide", () => {
    expect(steps("")).toEqual([]);
  });
});
