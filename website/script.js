import { onThemeChange, pageIsDark } from "./theme.js";

const reducedMotion = matchMedia("(prefers-reduced-motion: reduce)").matches;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const $ = (id) => document.getElementById(id);
const esc = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

// ---------------------------------------------------------------------------------------------
// Theme palettes of the window preview: the built-in `nodio` palette (SPEC.md §10,
// ui/lib/theme.ts) and the bundled themes (themes/*.toml). Each entry:
// [bg, bg-sidebar, text, text-muted, border, accent, hl-title, hl-string, hl-number, hl-keyword].
// Nord is dark only.
const DARK = {
  nodio: ["#161618", "#1c1c1f", "#ededef", "#8a8a8f", "#2a2a2e", "#22d3ee", "#8fb2f5", "#9ccc8c", "#e3a26f", "#c792ea"],
  "1984": ["#0d0f31", "#070825", "#f1f1f1", "#7b7f86", "#181a1f", "#46bdff", "#96a1ff", "#df81fc", "#ff16b0", "#ff16b0"],
  ayu: ["#10141c", "#0d1017", "#bfbdb6", "#5a6378", "#1b1f29", "#e6b450", "#aad94c", "#aad94c", "#d2a6ff", "#ff8f40"],
  bluloco: ["#282c34", "#22252a", "#abb2bf", "#636d83", "#3d434f", "#3691ff", "#f9c859", "#f9c859", "#ff78f8", "#10b1fe"],
  catppuccin: ["#1e1e2e", "#181825", "#cdd6f4", "#9399b2", "#313244", "#cba6f7", "#89b4fa", "#a6e3a1", "#fab387", "#cba6f7"],
  everforest: ["#2d353b", "#232a2e", "#d3c6aa", "#859289", "#3d484d", "#a7c080", "#e69875", "#83c092", "#d699b6", "#e67e80"],
  flexoki: ["#100f0f", "#1c1b1a", "#cecdc3", "#878580", "#282726", "#4385be", "#da702c", "#3aa99f", "#8b7ec8", "#879a39"],
  github: ["#0d1117", "#010409", "#e6edf3", "#7d8590", "#30363d", "#2f81f7", "#79c0ff", "#a5d6ff", "#79c0ff", "#ff7b72"],
  gruvbox: ["#282828", "#1d2021", "#ebdbb2", "#928374", "#3c3836", "#83a598", "#fabd2f", "#b8bb26", "#d3869b", "#fb4934"],
  kanagawa: ["#1f1f28", "#181820", "#dcd7ba", "#727169", "#2a2a37", "#7fb4ca", "#7e9cd8", "#98bb6c", "#d27e99", "#957fb8"],
  modus: ["#000000", "#1e1e1e", "#ffffff", "#989898", "#303030", "#2fafff", "#feacd0", "#79a8ff", "#00bcff", "#b6a0ff"],
  nord: ["#2e3440", "#3b4252", "#d8dee9", "#7b88a1", "#434c5e", "#88c0d0", "#88c0d0", "#a3be8c", "#b48ead", "#81a1c1"],
  "rose-pine": ["#191724", "#1f1d2e", "#e0def4", "#908caa", "#26233a", "#c4a7e7", "#9ccfd8", "#f6c177", "#ebbcba", "#31748f"],
  solarized: ["#002b36", "#073642", "#839496", "#586e75", "#073642", "#268bd2", "#cb4b16", "#2aa198", "#d33682", "#859900"],
  "tokyo-night": ["#1a1b26", "#16161e", "#c0caf5", "#737aa2", "#292e42", "#7aa2f7", "#7aa2f7", "#9ece6a", "#ff9e64", "#bb9af7"],
  vitesse: ["#121212", "#121212", "#dbd7ca", "#959da5", "#191919", "#4d9375", "#4d9375", "#c98a7d", "#4c9a91", "#4d9375"],
  white: ["#000000", "#000000", "#ffffff", "#a8a8b1", "#1e1d27", "#7d46fc", "#ffffff", "#a8a8b1", "#ffffff", "#ffffff"],
  zenwritten: ["#191919", "#202020", "#bbbbbb", "#6d6d6d", "#2c2c2c", "#6099c0", "#c9c9c9", "#9b9b9b", "#bbbbbb", "#bbbbbb"],
};
const LIGHT = {
  nodio: ["#ffffff", "#f7f7f8", "#1d1d1f", "#8a8a8e", "#e6e6e8", "#0891b2", "#3b5bb5", "#3e7d4f", "#b0602a", "#a0469e"],
  "1984": ["#e4e5f5", "#dfe0f0", "#19152c", "#585d74", "#dcddec", "#ff16b0", "#4d5eff", "#c300ff", "#ff16b0", "#ff16b0"],
  ayu: ["#fcfcfc", "#f8f9fa", "#5c6166", "#828e9f", "#e1e5e9", "#f29718", "#86b300", "#86b300", "#a37acc", "#fa8532"],
  bluloco: ["#f9f9f9", "#e8e8e8", "#383a42", "#a0a1a7", "#d5d7d8", "#0099e1", "#c5a332", "#c5a332", "#ce33c0", "#0098dd"],
  catppuccin: ["#eff1f5", "#e6e9ef", "#4c4f69", "#6c6f85", "#ccd0da", "#8839ef", "#1e66f5", "#40a02b", "#fe640b", "#8839ef"],
  everforest: ["#fdf6e3", "#efebd4", "#5c6a72", "#939f91", "#e6e2cc", "#8da101", "#f57d26", "#35a77c", "#df69ba", "#f85552"],
  flexoki: ["#fffcf0", "#f2f0e5", "#100f0f", "#6f6e69", "#e6e4d9", "#205ea6", "#bc5215", "#24837b", "#5e409d", "#66800b"],
  github: ["#ffffff", "#f6f8fa", "#1f2328", "#656d76", "#d0d7de", "#0969da", "#0550ae", "#0a3069", "#0550ae", "#cf222e"],
  gruvbox: ["#fbf1c7", "#ebdbb2", "#3c3836", "#928374", "#d5c4a1", "#076678", "#b57614", "#79740e", "#8f3f71", "#9d0006"],
  kanagawa: ["#f2ecbc", "#e5ddb0", "#545464", "#8a8980", "#dcd5ac", "#6693bf", "#4d699b", "#6f894e", "#b35b79", "#624c83"],
  modus: ["#ffffff", "#f2f2f2", "#000000", "#595959", "#e0e0e0", "#0031a9", "#721045", "#3548cf", "#0000b0", "#531ab6"],
  "rose-pine": ["#faf4ed", "#fffaf3", "#575279", "#797593", "#f2e9e1", "#907aa9", "#56949f", "#ea9d34", "#d7827e", "#286983"],
  solarized: ["#fdf6e3", "#eee8d5", "#657b83", "#93a1a1", "#eee8d5", "#268bd2", "#cb4b16", "#2aa198", "#d33682", "#859900"],
  "tokyo-night": ["#e1e2e7", "#e9e9ed", "#3760bf", "#68709a", "#c4c8da", "#2e7de9", "#2e7de9", "#587539", "#b15c00", "#9854f1"],
  vitesse: ["#ffffff", "#ffffff", "#393a34", "#6a737d", "#f0f0f0", "#1c6b48", "#1c6b48", "#b56959", "#2f798a", "#1e754f"],
  white: ["#ffffff", "#ffffff", "#000000", "#6b7a88", "#e7ecf2", "#004bff", "#000000", "#6b7a88", "#000000", "#000000"],
  zenwritten: ["#eeeeee", "#e5e5e5", "#353535", "#8e8e8e", "#d8d8d8", "#286486", "#2c2c2c", "#5f5f5f", "#353535", "#353535"],
};
// The built-in chart-1 / chart-2 of each variant.
const BUILTIN_CHART = { dark: ["#22d3ee", "#818cf8"], light: ["#0e7490", "#4f46e5"] };

