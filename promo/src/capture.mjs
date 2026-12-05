// Captures the real nodio UI for the film: the Svelte app on its in-browser mock backend (ui/lib/mock.ts),
// with the demo workspace from notes/ and the real Rust renderer (render-helper) answering render_note and
// format_tables, so tables compute and charts draw exactly as in the app. Writes PNGs (2x) to <outdir>.
// usage: node capture.mjs <outdir> [only-shot-prefix]
import { spawn } from "node:child_process";
import { mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { join, dirname, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { createInterface } from "node:readline";
import { createRequire } from "node:module";

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, "../..");
const { chromium } = createRequire(join(root, "package.json"))("playwright");
const [out, only = ""] = process.argv.slice(2);
if (!out) { console.error("usage: node capture.mjs <outdir> [prefix]"); process.exit(1); }
mkdirSync(out, { recursive: true });

/* the real renderer */
const helper = spawn(join(root, "target/promo/release/nodio-promo-render"), [], { stdio: ["pipe", "pipe", "inherit"] });
const queue = [];
createInterface({ input: helper.stdout }).on("line", l => queue.shift()(JSON.parse(l)));
const real = req => new Promise(res => { queue.push(res); helper.stdin.write(JSON.stringify(req) + "\n"); });

/* the UI */
const PORT = 1437;
const vite = spawn("npx", ["vite", "--port", String(PORT), "--strictPort"], { cwd: root, stdio: "ignore" });
const kill = () => { vite.kill(); helper.kill(); };
process.on("exit", kill);
for (let i = 0; i < 150; i++) {
  try { if ((await fetch(`http://localhost:${PORT}/`)).ok) break; } catch { /* starting */ }
  await new Promise(r => setTimeout(r, 200));
}

const notes = {};
(function walk(dir) {
  for (const n of readdirSync(dir)) {
    const p = join(dir, n);
    if (statSync(p).isDirectory()) walk(p); else if (n.endsWith(".md")) notes[relative(join(here, "notes"), p)] = readFileSync(p, "utf8");
  }
})(join(here, "notes"));

const W = 1600, H = 1000;
const browser = await chromium.launch();
const ctx = await browser.newContext({ viewport: { width: W, height: H }, deviceScaleFactor: 2, colorScheme: "dark" });
const page = await ctx.newPage();
await page.exposeFunction("__realRender", real);
// Wrap the mock's IPC: render_note and format_tables go to the real renderer.
// Bundled themes (themes/*.toml), parsed for the mock's get_theme.
const THEMES = {};
for (const f of readdirSync(join(root, "themes")).filter(f => f.endsWith(".toml"))) {
  const t = { name: f.slice(0, -5), dark: null, light: null };
  let sec = null;
  for (const l of readFileSync(join(root, "themes", f), "utf8").split("\n")) {
    const h = /^\[(dark|light)\]/.exec(l), kv = /^([\w-]+)\s*=\s*"([^"]*)"/.exec(l);
    if (h) sec = t[h[1]] = {}; else if (kv && sec) sec[kv[1]] = kv[2];
  }
  THEMES[t.name] = t;
}
await page.addInitScript(themes => {
  let internals;
  Object.defineProperty(window, "__TAURI_INTERNALS__", {
    configurable: true,
    get: () => internals,
    set(v) {
      internals = v;
      let inner;
      Object.defineProperty(v, "invoke", {
        configurable: true,
        get: () => async (cmd, args, opts) => {
          if (cmd === "render_note") return window.__realRender({ text: args.text, path: args.path, groups: args.groups ?? [] });
          if (cmd === "format_tables") return window.__realRender({ cmd: "format_tables", text: args.text, skipLine: args.skipLine ?? null });
          if (cmd === "list_themes") return Object.keys(themes);
          if (cmd === "get_theme" && themes[args.name]) return themes[args.name];
          const r = await inner(cmd, args, opts);
          if (cmd === "get_config") {
            Object.assign(r.ui, { sidebar_width: 220 });
            Object.assign(r.editor, { font_size: 11.5, max_line_width: 120, line_wrapping: false, spell_check: false });
            Object.assign(r.home, { widgets: ["recent", "tasks", "stats", "activity"] });
          }
          return r;
        },
        set: f => { inner = f; },
      });
    },
  });
}, THEMES);
await page.goto(`http://localhost:${PORT}/`);
await page.locator(".shell").waitFor();

