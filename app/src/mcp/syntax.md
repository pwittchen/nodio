# nodio syntax for agents

nodio notes are plain Markdown (CommonMark + GFM: tables, task lists, strikethrough, footnotes,
autolinks; `==highlighted text==`) with three additions that stay valid Markdown: **computed tables** (Excel-like
formulas in GFM table cells), **inline formulas** in prose and **charts** drawn from tables.
The `.md` file is the only source of truth — write everything as text in the note.

Workflow: write the note (`create_note` / `update_note`), then call `check_note` (write tools
also report problems) and `get_table` / `read_note_rendered` to see the computed values. Fix
every reported problem before telling the user you are done.

## Notes

- One `.md` file per note; the first `# Heading` is the title (`create_note` names the file
  after it). Folders are the only structure; `#tag` words in the text are tags.
- `view: spreadsheet` in a front matter block at the top opens the note as a full-size sheet: its
  tables fill the window (several as tabs), charts and other text show in a narrow pane beside
  them. Use it for notes that are mainly a table.
- `view: slides` in the front matter makes the note a presentation the user can show as
  slides, divided by `---` lines (blank line before and after). Only such notes can be presented.
- Tasks: `- [ ] open`, `- [x] done` (clickable in nodio).
- Callouts: `> [!NOTE]`, `> [!TIP]`, `> [!IMPORTANT]`, `> [!WARNING]`, `> [!CAUTION]` on the
  first line of a blockquote.
- Images live next to the note in `.img/` (`![alt](.img/photo.png)`); agents can't add image
  files through this server.

## Computed tables

A table is an ordinary GFM table. A cell whose content starts with `=` is a **formula**: the
file keeps the formula, nodio shows its value.

```markdown
<!-- nodio:table id=expenses format="Amount: 0.00 €; Share: 0%" -->
| Month | Category | Amount | Share                      |
|-------|----------|-------:|---------------------------:|
| Jan   | Rent     | 1200   | =[@Amount] / SUM([Amount]) |
| Jan   | Food     | 430.5  | =[@Amount] / SUM([Amount]) |
| Feb   | Rent     | 1200   | =[@Amount] / SUM([Amount]) |
| Total |          | =SUM([Amount]) |                    |
```

### The directive (optional)

An HTML comment directly above the table (blank lines allowed in between), invisible on GitHub:
`<!-- nodio:table id=NAME format="Column: pattern; Column: pattern" -->`

- `id` — the table's name: letters, digits, `_`, `-`; unique in the note. Give a table an `id`
  whenever a chart, an inline formula or another table refers to it. Without one, tables are
  `table1`, `table2`, … by their order in the note (fragile: inserting a table renumbers them).
- `format` — display formats per column (see Display formats). Quote the value (it has spaces).
- `options` — dropdown columns: `options="Status: Todo, Doing, Done; Priority: Low, High"`
  (column, a colon, its options separated by commas; columns separated by `;`). Cells hold one
  option as plain text (`Doing`); the preview shows them as colored tags with a picker. An
  option may set its color: `Done=green` (`gray`, `brown`, `orange`, `yellow`, `green`, `blue`,
  `purple`, `pink`, `red`); without one the color follows its position. Cells hold only the
  name (`Done`). Options can't contain `,` `;` `=` `"` `|` `<` `>`. A cell value that isn't an option is allowed (shown
  muted). Formulas see the text: `=COUNTIF([Status], "Done")`.

### Cell values

- Numbers: `1200`, `-3.5`, `1,234.56` (`,` thousands, `.` decimal by default), currency
  before or after (`€12`, `12 zł`, `$5`, `40 PLN`), percent (`15%` = 0.15).
- Booleans: `[x]` / `true` / `yes` / `✓` are TRUE; `[ ]` / `false` / `no` are FALSE. A cell that
  is just `[ ]` or `[x]` is a clickable checkbox.
- Dates: ISO `2026-03-31` (optionally `2026-03-31 14:30`). Anything else is text; empty is blank.
- Inline formatting is stripped for the value (`**12**` is 12).

### References

Data rows are numbered from 1 (the header row is not a data row); columns are lettered A, B, C…
from the left. Prefer header names: they survive reordering columns.

| Form | Meaning |
|------|---------|
| `[Amount]` | the whole column by header name (case-insensitive) |
| `[@Amount]`, `@C` | the cell of that column in the formula's own row |
| `C`, `C:C` | the whole column C |
| `C2`, `B2:D5` | one cell (column C, data row 2) / a rectangular range |
| `expenses![Amount]`, `expenses!C2`, `table2!C:C` | the same in another table of this note (by `id` or `tableN`) |

**Summary rows.** Whole-column references (`[Amount]`, `C`) cover every data row **except the
summary rows**: the trailing rows in which every non-empty cell other than the first is a
formula and at least one formula aggregates a whole column (e.g. `| Total | =SUM([Amount]) |`).
So a footer can have several rows (Total, Average, Max…) that don't count each other, and a
column's own total never counts itself. A formula in a *data* row must not aggregate its own
column (`=SUM([Amount])` inside the Amount column of a data row is a `#CYCLE!`).

### Operators

`+ - * / ^`, unary `-`, postfix `%` (`=[@Price] * 20%`), `&` joins text, comparisons
`= <> < <= > >=`, parentheses. Text literals use double quotes: `"Food"`. `TRUE` / `FALSE`.
date − date = days; date ± number = date.

### Functions

