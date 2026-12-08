// Sources for the palette panel (SPEC §5.5): commands, quick open, search, headings,
// themes / appearance (live preview), move to folder, export, sort column, note templates.

import { api, type Mode } from "./api";
import { paletteCommands, pushRecent } from "./commands";
import { fuzzyFilter, fuzzyMatch, rangesToIndices } from "./fuzzy";
import type { App } from "./stores.svelte";
import { BUILTIN_THEME } from "./theme";
import { debounce, errorMessage, folderOf, stemTitle } from "./util";

export type PaletteKind =
  | "commands"
  | "quick_open"
  | "search"
  | "headings"
  | "theme"
  | "appearance"
  | "move"
  | "export"
  | "sort_column"
  | "templates";

export interface PaletteItem {
  key: string;
  label: string;
  /** Highlighted character indices of the label. */
  marks?: number[];
  /** Muted text after the label (folder). */
  detail?: string;
  /** Right-aligned shortcut / hint. */
  shortcut?: string;
  aside?: string;
  indent?: number;
  current?: boolean;
  run(mod: { meta: boolean }): unknown;
  /** Live preview while highlighted (themes). */
  preview?(): void;
}

export interface PaletteSection {
  title?: string;
  items: PaletteItem[];
}

export interface PaletteSource {
  kind: PaletteKind;
  placeholder: string;
  /** Shown when nothing matches. */
  empty: string;
  /** Shown while the query is empty (search). */
  prompt?: string;
  /** Results for a query; may be async (search, debounced by the panel). */
  sections(query: string): PaletteSection[] | Promise<PaletteSection[]>;
  /** Debounce (ms) before calling sections for async sources. */
  delay?: number;
  /** Key of the initially highlighted item. */
  initial?: string;
  onCancel?(): void;
  hints: [string, string][];
}

const MAX = 80;

const baseHints: [string, string][] = [
  ["↑↓", "navigate"],
  ["↵", "select"],
  ["esc", "close"],
];

export function buildPalette(app: App, kind: PaletteKind): PaletteSource {
  switch (kind) {
    case "commands":
      return commandsSource(app);
    case "quick_open":
      return quickOpenSource(app);
    case "search":
      return searchSource(app);
    case "headings":
      return headingsSource(app);
    case "theme":
      return themeSource(app);
    case "appearance":
      return appearanceSource(app);
    case "move":
      return moveSource(app);
    case "export":
      return exportSource(app);
    case "sort_column":
      return sortSource(app);
    case "templates":
      return templatesSource(app);
  }
}

function noteItems(app: App, query: string, limit: number, meta = true): PaletteItem[] {
  const q = query.trim();
  const ranked = app.notes
    .map((n) => {
      const t = fuzzyMatch(q, n.title);
      const p = t ? null : fuzzyMatch(q, n.path);
      if (!t && !p) return null;
      // Matches in titles rank above matches in paths.
      const score = t ? t.score + 10_000 : p!.score;
      return { n, score, marks: t ? t.indices : [] };
    })
    .filter((x): x is NonNullable<typeof x> => x !== null);
  if (q) ranked.sort((a, b) => b.score - a.score);
  else ranked.sort((a, b) => b.n.modified - a.n.modified);
  return ranked.slice(0, limit).map(({ n, marks }) => ({
    key: "note:" + n.path,
    label: n.title,
    marks,
    detail: n.folder,
    run: async ({ meta: m }) => {
      await app.openNote(n.path);
      if (meta && m && app.config.ui.sidebar_visible) app.toggleSidebar();
    },
  }));
}

function commandsSource(app: App): PaletteSource {
  return {
    kind: "commands",
    placeholder: "Type a command or note…",
    empty: "No matching commands",
    hints: baseHints,
    sections(query) {
      const recent = app.state.recent_commands;
      const list = paletteCommands(app, query.trim() ? [] : recent);
      const cmds = fuzzyFilter(list, query, (c) => c.title)
        .slice(0, MAX)
        .map(({ item: c, match }) => ({
          key: "cmd:" + c.id,
          label: c.title,
          marks: match.indices,
          shortcut: c.shortcut,
          run: () => {
            app.state.recent_commands = pushRecent(app.state.recent_commands, c.id);
            app.stateChanged();
            return app.runCommand(c.id);
          },
        }));
      const sections: PaletteSection[] = [{ items: cmds }];
      if (query.trim() && app.hasWorkspace) {
        const notes = noteItems(app, query, 8);
        if (notes.length) sections.push({ title: "Open note", items: notes });
      }
      return sections;
    },
  };
}

