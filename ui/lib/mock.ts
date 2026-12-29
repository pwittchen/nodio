// In-memory fake backend for running the UI outside Tauri (`npm run dev` in a browser, playwright).
// Implements every command of api.ts over a small pre-filled workspace by mocking Tauri's IPC.
// Exposed as window.__nodioMock for tests (files, call log, emit()).

import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { emit } from "@tauri-apps/api/event";
import { OPTION_COLORS } from "./api";
import type {
  ActivityDay,
  ColumnOption,
  Config,
  GitChange,
  GitFiles,
  GitInfo,
  GitSyncPlan,
  GitSyncResult,
  HomeData,
  McpStatus,
  NoteCommit,
  NoteMeta,
  Patch,
  Rendered,
  SearchResult,
  TableAction,
  TableInfo,
  TaskItem,
  Theme,
  TreeNode,
  WorkspaceState,
} from "./api";

const DAY = 86_400_000;

const WELCOME = `# Welcome to nodio

Your notes are plain Markdown files. Click a checkbox in the preview — the file updates.

- [x] Install nodio
- [ ] Write the first note
- [ ] Try the command palette (⌘K)

## Budget

<!-- nodio:table id=expenses -->
| Month | Category | Amount |
|-------|----------|-------:|
| Jan   | Rent     | 1200   |
| Jan   | Food     | 430.5  |
| Feb   | Rent     | 1200   |

## Chart

\`\`\`chart
type: bar
data: expenses
x: Month
y: Amount
\`\`\`

See [Lisbon](trips/Lisbon.md) for a trip plan.
`;

const LISBON = `# Lisbon

- [x] book flights
- [ ] hotel
- [ ] pastéis de nata

| Day | Cost |
|-----|-----:|
| Mon | 120  |
| Tue | 80   |
`;

const IDEAS = `# Ideas

Some ideas for later.

- [ ] A tiny Markdown app
- [ ] Learn to sail
`;

const MOCK_THEMES: Record<string, Theme> = {
  catppuccin: {
    name: "catppuccin",
    dark: {
      bg: "#1e1e2e", "bg-sidebar": "#181825", text: "#cdd6f4", "text-muted": "#9399b2", border: "#313244",
      accent: "#cba6f7", selection: "#9399b240", caret: "#f5e0dc", "hl-keyword": "#cba6f7", "hl-string": "#a6e3a1",
      "hl-number": "#fab387", "hl-title": "#89b4fa", "hl-comment": "#9399b2",
    },
    light: {
      bg: "#eff1f5", "bg-sidebar": "#e6e9ef", text: "#4c4f69", "text-muted": "#6c6f85", border: "#ccd0da",
      accent: "#8839ef", selection: "#7c7f9340", caret: "#dc8a78", "hl-keyword": "#8839ef", "hl-string": "#40a02b",
      "hl-number": "#fe640b", "hl-title": "#1e66f5", "hl-comment": "#7c7f93",
    },
  },
  "1984": {
    name: "1984",
    light: null,
    dark: {
      bg: "#0d0d17", "bg-sidebar": "#0a0a12", text: "#e0e0ff", "text-muted": "#7a7aa8", border: "#22223a",
      accent: "#ff4ea8", selection: "#ff4ea840", "hl-keyword": "#ff4ea8", "hl-string": "#4effc8", "hl-number": "#ffd84e",
      "hl-title": "#4ec5ff", "hl-comment": "#55557a",
    },
  },
};

export interface MockBackend {
  files: Map<string, string>;
  folders: Set<string>;
  calls: { cmd: string; args: unknown }[];
  config: Config;
  emit(event: string, payload: unknown): Promise<void>;
  /** Simulate an edit made outside the app (another editor / MCP). */
  externalWrite(path: string, text: string): Promise<void>;
  /** Change the mock repository's status (e.g. commits pushed from another machine). */
  setGit(patch: Partial<GitInfo>): Promise<void>;
}

declare global {
  interface Window {
    __nodioMock?: MockBackend;
  }
}

function lines(text: string): string[] {
  return text.split("\n");
}

function applyPatch(text: string, p: Patch): string {
  const ls = lines(text);
  ls.splice(p.from_line, p.to_line - p.from_line, ...p.lines);
  return ls.join("\n");
}

const TASK_RE = /^(\s*(?:[-*+]|\d+\.)\s+)\[( |x|X)\](\s+.*)?$/;

function titleOf(path: string, text: string): string {
  const fm = /^---\n[\s\S]*?^title:\s*(.+)$[\s\S]*?^---$/m.exec(text);
  if (fm && text.startsWith("---")) return fm[1].trim();
  const h = /^#[ \t]+(.+)$/m.exec(text);
  if (h && h[1].trim()) return h[1].trim();
  const base = path.split("/").pop()!;
  return base.replace(/\.(md|markdown)$/, "").replace(/_/g, " ");
}

function folderOf(path: string): string {
  const i = path.lastIndexOf("/");
  return i < 0 ? "" : path.slice(0, i);
}

