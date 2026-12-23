---
name: tblctl
description: Use when bringing a table from an Excel, OpenDocument, Word or CSV file into a README, a specification or another Markdown page, when adding or reviewing a large Markdown table, and when a Markdown table is hard to read or to compare in a diff, or CI reports a tblctl failure.
---

# tblctl

A copied table can be correct cell by cell and still be wrong for the page: a
long table is hard to read and to compare in a diff, and colours, merged cells
and pictures are lost in Markdown. `tblctl` reads the source file and says which
form fits: a Markdown table, a CSV file, or a link to the source.

**Classify the source before you write anything.** `check` reads only the
Markdown page, so it cannot tell that a colour or a merged cell was lost.

**`import` replaces the file given with `--out`.** Never give it an existing
page: write a new file, then edit the page.

## Steps

1. Classify each table of the source:

   ```sh
   tblctl classify att/limits.xlsx
   ```

2. Import it into a new file in the directory of the page, so that a link in it
   is correct for the page:

   ```sh
   tblctl import att/limits.xlsx --out docs/limits.md
   ```

3. Put the result in the page, as the table below says.
4. Check the page, and report the result with the rule that applied:

   ```sh
   tblctl check docs/spec.md
   ```

If the source has several tables, choose one with `--sheet`.

## Use the rule

| Rule | Meaning                                    | What to do                                                                                                                        |
| ---- | ------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------- |
| `T0` | Empty, duplicate or revision history       | Nothing is written. Leave the table out and tell the user.                                                                        |
| `T1` | Fits in Markdown                           | Copy the table into the page, then delete the imported file.                                                                      |
| `T2` | Too large for a page                       | Use an `--out` path that ends in `.csv`. Keep the CSV file, and link it from the page with its number of rows and columns.        |
| `T3` | Would lose something, or cannot be decided | Copy the link line into the page, then delete the imported file. The reason in the output says what would be lost: tell the user. |

- **`T3` with the reason `colour`:** a Markdown table is possible when the text
  says what the colours say, for example `Yes (failed)`. Ask the user what the
  colours mean. Do not guess.
- **`--as md`** forces a Markdown table. Use it only when the user accepts what
  the reason says is lost.
- **`FAIL` from `check`:** the table is over a limit: 30 rows, 8 columns or 120
  characters in a cell. Move it to a CSV file and link it. Raise a limit with
  `--max-rows`, `--max-cols` or `--max-cell` only when the project uses that
  limit.
- **`REVIEW` from `check`:** look at the table and report what you decided.
  `check` exits 0 for a `REVIEW`, but 1 with `--strict`, which a CI job can use.

`tblctl import --help` lists the options of `import`. Exit code 1 means that a
check failed, and 2 that the command could not do its work: read the message.

If `tblctl` is not installed, ask the user before you install it
(<https://github.com/driftsys/tblctl#install>). Without it, say that the table
was not classified.
