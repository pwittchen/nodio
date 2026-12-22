# Formulas and charts

nodio notes are plain Markdown. On top of it, nodio adds three things that are still valid
Markdown, so a note looks fine on GitHub or in any other editor:

- **computed tables**: Excel-like formulas in the cells of ordinary tables,
- **inline formulas**: a formula in the text of a paragraph,
- **charts**: drawn from a table of the same note.

The `.md` file only ever holds what you typed (the formulas). nodio works out the values every
time the preview is shown. Nothing is stored anywhere else.

All examples below can be pasted into a note as they are.

## Contents

1. [Computed tables](#computed-tables)
2. [Cell values](#cell-values)
3. [References](#references)
4. [Summary rows](#summary-rows)
5. [Operators](#operators)
6. [Functions](#functions)
7. [Display formats](#display-formats)
8. [Sparklines](#sparklines)
9. [Inline formulas](#inline-formulas)
10. [Charts](#charts)
11. [Spreadsheet notes](#spreadsheet-notes)
12. [Working with tables in the preview](#working-with-tables-in-the-preview)
13. [Errors](#errors)
14. [A complete example](#a-complete-example)
15. [Tips](#tips)

## Computed tables

Any table can compute values. A cell that starts with `=` holds a **formula**. The preview
shows its value; hover over the value to see the formula.

```markdown
| Item   | Price | Qty | Total             |
|--------|------:|----:|------------------:|
| Coffee | 3.5   | 2   | =[@Price] * [@Qty] |
| Bagel  | 2.25  | 3   | =[@Price] * [@Qty] |
| Juice  | 4     | 1   | =[@Price] * [@Qty] |
| Total  |       |     | =SUM([Total])      |
```

The preview shows `7`, `6.75`, `4` and `17.75` in the Total column.

### The table directive (optional)

You can put a comment right above a table (blank lines in between are allowed) to give the
table a name and set how its columns look. Other Markdown viewers don't show the comment.

```markdown
<!-- nodio:table id=expenses format="Amount: 0.00 €; Share: 0%" -->
| Month | Category | Amount | Share                    |
|-------|----------|-------:|-------------------------:|
| Jan   | Rent     | 1200   | =[@Amount]/SUM([Amount]) |
| Jan   | Food     | 430.5  | =[@Amount]/SUM([Amount]) |
| Feb   | Rent     | 1200   | =[@Amount]/SUM([Amount]) |
| Total |          | =SUM([Amount]) |                  |
```

- `id`: the table's name. It can contain letters, digits, `_` and `-`, and must be unique in
  the note. Name a table when a chart, an inline formula or another table refers to it.
  Without an `id`, tables are called `table1`, `table2` and so on, by their order in the note.
  That's fragile: adding a table above renumbers them.
- `format`: how columns are displayed, as `Column: pattern` pairs separated by `;` (see
  [Display formats](#display-formats)). Put the value in quotes, because it contains spaces.

nodio writes this comment itself only when it has to: for example when you insert a chart for
a table that has no `id`, or pick a column format from the preview.

## Cell values

What nodio reads from a cell (with no formula):

| You write | nodio reads |
|-----------|-------------|
| `1200`, `-3.5`, `1,234.56` | numbers (by default `,` groups thousands and `.` is the decimal point; set in Settings → Sheets) |
| `€12`, `12 zł`, `$5`, `40 PLN` | numbers; the currency is ignored |
| `15%` | the number 0.15 |
| `[x]`, `true`, `yes`, `✓` | TRUE |
| `[ ]`, `false`, `no` | FALSE |
| `2026-03-31`, `2026-03-31 14:30` | dates (ISO format only) |
| anything else | text |
| nothing | blank |

Formatting is ignored when reading the value, so `**12**` is the number 12.

A cell that holds only `[ ]` or `[x]` shows as a checkbox you can click in the preview. It
counts as TRUE / FALSE in formulas.

## References

Data rows are numbered from 1; the header row doesn't count. Columns are lettered A, B, C…
from the left. Using header names is better than letters, because names keep working when you
reorder columns.

| Form | Meaning |
|------|---------|
| `[Amount]` | the whole Amount column, by header name (case doesn't matter) |
| `[@Amount]` or `@C` | the Amount (or C) cell in the formula's own row |
| `C` or `C:C` | the whole column C |
| `C2` | column C, data row 2 |
| `B2:D5` | the rectangle from B2 to D5 |
| `expenses![Amount]`, `expenses!C2`, `table2!C:C` | the same, in another table of this note |

A whole column by name, and a per-row calculation:

```markdown
| Product | Net | VAT rate | Gross                         |
|---------|----:|---------:|------------------------------:|
| Laptop  | 1000 | 23%     | =[@Net] * (1 + [@VAT rate])   |
| Book    | 40   | 5%      | =[@Net] * (1 + [@VAT rate])   |
| Total   | =SUM([Net]) |  | =SUM([Gross])                 |
```

The same with letters and explicit cells:

```markdown
| Product | Net  | VAT rate | Gross          |
|---------|-----:|---------:|---------------:|
| Laptop  | 1000 | 23%      | =B1 * (1 + C1) |
| Book    | 40   | 5%       | =B2 * (1 + C2) |
| Total   | =SUM(B1:B2) |   | =SUM(D1:D2)    |
```

Another table of the same note, by its `id`:

```markdown
<!-- nodio:table id=rates -->
| Currency | Rate |
|----------|-----:|
| EUR      | 4.30 |
| USD      | 3.95 |

| Invoice | Amount | Currency | In PLN                                                         |
|---------|-------:|----------|---------------------------------------------------------------:|
| #101    | 250    | EUR      | =[@Amount] * LOOKUP([@Currency], rates![Currency], rates![Rate]) |
| #102    | 400    | USD      | =[@Amount] * LOOKUP([@Currency], rates![Currency], rates![Rate]) |
```

## Summary rows

A whole column (`[Amount]` or `C`) covers every data row **except the summary rows** at the
bottom of the table. A summary row is one of the last rows of the table where every filled cell
(apart from the first one, the label) is a formula, and at least one of those formulas adds up
a whole column.

So you can have several footer rows that don't count each other, and a total never counts
itself:

```markdown
| Runner | Time (min) |
|--------|-----------:|
| Ana    | 24.5       |
| Ben    | 27         |
| Chloe  | 22.75      |
| Total  | =SUM([Time (min)])     |
| Avg    | =AVG([Time (min)])     |
| Best   | =MIN([Time (min)])     |
```

`Avg` is the average of the three runners only, not of the runners plus the Total row.

An explicit range like `B1:B10` always means exactly those cells.

A formula in a *data* row can't add up its own column: `=SUM([Amount])` inside the Amount column
of a normal row is a circular reference (`#CYCLE!`).

## Operators

| Operator | Example | Result |
|----------|---------|--------|
| `+ - * /` | `=[@Price] * [@Qty]` | arithmetic |
| `^` | `=2 ^ 10` | power: 1024 |
| `-` (unary) | `=-[@Amount]` | negation |
| `%` (after a number) | `=[@Price] * 20%` | percent: × 0.2 |
| `&` | `=[@First] & " " & [@Last]` | joins text |
| `= <> < <= > >=` | `=[@Score] >= 50` | comparison, TRUE or FALSE |
| `( )` | `=([@A] + [@B]) / 2` | grouping |

Text goes in double quotes (`"Food"`). `TRUE` and `FALSE` are booleans.

Dates: date − date gives the number of days between them; date ± number gives a date.

```markdown
| Task    | Start      | Due        | Days            | Reminder     |
|---------|------------|------------|----------------:|--------------|
| Report  | 2026-03-02 | 2026-03-20 | =[@Due] - [@Start] | =[@Due] - 3 |
| Release | 2026-04-01 | 2026-04-15 | =[@Due] - [@Start] | =[@Due] - 3 |
```

## Functions

Function names are case-insensitive. Aggregate functions skip blanks and text; arithmetic
treats a blank cell as 0.

**Aggregates**

| Function | What it does |
|----------|--------------|
| `SUM(range, …)` | sum of the numbers |
| `AVG(range, …)`, `AVERAGE(range, …)` | average of the numbers |
| `MIN(range, …)`, `MAX(range, …)` | smallest / largest number (0 when there are none) |
| `MEDIAN(range, …)` | median |
| `PRODUCT(range, …)` | product |
| `STDEV(range, …)` | sample standard deviation |
| `COUNT(range, …)` | number of numeric cells |
| `COUNTA(range, …)` | number of non-blank cells |
| `COUNTBLANK(range, …)` | number of blank cells |

**Conditional aggregates**

| Function | What it does |
|----------|--------------|
| `COUNTIF(range, criterion)` | number of cells that match |
| `SUMIF(range, criterion[, sum_range])` | sum of `sum_range` where `range` matches |
| `AVGIF(range, criterion[, avg_range])` | average of `avg_range` where `range` matches |

Criteria work like in Excel: `">100"`, `"<=0"`, `"<>Food"`, `"Food"` (case-insensitive),
`TRUE`.

```markdown
<!-- nodio:table id=spend -->
| Date       | Category | Amount |
|------------|----------|-------:|
| 2026-03-01 | Food     | 42     |
| 2026-03-03 | Travel   | 180    |
| 2026-03-05 | Food     | 18.5   |
| 2026-03-09 | Fun      | 60     |

| Question            | Answer                                             |
|---------------------|----------------------------------------------------|
| Spent on food       | =SUMIF(spend![Category], "Food", spend![Amount])   |
| Purchases over 50   | =COUNTIF(spend![Amount], ">50")                    |
| Average food bill   | =AVGIF(spend![Category], "Food", spend![Amount])   |
| Not food            | =SUMIF(spend![Category], "<>Food", spend![Amount]) |
```

**Tasks and checkboxes**

| Function | What it does |
|----------|--------------|
| `CHECKED(range)` | number of checked boxes / TRUE values |
| `PROGRESS(range)` | checked ÷ non-blank cells, shown as a percent |

```markdown
<!-- nodio:table format="Done: bar" -->
| Step          | Done |
|---------------|------|
| Design        | [x]  |
| Build         | [x]  |
| Test          | [ ]  |
| Ship          | [ ]  |
| Progress      | =PROGRESS([Done]) |
```

Click the checkboxes in the preview: the file is updated and the progress bar moves.

**Math**

| Function | What it does |
|----------|--------------|
| `ROUND(x[, digits])` | round half away from zero (default 0 decimals) |
| `FLOOR(x[, significance])`, `CEIL(x[, significance])` | round down / up to a multiple (default 1) |
| `ABS(x)`, `SQRT(x)`, `POW(x, y)` | absolute value, square root, power |
| `MOD(x, divisor)` | remainder, with the divisor's sign |

**Logic**

| Function | What it does |
|----------|--------------|
| `IF(condition, then[, else])` | `then` when true, otherwise `else` (blank when omitted) |
| `AND(value, …)`, `OR(value, …)`, `NOT(value)` | boolean logic |
| `ISBLANK(value)` | TRUE when the value or cell is blank |
| `IFERROR(value, fallback)` | `value`, or `fallback` when it is an error |

```markdown
| Student | Score | Result                              | Ratio                              |
|---------|------:|-------------------------------------|-----------------------------------:|
| Ana     | 78    | =IF([@Score] >= 50, "pass", "fail") | =IFERROR([@Score] / [@Max], "—")   |
| Ben     | 41    | =IF([@Score] >= 50, "pass", "fail") | =IFERROR([@Score] / [@Max], "—")   |
```

(There is no `Max` column, so `Ratio` falls back to `—` instead of showing `#REF!`.)

**Text**

| Function | What it does |
|----------|--------------|
| `CONCAT(value, …)` | joins texts (ranges included) |
| `LEN(text)` | number of characters |
| `UPPER(text)`, `LOWER(text)`, `TRIM(text)` | case and spaces |
| `LEFT(text[, count])`, `RIGHT(text[, count])` | first / last characters (default 1) |

**Dates**

| Function | What it does |
|----------|--------------|
| `TODAY()`, `NOW()` | current local date / date and time |
| `DATE(year, month, day)` | a date from its parts (months and days roll over) |
| `DAYS(end, start)` | number of days from start to end |
| `YEAR(date)`, `MONTH(date)`, `DAY(date)` | parts of a date |
| `WEEKDAY(date[, type])` | day of the week: type 1 Sunday = 1 (default), 2 Monday = 1, 3 Monday = 0 |

```markdown
| Contract | Ends       | Days left              | Status                                  |
|----------|------------|-----------------------:|-----------------------------------------|
| Office   | 2027-01-31 | =DAYS([@Ends], TODAY()) | =IF([@Days left] < 30, "renew", "ok")  |
| Hosting  | 2026-12-15 | =DAYS([@Ends], TODAY()) | =IF([@Days left] < 30, "renew", "ok")  |
```

**Lookup**

| Function | What it does |
|----------|--------------|
| `LOOKUP(value, search_range, result_range)` | the result cell at the position of the first exact match |

See the currency example in [References](#references).

**Sparklines**

| Function | What it does |
|----------|--------------|
| `SPARK(range)` | draws the numbers as a tiny line chart; the value is the last number |

## Display formats

Formats change only how numbers look, never the value. Set them in the directive's `format`, or
from the column menu in the preview (click a column header → Format).

| Pattern | Example value | Shows |
|---------|---------------|-------|
| `0` | 1234.567 | 1,235 |
| `0.00` | 1234.567 | 1,234.57 |
| `#` | 1234.567 | automatic |
| `0%` | 0.256 | 26% |
| `0.0%` | 0.256 | 25.6% |
| `0.00 €` | 12.5 | 12.50 € |
| `$0` | 12.5 | $13 |
| `0 km`, `0.0 h` | 7.4 | 7 km, 7.4 h |
| `date:YYYY-MM-DD` | 2026-03-31 | 2026-03-31 |
| `date:D MMM YYYY` | 2026-03-31 | 31 Mar 2026 |
| `bar` | 0.6 | a thin progress bar with 60% |

Date tokens: `YYYY YY MMMM MMM MM M DD D HH H mm ss`.

Without a format, integers show as they are, other numbers with up to 4 decimals, and
`PROGRESS(…)` as a percent.

```markdown
<!-- nodio:table id=trip format="Cost: 0.00 €; Share: 0%; Booked on: date:D MMM YYYY" -->
| Item   | Cost | Share                | Booked on  |
|--------|-----:|---------------------:|------------|
| Flight | 189  | =[@Cost]/SUM([Cost]) | 2026-02-14 |
| Hotel  | 420  | =[@Cost]/SUM([Cost]) | 2026-02-20 |
| Food   | 150  | =[@Cost]/SUM([Cost]) | 2026-03-01 |
| Total  | =SUM([Cost]) |              |            |
```

## Sparklines

`=SPARK(…)` draws a small line chart inside a cell. Down a column use `=SPARK(B1:B12)`; across a
row use `=SPARK([@Jan]:[@Dec])`.

```markdown
<!-- nodio:table id=months -->
| Metric  | Jan | Feb | Mar | Apr | Trend                 |
|---------|----:|----:|----:|----:|-----------------------|
| Revenue | 120 | 135 | 160 | 150 | =SPARK([@Jan]:[@Apr]) |
| Costs   | 90  | 95  | 99  | 110 | =SPARK([@Jan]:[@Apr]) |
```

## Inline formulas

Inline code that starts with `=` in a paragraph is replaced by its value. It can use every table
of the note; name the table, because a paragraph has no table of its own:

```markdown
We spent `=SUM(expenses![Amount])` in total,
`=SUMIF(expenses![Category], "Food", expenses![Amount])` of it on food,
across `=COUNTA(expenses![Month])` entries.
```

A value from a single column is shown in that column's format (`2,830.50 €` with the
`expenses` table above). Counts such as `COUNT`, `COUNTIF` or `CHECKED` stay plain numbers.

Inline formulas can be turned off in Settings → Sheets. Then `` `=…` `` shows as ordinary code.

## Charts

A chart is a fenced code block with `chart` after the opening backticks. Inside, each line is a
`key: value` pair, and `#` starts a comment. The data comes from the **computed** values of a
table in the same note, so formula columns can be charted too. Summary rows are left out.

````markdown
<!-- nodio:table id=sales -->
| Month | Revenue | Costs |
|-------|--------:|------:|
| Jan   | 120     | 90    |
| Feb   | 135     | 95    |
| Mar   | 160     | 99    |

```chart
type: bar
data: sales
x: Month
y: Revenue, Costs
title: Revenue vs costs
```
````

### Keys

| Key | Values | Default |
|-----|--------|---------|
| `type` | `bar`, `hbar`, `line`, `area`, `pie`, `donut`, `scatter` | `bar` |
| `data` | table `id` or `tableN` | the nearest table above the chart |
| `x` | column for the categories / x axis | the first non-numeric column |
| `y` | one or more numeric columns, comma-separated | all numeric columns |
| `group` | how rows with the same `x` combine: `sum`, `avg`, `min`, `max`, `count`, `none` | `sum` |
| `stacked` | `true` / `false` (bar, area) | `false` |
| `filter` | one condition: `Category = Food`, `Amount > 100` (also `<>`, `>=`, `<=`) | none |
| `sort` | `x`, `y` (largest first), `none` | `none` |
| `limit` | keep the first N categories (after sorting) | all |
| `title` | chart title | none |
| `height` | pixels, 120–600 | `240` |
| `legend` | `auto`, `top`, `bottom`, `none` | `auto` |
| `colors` | theme palette indices 1–8: `colors: 2, 5` | in order |
| `values`, `labels` | data typed in directly, without a table | none |

### Chart types

- `bar`: vertical bars, side by side for several `y` columns, or on top of each other with
  `stacked: true`.
- `hbar`: horizontal bars, good for long category names.
- `line`, `area`: trends. `area` can be stacked.
- `pie`, `donut`: shares of a whole. They need exactly one `y`; `x` gives the labels.
- `scatter`: points; `x` must be numeric.

If `x` is a date column, the chart uses a time axis sorted by date.

### Examples

Total per category, largest first. `group: sum` adds up rows that share a category:

````markdown
```chart
type: hbar
data: spend
x: Category
y: Amount
sort: y
title: Spending by category
```
````

How many entries per category. `group: count` counts rows, so `y` isn't needed:

````markdown
```chart
type: donut
data: spend
x: Category
group: count
```
````

Only one category:

````markdown
```chart
type: line
data: spend
x: Date
y: Amount
filter: Category = Food
title: Food over time
```
````

Stacked monthly costs:

````markdown
```chart
type: bar
data: sales
x: Month
y: Revenue, Costs
stacked: true
legend: bottom
colors: 3, 6
```
````

Top three by value:

````markdown
```chart
type: bar
data: spend
x: Category
y: Amount
sort: y
limit: 3
```
````

Correlation between two numeric columns:

````markdown
<!-- nodio:table id=study -->
| Hours | Score |
|------:|------:|
| 1     | 52    |
| 2     | 61    |
| 4     | 70    |
| 6     | 84    |

```chart
type: scatter
data: study
x: Hours
y: Score
```
````

A quick chart without a table:

````markdown
```chart
type: pie
values: 45, 30, 25
labels: Rent, Food, Other
title: Budget split
```
````

If something is wrong in a chart (an unknown column, no numeric data…), a small error box names
the problem instead of the chart. The rest of the note still renders.

Hover over a chart for exact values, and use its menu to **Copy as PNG**, **Save as PNG…** or
**Copy SVG**.

## Spreadsheet notes

A note that is just a table can open as a full-size sheet: use **New Sheet**, or put this at
the top of the file:

```markdown
---
view: spreadsheet
---
```

The grid edits the Markdown table below it, with the same formulas and formats as anywhere else.
Copying or filling a formula moves its references along; `$` keeps one fixed (`$A$1`, `A$1`).
The `Σ` button (or a right click, or the Sheet menu) calculates on the selected cells: sums and
averages, percent of total, running totals, changing numbers by a percentage. `⌘E` shows the text;
edits that would break the table are refused there.

Right click a column letter to sort, filter or group what the grid shows (**Sort View**,
**Filter…**, **Group by**) without changing the file, to turn the column into a dropdown and color
its options, or to insert a chart. **Sort Ascending / Descending** reorder the rows in the file.
Charts and any other text of the note show in a pane beside the grid.

## Working with tables in the preview

Most of the above can be done with clicks instead of typing. Hover over a table to see its
toolbar:

- **Σ Summary row**: adds a `Total` row that sums every numeric column, or removes it.
- **Chart**: inserts a ` ```chart ` block below the table (and gives the table an `id` if it
  has none).
- **Copy as CSV** / **Copy as Markdown**: the computed values.
- **Full width / Narrow table**: lets the table span the whole preview, and back. Remembered
  for each table.

Click a column header for:

- **Calculate**: None / Sum / Average / Min / Max / Count / Count non-empty / Median / Checked /
  Progress. This writes the formula into the summary row.
- **Format**: Automatic / Number / Percent / Currency… / Date / Progress bar. This is written to
  the directive.
- **Sort** and **Filter…**: only change what the preview shows, never the file.
- **Group by column**: shows one table per value, each with its own totals. This also only
  changes the preview.

Click a cell to edit its value or formula right in the preview; `Tab` moves to the next cell.
The pencil in the table's toolbar (**Edit as Markdown**) opens the whole table, directive
included, to rename headers or add columns. Editing in the preview is on by default
(**Settings → Editor → Edit in the preview**).

In the editor:

- typing `=` in a cell suggests functions and column names;
- the value of the formula under the cursor shows next to it;
- tables are re-aligned when you leave them.

## Errors

A formula that can't be computed shows a red badge. Hover over the badge to see why.

| Error | Meaning |
|-------|---------|
| `#REF!` | unknown cell, column, header or table |
| `#NAME?` | unknown function |
| `#VALUE!` | wrong type, e.g. a number expected, text found |
| `#DIV/0!` | division by zero |
| `#CYCLE!` | circular reference, e.g. a data row summing its own column |
| `#PARSE!` | the formula can't be read (with the position) |

Wrap a formula in `IFERROR(…, fallback)` to show something else instead of an error.

## A complete example

````markdown
# Q1 budget

<!-- nodio:table id=budget format="Planned: 0 €; Actual: 0 €; Diff: 0 €; Used: bar" -->
| Category | Planned | Actual | Diff                    | Used                    |
|----------|--------:|-------:|------------------------:|-------------------------|
| Rent     | 3600    | 3600   | =[@Planned] - [@Actual] | =[@Actual] / [@Planned] |
| Food     | 1500    | 1320.5 | =[@Planned] - [@Actual] | =[@Actual] / [@Planned] |
| Travel   | 800     | 940    | =[@Planned] - [@Actual] | =[@Actual] / [@Planned] |
| Total    | =SUM([Planned]) | =SUM([Actual]) | =SUM([Diff]) | =SUM([Actual]) / SUM([Planned]) |

Spent `=SUM(budget![Actual])` of `=SUM(budget![Planned])`.
Categories over budget: `=COUNTIF(budget![Diff], "<0")`.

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

- Type numbers plainly in cells (`1320.5`) and put currencies and units in the `format`. They
  stay numbers and look the same everywhere.
- A `|` inside a cell, even inside a formula's text, must be written as `\|`.
- Keep header names short and unique, and refer to them as `[Header]` rather than by letter.
- Use `[@Column]` for calculations within a row; put summary rows at the bottom.
- Give a table an `id` as soon as a chart or another table uses it.
- Charts need numeric `y` columns; to count rows per category use `group: count`.