function escapeHtml(s: string): string {
  return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

function inline(s: string, notePath: string): string {
  let out = escapeHtml(s);
  out = out.replace(/`([^`]+)`/g, "<code>$1</code>");
  out = out.replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>");
  out = out.replace(/(^|[^*])\*([^*]+)\*/g, "$1<em>$2</em>");
  out = out.replace(/~~([^~]+)~~/g, "<del>$1</del>");
  out = out.replace(/==(?=\S)([^=]+?)(?<=\S)==/g, "<mark>$1</mark>");
  out = out.replace(/!\[([^\]]*)\]\(([^)]+)\)/g, (_m, alt, src) => {
    const url = /^https?:/.test(src) ? src : "nodio-img://localhost/" + [folderOf(notePath), src].filter(Boolean).join("/");
    return `<img alt="${alt}" src="${url}">`;
  });
  out = out.replace(/\[([^\]]+)\]\(([^)]+)\)/g, (_m, label, href) => {
    if (/\.md$/.test(href) && !/^https?:/.test(href)) {
      const target = [folderOf(notePath), href].filter(Boolean).join("/");
      return `<a href="${href}" data-href="${href}" data-note="${target}">${label}</a>`;
    }
    return `<a href="${href}" data-href="${href}">${label}</a>`;
  });
  return out;
}

interface MockTable extends TableInfo {
  rows: string[][];
}

function splitRow(line: string): string[] {
  let s = line.trim();
  if (s.startsWith("|")) s = s.slice(1);
  if (s.endsWith("|")) s = s.slice(0, -1);
  return s.split("|").map((c) => c.trim());
}

/** The directive's `options` attribute: `Status: Todo, Done; Tags:` (like tables.rs). */
function parseOptions(attr: string): [string, string[]][] {
  return attr
    .split(";")
    .map((part) => part.split(/:(.*)/s))
    .filter((p) => p.length > 1 && p[0].trim())
    .map(([name, list]) => [name.trim(), [...new Set(list.split(",").map((o) => o.trim()).filter(Boolean))]]);
}

/** `Done=green` → { name, color } (known color names only, like ColumnOption::parse). */
function toOption(raw: string): ColumnOption {
  const m = /^(.*\S)\s*=\s*([a-z]+)$/i.exec(raw.trim());
  const color = m?.[2].toLowerCase();
  return m && (OPTION_COLORS as readonly string[]).includes(color!) ? { name: m[1].trim(), color: color! } : { name: raw.trim(), color: null };
}

const fromOption = (o: ColumnOption) => (o.color ? `${o.name}=${o.color}` : o.name);

function writeOptions(all: [string, string[]][]): string {
  return all.map(([h, o]) => (o.length ? `${h}: ${o.join(", ")}` : `${h}:`)).join("; ");
}

/** The table's directive line with `options` set for `column` (null removes it), or null for no directive. */
function directiveWithOptions(t: MockTable, ls: string[], column: string, options: string[] | null): string | null {
  const line = t.directive_line !== null ? ls[t.directive_line] : "<!-- nodio:table -->";
  const all = parseOptions(/options="([^"]*)"/.exec(line)?.[1] ?? "");
  const at = all.findIndex(([h]) => h.toLowerCase() === column.toLowerCase());
  if (options === null) {
    if (at >= 0) all.splice(at, 1);
  } else if (at >= 0) all[at] = [all[at][0], options];
  else all.push([column, options]);
  const rest = line.replace(/\s*options="[^"]*"/, "");
  const out = all.length ? rest.replace(/\s*-->$/, ` options="${writeOptions(all)}" -->`) : rest;
  return /^<!--\s*nodio:table\s*-->$/.test(out) ? null : out;
}

function findTables(text: string): MockTable[] {
  const ls = lines(text);
  const tables: MockTable[] = [];
  let inFence = false;
  for (let i = 0; i < ls.length; i++) {
    if (/^```/.test(ls[i])) inFence = !inFence;
    if (inFence) continue;
    if (/^\s*\|/.test(ls[i]) && i + 1 < ls.length && /^\s*\|?\s*:?-+/.test(ls[i + 1])) {
      const start = i;
      let end = i + 2;
      while (end < ls.length && /^\s*\|/.test(ls[end])) end++;
      const headers = splitRow(ls[start]);
      const rows = ls.slice(start + 2, end).map(splitRow);
      let d = start - 1;
      while (d >= 0 && ls[d].trim() === "") d--;
      const directive = d >= 0 && /<!--\s*nodio:table/.test(ls[d]) ? d : null;
      const id = directive !== null ? (/id=([\w-]+)/.exec(ls[directive])?.[1] ?? `table${tables.length + 1}`) : `table${tables.length + 1}`;
      const kinds = headers.map((_, c) => {
        const vals = rows.map((r) => r[c] ?? "").filter((v) => v && !v.startsWith("="));
        const nums = vals.filter((v) => /^-?[\d.,]+$/.test(v));
        return nums.length > 0 && nums.length >= vals.length / 2 ? ("number" as const) : ("text" as const);
      });
      const last = rows[rows.length - 1];
      const has_summary = !!last && last.slice(1).some((c) => c.startsWith("=")) && last.slice(1).every((c) => !c || c.startsWith("="));
      const declared = directive !== null ? parseOptions(/options="([^"]*)"/.exec(ls[directive])?.[1] ?? "") : [];
      const options = headers.map((h) => declared.find(([name]) => name.toLowerCase() === h.toLowerCase())?.[1].map(toOption) ?? null);
      tables.push({ index: tables.length, id, start_line: start, end_line: end, directive_line: directive, headers, kinds, has_summary, options, rows });
      i = end - 1;
    }
  }
  return tables;
}

function renderMarkdown(text: string, path: string, groups: [string, string][] = []): Rendered {
  const ls = lines(text);
  const html: string[] = [];
  const headings: Rendered["headings"] = [];
  const tables = findTables(text);
  let i = 0;
  if (ls[0] === "---") {
    const end = ls.indexOf("---", 1);
    if (end > 0) i = end + 1;
  }
  let chartIndex = 0;
  let para: { line: number; text: string[] } | null = null;
  let list: string[] | null = null;
  const flushPara = () => {
    if (para) html.push(`<p data-line="${para.line}" data-end="${para.line + para.text.length}">${inline(para.text.join(" "), path)}</p>`);
    para = null;
  };
  const flushList = () => {
    if (list) html.push(`<ul>${list.join("")}</ul>`);
    list = null;
  };
  while (i < ls.length) {
    const line = ls[i];
    const table = tables.find((t) => t.start_line === i);
    if (table) {
      flushPara();
      flushList();
      const th = table.headers.map((h, c) => `<th data-col="${c}">${inline(h, path)}</th>`).join("");
      const row = (r: string[], ri: number) => {
        const summary = table.has_summary && ri === table.rows.length - 1;
        const tds = table.headers
          .map((_, c) => {
            const v = r[c] ?? "";
            const num = table.kinds[c] === "number" ? " num" : "";
            if (/^\[( |x|X)\]$/.test(v)) {
              return `<td data-row="${ri}" data-col="${c}"><input type="checkbox" class="cell-box" data-table="${table.index}" data-row="${ri}" data-col="${c}"${v !== "[ ]" ? " checked" : ""}></td>`;
            }
            const opts = table.options[c];
            if (opts && !summary && !v.startsWith("=")) {
              const i = opts.findIndex((o) => o.name === v);
              const tone = i < 0 ? "tag-none" : opts[i].color ? `tag-${opts[i].color}` : `tag-${(i % 8) + 1}`;
              const tag = v ? `<span class="nodio-tag ${tone}">${escapeHtml(v)}</span>` : "";
              return `<td class="select" data-row="${ri}" data-col="${c}">${tag}</td>`;
            }
            if (v.startsWith("=")) return `<td class="formula${num}" data-row="${ri}" data-col="${c}" title="${escapeHtml(v)}">${escapeHtml(v)}</td>`;
            return `<td class="${num.trim()}" data-row="${ri}" data-col="${c}">${inline(v, path)}</td>`;
          })
          .join("");
        return `<tr${summary ? ' class="summary"' : ""} data-line="${table.start_line + 2 + ri}">${tds}</tr>`;
      };
      const head = `<thead><tr>${th}</tr></thead>`;
      const groupBy = groups.find(([id]) => id === table.id)?.[1];
      const col = groupBy ? table.headers.findIndex((h) => h.toLowerCase() === groupBy.toLowerCase()) : -1;
      const dataCount = table.rows.length - (table.has_summary ? 1 : 0);
      if (col >= 0 && dataCount > 0) {
        // Like the Rust renderer (crates/nodio-core/src/groups.rs), without re-evaluating summaries.
        const byValue = new Map<string, number[]>();
        for (let ri = 0; ri < dataCount; ri++) {
          const key = (table.rows[ri][col] ?? "").trim();
          byValue.set(key, [...(byValue.get(key) ?? []), ri]);
        }
        const keys = [...byValue.keys()].sort((a, b) => (a === "" ? 1 : b === "" ? -1 : a.localeCompare(b, undefined, { numeric: true })));
        const parts = keys.map((k, g) => {
          const rows = byValue.get(k)!.map((ri) => row(table.rows[ri], ri));
          if (table.has_summary) rows.push(row(table.rows[table.rows.length - 1], table.rows.length - 1));
          const name = k ? escapeHtml(k) : "No value";
          return `<div class="nodio-table nodio-group" data-table="${table.index}" data-group="${g}"><div class="nodio-group-head"><span class="nodio-group-name${k ? "" : " empty"}">${name}</span><span class="nodio-group-count">${byValue.get(k)!.length}</span></div><table>${head}<tbody>${rows.join("")}</tbody></table></div>`;
        });
        html.push(`<div class="nodio-table-groups" data-table="${table.index}" data-line="${i}" data-group-col="${col}">${parts.join("")}</div>`);
      } else {
        const body = table.rows.map(row).join("");
        html.push(`<div class="nodio-table" data-table="${table.index}" data-line="${i}"><table>${head}<tbody>${body}</tbody></table></div>`);
      }
      i = table.end_line;
      continue;
    }
    const fence = /^```(\w*)/.exec(line);
    if (fence) {
      flushPara();
      flushList();
      const start = i;
      i++;
      const body: string[] = [];
      while (i < ls.length && !/^```/.test(ls[i])) body.push(ls[i++]);
      i++;
      if (fence[1] === "chart") {
        const k = chartIndex++;
        html.push(
          `<div class="nodio-chart-block" data-line="${start}" data-end="${i}" data-chart="${k}"><svg class="nodio-chart" viewBox="0 0 300 120" width="300" height="120">` +
            `<rect x="20" y="40" width="60" height="70" fill="var(--chart-1)" data-tip="Jan: 1630.5"/>` +
            `<rect x="120" y="60" width="60" height="50" fill="var(--chart-1)" data-tip="Feb: 1200"/></svg></div>`,
        );
      } else html.push(`<pre data-line="${start}" data-end="${i}"><code>${escapeHtml(body.join("\n"))}</code></pre>`);
      continue;
    }
    const h = /^(#{1,6})\s+(.*)$/.exec(line);
    if (h) {
      flushPara();
      flushList();
      headings.push({ level: h[1].length, text: h[2].trim(), line: i });
      html.push(`<h${h[1].length} data-line="${i}" data-end="${i + 1}">${inline(h[2], path)}</h${h[1].length}>`);
      i++;
      continue;
    }
    const task = TASK_RE.exec(line);
    const bullet = /^\s*(?:[-*+]|\d+\.)\s+(.*)$/.exec(line);
    if (task || bullet) {
      flushPara();
      list ??= [];
      if (task) {
        const done = task[2] !== " ";
        (list as string[]).push(
          `<li class="task${done ? " done" : ""}" data-line="${i}" data-end="${i + 1}"><input type="checkbox" class="task-box" data-line="${i}"${done ? " checked" : ""}> ${inline((task[3] ?? "").trim(), path)}</li>`,
        );
      } else (list as string[]).push(`<li data-line="${i}" data-end="${i + 1}">${inline(bullet![1], path)}</li>`);
      i++;
      continue;
    }
    if (line.trim() === "" || /^<!--/.test(line.trim())) {
      flushPara();
      flushList();
      i++;
      continue;
    }
    flushList();
    if (!para) para = { line: i, text: [] };
    (para as { line: number; text: string[] }).text.push(line.trim());
    i++;
  }
  flushPara();
  flushList();
  const words = text.split(/\s+/).filter(Boolean).length;
  return {
    html: html.join("\n"),
    title: titleOf(path, text),
    headings,
    tables: tables.map(({ rows: _rows, ...t }) => t),
    words,
    large: false,
    backlinks: [],
    links: [],
    tasks: ls.flatMap((l, line) => {
      const t = TASK_RE.exec(l);
      return t ? [{ line, text: (t[3] ?? "").trim(), checked: t[2] !== " " }] : [];
    }),
  };
}