// Replace the mock's sample workspace with the demo notes.
await page.evaluate(async notes => {
  const m = window.__nodioMock;
  for (const p of [...m.files.keys()]) m.files.delete(p);
  m.folders.clear();
  for (const p of Object.keys(notes)) { const d = p.split("/").slice(0, -1).join("/"); if (d) m.folders.add(d); }
  for (const [p, t] of Object.entries(notes)) await m.externalWrite(p, t);
  await m.emit("fs://changed", { paths: Object.keys(notes), structure: true });
}, notes);
await page.waitForTimeout(400);

async function setUi(patch) {
  await page.evaluate(async p => { const { app } = await import("/lib/stores.svelte.ts"); Object.assign(app.config.ui, p); }, patch);
  await page.waitForTimeout(150);
}
async function openNote(title) {
  await page.keyboard.press("Meta+KeyP");
  const pal = page.getByRole("dialog", { name: "Command palette" });
  await pal.getByRole("combobox").fill(title);
  await page.waitForTimeout(150);
  await page.keyboard.press("Enter");
  await page.locator(".cm-content").waitFor();
  await page.waitForTimeout(400);
}
let shots = 0;
async function shot(name) {
  if (only && !name.startsWith(only)) return;
  await page.mouse.move(W - 2, H - 2);
  await page.waitForTimeout(250);
  await page.screenshot({ path: join(out, `${name}.png`) });
  shots++;
}

const settle = (ms = 500) => page.waitForTimeout(ms);
const theme = (name, mode = "dark") => page.evaluate(async ([n, m]) => { const { app } = await import("/lib/stores.svelte.ts"); await app.applyTheme(n, m); }, [name, mode]);
// Where things are (centres in CSS pixels of the 1600x1000 window), for the film's camera: marks.js.
const marks = {};
async function mark(name, selector, text = "", which = "first") {
  marks[name] = await page.evaluate(([sel, txt, w]) => {
    let els = [...document.querySelectorAll(sel)].filter(e => !txt || e.textContent.includes(txt));
    const e = w === "last" ? els.at(-1) : els[0];
    if (!e) return null;
    const b = e.getBoundingClientRect();
    return [Math.round(b.x + b.width / 2), Math.round(b.y + b.height / 2), Math.round(b.width), Math.round(b.height)];
  }, [selector, text, which]);
  if (!marks[name]) console.warn(`no mark ${name} (${selector})`);
}

await setUi({ side_by_side: true, preview_visible: true, preview_split: 0.56, editor_full_width: true, preview_full_width: true });

await page.addStyleTag({ content: ":root { --nodio-editor-pad-x: 36px !important; } .editor-pane, .cm-editor { --nodio-editor-pad-x: 36px !important; }" });

