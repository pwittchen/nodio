// 16px monochrome line icons, 1.5px stroke, drawn in currentColor (SPEC §5.1).
// Each entry is the inner markup of a 16×16 viewBox; see components/Icon.svelte.

export const icons = {
  home: `<path d="M2.25 7.25 8 2.5l5.75 4.75"/><path d="M3.75 6.25v6.5a1 1 0 0 0 1 1h2V10.5h2.5v3.25h2a1 1 0 0 0 1-1v-6.5"/>`,
  library: `<path d="M2.75 2.75h2.5v10.5h-2.5zM6.75 2.75h2.5v10.5h-2.5z"/><path d="m10.6 3.4 2.4-.65 2.25 10.15-2.4.6z"/>`,
  search: `<circle cx="7" cy="7" r="4.25"/><path d="m10.25 10.25 3.5 3.5"/>`,
  plus: `<path d="M8 3.25v9.5M3.25 8h9.5"/>`,
  newNote: `<path d="M9 2.25H4.25a1.5 1.5 0 0 0-1.5 1.5v8.5a1.5 1.5 0 0 0 1.5 1.5h7.5a1.5 1.5 0 0 0 1.5-1.5V7"/><path d="M11.75 1.75v4.5M9.5 4h4.5"/>`,
  newFolder: `<path d="M7.25 13.75h-4a1.5 1.5 0 0 1-1.5-1.5v-7.75a1.5 1.5 0 0 1 1.5-1.5h2.6l1.5 1.6h5.4a1.5 1.5 0 0 1 1.5 1.5v2"/><path d="M11.75 9.25v4.5M9.5 11.5h4.5"/>`,
  folder: `<path d="M1.75 4.5a1.5 1.5 0 0 1 1.5-1.5h2.6l1.5 1.6h5.4a1.5 1.5 0 0 1 1.5 1.5v5.9a1.5 1.5 0 0 1-1.5 1.5h-9.5a1.5 1.5 0 0 1-1.5-1.5z"/>`,
  file: `<path d="M9.25 1.75H4.5A1.5 1.5 0 0 0 3 3.25v9.5a1.5 1.5 0 0 0 1.5 1.5h7a1.5 1.5 0 0 0 1.5-1.5V5.5z"/><path d="M9.25 1.75V5.5H13M5.75 8.75h4.5M5.75 11.25h3"/>`,
  chevron: `<path d="M6.25 4 10.25 8l-4 4"/>`,
  chevronDown: `<path d="M4 6.25 8 10.25l4-4"/>`,
  chevronUp: `<path d="M4 9.75 8 5.75l4 4"/>`,
  pin: `<path d="M9.75 1.75l4.5 4.5-2.1.7-2.4 2.4-.35 3.15-1.4 1.4L2.1 8l1.4-1.4 3.15-.35 2.4-2.4z"/><path d="M5.1 10.9 1.75 14.25"/>`,
  command: `<path d="M6 6h4v4H6zM6 6V4.25A1.75 1.75 0 1 0 4.25 6H6zM10 6V4.25A1.75 1.75 0 1 1 11.75 6H10zM6 10v1.75A1.75 1.75 0 1 1 4.25 10H6zM10 10v1.75A1.75 1.75 0 1 0 11.75 10H10z"/>`,
  eye: `<path d="M1.5 8s2.4-4.5 6.5-4.5S14.5 8 14.5 8s-2.4 4.5-6.5 4.5S1.5 8 1.5 8z"/><circle cx="8" cy="8" r="2"/>`,
  eyeOff: `<path d="M1.5 8s2.4-4.5 6.5-4.5S14.5 8 14.5 8s-2.4 4.5-6.5 4.5S1.5 8 1.5 8z"/><circle cx="8" cy="8" r="2"/><path d="m2.5 2.5 11 11"/>`,
  sun: `<circle cx="8" cy="8" r="2.75"/><path d="M8 1.5v1.25M8 13.25v1.25M1.5 8h1.25M13.25 8h1.25M3.4 3.4l.9.9M11.7 11.7l.9.9M3.4 12.6l.9-.9M11.7 4.3l.9-.9"/>`,
  moon: `<path d="M13.5 9.6A5.75 5.75 0 1 1 6.4 2.5a4.6 4.6 0 0 0 7.1 7.1z"/>`,
  contrast: `<circle cx="8" cy="8" r="5.75"/><path d="M8 2.25a5.75 5.75 0 0 1 0 11.5z" fill="currentColor" stroke="none"/>`,
  branch: `<circle cx="4.75" cy="3.75" r="1.5"/><circle cx="4.75" cy="12.25" r="1.5"/><circle cx="11.25" cy="5.25" r="1.5"/><path d="M4.75 5.25v5.5M11.25 6.75c0 2.5-2 3-4.75 3.75"/>`,
  github: `<path fill="currentColor" stroke="none" d="M8 1.2a6.8 6.8 0 0 0-2.15 13.25c.34.06.46-.15.46-.33v-1.2c-1.9.41-2.3-.8-2.3-.8-.31-.8-.76-1-.76-1-.62-.42.05-.41.05-.41.68.05 1.04.7 1.04.7.6 1.04 1.59.74 1.98.56.06-.44.24-.74.43-.9-1.51-.18-3.1-.76-3.1-3.37 0-.74.27-1.35.7-1.83-.07-.17-.3-.86.07-1.8 0 0 .57-.18 1.87.7a6.5 6.5 0 0 1 3.4 0c1.3-.88 1.87-.7 1.87-.7.37.94.14 1.63.07 1.8.44.48.7 1.09.7 1.83 0 2.62-1.6 3.19-3.11 3.36.24.21.46.62.46 1.25v1.86c0 .18.12.4.47.33A6.8 6.8 0 0 0 8 1.2z"/>`,
  // Settings: two sliders, the same icon as kayet's settings button.
  settings: `<path d="M1.75 4.5h7M12.5 4.5h1.75M1.75 11.5h1.75M7 11.5h7.25"/><circle cx="10.75" cy="4.5" r="1.75"/><circle cx="5.25" cy="11.5" r="1.75"/>`,
  sidebar: `<rect x="1.75" y="2.75" width="12.5" height="10.5" rx="2"/><path d="M6.25 2.75v10.5"/>`,
  notePanel: `<rect x="1.75" y="2.75" width="12.5" height="10.5" rx="2"/><path d="M9.75 2.75v10.5"/>`,
  arrowLeft: `<path d="M13 8H3.25M7.25 4 3.25 8l4 4"/>`,
  arrowRight: `<path d="M3 8h9.75M8.75 4l4 4-4 4"/>`,
  sync: `<path d="M13 6.5A5.25 5.25 0 0 0 3.4 5M3 9.5A5.25 5.25 0 0 0 12.6 11"/><path d="M3.25 2.5V5.25H6M12.75 13.5V10.75H10"/>`,
  trash: `<path d="M2.75 4.25h10.5M6.25 4.25V2.75h3.5v1.5M4.25 4.25l.6 8.6a1 1 0 0 0 1 .9h4.3a1 1 0 0 0 1-.9l.6-8.6"/>`,
  terminal: `<rect x="1.75" y="2.75" width="12.5" height="10.5" rx="2"/><path d="m4.75 6.25 2 1.75-2 1.75M8.5 10.25h2.75"/>`,
  // Transcription: record (microphone) and stop.
  mic: `<rect x="5.75" y="1.75" width="4.5" height="8" rx="2.25"/><path d="M3.25 7.75a4.75 4.75 0 0 0 9.5 0M8 12.5v1.75"/>`,
  stop: `<rect x="4" y="4" width="8" height="8" rx="1.75" fill="currentColor" stroke="none"/>`,
  plug: `<path d="M5.75 1.75v3M10.25 1.75v3M3.75 4.75h8.5v2.5a4.25 4.25 0 0 1-8.5 0zM8 11.5v2.75"/>`,
  grid: `<rect x="2.25" y="2.25" width="4.5" height="4.5" rx="1"/><rect x="9.25" y="2.25" width="4.5" height="4.5" rx="1"/><rect x="2.25" y="9.25" width="4.5" height="4.5" rx="1"/><rect x="9.25" y="9.25" width="4.5" height="4.5" rx="1"/>`,
  list: `<path d="M5.5 4h8M5.5 8h8M5.5 12h8"/><circle cx="2.75" cy="4" r=".6" fill="currentColor"/><circle cx="2.75" cy="8" r=".6" fill="currentColor"/><circle cx="2.75" cy="12" r=".6" fill="currentColor"/>`,
  more: `<circle cx="3.5" cy="8" r=".9" fill="currentColor" stroke="none"/><circle cx="8" cy="8" r=".9" fill="currentColor" stroke="none"/><circle cx="12.5" cy="8" r=".9" fill="currentColor" stroke="none"/>`,
  // Drag handle: two columns of three dots (home widgets).
  grip: `<circle cx="6" cy="3.75" r=".9" fill="currentColor" stroke="none"/><circle cx="10" cy="3.75" r=".9" fill="currentColor" stroke="none"/><circle cx="6" cy="8" r=".9" fill="currentColor" stroke="none"/><circle cx="10" cy="8" r=".9" fill="currentColor" stroke="none"/><circle cx="6" cy="12.25" r=".9" fill="currentColor" stroke="none"/><circle cx="10" cy="12.25" r=".9" fill="currentColor" stroke="none"/>`,
  close: `<path d="M4 4l8 8M12 4l-8 8"/>`,
  check: `<path d="M3.25 8.5 6.5 11.5l6.25-7"/>`,
  sliders: `<path d="M1.75 4.5h7M12.5 4.5h1.75M1.75 11.5h1.75M7 11.5h7.25"/><circle cx="10.75" cy="4.5" r="1.75"/><circle cx="5.25" cy="11.5" r="1.75"/>`,
  palette: `<path d="M8 1.75a6.25 6.25 0 0 0 0 12.5c.9 0 1.25-.6 1.25-1.15 0-.8-.75-1.1-.75-1.85 0-.7.55-1.25 1.25-1.25h1.5a3 3 0 0 0 3-3c0-2.9-2.8-5.25-6.25-5.25z"/><circle cx="5" cy="7.5" r=".8" fill="currentColor" stroke="none"/><circle cx="7.5" cy="4.75" r=".8" fill="currentColor" stroke="none"/><circle cx="10.75" cy="6" r=".8" fill="currentColor" stroke="none"/>`,
  pencil: `<path d="M10.5 2.75 13.25 5.5 6 12.75H3.25V10z"/><path d="M8.75 4.5 11.5 7.25"/>`,
  // Line numbers beside lines: code editor mode (kayet's icon).
  // Arrows out / in: widen the preview to the full pane, narrow it back to the readable column.
  widen: `<path d="M1.75 8h4.5M14.25 8h-4.5M3.75 6 1.75 8l2 2M12.25 6l2 2-2 2"/><path d="M8 3.5v9" opacity=".5"/>`,
  narrow: `<path d="M1.75 8h4.5M14.25 8h-4.5M4.25 6l2 2-2 2M11.75 6l-2 2 2 2"/><path d="M8 3.5v9" opacity=".5"/>`,
  // Line wrapping on (a line wraps back under itself) / off (lines run past the edge).
  wrap: `<path d="M2.25 3.75h11.5M2.25 8h9.25a2.25 2.25 0 0 1 0 4.5H8.5"/><path d="M10 11 8.5 12.5 10 14M2.25 12.25h3.5"/>`,
  // An open circle around a dot: zen mode (kayet's icon).
  zen: `<path d="M12.9 5.2A5.75 5.75 0 1 0 13.75 8.3"/><circle cx="8" cy="8" r=".9" fill="currentColor" stroke="none"/>`,
  noWrap: `<path d="M2.25 4.25h11.5M2.25 8h11.5M2.25 11.75h6.5"/><path d="M11 2.25v11.5" opacity=".5"/>`,
  // A screen on a stand with a play mark: present the note as slides (SPEC §8.10).
  present: `<rect x="1.75" y="2.25" width="12.5" height="8.5" rx="1.5"/><path d="M8 10.75v3M5.5 13.75h5M6.75 4.75v3.5l3-1.75z"/>`,
  chevronLeft: `<path d="M10 3.5 5.5 8l4.5 4.5"/>`,
  chevronRight: `<path d="M6 3.5 10.5 8 6 12.5"/>`,
  // Back to the first slide.
  toStart: `<path d="M3.5 3.5v9M12 3.5 7.5 8l4.5 4.5"/>`,
  pencilOff: `<path d="M10.5 2.75 13.25 5.5 6 12.75H3.25V10z"/><path d="M8.75 4.5 11.5 7.25"/><path d="m2.5 2.5 11 11"/>`,
  table: `<rect x="1.75" y="2.75" width="12.5" height="10.5" rx="1.5"/><path d="M1.75 6.25h12.5M1.75 9.75h12.5M6 6.25v7"/>`,
  info: `<circle cx="8" cy="8" r="5.75"/><path d="M8 7.25v3.5M8 5.1v.05"/>`,
  image: `<rect x="1.75" y="2.75" width="12.5" height="10.5" rx="1.5"/><circle cx="5.5" cy="6.25" r="1.1"/><path d="m2 12 3.75-3.5 2.5 2.25 2-1.75L14 12"/>`,
  external: `<path d="M9.25 2.75h4v4M13.25 2.75 7.5 8.5M11.25 9.5v3a1 1 0 0 1-1 1h-6.5a1 1 0 0 1-1-1v-6.5a1 1 0 0 1 1-1h3"/>`,
  copy: `<rect x="5.25" y="5.25" width="8.5" height="8.5" rx="1.5"/><path d="M10.75 5.25v-1.5a1.5 1.5 0 0 0-1.5-1.5h-5.5a1.5 1.5 0 0 0-1.5 1.5v5.5a1.5 1.5 0 0 0 1.5 1.5h1.5"/>`,
  // Weather (Weather widget).
  cloud: `<path d="M4.5 12.75a2.75 2.75 0 0 1-.3-5.48 4 4 0 0 1 7.7-.9 3.2 3.2 0 0 1-.4 6.38z"/>`,
  cloudSun: `<path d="M5.5 4.1a2.5 2.5 0 0 1 3.6.7M3.2 6.4a2.5 2.5 0 0 1 .4-1.2M5.25 1.5v.75M1.75 5h.75M2.75 2.5l.5.5M7.75 2.5l-.5.5"/><path d="M5.25 14a2.25 2.25 0 0 1-.25-4.48 3.4 3.4 0 0 1 6.5-.77A2.65 2.65 0 0 1 11.25 14z"/>`,
  cloudMoon: `<path d="M9.4 2.2a3 3 0 0 0 3.9 3.9 3.1 3.1 0 0 1-1 2"/><path d="M5.25 14a2.25 2.25 0 0 1-.25-4.48 3.4 3.4 0 0 1 6.5-.77A2.65 2.65 0 0 1 11.25 14z"/>`,
  fog: `<path d="M2.25 6h11.5M3.75 9h8.5M2.25 12h11.5"/>`,
  drizzle: `<path d="M4.5 9.75a2.75 2.75 0 0 1-.3-5.48 4 4 0 0 1 7.7-.9 3.2 3.2 0 0 1-.4 6.38z"/><path d="M5.5 12v.05M8 13v.05M10.5 12v.05"/>`,
  rain: `<path d="M4.5 9.75a2.75 2.75 0 0 1-.3-5.48 4 4 0 0 1 7.7-.9 3.2 3.2 0 0 1-.4 6.38z"/><path d="m5.75 11.5-.75 2M8.5 11.5l-.75 2M11.25 11.5l-.75 2"/>`,
  snow: `<path d="M4.5 9.75a2.75 2.75 0 0 1-.3-5.48 4 4 0 0 1 7.7-.9 3.2 3.2 0 0 1-.4 6.38z"/><path d="M5.5 12.5v.05M8 11.75v.05M10.5 12.5v.05M6.75 14.25v.05M9.25 14.25v.05"/>`,
  storm: `<path d="M4.5 9.75a2.75 2.75 0 0 1-.3-5.48 4 4 0 0 1 7.7-.9 3.2 3.2 0 0 1-.4 6.38z"/><path d="m8.5 8.5-1.5 2.75h2l-1.5 2.75"/>`,
} as const;

export type IconName = keyof typeof icons;