function quickOpenSource(app: App): PaletteSource {
  return {
    kind: "quick_open",
    placeholder: "Open note…",
    empty: "No notes",
    hints: [
      ["↑↓", "navigate"],
      ["↵", "open"],
      ["⌘↵", "open, hide sidebar"],
      ["esc", "close"],
    ],
    sections(query) {
      const items = noteItems(app, query, MAX);
      const q = query.trim();
      if (items.length === 0 && q) {
        items.push({
          key: "create",
          label: `Create note “${q}”`,
          run: () => app.createNoteTitled(q, app.targetFolder()),
        });
      }
      return [{ items }];
    },
  };
}

function searchSource(app: App): PaletteSource {
  return {
    kind: "search",
    placeholder: "Search all notes…",
    empty: "No results",
    prompt: "Type to search titles, tags and text",
    delay: 150,
    hints: baseHints,
    async sections(query) {
      const q = query.trim();
      if (!q) return [];
      const openPath = app.currentPath && !app.isConfigNote ? app.currentPath : null;
      const openText = openPath && app.editor ? app.editor.getText() : null;
      let results;
      try {
        results = await api.search(q, openPath, openText);
      } catch (e) {
        app.toast(errorMessage(e), { kind: "error" });
        return [];
      }
      return results.map((r) => ({
        title: r.folder ? `${r.title} · ${r.folder}` : r.title,
        items:
          r.hits.length > 0
            ? r.hits.map((h, i) => ({
                key: `hit:${r.path}:${h.line}:${i}`,
                label: h.text,
                marks: rangesToIndices(h.ranges),
                aside: `${h.line + 1}`,
                indent: 1,
                run: () => {
                  const first = h.ranges[0];
                  app.openNote(r.path, { line: h.line, from: first?.[0], to: first?.[1] });
                },
              }))
            : [{ key: `hit:${r.path}`, label: r.title, detail: r.folder, run: () => app.openNote(r.path) }],
      }));
    },
  };
}

function headingsSource(app: App): PaletteSource {
  return {
    kind: "headings",
    placeholder: "Go to heading…",
    empty: "No headings",
    hints: baseHints,
    sections(query) {
      const hs = app.rendered?.headings ?? [];
      const min = Math.min(...hs.map((h) => h.level), 6);
      return [
        {
          items: fuzzyFilter(hs, query, (h) => h.text).map(({ item: h, match }) => ({
            key: `h:${h.line}`,
            label: h.text,
            marks: match.indices,
            indent: query.trim() ? 0 : h.level - min,
            aside: `H${h.level}`,
            run: () => app.openNote(app.currentPath!, { line: h.line }),
          })),
        },
      ];
    },
  };
}

function themeSource(app: App): PaletteSource {
  const original = app.config.ui.theme;
  const names = [BUILTIN_THEME, ...app.themes.filter((t) => t !== BUILTIN_THEME)];
  const preview = debounce((name: string) => app.applyTheme(name, app.config.ui.mode), 40);
  if (app.themes.length === 0) {
    api.listThemes().then((t) => (app.themes = t)).catch(() => {});
  }
  return {
    kind: "theme",
    placeholder: "Switch theme…",
    empty: "No themes",
    initial: "theme:" + original,
    hints: baseHints,
    onCancel: () => {
      preview.cancel();
      app.applyTheme();
    },
    sections(query) {
      const all = [BUILTIN_THEME, ...app.themes.filter((t) => t !== BUILTIN_THEME)];
      const list = all.length > 1 ? all : names;
      return [
        {
          items: fuzzyFilter(list, query, (n) => n).map(({ item: n, match }) => ({
            key: "theme:" + n,
            label: n,
            marks: match.indices,
            current: n === original,
            aside: n === original ? "current" : undefined,
            preview: () => preview(n),
            run: () => {
              preview.cancel();
              app.setThemeName(n);
            },
          })),
        },
      ];
    },
  };
}