Names are case-insensitive. Aggregates skip blanks and text; arithmetic treats blank as 0.
Criteria (COUNTIF / SUMIF / AVGIF, chart `filter`) as in Excel: `">100"`, `"<>Food"`, `"Food"`
(case-insensitive), `TRUE`.

{{FUNCTIONS}}

### Errors

`#REF!` unknown cell, column, header or table · `#NAME?` unknown function · `#VALUE!` wrong
type · `#DIV/0!` · `#CYCLE!` circular reference · `#PARSE!` syntax error. `check_note` lists
every error with its line, cell and explanation.

### Display formats

In the directive's `format` (they change only how values look):

- `0`, `0.0`, `0.00` — fixed decimals with thousands grouping; `#` — automatic.
- `0%`, `0.0%` — percent (0.25 shows as 25%).
- Text around the pattern for currencies and units: `0.00 €`, `$0`, `0 km`, `0.0 h`.
- `date:YYYY-MM-DD`, `date:D MMM YYYY` (tokens `YYYY YY MMMM MMM MM M DD D HH H mm ss`).
- `bar` — a number 0…1 (or a percent) as a small progress bar.

Without a format: integers as-is, other numbers with up to 4 decimals; `PROGRESS` as a percent.

### Sparklines

`=SPARK(B1:B12)` draws a tiny line chart in the cell; across a row: `=SPARK([@Jan]:[@Dec])`
(the value is the last number).

```markdown
<!-- nodio:table id=months -->
| Metric  | Jan | Feb | Mar | Trend                   |
|---------|----:|----:|----:|-------------------------|
| Revenue | 120 | 135 | 160 | =SPARK([@Jan]:[@Mar])   |
| Costs   | 90  | 95  | 99  | =SPARK([@Jan]:[@Mar])   |
```

## Inline formulas

Inline code starting with `=` in prose is evaluated against the note's tables and shown as its
value (with the referenced column's format):

```markdown
We spent `=SUM(expenses![Amount])` in total, `=SUMIF(expenses![Category], "Food", expenses![Amount])`
on food, across `=COUNTA(expenses![Month])` entries.
```

Qualify references with the table (`expenses![Amount]`): prose has no table of its own.

## Charts

A fenced code block with the info string `chart`; the body is `key: value` lines (`#` starts a
comment). Data comes from the **computed** values of a table in the same note (summary rows
excluded), so formula columns can be charted.

````markdown
```chart
type: bar            # bar | hbar | line | area | pie | donut | scatter
data: expenses       # table id or tableN; default: the nearest table above the chart
x: Month             # categories / x axis; default: the first non-numeric column
y: Amount            # one or more numeric columns, comma-separated; default: all numeric columns
group: sum           # rows with the same x: sum | avg | min | max | count | none (default sum)
title: Spending by month
```
````

| Key | Values |
|-----|--------|
| `type` | `bar` (vertical; grouped, or `stacked: true`), `hbar` (horizontal), `line`, `area` (stackable), `pie` / `donut` (exactly one `y`; `x` = labels), `scatter` (numeric `x`) |
| `data` | table `id` or `tableN` |
| `x`, `y` | header names; `y` may list several columns: `y: Revenue, Costs` |
| `group` | `sum` (default), `avg`, `min`, `max`, `count` (count rows; no `y` needed), `none` |
| `stacked` | `true` / `false` (bar, area) |
| `filter` | one condition: `filter: Category = Food`, `filter: Amount > 100`, `<>`, `>=`, `<=` |
| `sort` | `x`, `y` (descending by value), `none` |
| `limit` | keep the first N categories (after sorting) |
| `title` | chart title |
| `height` | pixels, 120–600 (default 240) |
| `legend` | `auto`, `top`, `bottom`, `none` |
| `colors` | palette indices 1–8: `colors: 2, 5` |
| `values`, `labels` | inline data without a table: `values: 3, 5, 2` and `labels: A, B, C` |

`x` may be a date column (time axis, sorted chronologically). A wrong spec renders as an error
box naming the problem (unknown column, no numeric data…); `check_note` reports it.

## A complete example

````markdown
# Q1 budget

<!-- nodio:table id=budget format="Planned: 0 €; Actual: 0 €; Diff: 0 €; Used: bar" -->
| Category | Planned | Actual | Diff                    | Used                      |
|----------|--------:|-------:|------------------------:|---------------------------|
| Rent     | 3600    | 3600   | =[@Planned] - [@Actual] | =[@Actual] / [@Planned]   |
| Food     | 1500    | 1320.5 | =[@Planned] - [@Actual] | =[@Actual] / [@Planned]   |
| Travel   | 800     | 940    | =[@Planned] - [@Actual] | =[@Actual] / [@Planned]   |
| Total    | =SUM([Planned]) | =SUM([Actual]) | =SUM([Diff]) | =SUM([Actual]) / SUM([Planned]) |

Spent `=SUM(budget![Actual])` of `=SUM(budget![Planned])`. Categories over budget:
`=COUNTIF(budget![Diff], "<0")`.

```chart
type: bar
data: budget
x: Category
y: Planned, Actual
title: Planned vs actual
```

```chart
type: donut
data: budget
x: Category
y: Actual
```
````

## Tips

- Write numbers plainly in cells (`1320.5`) and put currency / units in the `format`, so they
  stay numeric and format consistently.
- A `|` inside a cell (also inside a formula's text) must be escaped as `\|`.
- Keep header names simple and unique; reference them with `[Header]` rather than letters.
- Put the summary row last; use `[@Column]` for per-row formulas.
- Charts need numeric `y` columns; for counts per category use `group: count`.
- `eval_formula` evaluates a formula against a saved note's tables without changing it.
