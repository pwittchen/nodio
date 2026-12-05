// Renders src/film.html frame by frame through headless Chrome (DevTools protocol, no dependencies)
// and writes JPEG frames plus cues.json (the film's sound cues) to the output directory.
// usage: node film-render.mjs <outdir> [fromSecond] [toSecond] [step]
import { spawn } from "node:child_process";
import { mkdirSync, writeFileSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const [out, from = "0", to = "", step = "1"] = process.argv.slice(2);
if (!out) { console.error("usage: node film-render.mjs <outdir> [from] [to] [step]"); process.exit(1); }
mkdirSync(out, { recursive: true });

const CHROME = process.env.CHROME || "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const port = 9300 + Math.floor(Math.random() * 500);
const chrome = spawn(CHROME, [
  "--headless=new", "--disable-gpu", "--hide-scrollbars", "--allow-file-access-from-files", "--force-device-scale-factor=1",
  `--remote-debugging-port=${port}`, `--user-data-dir=${mkdtempSync(join(tmpdir(), "nodio-film-"))}`,
  "--window-size=1920,1080", "about:blank",
], { stdio: "ignore" });
process.on("exit", () => chrome.kill());

let target;
for (let i = 0; i < 100 && !target; i++) {
  try { target = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()).find(t => t.type === "page"); }
  catch { await new Promise(r => setTimeout(r, 100)); }
}
const ws = new WebSocket(target.webSocketDebuggerUrl);
await new Promise(r => ws.addEventListener("open", r, { once: true }));
let id = 0; const pending = new Map(), waiters = [];
ws.addEventListener("message", e => {
  const m = JSON.parse(e.data);
  if (m.id && pending.has(m.id)) { const { res, rej } = pending.get(m.id); pending.delete(m.id); m.error ? rej(new Error(m.error.message)) : res(m.result); }
  else if (m.method) waiters.filter(w => w.method === m.method).forEach(w => { waiters.splice(waiters.indexOf(w), 1); w.res(m.params); });
});
const send = (method, params = {}) => new Promise((res, rej) => { const i = ++id; pending.set(i, { res, rej }); ws.send(JSON.stringify({ id: i, method, params })); });
const once = method => new Promise(res => waiters.push({ method, res }));
const evaluate = async expr => {
  const r = await send("Runtime.evaluate", { expression: expr, awaitPromise: true, returnByValue: true });
  if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text);
  return r.result.value;
};

await send("Page.enable");
await send("Emulation.setDeviceMetricsOverride", { width: 1920, height: 1080, deviceScaleFactor: 1, mobile: false });
const loaded = once("Page.loadEventFired");
await send("Page.navigate", { url: `file://${join(here, "film.html")}` });
await loaded;
await evaluate("READY");
const film = await evaluate("({ duration: FILM.duration, fps: FILM.fps, cues: FILM.cues })");
writeFileSync(join(out, "cues.json"), JSON.stringify(film, null, 1));

const f0 = Math.round(+from * film.fps), f1 = to ? Math.round(+to * film.fps) : Math.round(film.duration * film.fps);
const t0 = Date.now();
for (let f = f0; f < f1; f += +step) {
  await evaluate(`renderFrame(${f / film.fps}); new Promise(r => requestAnimationFrame(() => r(true)))`);
  const { data } = await send("Page.captureScreenshot", { format: "jpeg", quality: 94 });
  writeFileSync(join(out, `f${String(f).padStart(5, "0")}.jpg`), Buffer.from(data, "base64"));
  if (f % 60 === 0) process.stdout.write(`frame ${f}/${f1}  ${((Date.now() - t0) / 1000).toFixed(0)}s\n`);
}
ws.close(); chrome.kill();
process.exit(0);
