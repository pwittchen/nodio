// 16px monochrome line icons, 1.5px stroke, drawn in the current text color (editor + preview).

const svg = (body: string) =>
  `<svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${body}</svg>`;

export const icons = {
  close: svg(`<path d="M4 4l8 8M12 4l-8 8"/>`),
  check: svg(`<path d="M3.5 8.5 6.5 11.5 12.5 4.5"/>`),
  chevronUp: svg(`<path d="M4 10l4-4 4 4"/>`),
  chevronDown: svg(`<path d="M4 6l4 4 4-4"/>`),
  chevronRight: svg(`<path d="M6 4l4 4-4 4"/>`),
  chevronLeft: svg(`<path d="M10 4 6 8l4 4"/>`),
  // Arrows out / in: a table at the preview's full width, or back in the readable column.
  widen: svg(`<path d="M1.75 8h4.5M14.25 8h-4.5M3.75 6 1.75 8l2 2M12.25 6l2 2-2 2"/><path d="M8 3.5v9" opacity=".5"/>`),
  narrow: svg(`<path d="M1.75 8h4.5M14.25 8h-4.5M4.25 6l2 2-2 2M11.75 6l-2 2 2 2"/><path d="M8 3.5v9" opacity=".5"/>`),
  sigma: svg(`<path d="M12 3.25H4.25L8.5 8l-4.25 4.75H12"/>`),
  chart: svg(`<path d="M2.25 13.75h11.5"/><path d="M4.5 11V7.5M8 11V4M11.5 11V8.75"/>`),
  csv: svg(`<rect x="2.25" y="2.75" width="11.5" height="10.5" rx="1.5"/><path d="M2.25 6.25h11.5M2.25 9.75h11.5M6.25 2.75v10.5"/>`),
  markdown: svg(`<rect x="1.75" y="3.75" width="12.5" height="8.5" rx="1.5"/><path d="M4.25 10V6l1.75 2 1.75-2v4M10.5 6v4M9.25 8.75l1.25 1.25 1.25-1.25"/>`),
  copy: svg(`<rect x="5.25" y="5.25" width="8.5" height="8.5" rx="1.5"/><path d="M10.75 5.25v-1.5a1.5 1.5 0 0 0-1.5-1.5h-5.5a1.5 1.5 0 0 0-1.5 1.5v5.5a1.5 1.5 0 0 0 1.5 1.5h1.5"/>`),
  image: svg(`<rect x="2.25" y="2.75" width="11.5" height="10.5" rx="1.5"/><circle cx="5.75" cy="6.25" r="1.1"/><path d="m2.75 12 3.75-3.75 2.25 2.25 1.5-1.5 3 3"/>`),
  download: svg(`<path d="M8 2.75v7.5M4.75 7 8 10.25 11.25 7M2.75 13.25h10.5"/>`),
  pencil: svg(`<path d="M10.5 2.75 13.25 5.5 6 12.75H3.25V10z"/><path d="M8.75 4.5 11.5 7.25"/>`),
  plus: svg(`<path d="M8 3.25v9.5M3.25 8h9.5"/>`),
  trash: svg(`<path d="M2.75 4.25h10.5M6.25 4.25V2.75h3.5v1.5M4.25 4.25l.6 8.6a1 1 0 0 0 1 .9h4.3a1 1 0 0 0 1-.9l.6-8.6"/>`),
  code: svg(`<path d="M5.25 4.5 1.75 8l3.5 3.5M10.75 4.5 14.25 8l-3.5 3.5"/>`),
};