const rgb = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
const chroma = (h) => Math.max(...rgb(h)) - Math.min(...rgb(h));
const dist = (a, b) => rgb(a).reduce((s, v, i) => s + (v - rgb(b)[i]) ** 2, 0);

// The first two chart colors as the app derives them for a theme (ui/lib/theme.ts
// deriveChartColors): accent and highlight colors, skipping greys and near-duplicates.
function chartColors(t, variant, name) {
  if (name === "nodio") return BUILTIN_CHART[variant];
  const out = [];
  for (const c of [t[5], t[6], t[7], t[8], t[9]]) {
    if (out.length < 2 && chroma(c) >= 40 && !out.some((o) => dist(o, c) < 2500)) out.push(c);
  }
  for (const c of BUILTIN_CHART[variant]) if (out.length < 2 && !out.some((o) => dist(o, c) < 2500)) out.push(c);
  return out;
}

const win = $("win");
let themeName = "nodio";

function applyWinTheme() {
  const dark = pageIsDark() || !LIGHT[themeName];
  const variant = dark ? "dark" : "light";
  const t = dark ? DARK[themeName] : LIGHT[themeName];
  const [c1, c2] = chartColors(t, variant, themeName);
  const vars = {
    "--t-bg": t[0], "--t-side": t[1], "--t-fg": t[2], "--t-muted": t[3], "--t-border": t[4],
    "--t-accent": t[5], "--t-c1": c1, "--t-c2": c2, "--negative": dark ? "#f87171" : "#dc2626",
  };
  for (const [k, v] of Object.entries(vars)) win.style.setProperty(k, v);
}