/* budget: change a number, the table, the inline formulas and the chart follow */
await openNote("Q4 Budget");
await page.locator(".cm-content").click({ position: { x: 5, y: 5 } });
await page.keyboard.press("Meta+ArrowUp");
await settle();
await shot("budget-0");
await mark("check", ".preview-pane li.task input");
await mark("pvTools", ".preview-pane tr", "Tools");
await mark("pvTotal", ".preview-pane tr.summary");
await mark("inline", ".preview-pane p");
await mark("chart", ".preview-pane .nodio-chart-block");
await mark("edTitle", ".cm-line", "Q4 Budget");
// Select the 410 Tools spent in the editor: click just after it, then shift-left over it.
const at = await page.evaluate(() => {
  const line = [...document.querySelectorAll(".cm-line")].find(l => l.textContent.includes("| Tools"));
  const walker = document.createTreeWalker(line, NodeFilter.SHOW_TEXT);
  for (let n; (n = walker.nextNode());) {
    const i = n.data.indexOf("410");
    if (i >= 0) { const r = document.createRange(); r.setStart(n, i + 3); r.setEnd(n, i + 3); const b = r.getBoundingClientRect(); return [b.x, b.y + b.height / 2]; }
  }
});
marks.edTools = at.map(Math.round);
await page.mouse.click(at[0], at[1]);
for (let i = 0; i < 3; i++) await page.keyboard.press("Shift+ArrowLeft");
await settle(300);
console.log("selected:", JSON.stringify(await page.evaluate(() => getSelection().toString())));
await shot("budget-1");
let typed = "";
for (const ch of "860") {
  await page.keyboard.type(ch);
  typed += ch;
  await settle(700);
  await shot(`budget-2-${typed.length}`);
}
await page.keyboard.press("Escape");
await settle(900);
await shot("budget-3");

/* palette: jump to a note */
await page.keyboard.press("Meta+KeyK");
await settle(300);
await shot("pal-0");
await mark("palQ", "[role=dialog] [role=combobox]");
typed = "";
for (const ch of "launch") {
  await page.keyboard.type(ch);
  typed += ch;
  await settle(250);
  await shot(`pal-1-${typed.length}`);
}
await mark("palRow", "[role=dialog] [role=option]", "Launch Plan");
await page.keyboard.press("Enter");
await page.locator(".cm-content").waitFor();
await settle(900);
await shot("launch-0");
await mark("progress", ".preview-pane tr", "Progress");
await mark("launchBox", ".preview-pane tr", "Launch post");
await mark("launchTask", ".preview-pane li.task", "Schedule the post");
await mark("edLaunchTask", ".cm-line", "Schedule the post");

/* tasks: tick a box in the preview, the file updates */
await page.locator(".preview-pane input.cell-box").last().click();
await settle(900);
await shot("launch-1");
await page.locator(".preview-pane li.task:not(.done) input").first().click();
await settle(900);
await shot("launch-2");

/* charts */
await openNote("Running");
await settle(900);
await shot("running-0");
await mark("runChart", ".preview-pane .nodio-chart-block");
await mark("runTable", ".preview-pane .nodio-table");

/* the agent adds a task (the file changes outside the app) */
await page.evaluate(async t => window.__nodioMock.externalWrite("work/Q4 Budget.md", t), notes["work/Q4 Budget.md"]);
await openNote("Q4 Budget");
await settle(900);
await shot("agent-0");
await page.evaluate(async () => {
  const m = window.__nodioMock, p = "work/Q4 Budget.md";
  await m.externalWrite(p, m.files.get(p).replace(/\n*$/, "\n- [ ] Cut the marketing spend\n"));
});
await settle(1200);
await shot("agent-1");
await mark("agentTask", ".preview-pane li.task", "Cut the marketing");
await mark("edAgentTask", ".cm-line", "Cut the marketing");

/* themes */
await page.mouse.click(W - 5, H - 5);
for (const [n, m] of [["catppuccin"], ["gruvbox"], ["tokyo-night"], ["rose-pine"], ["everforest", "light"], ["nord"], ["kanagawa"], ["flexoki", "light"], ["1984"], ["nodio"]]) {
  await theme(n, m ?? "dark");
  await settle(500);
  await shot(`theme-${n}${m === "light" ? "-light" : ""}`);
  (marks.themes ??= []).push([`theme-${n}${m === "light" ? "-light" : ""}`, `${n}${m === "light" ? " · light" : ""}`,
    await page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue("--accent").trim())]);
}

if (!only) writeFileSync(join(out, "marks.js"), `window.MARKS = ${JSON.stringify(marks, null, 1)};\n`);
console.log(`${shots} shots in ${out}`);
await browser.close();
kill();
process.exit(0);
