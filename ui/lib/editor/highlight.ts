// Subtle Markdown highlighting (SPEC §6): weights and opacity; the accent only for links, inline
// code muted. Fenced code gets a few muted hues from the theme's highlight tokens.

import { HighlightStyle } from "@codemirror/language";
import { tags as t } from "@lezer/highlight";

export const nodioHighlight = HighlightStyle.define([
  // Markdown
  { tag: t.heading, fontWeight: "600" },
  { tag: t.heading1, fontWeight: "650" },
  { tag: t.strong, fontWeight: "600" },
  { tag: t.emphasis, fontStyle: "italic" },
  { tag: t.strikethrough, textDecoration: "line-through", opacity: "0.6" },
  { tag: [t.link, t.url], color: "var(--accent)" },
  // Styled in editor.css (monospace font only when the editor uses the system font).
  { tag: t.monospace, class: "nodio-code" },
  { tag: t.quote, color: "var(--text-muted)" },
  { tag: [t.processingInstruction, t.contentSeparator], color: "var(--text-muted)", opacity: "0.75" },
  // Code inside fences
  { tag: [t.keyword, t.operatorKeyword, t.controlKeyword, t.definitionKeyword, t.moduleKeyword], color: "var(--hl-keyword)" },
  { tag: [t.string, t.special(t.string), t.regexp, t.inserted], color: "var(--hl-string)" },
  { tag: [t.number, t.bool, t.null, t.atom, t.constant(t.variableName)], color: "var(--hl-number)" },
  { tag: [t.typeName, t.className, t.definition(t.variableName), t.function(t.variableName), t.tagName], color: "var(--hl-title)" },
  { tag: [t.comment, t.meta, t.deleted], color: "var(--hl-comment)" },
  { tag: t.invalid, textDecoration: "underline wavy" },
]);