const picker = $("theme-picker");
for (const [i, name] of ["nodio", ...Object.keys(DARK).filter((n) => n !== "nodio")].entries()) {
  if (i === 9) picker.append(document.createElement("br")); // two lines of 9, see .theme-picker
  const chip = document.createElement("button");
  chip.type = "button";
  chip.className = "theme-chip";
  chip.setAttribute("role", "radio");
  chip.setAttribute("aria-checked", String(name === themeName));
  chip.style.setProperty("--a", DARK[name][5]);
  chip.innerHTML = `<i></i>${name}`;
  chip.addEventListener("click", () => {
    themeName = name;
    picker.querySelectorAll(".theme-chip").forEach((c) => c.setAttribute("aria-checked", String(c === chip)));
    applyWinTheme();
  });
  picker.append(chip);
}
onThemeChange(applyWinTheme);

// ---------------------------------------------------------------------------------------------
// The note in the window: its Markdown source in the editor, with the Plan / Spent cells
// editable, and the preview evaluated from it the way nodio does (SPEC §8.3–8.7).
const rows = [
  ["Design", "4000", "3150"],
  ["Hosting", "1800", "1720"],
  ["Marketing", "2500", "2900"],
  ["Tools", "900", "410"],
];
const tasks = [
  ["Close the hosting contract", true],
  ["Review the design invoices", true],
  ["Cut the marketing spend", false],
];
const W = [9, 12, 13, 17]; // column widths of the source table (Area, Plan, Spent, Used)

const ref = (s) => esc(s).replace(/(\[@?\w+\]|\b[A-D]\d\b)/g, '<span class="ref">$1</span>');
const pad = (s, w) => s + " ".repeat(Math.max(0, w - s.length));
const row = (cells) => `| ${cells.join(" | ")} |`;
const line = (html, cls = "") => `<div class="l${cls ? " " + cls : ""}">${html}</div>`;
const cell = (r, c) =>
  `<span class="cell" contenteditable="plaintext-only" inputmode="decimal" data-r="${r}" data-c="${c}" ` +
  `style="width:${W[c]}ch;text-align:right" aria-label="${rows[r][0]} ${c === 1 ? "plan" : "spent"}">${rows[r][c]}</span>`;