/** Workspace path a relative link of `notePath` points to (no fragment), or null. */
function resolveLink(notePath: string, href: string): string | null {
  if (/^[a-z][a-z0-9+.-]*:/i.test(href) || href.startsWith("#") || href.startsWith("/")) return null;
  const parts = folderOf(notePath).split("/").filter(Boolean);
  for (const seg of decodeURIComponent(href.split(/[#?]/)[0]).split("/")) {
    if (seg === "..") parts.pop();
    else if (seg && seg !== ".") parts.push(seg);
  }
  return parts.join("/") || null;
}

/** Relative path from a folder to a workspace path. */
function relativeTo(dir: string, to: string): string {
  const from = dir.split("/").filter(Boolean);
  const target = to.split("/");
  let common = 0;
  while (common < from.length && common < target.length - 1 && from[common] === target[common]) common++;
  return [...from.slice(common).map(() => ".."), ...target.slice(common)].join("/");
}

const LINK_RE = /(?<!!)\[[^\]]*\]\((<[^>]+>|[^)\s]+)/g;

function slug(title: string): string {
  return title
    .replace(/[\s/:.,&+_]+/g, "_")
    .replace(/[^\p{L}\p{N}\-_]/gu, "")
    .replace(/_+/g, "_")
    .replace(/^_|_$/g, "")
    .slice(0, 80)
    .replace(/_$/, "");
}

export function installMock(): MockBackend {
  const now = Date.now();
  const files = new Map<string, string>();
  const meta = new Map<string, { modified: number; created: number }>();
  const folders = new Set<string>(["trips", "work"]);
  const images = new Map<string, number>([["trips/.img/old-photo.png", 48_210]]);
  const trashStack: { files: [string, string][]; folders: string[] }[] = [];
  const calls: { cmd: string; args: unknown }[] = [];
  const params = new URLSearchParams(location.search);

  const put = (path: string, text: string, age = 0) => {
    files.set(path, text);
    const m = meta.get(path);
    meta.set(path, { modified: now - age, created: m?.created ?? now - age - DAY });
  };
  put("Welcome.md", WELCOME, 60_000);
  put("trips/Lisbon.md", LISBON, 3 * DAY);
  put("work/Ideas.md", IDEAS, 9 * DAY);
  for (let k = 0; k < 6; k++) put(`work/Log ${k + 1}.md`, `# Log ${k + 1}\n\nEntry ${k + 1}.\n`, (k * 11 + 2) * DAY);

  const config: Config = {
    workspace: { path: "/Users/mock/Documents/nodio", recent: ["/Users/mock/Documents/nodio", "/Users/mock/work-notes"] },
    home: { screen: "summary", note: "", widgets: ["recent", "tasks", "stats", "activity"], beside: [], below: [], temperature_unit: "celsius" },
    ui: {
      theme: "nodio", mode: "system", sidebar_visible: true, sidebar_width: 248, note_panel_visible: false, note_panel_width: 240, preview_visible: true, side_by_side: false, preview_editing: true, preview_split: 0.5,
      library_view: "list", strike_done_tasks: true, clickable_links: true, ui_font_size: 13, editor_full_width: false, preview_full_width: false, home_full_width: false, transparency: false, presentation: true, presentation_steps: true,
    },
    sidebar: { sort: "name", show_other_files: false },
    notes: { autosave: true, rename_from_title: true, update_links: true, daily_folder: "Daily", templates_folder: "Templates" },
    editor: {
      font_family: "mono", font_size: 15, line_height: 1.6, max_line_width: 72, line_numbers: false, line_wrapping: true,
      spell_check: true,
      smart_markdown: true, table_autoformat: true, vim: false,
    },
    sheets: { decimal_separator: ".", thousands_separator: ",", currency: "", date_format: "YYYY-MM-DD", inline_formulas: true },
    mcp: { enabled: false, access: "read", port: 7339 },
    transcription: { enabled: params.get("transcription") === "on", microphone: true, system_audio: true, folder: "Recordings", language: "" },
    updates: { check_automatically: true },
  };
  let state: WorkspaceState = {
    pinned: [], expanded: [], last_note: null, history: [], library_sort: "modified", library_desc: true,
    library_folder: null, library_tag: null, recent_commands: [], user_named: [], table_groups: {}, wide_tables: {}, wide_charts: {}, sheet_columns: {},
  };
  let workspace: { path: string; name: string } | null = params.has("welcome") ? null : { path: config.workspace.path, name: "nodio" };
  let token = "nodio_mock_token_0123456789";
  let mcpRunning = false;
  let cliInstalled = false;
  // Transcription (SPEC §4.9): ?model=ready starts with the speech model downloaded,
  // ?transcription=on also turns transcription on.
  /** `?mic=granted|denied`; undetermined by default (asking grants it). */
  let micAccess = (params.get("mic") ?? "undetermined") as "granted" | "denied" | "undetermined";
  let modelState: "absent" | "downloading" | "ready" = params.get("model") === "ready" || params.get("transcription") === "on" ? "ready" : "absent";
  const MODEL_SIZE = 1_614_794_610;
  const modelStatus = () => ({
    name: "Whisper large-v3-turbo",
    state: modelState,
    size: MODEL_SIZE,
    downloaded: modelState === "downloading" ? MODEL_SIZE / 2 : 0,
    error: null,
    path: "/Users/mock/.nodio/models/whisper-large-v3-turbo",
  });
  const idleRecording = { state: "idle", started_at: null, elapsed_ms: 0, sources: [] as string[], pending_secs: 0 };
  let recording: { state: string; started_at: number | null; elapsed_ms: number; sources: string[]; pending_secs: number } =
    params.get("recording") === "on" ? { state: "recording", started_at: Date.now(), elapsed_ms: 0, sources: ["microphone", "system audio"], pending_secs: 0 } : { ...idleRecording };

  const mcpStatus = (): McpStatus => ({
    enabled: config.mcp.enabled,
    running: mcpRunning,
    url: mcpRunning ? `http://127.0.0.1:${config.mcp.port}/mcp` : null,
    port: mcpRunning ? config.mcp.port : null,
    clients: mcpRunning ? 1 : 0,
    token: config.mcp.enabled ? token : null,
    access: config.mcp.access,
    error: null,
  });

  const git: GitInfo = {
    root: "/Users/mock/Documents/nodio",
    branch: "main",
    head_short: "a1b2c3d",
    remote_url: "git@github.com:someone/notes.git",
    is_github: true,
    github_url: "https://github.com/someone/notes/tree/main",
    dirty: 2,
    ahead: 1,
    behind: 0,
    upstream: "origin/main",
    last_commit: { subject: "Update budget", time: now - 2 * 3_600_000 },
  };

  // The two changed files of `git.dirty`: an edited note and a new one.
  const gitFiles: GitFiles = {
    paths: { "Welcome.md": "modified", "work/Ideas.md": "added", work: "added" },
    trees: {},
  };

  const fsChanged = (paths: string[], structure: boolean) => {
    setTimeout(() => emit("fs://changed", { paths, structure }), 0);
  };

  const notes = (): NoteMeta[] =>
    [...files.entries()].map(([path, text]) => {
      const m = meta.get(path)!;
      const body = text.replace(/^#.*$/m, "").replace(/[#*`|>-]/g, " ").replace(/\s+/g, " ").trim();
      const tasks = lines(text).map((l) => TASK_RE.exec(l)).filter(Boolean) as RegExpExecArray[];
      return {
        path,
        title: titleOf(path, text),
        folder: folderOf(path),
        tags: /#(\w+)/.exec(body)?.slice(1) ?? [],
        modified: m.modified,
        created: m.created,
        words: text.split(/\s+/).filter(Boolean).length,
        excerpt: body.slice(0, 140),
        first_image: null,
        tasks_open: tasks.filter((t) => t[2] === " ").length,
        tasks_done: tasks.filter((t) => t[2] !== " ").length,
      };
    });

  const tree = (): TreeNode => {
    const root: TreeNode = { name: "nodio", path: "", kind: "folder", title: "nodio", modified: now, children: [] };
    const dirNode = (dir: string): TreeNode => {
      if (dir === "") return root;
      const parent = dirNode(folderOf(dir));
      let n = parent.children.find((c) => c.path === dir);
      if (!n) {
        n = { name: dir.split("/").pop()!, path: dir, kind: "folder", title: dir.split("/").pop()!, modified: now, children: [] };
        parent.children.push(n);
      }
      return n;
    };
    for (const f of [...folders].sort()) dirNode(f);
    for (const [path, text] of files) {
      dirNode(folderOf(path)).children.push({
        name: path.split("/").pop()!, path, kind: "note", title: titleOf(path, text), modified: meta.get(path)!.modified, children: [],
      });
    }
    const sort = (n: TreeNode) => {
      n.children.sort((a, b) =>
        a.kind !== b.kind ? (a.kind === "folder" ? -1 : 1) : (a.kind === "folder" ? a.name : a.title).localeCompare(b.kind === "folder" ? b.name : b.title, undefined, { numeric: true, sensitivity: "base" }),
      );
      n.children.forEach(sort);
    };
    sort(root);
    return root;
  };

  const unique = (dir: string, base: string, sep = " "): string => {
    let name = base;
    for (let k = 2; files.has(dir ? `${dir}/${name}.md` : `${name}.md`); k++) name = `${base}${sep}${k}`;
    return dir ? `${dir}/${name}.md` : `${name}.md`;
  };

  const tasks = (): TaskItem[] => {
    const out: TaskItem[] = [];
    for (const [path, text] of files) {
      lines(text).forEach((l, line) => {
        const t = TASK_RE.exec(l);
        if (t) out.push({ path, title: titleOf(path, text), line, text: (t[3] ?? "").trim(), checked: t[2] !== " ", modified: meta.get(path)!.modified });
      });
    }
    return out.sort((a, b) => b.modified - a.modified);
  };

  const movePath = (from: string, to: string) => {
    for (const [p, t] of [...files]) {
      if (p === from || p.startsWith(from + "/")) {
        const n = to + p.slice(from.length);
        files.delete(p);
        files.set(n, t);
        meta.set(n, meta.get(p)!);
        meta.delete(p);
      }
    }
    for (const f of [...folders]) {
      if (f === from || f.startsWith(from + "/")) {
        folders.delete(f);
        folders.add(to + f.slice(from.length));
      }
    }
  };

  /** Notes linking to `path` (SPEC §4.2), as the Rust index does. */
  const backlinksOf = (path: string): Rendered["backlinks"] => {
    const out: Rendered["backlinks"] = [];
    for (const [p, text] of files) {
      if (p === path) continue;
      const ls = lines(text);
      const line = ls.findIndex((l) => [...l.matchAll(LINK_RE)].some((m) => resolveLink(p, m[1].replace(/^<|>$/g, "")) === path));
      if (line >= 0) out.push({ path: p, title: titleOf(p, text), line, context: ls[line].trim() });
    }
    return out.sort((a, b) => a.title.localeCompare(b.title));
  };

  /** Existing notes `text` (the note at `path`) links to. */
  const linksOf = (path: string, text: string): Rendered["links"] => {
    const targets = new Set([...text.matchAll(LINK_RE)].map((m) => resolveLink(path, m[1].replace(/^<|>$/g, ""))));
    return [...files]
      .filter(([p]) => p !== path && targets.has(p))
      .map(([p, t]) => ({ path: p, title: titleOf(p, t) }))
      .sort((a, b) => a.title.localeCompare(b.title));
  };

  /** Commits of Welcome.md, the only note with a history here. */
  const history: NoteCommit[] = Array.from({ length: 10 }, (_, k) => ({
    hash: String(k).repeat(40),
    time: now - (k + 1) * DAY,
    author: "Mock",
    subject: k === 9 ? "Add Welcome.md" : `Update Welcome.md (${9 - k})`,
    path: "Welcome.md",
  }));

  /** After `from` became `to`: rewrites links to what moved, and the moved notes' own links. */
  const relink = (from: string, to: string) => {
    const moved = (p: string) => (p === from ? to : p.startsWith(from + "/") ? to + p.slice(from.length) : null);
    let count = 0;
    for (const [path, text] of [...files]) {
      const before = path === to ? from : path.startsWith(to + "/") ? from + path.slice(to.length) : path;
      const next = text.replace(LINK_RE, (m, dest: string) => {
        const angle = dest.startsWith("<");
        const raw = angle ? dest.slice(1, -1) : dest;
        const target = resolveLink(before, raw);
        if (!target || !/\.md$/.test(target)) return m;
        const now = moved(target) ?? target;
        if (resolveLink(path, raw) === now) return m;
        const hash = raw.includes("#") ? raw.slice(raw.indexOf("#")) : "";
        const rel = relativeTo(folderOf(path), now);
        return m.slice(0, m.length - dest.length) + (angle ? `<${rel}${hash}>` : rel.replace(/ /g, "%20") + hash);
      });
      if (next !== text) {
        files.set(path, next);
        count++;
      }
    }
    if (count) setTimeout(() => emit("notice", { message: `Updated links in ${count} ${count === 1 ? "note" : "notes"}`, kind: "info", action: null }), 0);
  };

  const templatesFolder = () => config.notes.templates_folder.replace(/^\/+|\/+$/g, "");
  const isTemplate = (path: string) => !!templatesFolder() && path.toLowerCase().startsWith(templatesFolder().toLowerCase() + "/");

  const tableAction = (text: string, index: number, action: TableAction): Patch | null => {
    const t = findTables(text)[index];
    if (!t) return null;
    const ls = lines(text);
    switch (action.kind) {
      case "toggle_summary": {
        if (t.has_summary) return { from_line: t.end_line - 1, to_line: t.end_line, lines: [] };
        const cells = t.headers.map((_, c) => (c === 0 ? "Total" : t.kinds[c] === "number" ? `=SUM(${String.fromCharCode(65 + c)})` : ""));
        return { from_line: t.end_line, to_line: t.end_line, lines: [`| ${cells.join(" | ")} |`] };
      }
      case "sort": {
        const data = ls.slice(t.start_line + 2, t.end_line - (t.has_summary ? 1 : 0));
        const key = (l: string) => splitRow(l)[action.column] ?? "";
        data.sort((a, b) => {
          const x = key(a);
          const y = key(b);
          const nx = Number(x);
          const ny = Number(y);
          const c = !isNaN(nx) && !isNaN(ny) ? nx - ny : x.localeCompare(y);
          return action.desc ? -c : c;
        });
        return { from_line: t.start_line + 2, to_line: t.start_line + 2 + data.length, lines: data };
      }
      case "insert_chart":
        return { from_line: t.end_line, to_line: t.end_line, lines: ["", "```chart", "type: bar", `data: ${t.id}`, `x: ${t.headers[0]}`, `y: ${t.headers.filter((_, c) => t.kinds[c] === "number").join(", ")}`, "```"] };
      case "column_options": {
        const name = t.headers[action.column];
        if (name === undefined) return null;
        const data = t.rows.slice(0, t.rows.length - (t.has_summary ? 1 : 0));
        const seeded = action.options?.length ? action.options : data.map((r) => r[action.column] ?? "").filter((v) => v && !v.startsWith("=") && !/^\[( |x|X)\]$/.test(v));
        const list = action.options === null ? null : [...new Set(seeded)];
        const d = directiveWithOptions(t, ls, name, list);
        if (t.directive_line !== null) return { from_line: t.directive_line, to_line: t.directive_line + 1, lines: d === null ? [] : [d] };
        return d === null ? null : { from_line: t.start_line, to_line: t.start_line, lines: [d] };
      }
      case "option_color": {
        const opts = t.options[action.column];
        if (!opts || t.directive_line === null || !opts.some((o) => o.name === action.option)) return null;
        const list = opts.map((o) => fromOption(o.name === action.option ? { name: o.name, color: action.color } : o));
        const d = directiveWithOptions(t, ls, t.headers[action.column], list);
        return { from_line: t.directive_line, to_line: t.directive_line + 1, lines: d === null ? [] : [d] };
      }
      case "select_option": {
        const opts = t.options[action.column];
        if (!opts) return null;
        const line = t.start_line + 2 + action.row;
        const cells = splitRow(ls[line]);
        cells[action.column] = action.value;
        const row = `| ${cells.join(" | ")} |`;
        if (!action.value || opts.some((o) => o.name === action.value) || t.directive_line === null) return { from_line: line, to_line: line + 1, lines: [row] };
        const d = directiveWithOptions(t, ls, t.headers[action.column], [...opts.map(fromOption), action.value]) ?? ls[t.directive_line];
        return { from_line: t.directive_line, to_line: line + 1, lines: [d, ...ls.slice(t.directive_line + 1, line), row] };
      }
      case "insert_row": {
        const data = t.rows.length - (t.has_summary ? 1 : 0);
        const at = Math.min(action.below ? action.row + 1 : action.row, data);
        return { from_line: t.start_line + 2 + at, to_line: t.start_line + 2 + at, lines: [`|${t.headers.map(() => "   |").join("")}`] };
      }
      case "delete_row": {
        if (action.row >= t.rows.length) return null;
        const line = t.start_line + 2 + action.row;
        return { from_line: line, to_line: line + 1, lines: [] };
      }
      case "toggle_cell": {
        const line = t.start_line + 2 + action.row;
        const cells = splitRow(ls[line]);
        cells[action.column] = cells[action.column] === "[ ]" ? "[x]" : "[ ]";
        return { from_line: line, to_line: line + 1, lines: [`| ${cells.join(" | ")} |`] };
      }
      default:
        return null;
    }
  };

  const tableCsv = (text: string, index: number) => {
    const t = findTables(text)[index];
    if (!t) return "";
    return [t.headers, ...t.rows].map((r) => r.map((c) => (/[",]/.test(c) ? `"${c.replace(/"/g, '""')}"` : c)).join(",")).join("\n");
  };

  const handlers: Record<string, (a: Record<string, any>) => unknown> = {
    startup: () => ({
      config,
      workspace,
      missing_workspace: params.has("missing") ? "/Users/mock/Gone" : null,
      state,
      config_path: "/Users/mock/.nodio/config.toml",
      version: "0.1.0-mock",
      default_workspace: "/Users/mock/.nodio/workspace",
    }),
    get_config: () => config,
    set_config: (a) => {
      Object.assign(config, structuredClone(a.config));
      if (modelState !== "ready") config.transcription.enabled = false;
      return config;
    },
    set_state: (a) => {
      state = structuredClone(a.state);
    },
    open_workspace: (a) => {
      workspace = { path: a.path, name: a.path.split("/").filter(Boolean).pop() ?? a.path };
      config.workspace.path = a.path;
      config.workspace.recent = [a.path, ...config.workspace.recent.filter((p) => p !== a.path)].slice(0, 5);
      return { info: workspace, state };
    },
    remove_workspace: (a) => {
      if (workspace && a.path === workspace.path) throw new Error("The open workspace can't be removed.");
      config.workspace.recent = config.workspace.recent.filter((p) => p !== a.path);
      return config;
    },
    create_default_workspace: () => {
      workspace = { path: "/Users/mock/.nodio/workspace", name: "nodio" };
      config.workspace.path = workspace.path;
      return { info: workspace, state };
    },
    list_tree: () => tree(),
    list_notes: () => notes(),
    list_folders: () => ["", ...[...folders].sort()],
    read_note: (a) => {
      const t = files.get(a.path);
      if (t === undefined) throw new Error(`No such note: ${a.path}`);
      return t;
    },
    write_note: (a) => {
      put(a.path, a.text);
    },
    create_note: (a) => {
      const path = unique(a.dir, "Untitled");
      put(path, "# ");
      fsChanged([path], true);
      return path;
    },
    create_spreadsheet: (a) => {
      const path = unique(a.dir, "Spreadsheet", "_");
      put(path, "---\nview: spreadsheet\n---\n\n|     |     |     |\n| --- | --- | --- |\n|     |     |     |\n");
      fsChanged([path], true);
      return path;
    },
    create_presentation: (a) => {
      const path = unique(a.dir, "Slides", "_");
      put(path, "---\nview: slides\n---\n\n# \n\n---\n\n");
      fsChanged([path], true);
      return path;
    },
    create_note_titled: (a) => {
      const s = slug(a.title);
      const path = s ? unique(a.dir, s, "_") : unique(a.dir, "Untitled");
      put(path, `# ${a.title}\n`);
      fsChanged([path], true);
      return path;
    },
    daily_note: (a) => {
      const dir = config.notes.daily_folder.replace(/^\/+|\/+$/g, "");
      const path = dir ? `${dir}/${a.date}.md` : `${a.date}.md`;
      if (files.has(path)) return { path, created: false };
      const tpl = templatesFolder() ? files.get(`${templatesFolder()}/Daily.md`) : undefined;
      const fill = (t: string) => t.replace(/\{\{\s*(date|time|title)\s*\}\}/gi, (_m, k: string) => (k.toLowerCase() === "time" ? a.time : a.date));
      put(path, tpl !== undefined ? fill(tpl) : `# ${a.date}\n\n`);
      if (dir) folders.add(dir);
      fsChanged([path], true);
      return { path, created: true };
    },
    create_from_template: (a) => {
      const tpl = files.get(a.template);
      if (tpl === undefined) throw new Error("No such template");
      const text = tpl.replace(/\{\{\s*(date|time|title)\s*\}\}/gi, (_m, k: string) => ({ date: a.date, time: a.time, title: "" })[k.toLowerCase() as "date"]);
      const h = /^#\s+(.+)$/m.exec(text);
      const s = h ? slug(h[1]) : "";
      const path = s ? unique(a.dir, s, "_") : unique(a.dir, "Untitled");
      put(path, text);
      fsChanged([path], true);
      return { path, created: true };
    },
    create_folder: (a) => {
      const path = a.dir ? `${a.dir}/${a.name}` : a.name;
      folders.add(path);
      fsChanged([path], true);
      return path;
    },
    rename: (a) => {
      const dir = folderOf(a.path);
      const isNote = files.has(a.path);
      const next = isNote ? (dir ? `${dir}/${a.name}.md` : `${a.name}.md`) : dir ? `${dir}/${a.name}` : a.name;
      if (next !== a.path && (files.has(next) || folders.has(next))) throw new Error(`“${a.name}” already exists`);
      movePath(a.path, next);
      if (config.notes.update_links) relink(a.path, next);
      fsChanged([a.path, next], true);
      return next;
    },
    rename_from_title: (a) => {
      const stem = a.path.split("/").pop()!.replace(/\.(md|markdown)$/, "");
      if (/^\d{4}-\d{2}-\d{2}$/.test(stem)) return null; // a daily note keeps its name
      const follows =
        /^Untitled( \d+)?$/.test(stem) || (a.previous != null && slug(titleOf(a.path, a.previous)) === stem.replace(/ /g, "_"));
      if (!follows) return null;
      const h = /^#[ \t]+(.+)$/m.exec(a.text);
      if (!h) return null;
      const s = slug(h[1]);
      if (!s || s === stem) return null;
      const dir = folderOf(a.path);
      const wanted = dir ? `${dir}/${s}.md` : `${s}.md`;
      const next = files.has(wanted) ? unique(dir, s, "_") : wanted;
      movePath(a.path, next);
      fsChanged([a.path, next], true);
      return next;
    },
    move_entry: (a) => {
      const name = a.path.split("/").pop()!;
      const next = a.destDir ? `${a.destDir}/${name}` : name;
      if (next === a.path) return next;
      movePath(a.path, next);
      if (config.notes.update_links) relink(a.path, next);
      fsChanged([a.path, next], true);
      return next;
    },
    duplicate: (a) => {
      const base = a.path.split("/").pop()!.replace(/\.md$/, "");
      const next = unique(folderOf(a.path), `${base} copy`);
      put(next, files.get(a.path) ?? "");
      fsChanged([next], true);
      return next;
    },
    count_notes: (a) => [...files.keys()].filter((p) => p.startsWith(a.path + "/")).length,
    exclusive_images: (a) => (a.path === "trips/Lisbon.md" ? 1 : 0),
    trash: (a) => {
      const entry = { files: [] as [string, string][], folders: [] as string[] };
      for (const [p, t] of [...files]) if (p === a.path || p.startsWith(a.path + "/")) {
        entry.files.push([p, t]);
        files.delete(p);
      }
      for (const f of [...folders]) if (f === a.path || f.startsWith(a.path + "/")) {
        entry.folders.push(f);
        folders.delete(f);
      }
      trashStack.push(entry);
      fsChanged([a.path], true);
    },
    undo_trash: () => {
      const e = trashStack.pop();
      if (!e) throw new Error("Nothing to restore");
      for (const f of e.folders) folders.add(f);
      for (const [p, t] of e.files) put(p, t);
      fsChanged(e.files.map(([p]) => p), true);
    },
    import_image: (a) => {
      const ext = "path" in a.source ? String(a.source.path).split(".").pop() : a.source.ext;
      const rel = `.img/image-${Date.now()}.${ext}`;
      images.set([folderOf(a.note), rel].filter(Boolean).join("/"), 1000);
      return rel;
    },
    import_files: (a) => {
      const created: string[] = [];
      for (const p of a.paths as string[]) {
        if (p.endsWith(".md")) {
          const path = unique(a.dir, p.split("/").pop()!.replace(/\.md$/, ""));
          put(path, `# ${p.split("/").pop()!.replace(/\.md$/, "")}\n`);
          created.push(path);
        }
      }
      fsChanged(created, true);
      return created;
    },
    unused_images: () => [...images.entries()].map(([path, size]) => ({ path, url: "data:image/svg+xml;utf8," + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="40" height="30"><rect width="40" height="30" fill="#8a8a8e"/></svg>'), size })),
    trash_images: (a) => {
      for (const p of a.paths) images.delete(p);
    },
    download_remote_images: () => null,
    weather: () => ({ city: "Lisbon", temperature: 17.6, high: 19.2, low: 12.4, code: 2, is_day: true }),
    render_note: (a) => ({ ...renderMarkdown(a.text, a.path, a.groups ?? []), backlinks: backlinksOf(a.path), links: linksOf(a.path, a.text) }),
    toggle_task: (a) => {
      const l = lines(a.text)[a.line];
      const t = l !== undefined ? TASK_RE.exec(l) : null;
      if (!t) return null;
      const next = `${t[1]}[${t[2] === " " ? "x" : " "}]${t[3] ?? ""}`;
      return { from_line: a.line, to_line: a.line + 1, lines: [next] };
    },
    toggle_task_on_disk: (a) => {
      const text = files.get(a.path);
      if (text === undefined) throw new Error("No such note");
      const ls = lines(text);
      const t = TASK_RE.exec(ls[a.line] ?? "");
      if (!t || (t[3] ?? "").trim() !== a.expected) throw new Error("The task changed on disk");
      ls[a.line] = `${t[1]}[${t[2] === " " ? "x" : " "}]${t[3] ?? ""}`;
      put(a.path, ls.join("\n"));
      fsChanged([a.path], false);
    },
    table_action: (a) => tableAction(a.text, a.table, a.action),
    format_tables: () => [],
    eval_formula: (a) => ({ display: String(a.formula).startsWith("=SUM") ? "2830.5" : "…", error: null }),
    functions: () => [
      { name: "SUM", signature: "SUM(range)", help: "Adds numbers" },
      { name: "AVG", signature: "AVG(range)", help: "Average of numbers" },
      { name: "COUNT", signature: "COUNT(range)", help: "Counts numbers" },
    ],
    table_csv: (a) => tableCsv(a.text, a.table),
    table_markdown: (a) => {
      const t = findTables(a.text)[a.table];
      return t ? lines(a.text).slice(t.start_line, t.end_line).join("\n") : "";
    },
    search: (a): SearchResult[] => {
      const q: string = a.query;
      const cs = /[A-Z]/.test(q);
      const out: SearchResult[] = [];
      for (const [path, saved] of files) {
        const text = path === a.openPath && a.openText !== null ? a.openText : saved;
        const hits = lines(text)
          .map((l, line) => {
            const hay = cs ? l : l.toLowerCase();
            const needle = cs ? q : q.toLowerCase();
            const at = hay.indexOf(needle);
            return at < 0 ? null : { line, text: l, ranges: [[at, at + q.length]] as [number, number][] };
          })
          .filter((h): h is NonNullable<typeof h> => h !== null)
          .slice(0, 3);
        if (hits.length) out.push({ path, title: titleOf(path, text), folder: folderOf(path), hits });
      }
      return out;
    },
    home_data: (): HomeData => {
      const isoDay = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
      const ns = notes();
      const ts = tasks().filter((t) => !isTemplate(t.path));
      const activity: ActivityDay[] = [];
      const today = new Date();
      today.setHours(0, 0, 0, 0);
      for (let d = 111; d >= 0; d--) {
        const day = new Date(today.getTime() - d * DAY);
        const iso = isoDay(day);
        const touched = ns.filter((n) => {
          const m = new Date(n.modified);
          m.setHours(0, 0, 0, 0);
          return m.getTime() === day.getTime();
        });
        const extra = (d * 7) % 5 === 0 ? (d % 3) + 1 : 0;
        activity.push({ date: iso, count: touched.length + extra, notes: touched.map((n) => n.path) });
      }
      const top = new Map<string, number>();
      for (const n of ns) {
        const f = n.folder.split("/")[0] || "(root)";
        top.set(f, (top.get(f) ?? 0) + 1);
      }
      return {
        name: workspace?.name ?? "nodio",
        notes: ns.length,
        folders: folders.size,
        words: ns.reduce((s, n) => s + n.words, 0),
        images: images.size,
        tables: [...files.values()].reduce((s, t) => s + findTables(t).length, 0),
        charts: [...files.values()].reduce((s, t) => s + (t.match(/^```chart/gm)?.length ?? 0), 0),
        reading_minutes: Math.max(1, Math.round(ns.reduce((s, n) => s + n.words, 0) / 230)),
        recent: [...ns].sort((a, b) => b.modified - a.modified).slice(0, 8),
        pinned: state.pinned.map((p) => ns.find((n) => n.path === p)).filter((n): n is NoteMeta => !!n),
        tasks_open: ts.filter((t) => !t.checked).length,
        tasks_done: ts.filter((t) => t.checked).length,
        tasks: ts.filter((t) => !t.checked).slice(0, 10),
        activity,
        folders_chart: [...top.entries()].map(([name, count]) => ({ name, count })).sort((a, b) => b.count - a.count),
        git,
        daily: (() => {
          const dir = config.notes.daily_folder.replace(/^\/+|\/+$/g, "").toLowerCase();
          const date = isoDay(today);
          const daily = ns
            .map((n) => ({ n, m: /^(?:(.*)\/)?(\d{4}-\d{2}-\d{2})\.md$/i.exec(n.path) }))
            .filter((d) => d.m && (d.m[1] ?? "").toLowerCase() === dir)
            .map((d) => ({ note: d.n, date: d.m![2] }));
          const note = daily.find((d) => d.date === date)?.note ?? null;
          const previous = daily.filter((d) => d.date < date).sort((a, b) => b.date.localeCompare(a.date))[0]?.note ?? null;
          const own = note ? ts.filter((t) => t.path === note.path).sort((a, b) => Number(a.checked) - Number(b.checked) || a.line - b.line) : [];
          return { date, note, tasks: own, previous };
        })(),
      };
    },
    list_tasks: (a) => tasks().filter((t) => !isTemplate(t.path) && (a.status === "all" || (a.status === "done") === t.checked)),
    git_status: () => git,
    git_files: () => structuredClone(gitFiles),
    note_history: (a) => history.filter((c) => c.path === a.path),
    note_version: (a) => `# Welcome to nodio\n\nVersion ${String(a.hash)[0]} of this note.\n`,
    git_sync_plan: (): GitSyncPlan => {
      const changes = Object.entries(gitFiles.paths)
        .filter(([p]) => p.endsWith(".md"))
        .map(([path, s]) => ({ kind: s === "added" ? "added" : "modified", path, from: null }) as GitChange);
      const name = (p: string) => p.split("/").pop();
      const message =
        changes.length === 0
          ? ""
          : changes.length === 1
            ? `Update ${name(changes[0].path)}`
            : `Sync ${changes.length} files\n\n${changes.map((c) => `- ${c.kind === "added" ? "Add" : "Update"}: ${c.path}`).join("\n")}`;
      return { changes, message, branch: git.branch, push_to: "origin/main", ahead: git.ahead, pull_from: git.upstream, conflicts: [] };
    },
    git_sync: (a): GitSyncResult => {
      const committed = git.dirty > 0;
      if (!committed && !git.upstream) throw new Error("Nothing to sync");
      const pulled = git.behind;
      const pushed = committed || git.ahead > 0;
      const message = committed ? String(a.message).trim() : "";
      if (committed) git.last_commit = { subject: message.split("\n")[0], time: Date.now() };
      git.dirty = 0;
      git.ahead = 0;
      git.behind = 0;
      gitFiles.paths = {};
      setTimeout(() => emit("git://changed", { ...git }), 0);
      return { commit: committed ? "f00ba47" : null, message, pushed_to: pushed ? "origin/main" : null, push_error: null, pulled, pull_error: null };
    },
    git_discard: () => {
      git.dirty = 0;
      gitFiles.paths = {};
      setTimeout(() => emit("git://changed", { ...git }), 0);
      return null;
    },
    list_themes: () => Object.keys(MOCK_THEMES),
    get_theme: (a) => {
      const t = MOCK_THEMES[a.name];
      if (!t) throw new Error(`Unknown theme ${a.name}`);
      return t;
    },
    export_html: () => undefined,
    export_html_string: (a) => `<!doctype html><html><body>${renderMarkdown(a.text, a.path).html}</body></html>`,
    print_html: () => undefined,
    export_csv: () => undefined,
    set_traffic_lights: () => undefined,
    reveal_in_finder: () => undefined,
    open_with_default_app: () => undefined,
    kayet_installed: () => new URLSearchParams(location.search).has("kayet"),
    open_in_kayet: () => undefined,
    open_url: () => undefined,
    absolute_path: (a) => `${workspace?.path ?? ""}/${a.path}`,
    read_config_text: () => `[ui]\ntheme = "${config.ui.theme}"\nmode = "${config.ui.mode}"\n`,
    write_config_text: (a) => {
      const theme = /theme\s*=\s*"([^"]*)"/.exec(a.text)?.[1];
      const mode = /mode\s*=\s*"([^"]*)"/.exec(a.text)?.[1];
      if (theme) config.ui.theme = theme;
      if (mode === "light" || mode === "dark" || mode === "system") config.ui.mode = mode;
      return config;
    },
    mcp_set_enabled: (a) => {
      config.mcp.enabled = a.enabled;
      mcpRunning = a.enabled;
      const s = mcpStatus();
      setTimeout(() => emit("mcp://status", s), 0);
      return s;
    },
    mcp_status: () => mcpStatus(),
    mcp_regenerate_token: () => {
      token = "nodio_mock_token_" + Math.random().toString(36).slice(2);
      return mcpStatus();
    },
    mcp_client_config: (a) =>
      a.kind === "claude_code"
        ? `claude mcp add --transport http nodio http://127.0.0.1:${config.mcp.port}/mcp --header "Authorization: Bearer ${token}"`
        : JSON.stringify({ mcpServers: { nodio: { command: "/Applications/nodio.app/Contents/MacOS/nodio", args: ["mcp"] } } }, null, 2),
    transcription_model: () => modelStatus(),
    transcription_download_model: () => {
      if (modelState !== "absent") return modelStatus();
      modelState = "downloading";
      setTimeout(() => {
        if (modelState !== "downloading") return;
        modelState = "ready";
        emit("transcribe://model", modelStatus());
      }, Number(params.get("download_ms") ?? 300));
      return modelStatus();
    },
    transcription_cancel_download: () => {
      modelState = "absent";
      setTimeout(() => emit("transcribe://model", modelStatus()), 0);
    },
    transcription_remove_model: () => {
      if (recording.state !== "idle") throw new Error("stop the recording first");
      modelState = "absent";
      config.transcription.enabled = false;
      return modelStatus();
    },
    transcription_status: () => recording,
    transcription_start: () => {
      if (!config.transcription.enabled) throw new Error("transcription is turned off (Settings → Transcription)");
      if (recording.state !== "idle") throw new Error("already recording");
      const sources = [config.transcription.microphone && "microphone", config.transcription.system_audio && "system audio"].filter(Boolean) as string[];
      if (!sources.length) throw new Error("choose what to record: the microphone, system audio or both");
      recording = { state: "recording", started_at: Date.now(), elapsed_ms: 0, sources, pending_secs: 0 };
      setTimeout(() => emit("transcribe://status", recording), 0);
      return recording;
    },
    transcription_stop: () => {
      if (recording.state !== "recording") return recording;
      const started = recording.started_at ?? Date.now();
      recording = { ...recording, state: "finishing", elapsed_ms: Date.now() - started, pending_secs: 4 };
      setTimeout(() => {
        const dir = config.transcription.folder.replace(/^\/+|\/+$/g, "");
        const d = new Date(started);
        const pad = (n: number) => String(n).padStart(2, "0");
        const title = `Recording ${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
        if (dir) folders.add(dir);
        const path = unique(dir, slug(title), "_");
        put(path, `# ${title}\n\nRecorded ${pad(d.getHours())}:${pad(d.getMinutes())} · 1 min · ${recording.sources.join(" and ")}\n\n**00:00** Good morning everyone. Let's start the weekly meeting.\n`);
        fsChanged([path], true);
        recording = { ...idleRecording };
        emit("transcribe://status", recording);
        emit("transcribe://done", { path });
      }, Number(params.get("transcribe_ms") ?? 200));
      setTimeout(() => emit("transcribe://status", recording), 0);
      return recording;
    },
    show_main_window: () => undefined,
    open_privacy_settings: () => undefined,
    transcription_permissions: () => ({ microphone: micAccess, bundled: params.get("bundled") !== "no" }),
    transcription_request_permission: (a) => {
      if (a.source === "microphone" && micAccess === "undetermined") micAccess = "granted";
      return { microphone: micAccess, bundled: params.get("bundled") !== "no" };
    },
    cli_pending: () => null,
    cli_status: () => cliInstalled,
    install_cli: () => {
      const was = cliInstalled;
      cliInstalled = true;
      return was ? "alreadyInstalled" : "installed";
    },
    uninstall_cli: () => {
      const was = cliInstalled;
      cliInstalled = false;
      return was ? "uninstalled" : "notInstalled";
    },
    check_for_updates: () => ({ kind: "up-to-date", current: "0.1.0" }),
    install_update: () => "download",
    restart_app: () => undefined,
    hide_window: () => undefined,
    "plugin:dialog|open": (a) => (a.options?.directory ? "/Users/mock/Documents/other-notes" : "/Users/mock/Pictures/photo.png"),
    "plugin:dialog|save": (a) => `/Users/mock/Desktop/${a.options?.defaultPath ?? "export"}`,
  };

  mockWindows("main");
  mockIPC(
    (cmd, payload) => {
      const args = (payload ?? {}) as Record<string, any>;
      calls.push({ cmd, args: structuredClone(args) });
      const h = handlers[cmd];
      if (h) return h(args);
      if (cmd.startsWith("plugin:")) return null;
      throw new Error(`mock: unknown command ${cmd}`);
    },
    { shouldMockEvents: true },
  );

  const backend: MockBackend = {
    files,
    folders,
    calls,
    config,
    emit: (event, payload) => emit(event, payload),
    async externalWrite(path, text) {
      put(path, text);
      await emit("fs://changed", { paths: [path], structure: false });
    },
    async setGit(patch) {
      Object.assign(git, patch);
      await emit("git://changed", { ...git });
    },
  };
  window.__nodioMock = backend;
  return backend;
}

export { applyPatch as mockApplyPatch, renderMarkdown as mockRender, findTables as mockFindTables };