function appearanceSource(app: App): PaletteSource {
  const original = app.config.ui.mode;
  const modes: Mode[] = ["system", "light", "dark"];
  return {
    kind: "appearance",
    placeholder: "Switch appearance…",
    empty: "",
    initial: "mode:" + original,
    hints: baseHints,
    onCancel: () => app.applyTheme(),
    sections(query) {
      return [
        {
          items: fuzzyFilter(modes, query, (m) => m).map(({ item: m, match }) => ({
            key: "mode:" + m,
            label: m[0].toUpperCase() + m.slice(1),
            marks: match.indices,
            current: m === original,
            aside: m === original ? "current" : undefined,
            preview: () => app.applyTheme(app.config.ui.theme, m),
            run: () => app.setMode(m),
          })),
        },
      ];
    },
  };
}

function moveSource(app: App): PaletteSource {
  let folders: string[] | null = null;
  const path = app.currentPath!;
  const here = folderOf(path);
  return {
    kind: "move",
    placeholder: "Move note to…",
    empty: "No folders",
    hints: baseHints,
    async sections(query) {
      if (!folders) {
        try {
          folders = await api.listFolders();
        } catch {
          folders = [];
        }
        if (!folders.includes("")) folders.unshift("");
      }
      return [
        {
          items: fuzzyFilter(folders, query, (f) => f || "/")
            .filter(({ item }) => item !== here)
            .map(({ item: f, match }) => ({
              key: "dir:" + f,
              label: f || `${app.workspace?.name ?? "Workspace"} (root)`,
              marks: f ? match.indices : [],
              run: () => app.moveEntry(path, f),
            })),
        },
      ];
    },
  };
}

/** A template's name: its title, or its file name when the title is a placeholder (`# {{title}}`). */
const templateName = (n: { path: string; title: string }) => (n.title.includes("{{") || !n.title.trim() ? stemTitle(n.path) : n.title);

/** New Note from Template… (SPEC §4.8): the notes of the templates folder. */
function templatesSource(app: App): PaletteSource {
  let templates: ReturnType<App["templates"]> | null = null;
  const folder = app.templatesFolder();
  return {
    kind: "templates",
    placeholder: "New note from template…",
    empty: folder ? `No templates: add notes to the “${folder}” folder` : "No templates folder set in Settings",
    hints: baseHints,
    async sections(query) {
      // The index as it is now (a template may have just been added).
      templates ??= app.templates(await api.listNotes().catch(() => app.notes));
      return [
        {
          items: fuzzyFilter(templates, query, templateName)
            .slice(0, MAX)
            .map(({ item: n, match }) => ({
              key: n.path,
              label: templateName(n),
              marks: match.indices,
              detail: n.path.slice(folder.length + 1).includes("/") ? folderOf(n.path.slice(folder.length + 1)) : undefined,
              run: () => app.newNoteFromTemplate(n.path),
            })),
        },
      ];
    },
  };
}

function exportSource(app: App): PaletteSource {
  const items: PaletteItem[] = [
    { key: "html", label: "Export as HTML…", run: () => app.exportHtml() },
    { key: "pdf", label: "Export as PDF…", run: () => app.exportPdf() },
  ];
  if (app.inTable) items.push({ key: "csv", label: "Export Table as CSV…", run: () => app.exportCsv() });
  return {
    kind: "export",
    placeholder: "Export…",
    empty: "",
    hints: baseHints,
    sections: (query) => [{ items: fuzzyFilter(items, query, (i) => i.label).map(({ item, match }) => ({ ...item, marks: match.indices })) }],
  };
}

function sortSource(app: App): PaletteSource {
  const table = app.cursor.table;
  const info = table !== null ? app.rendered?.tables[table] : undefined;
  const headers = info?.headers ?? [];
  const items: PaletteItem[] = [];
  headers.forEach((h, column) => {
    const name = h.trim() || `Column ${String.fromCharCode(65 + column)}`;
    items.push({ key: `s:${column}:a`, label: `${name} — ascending`, run: () => app.tableAction(table!, { kind: "sort", column, desc: false }) });
    items.push({ key: `s:${column}:d`, label: `${name} — descending`, run: () => app.tableAction(table!, { kind: "sort", column, desc: true }) });
  });
  return {
    kind: "sort_column",
    placeholder: "Sort table by column…",
    empty: "No columns",
    hints: baseHints,
    sections: (query) => [{ items: fuzzyFilter(items, query, (i) => i.label).map(({ item, match }) => ({ ...item, marks: match.indices })) }],
  };
}