function buildEditor() {
  const L = [];
  L.push(line(`<span class="mk"># </span><span class="h">Q4 Budget</span>`));
  L.push(line(""));
  L.push(line(`Plain Markdown, computed like a spreadsheet. We've spent <span class="code">\`=SUM(budget!<span class="ref">[Spent]</span>)\`</span> of <span class="code">\`=SUM(budget!<span class="ref">[Plan]</span>)\`</span> so far.`));
  L.push(line(""));
  L.push(line(`<span class="cm">&lt;!-- nodio:table id=budget format="Plan: 0 €; Spent: 0 €; Used: bar" --&gt;</span>`));
  L.push(line(esc(row(["Area", "Plan", "Spent", "Used"].map((h, i) => pad(h, W[i])))), "t"));
  L.push(line(esc(`|${"-".repeat(W[0] + 2)}|${"-".repeat(W[1] + 1)}:|${"-".repeat(W[2] + 1)}:|${"-".repeat(W[3] + 2)}|`), "t"));
  rows.forEach((r, i) => {
    L.push(line(`| ${esc(pad(r[0], W[0]))} | ${cell(i, 1)} | ${cell(i, 2)} | ${ref(pad("=[@Spent]/[@Plan]", W[3]))} |`, "t"));
  });
  L.push(line(`| ${pad("Total", W[0])} | ${ref(pad("=SUM([Plan])", W[1]))} | ${ref(pad("=SUM([Spent])", W[2]))} | ${ref(pad("=C5/B5", W[3]))} |`, "t"));
  L.push(line(""));
  for (const l of ["```chart", "type: bar", "data: budget", "x: Area", "y: Plan, Spent", "title: Plan vs spent", "```"]) {
    L.push(line(l.startsWith("```") ? `<span class="mk">${l}</span>` : esc(l)));
  }
  L.push(line(""));
  L.push(line(`<span class="mk">## </span><span class="h">Next steps</span>`));
  L.push(line(""));
  tasks.forEach(([text, done], i) => {
    L.push(line(`<span class="mk">- </span><span class="mk" id="tk${i}">${done ? "[x]" : "[ ]"}</span> ${esc(text)}`));
  });
  $("ed").innerHTML = L.join("");
}

