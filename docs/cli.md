# The `nodio` command

nodio comes with a command line tool. With it you can read, search and edit your notes, check
tasks, print computed tables and open notes in the app, from a terminal or a script.

```sh
nodio tasks
nodio table Budget
echo "- [ ] call Anna" | nodio append Inbox
nodio open Budget
```

## Installing

The command is the app itself (`nodio.app/Contents/MacOS/nodio`), so it always matches the app
version.

- **Homebrew:** `brew install --cask pwittchen/tap/nodio` links `nodio` for you.
- **DMG:** open nodio and choose **nodio → Install Command Line Tool…** (also in the command
  palette, `⌘K`). It links `/usr/local/bin/nodio` to the app. macOS asks for your password when
  that folder isn't writable.

Check it with `nodio version`.

## Which workspace

Commands work on the workspace nodio has open (the folder in Settings → General). To use
another folder, pass `-w` / `--workspace`:

```sh
nodio list -w ~/Documents/work-notes
```

Note commands read and write the `.md` files directly. They work when the app is closed, too.
When it's open, it shows the changes right away. If a note you're editing has unsaved changes,
you get the usual "Changed on disk" banner.

## Naming a note

Wherever a command takes a `<note>`, you can write:

- its path in the workspace, with or without `.md`: `work/Plan.md`, `work/Plan`;
- a file path from the current folder, or an absolute path, as long as it's inside the
  workspace: `./Plan.md`, `~/notes/work/Plan.md`;
- its title, ignoring case: `Plan`, `"Q1 budget"`. If several notes have that title, nodio
  lists them and asks you to use the path.

Line numbers start at 1, as in the editor.

## Commands

### App

| Command | Does |
|---------|------|
| `nodio open` | brings nodio to the front (starts it if needed) |
| `nodio open <note>` | opens a note in the app |
| `nodio open <folder>` | opens a folder as the workspace |

### Notes

| Command | Does |
|---------|------|
| `nodio list` | lists notes: path, title and tags. `--folder F`, `--tag T` |
| `nodio read <note>` | prints the Markdown. `--rendered` replaces formulas with their values |
| `nodio search <query>` | full-text search, with the matching lines. `--limit N` |
| `nodio tasks` | open tasks as `[ ] path:line  text`. `--done`, `--all`, `--folder F` |
| `nodio toggle <note> <line>` | checks or unchecks the task on that line |
| `nodio new <title>` | creates a note (named after the title). `--folder F`; `--open` opens it in the app; piped text becomes its content |
| `nodio append <note> [text]` | adds text (or what you pipe in) at the end of a note |
| `nodio write <note>` | replaces a note with what you pipe in |
| `nodio move <note> <folder>` | moves a note and its images to an existing folder; links to it follow |

`ls` and `cat` work as short forms of `list` and `read`. There's no delete command; delete notes
in the app, so they go to the Trash.

### Tables and formulas

| Command | Does |
|---------|------|
| `nodio table <note> [table]` | prints a table's computed values. The table is its `id`, `tableN` or number; the first table by default. `--csv` for CSV |
| `nodio eval <note> <formula>` | evaluates a formula with the note's tables (the leading `=` is optional) |
| `nodio check <note>` | lists formula and chart problems; exits with 1 when there are any |
| `nodio check -` | the same for Markdown piped in, e.g. a draft |
| `nodio guide` | prints the syntax guide for tables, formulas and charts |

See [formulas-and-charts.md](formulas-and-charts.md) for the syntax.

### Other

| Command | Does |
|---------|------|
| `nodio info` | workspace name, folder, note / folder / table counts, git branch |
| `nodio mcp` | stdio bridge to the app's MCP server, for MCP clients that only speak stdio |
| `nodio help` | usage |
| `nodio version` | version |

## Options

| Option | Does |
|--------|------|
| `-w`, `--workspace <folder>` | use this folder as the workspace |
| `--json` | machine-readable output (every command) |
| `-h`, `--help` | usage |

Options can go anywhere after the command. Use `--` to pass text that starts with `-`:
`nodio append Inbox -- "- [ ] buy milk"`.

## Exit codes

| Code | Meaning |
|------|---------|
| `0` | done |
| `1` | something failed (the message is on stderr), or `check` found problems |
| `2` | wrong usage: an unknown command or option, or a missing argument |

## Examples

A daily log, from a script or a shortcut:

```sh
printf '\n## %s\n\n- %s\n' "$(date +%H:%M)" "$*" | nodio append "Journal"
```

New note from a template, opened in the app:

```sh
sed "s/{{date}}/$(date +%F)/" ~/templates/meeting.md | nodio new "Meeting $(date +%F)" --folder meetings --open
```

Today's open tasks in one folder, as JSON for another tool:

```sh
nodio tasks --folder work --json | jq -r '.[] | "\(.path):\(.line + 1) \(.text)"'
```

Check every note with tables before committing (e.g. a git pre-commit hook in your notes repo):

```sh
for f in $(git diff --cached --name-only -- '*.md'); do nodio check "$f" -w . || exit 1; done
```

Export a table to a spreadsheet:

```sh
nodio table Budget expenses --csv > expenses.csv
```

A number for a status bar:

```sh
nodio eval Budget 'SUM(expenses![Amount])'
```
