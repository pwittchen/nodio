<div align="center">

<img src="logo.png" alt="nodio logo" width="160" height="160">

# nodio

the minimalistic note taking app for macOS

Your knowledge. Your files. Your rules.

[![CI](https://github.com/pwittchen/nodio/actions/workflows/ci.yml/badge.svg)](https://github.com/pwittchen/nodio/actions/workflows/ci.yml)

</div>

nodio is a quiet place for notes — a simpler alternative to Notion and Obsidian. Every note is
a plain `.md` file in a folder you choose; folders are the only structure. On top of Markdown it
adds a live preview, clickable task lists and **tables that compute** — sums, averages and
formulas like in a spreadsheet, plus charts drawn from those tables — while the Markdown file
stays the source of truth and renders fine on GitHub. See [SPEC.md](SPEC.md) for the full product specification.

nodio is meant for working with Markdown notes and building simple knowledge databases, with
optional spreadsheet-like features and charts when you need them. If you're looking for just a
simple text editor, have a look at [kayet](https://getkayet.app).

````markdown
<!-- nodio:table id=budget format="Amount: 0.00 €" -->
| Month | Amount         |
|-------|---------------:|
| Jan   | 1200           |
| Feb   | 980            |
| Total | =SUM([Amount]) |

```chart
type: bar
data: budget
x: Month
y: Amount
```
````

## Features

- Notes are plain Markdown files in a working directory; images live next to them in `.img/`.
- Editor / live preview split (`⌘⇧P`), read mode (`⌘E`), focus mode (`⌘⇧J`).
- Clickable checkboxes in the preview that update the file.
- Computed tables: formulas (`=SUM([Amount])`, `=[@Price]*[@Qty]`, `COUNTIF`, `PROGRESS`, …),
  summary rows, column formats, sparklines — and charts (bar, line, area, pie, donut, scatter).
- Command palette (`⌘K`), quick open (`⌘P`), full-text search (`⌘⇧F`).
- Home screen with recent notes, tasks, stats and an activity grid; a library of all notes.
- Light / dark mode and the themes shared with kayet and nox.
- Git awareness: branch, GitHub remote, uncommitted changes in the sidebar footer.
- Built-in MCP server (off by default) so AI agents like Claude Code can read your notes,
  tasks and computed tables — and, if you allow it, write notes.

## Install

Requires macOS 14 Sonoma or newer on Apple Silicon.

```sh
brew install --cask pwittchen/tap/nodio
```

Or download `nodio-macos-aarch64.dmg` from the [latest release](https://github.com/pwittchen/nodio/releases/latest).

## Development

Requirements: Rust (pinned in `rust-toolchain.toml`), Node.js 22, macOS on Apple Silicon.

```sh
npm ci                     # frontend dependencies
npx tauri dev              # run the app in development mode
npm run dev                # the UI alone in a browser, with an in-memory mock backend
scripts/test.sh            # everything CI checks: build, vitest, rustfmt, clippy, cargo test
npm run test:e2e           # Playwright end-to-end tests against the mock backend
npx tauri build --bundles app --target aarch64-apple-darwin
git tag v0.2.0 && git push origin v0.2.0   # release: CI commits the version bump to master
```

Layout (SPEC §11):

| Path | What |
|------|------|
| `crates/nodio-sheet` | Formula engine: parser, evaluator, dependency graph, formats |
| `crates/nodio-chart` | ` ```chart ` spec parser and SVG renderer |
| `crates/nodio-core` | Note model, render pipeline, tables as text, tasks, images, workspace index |
| `app/` | Tauri app: commands, watcher, git, config, themes, export, MCP server |
| `ui/` | Svelte 5 + TypeScript frontend, CodeMirror 6 editor |
| `themes/` | Bundled themes (same format as kayet / nox) |

App state lives in `~/.nodio/` (config, per-workspace state, caches); nodio writes nothing into
your notes folder except notes, folders and `.img/` folders.

### MCP

Turn the server on in Settings → Integrations, then use **Copy client config**, e.g. for
Claude Code:

```sh
claude mcp add --transport http nodio http://127.0.0.1:7339/mcp --header "Authorization: Bearer <token>"
```

Clients that only speak stdio can run `nodio mcp` (the Homebrew cask links the `nodio` command)
or `/Applications/nodio.app/Contents/MacOS/nodio mcp`.