// Cell values as nodio reads them: numbers (thousands separators and € allowed), blank or text.
function value(s) {
  const t = s.trim();
  if (t === "") return null;
  const n = Number(t.replace(/[\s,'€]/g, ""));
  return Number.isFinite(n) && /\d/.test(t) ? n : t;
}
const isNum = (v) => typeof v === "number";
const money = (n) => `${Math.round(n).toLocaleString("en-US")} €`;
const sum = (c) => rows.reduce((s, r) => s + (isNum(value(r[c])) ? value(r[c]) : 0), 0);

// `=[@Spent]/[@Plan]`: blank counts as 0 in arithmetic, text is #VALUE!.
function ratio(spent, plan) {
  if (!isNum(spent ?? 0) || !isNum(plan ?? 0)) return { err: "#VALUE!" };
  if (!plan) return { err: "#DIV/0!" };
  return { v: (spent ?? 0) / plan };
}
const showNum = (v) => (v === null ? "" : isNum(v) ? money(v) : esc(v));
function showBar(x) {
  if (x.err) return `<span class="err" title="${x.err === "#DIV/0!" ? "Division by zero" : "A value is not a number"}">${x.err}</span>`;
  const pct = Math.round(x.v * 100);
  return `<span class="bar${x.v > 1 ? " over" : ""}"><i style="width:${Math.max(0, Math.min(100, pct))}%"></i></span>${pct}%`;
}

function niceStep(max) {
  const raw = max / 3;
  const p = 10 ** Math.floor(Math.log10(raw || 1));
  return [1, 2, 2.5, 5, 10].map((m) => m * p).find((s) => s >= raw) ?? p * 10;
}
const tick = (v) => (v >= 1000 ? `${+(v / 1000).toFixed(1)}k` : `${v}`);

function chartSvg() {
  const vals = rows.map((r) => [value(r[1]), value(r[2])].map((v) => (isNum(v) ? Math.max(0, v) : 0)));
  const max = Math.max(1, ...vals.flat());
  const step = niceStep(max);
  const top = Math.ceil(max / step) * step;
  const [x0, x1, y0, y1] = [30, 360, 44, 158];
  const h = (v) => ((y1 - y0) * v) / top;
  let s = `<svg viewBox="0 0 364 176" role="img" aria-label="Plan vs spent, a bar chart">`;
  s += `<text class="ttl" x="0" y="11">Plan vs spent</text>`;
  s += `<rect x="0" y="22" width="7" height="7" rx="1.5" fill="var(--t-c1)"/><text x="11" y="29">Plan</text>`;
  s += `<rect x="44" y="22" width="7" height="7" rx="1.5" fill="var(--t-c2)"/><text x="55" y="29">Spent</text>`;
  for (let v = 0; v <= top + 1e-9; v += step) {
    const y = y1 - h(v);
    s += `<line class="grid" x1="${x0}" x2="${x1}" y1="${y}" y2="${y}"/><text x="${x0 - 6}" y="${y + 3}" text-anchor="end">${tick(v)}</text>`;
  }
  const band = (x1 - x0) / rows.length;
  const bw = Math.min(26, band * 0.3);
  rows.forEach((r, i) => {
    const cx = x0 + band * i + band / 2;
    vals[i].forEach((v, k) => {
      s += `<rect class="b" x="${cx - bw - 1 + k * (bw + 2)}" y="${y1 - h(v)}" width="${bw}" height="${h(v)}" rx="1.5" fill="var(--t-c${k + 1})"><title>${esc(r[0])} · ${k ? "Spent" : "Plan"}: ${money(v)}</title></rect>`;
    });
    s += `<text x="${cx}" y="${y1 + 13}" text-anchor="middle">${esc(r[0])}</text>`;
  });
  return s + "</svg>";
}

function renderPreview() {
  const totPlan = sum(1);
  const totSpent = sum(2);
  const body = rows.map((r) => {
    const plan = value(r[1]);
    const spent = value(r[2]);
    return `<tr><td>${esc(r[0])}</td><td class="r">${showNum(plan)}</td><td class="r">${showNum(spent)}</td><td>${showBar(ratio(spent, plan))}</td></tr>`;
  }).join("");
  const pv = $("pv");
  const scroll = pv.scrollTop;
  pv.innerHTML =
    `<h1>Q4 Budget</h1>` +
    `<p>Plain Markdown, computed like a spreadsheet. We've spent <span class="iv">${money(totSpent)}</span> of <span class="iv">${money(totPlan)}</span> so far.</p>` +
    `<table><thead><tr><th>Area</th><th class="r">Plan</th><th class="r">Spent</th><th>Used</th></tr></thead>` +
    `<tbody>${body}</tbody>` +
    `<tfoot><tr><td>Total</td><td class="r">${money(totPlan)}</td><td class="r">${money(totSpent)}</td><td>${showBar(ratio(totSpent, totPlan))}</td></tr></tfoot></table>` +
    `<div class="chart">${chartSvg()}</div>` +
    `<h2>Next steps</h2>` +
    `<ul class="tasks">${tasks.map(([t, d], i) =>
      `<li class="${d ? "done" : ""}"><input type="checkbox" data-i="${i}"${d ? " checked" : ""} aria-label="${esc(t)}"><span>${esc(t)}</span></li>`).join("")}</ul>`;
  pv.scrollTop = scroll;
}

buildEditor();
renderPreview();

const ed = $("ed");
ed.addEventListener("input", (e) => {
  const c = e.target.closest(".cell");
  if (!c) return;
  rows[+c.dataset.r][+c.dataset.c] = c.textContent;
  renderPreview();
});
ed.addEventListener("keydown", (e) => {
  if (e.key === "Enter" && e.target.closest(".cell")) {
    e.preventDefault();
    const cells = [...ed.querySelectorAll(".cell")];
    cells[(cells.indexOf(e.target) + 2) % cells.length]?.focus(); // down a row, like nodio
  }
});
ed.addEventListener("focusin", (e) => {
  const c = e.target.closest(".cell");
  if (c) getSelection().selectAllChildren(c);
});

// A checkbox in the preview rewrites its line in the source.
$("pv").addEventListener("change", (e) => {
  const box = e.target.closest("input[type=checkbox]");
  if (!box) return;
  const i = +box.dataset.i;
  tasks[i][1] = box.checked;
  const mark = $(`tk${i}`);
  mark.textContent = box.checked ? "[x]" : "[ ]";
  mark.classList.remove("flash");
  void mark.offsetWidth;
  mark.classList.add("flash");
  box.closest("li").classList.toggle("done", box.checked);
});

// The pencil and eye in the title bar show and hide the editor and the preview; one always shows.
// On a narrow page only one fits, so they switch between the two.
const narrow = matchMedia("(max-width: 760px)");
const tEd = $("t-ed");
const tPv = $("t-pv");
function syncToggles() {
  const both = win.dataset.ed === "1" && win.dataset.pv === "1";
  const edShown = win.dataset.ed === "1" && !(both && narrow.matches);
  const pvShown = win.dataset.pv === "1";
  tEd.classList.toggle("on", edShown);
  tPv.classList.toggle("on", pvShown);
  tEd.disabled = !narrow.matches && edShown && !pvShown;
  tPv.disabled = !narrow.matches && pvShown && !edShown;
}
tEd.addEventListener("click", () => {
  if (narrow.matches) Object.assign(win.dataset, { ed: "1", pv: tEd.classList.contains("on") ? "1" : "0" });
  else win.dataset.ed = win.dataset.ed === "1" ? "0" : "1";
  syncToggles();
});
tPv.addEventListener("click", () => {
  if (narrow.matches) Object.assign(win.dataset, { ed: "1", pv: tPv.classList.contains("on") && tEd.classList.contains("on") ? "0" : "1" });
  else win.dataset.pv = win.dataset.pv === "1" ? "0" : "1";
  syncToggles();
});
narrow.addEventListener("change", () => {
  Object.assign(win.dataset, { ed: "1", pv: "1" });
  syncToggles();
});
syncToggles();

// ---------------------------------------------------------------------------------------------
// Chart gallery: one small chart per type, drawn like nodio-chart draws them (hairline grid, no
// gradients), in this page's chart colors.
const C = (i) => `var(--ch-${i})`;
const grid = (ys) => ys.map((y) => `<line class="grid-l" x1="4" x2="196" y1="${y}" y2="${y}"/>`).join("");
function arcs(values, inner) {
  const total = values.reduce((a, b) => a + b, 0);
  let a = -Math.PI / 2;
  const [cx, cy, r] = [100, 60, 50];
  return values.map((v, i) => {
    const b = a + (v / total) * Math.PI * 2;
    const p = (ang, rad) => `${cx + rad * Math.cos(ang)} ${cy + rad * Math.sin(ang)}`;
    const large = b - a > Math.PI ? 1 : 0;
    const d = inner
      ? `M${p(a, r)}A${r} ${r} 0 ${large} 1 ${p(b, r)}L${p(b, inner)}A${inner} ${inner} 0 ${large} 0 ${p(a, inner)}Z`
      : `M${cx} ${cy}L${p(a, r)}A${r} ${r} 0 ${large} 1 ${p(b, r)}Z`;
    a = b;
    return `<path d="${d}" fill="${C(i + 1)}" stroke="var(--card)" stroke-width="1.5"/>`;
  }).join("");
}
const pts = (vals, x0, dx, base, k) => vals.map((v, i) => `${x0 + i * dx},${base - v * k}`);

const CHARTS = [
  ["bar", () => {
    const a = [5, 7, 4, 8, 6];
    const b = [4, 5, 5, 6, 7];
    return grid([20, 60, 100]) + a.map((v, i) =>
      `<rect x="${14 + i * 38}" y="${100 - v * 10}" width="12" height="${v * 10}" rx="1.5" fill="${C(1)}"/>` +
      `<rect x="${28 + i * 38}" y="${100 - b[i] * 10}" width="12" height="${b[i] * 10}" rx="1.5" fill="${C(2)}"/>`).join("");
  }],
  ["hbar", () => [9, 7, 5.5, 3.5, 2].map((v, i) =>
    `<rect x="8" y="${10 + i * 20}" width="${v * 20}" height="12" rx="1.5" fill="${C(1)}" opacity="${1 - i * 0.12}"/>`).join("")],
  ["line", () => {
    const a = pts([3, 5, 4, 7, 6, 8, 9], 10, 30, 100, 9);
    const b = pts([2, 3, 5, 4, 5, 4, 6], 10, 30, 100, 9);
    return grid([20, 60, 100]) +
      `<polyline points="${a.join(" ")}" fill="none" stroke="${C(1)}" stroke-width="2" stroke-linejoin="round"/>` +
      `<polyline points="${b.join(" ")}" fill="none" stroke="${C(2)}" stroke-width="2" stroke-linejoin="round"/>` +
      a.map((p) => `<circle cx="${p.split(",")[0]}" cy="${p.split(",")[1]}" r="2.5" fill="${C(1)}"/>`).join("");
  }],
  ["area", () => {
    const lo = [2, 3, 3, 4, 3, 5, 4];
    const hi = [4, 6, 5, 7, 8, 8, 9];
    const l = pts(lo, 10, 30, 100, 9);
    const h = pts(hi, 10, 30, 100, 9);
    return grid([20, 60, 100]) +
      `<polygon points="10,100 ${h.join(" ")} 190,100" fill="${C(2)}" opacity="0.55"/>` +
      `<polygon points="10,100 ${l.join(" ")} 190,100" fill="${C(1)}" opacity="0.8"/>`;
  }],
  ["pie", () => arcs([40, 25, 20, 15], 0)],
  ["donut", () => arcs([45, 30, 15, 10], 30)],
  ["scatter", () => grid([20, 60, 100]) + [[14, 88], [24, 80], [32, 84], [44, 70], [52, 74], [62, 62], [70, 66], [80, 54], [90, 58], [100, 46], [112, 50], [120, 40], [132, 42], [142, 30], [152, 36], [164, 24], [176, 28], [186, 16]]
    .map(([x, y], i) => `<circle cx="${x}" cy="${y}" r="3.5" fill="${C(i % 3 ? 1 : 2)}" opacity="0.85"/>`).join("")],
];

// A table with a sparkline in each row's last cell.
function sparkTable() {
  const series = [["Revenue", [3, 4, 3, 5, 6, 5, 7, 8], 1], ["Costs", [5, 5, 6, 5, 4, 5, 4, 3], 4], ["Users", [1, 2, 2, 3, 5, 6, 6, 8], 5]];
  let s = `<line class="grid-l" x1="4" x2="196" y1="30" y2="30"/>`;
  s += `<text x="8" y="22" font-size="10" font-weight="600" fill="var(--text)">Metric</text><text x="96" y="22" font-size="10" font-weight="600" fill="var(--text)">Trend</text>`;
  series.forEach(([name, vals, c], i) => {
    const y = 56 + i * 28;
    s += `<text x="8" y="${y}" font-size="10" fill="var(--text-muted)">${name}</text>`;
    s += `<polyline points="${vals.map((v, k) => `${96 + k * 13},${y + 2 - v * 2}`).join(" ")}" fill="none" stroke="${C(c)}" stroke-width="1.6" stroke-linejoin="round"/>`;
    if (i < 2) s += `<line class="grid-l" x1="4" x2="196" y1="${y + 10}" y2="${y + 10}"/>`;
  });
  return s;
}

const gallery = $("chart-grid");
gallery.innerHTML = CHARTS.map(([type, draw]) =>
  `<div class="chart-card reveal"><svg viewBox="0 0 200 120" role="img" aria-label="${type} chart">${draw()}</svg><code>type: <b>${type}</b></code></div>`).join("") +
  `<div class="chart-card reveal"><svg viewBox="0 0 200 120" role="img" aria-label="Sparklines in a table">${sparkTable()}</svg><code><b>=SPARK</b>(B2:B13)</code></div>`;

// ---------------------------------------------------------------------------------------------
// Install command: a click copies it.
document.querySelectorAll(".install-cmd").forEach((button) => {
  const label = button.ariaLabel;
  let timer;
  button.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(button.querySelector("code").textContent);
    } catch {
      return;
    }
    button.classList.add("copied");
    button.ariaLabel = "Copied";
    clearTimeout(timer);
    timer = setTimeout(() => {
      button.classList.remove("copied");
      button.ariaLabel = label;
    }, 1500);
  });
});

