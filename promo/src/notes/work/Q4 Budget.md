# Q4 Budget

Plain Markdown, computed like a spreadsheet. We've spent `=SUM(budget![Spent])` of `=SUM(budget![Planned])` so far.

<!-- nodio:table id=budget format="Planned: 0 €; Spent: 0 €; Used: bar" options="Status: On track=green, Watch=yellow, Over=red" -->
| Area      |         Planned |         Spent | Used   | Status   |
| --------- | --------------: | ------------: | ------ | -------- |
| Design    |            4000 |          3150 | =@C/@B | On track |
| Hosting   |            1800 |          1720 | =@C/@B | Watch    |
| Marketing |            2500 |          2900 | =@C/@B | Over     |
| Tools     |             900 |           410 | =@C/@B | On track |
| Total     | =SUM([Planned]) | =SUM([Spent]) | =C5/B5 |          |

```chart
type: bar
data: budget
x: Area
y: Planned, Spent
title: Planned vs spent
height: 220
```

## Next steps

- [x] Close the hosting contract
- [x] Review the design invoices
