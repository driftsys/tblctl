---
name: tblctl
description: Use when bringing a table from an Excel, ODS, DOCX or CSV file into a README, a specification or another Markdown page, when adding or reviewing a large Markdown table, and when a Markdown table is hard to read or to compare in a diff, or CI reports a tblctl failure.
---

# tblctl

A copied table can be correct cell by cell and still be wrong for the page: a
long table is hard to read and to compare in a diff, and colours, merged cells
and pictures are lost in Markdown. `tblctl` reads the source file and says which
form fits: a Markdown table, a CSV file, or a link to the source.

**Classify the source before you write anything.** `check` reads only the
Markdown page, so it cannot tell that a colour or a merged cell was lost.

**Colour is detected only in XLSX and XLSM, and only for whole cells.** For XLS,
XLSB, ODS and DOCX, for cells with text in several colours or a colour from the
number format, and for a table whose colours alternate from row to row, look at
the source yourself before you use a Markdown table or a CSV file.

**`import` writes a whole file. It does not insert into a page.** Give `--out` a
new file, then edit the page. `import` refuses a page that holds anything else
than one table or one link, and `--force` deletes its content: do not use it on
a page. An existing CSV file is replaced without a warning.

## Steps

1. Classify each table of the source, and note its rule and the reason:

   ```sh
   tblctl classify att/limits.xlsx
   ```

2. Import it into a new file in the directory of the page, so that a link in it
   is correct for the page:

   ```sh
   tblctl import att/limits.xlsx --out docs/limits.md
   ```

   For the rule `T2`, use `--out docs/limits.csv`.

3. Put the result in the page, as the table below says.
4. Check the page. Report its result, and the rule from step 1:

   ```sh
   tblctl check docs/spec.md
   ```

If the source has several tables, choose one with `--sheet`, by the name that
`classify` prints after the `#`.

## Use the rule

| Rule | Meaning                                    | What to do                                                                                 |
| ---- | ------------------------------------------ | ------------------------------------------------------------------------------------------ |
| `T0` | Empty, duplicate or revision history       | Leave the table out and tell the user. Do not import a duplicate: `import` can write it.   |
| `T1` | Fits in Markdown                           | Copy the table into the page, then delete the imported file.                               |
| `T2` | Too large for a page                       | Keep the `.csv` file, and link it from the page with its number of rows and columns.       |
| `T3` | Would lose something, or cannot be decided | Copy the link line into the page, then delete the imported file. Tell the user the reason. |

- **`T3` with `colour` as the only reason:** a Markdown table is possible when
  the text says what the colours say, for example `Yes (failed)`. Ask the user
  what the colours mean. Do not guess.
- **`--as md`** forces a Markdown table. Use it only when the user accepts what
  the reason says is lost.
- **`FAIL` from `check`:** the table is over a limit: 30 rows, 8 columns or 120
  characters in a cell. Move it to a CSV file and link it: `import` also reads a
  Markdown page. Raise a limit with `--max-rows`, `--max-cols` or `--max-cell`
  only when the project uses that limit, and then in `classify`, `import` and
  `check`.
- **`REVIEW` from `check`:** look at the table and report what you decided.
  `check` exits 0 for a `REVIEW`, but 1 with `--strict`, which a CI job can use.

To give a table back as a workbook, use `tblctl export`.

`tblctl import --help` lists the options of `import`. Exit code 1 means that a
check failed, and 2 that the command could not do its work: read the message.

If `tblctl` is not installed, ask the user before you install it
(<https://github.com/driftsys/tblctl#install>). Without it, say that the table
was not classified.