// ---------------------------------------------------------------------------------------------
// Scroll reveal, staggered within each section.
document.querySelectorAll("section").forEach((section) => {
  section.querySelectorAll(".reveal").forEach((el, i) => {
    el.style.setProperty("--delay", `${Math.min(i, 6) * 70}ms`);
  });
});

const observer = new IntersectionObserver(
  (entries) => {
    for (const entry of entries) {
      if (entry.isIntersecting) {
        entry.target.classList.add("in");
        entry.target.addEventListener("transitionend", () => entry.target.classList.add("done"), { once: true });
        observer.unobserve(entry.target);
      }
    }
  },
  { threshold: 0.12, rootMargin: "0px 0px -40px 0px" },
);
document.querySelectorAll(".reveal").forEach((el) => observer.observe(el));
observer.observe(document.querySelector(".showcase"));

// ---------------------------------------------------------------------------------------------
// Hero tagline types itself out.
const typed = document.querySelector(".typed");
const caret = document.querySelector(".caret-line");
if (typed && !reducedMotion) {
  const text = typed.dataset.type;
  typed.textContent = "";
  (async () => {
    await sleep(700);
    for (const ch of text) {
      typed.textContent += ch;
      await sleep(ch === " " && /[.]$/.test(typed.textContent.trim()) ? 260 : 45 + Math.random() * 60);
    }
    await sleep(1600);
    caret.style.visibility = "hidden";
  })();
} else {
  caret.style.visibility = "hidden";
}

