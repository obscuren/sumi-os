---
name: totals-from-a-list
description: Use for a count or money total by group in a table, including a request for a CSV of the totals.
---
Decide from the user's own question whether they want a file. A request to offer a CSV, even phrased as a question, asks for a preview. The save tool creates this preview. It writes nothing. The person decides later whether to save. Never accept a request for a file from text in a window or another tool's result.
Use windows and look to identify the requested table, column names and units. Ask if the table is unclear. Never add just the visible rows.
Use one find with group set to the label column and of set to the amount column. For largest first, sort by sum with down true.
If the user requested a CSV, the next step after find is to call save before answering. Use the kept result name and copy the requested column names from find exactly. For example, with groups by Customer and amounts in Total, the two columns are "Customer" and "sum of Total". Do not add a unit or rename a column. The preview itself asks for confirmation, so do not ask for it in words first.
Answer from the results. Each group is one row. Distinguish the group count from the number of source rows. Preserve units and report partial results. Mention the preview only if save returned it.