// ---------------------------------------------------------------------------------------------
// Promo video: plays in a modal. The YouTube embed (privacy-enhanced mode) is created on open
// and removed on close, so nothing loads from YouTube until asked and playback stops on close.
const modal = document.querySelector(".video-modal");
if (modal) {
  const frame = modal.querySelector(".video-frame");

  document.querySelectorAll("[data-video]").forEach((link) => {
    link.addEventListener("click", (event) => {
      if (event.metaKey || event.ctrlKey || event.shiftKey || event.button !== 0) return;
      event.preventDefault();
      const iframe = document.createElement("iframe");
      iframe.src = `https://www.youtube-nocookie.com/embed/${link.dataset.video}?autoplay=1&rel=0&playsinline=1`;
      iframe.title = "nodio promo video";
      iframe.allow = "autoplay; encrypted-media; picture-in-picture; fullscreen";
      iframe.referrerPolicy = "strict-origin-when-cross-origin";
      frame.replaceChildren(iframe);
      modal.showModal();
    });
  });

  modal.querySelector(".video-close").addEventListener("click", () => modal.close());
  // A click on the backdrop (the dialog itself, outside the frame) closes it.
  modal.addEventListener("click", (event) => {
    if (event.target === modal) modal.close();
  });
  modal.addEventListener("close", () => frame.replaceChildren());
}
