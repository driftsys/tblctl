# Design: `classify`, `import` and `export`

As built. Code: `src/read.rs`, `src/colour.rs`, `src/rules.rs`, `src/write.rs`,
`src/commands.rs`, `src/error.rs`, `src/output.rs`. Output format:
[AD-0005](../decisions/0005-json-envelope-and-human-output.md).

## Table model

Every reader returns `Grid` values (`src/table.rs`): rows of text with the
header first, padded to one width, and the facts the rules need (merged data
cells, formulas, images, meaningful colour, number of visible sheets).

## Readers

| Input                      | Library                                    | One table per                             |
| -------------------------- | ------------------------------------------ | ----------------------------------------- |
| XLSX, XLSM, XLS, XLSB, ODS | `calamine`                                 | visible worksheet                         |
| DOCX                       | `zip` + `quick-xml` on `word/document.xml` | top-level `w:tbl`                         |
| CSV                        | `csv`                                      | file                                      |
| Markdown                   | `src/markdown.rs`                          | pipe table outside code and HTML comments |

- Hidden sheets, chart sheets, dialog sheets, macro sheets and VBA sheets are
  skipped.
- A merged range is flattened by repeating its top-left value. A merge that
  reaches below the header row is a merged data cell. A merge wholly outside the
  used range (formatting only) is ignored; a merge partly outside it is clipped
  to it, so a merge never widens the table. Merges are read for XLSX and XLS
  through `calamine`, and for ODS from `content.xml`
  (`table:number-rows-spanned`, `table:number-columns-spanned`). The XLSB reader
  does not expose merges, so XLSB merges are not detected. Because merged data
  cells cannot be ruled out, every XLSB table that T0 does not skip gets the
  reason `merged cells
  unknown (XLSB)` and is T3.
- Colour is read for XLSX and XLSM only, by `src/colour.rs` with `zip` +
  `quick-xml` from `xl/styles.xml`, `xl/sharedStrings.xml` (the colours of parts
  of a text), `xl/workbook.xml` (the sheet names), the workbook relationships
  (to find each sheet part) and the sheet parts. The colour of a data cell is
  (fill, font) as written, without theme resolution. A gradient fill is the
  colours of its stops, without the angle and the positions. A row or cell
  without an `r` attribute takes the next position, numbered as `calamine`
  numbers it. A `<c>` element without `s` uses style 0. A cell with no `<c>`
  element uses the row `s` with `customFormat`, else the column style, else
  style 0. A cell with the colour of style 0 is uncoloured. A link cell (in a
  `<hyperlink>` range, or with a style based on the built-in Hyperlink or
  Followed Hyperlink cell style) whose font colour is a link colour (`theme` 10
  or 11, or the font colour of those cell styles) takes the font colour of style
  0 and keeps its fill. The header is the first row of the used range. The rule
  is [AD-0006](../decisions/0006-meaningful-colour-rule.md). For XLS, XLSB, ODS
  and DOCX colour is not detected.
- Images are detected for XLSX and ODS, and for XLS as described below. In XLSX,
  only the pictures that `calamine` reports (`pictures_with_metadata`) count;
  charts and shapes are not detected as images. In ODS, a sheet holds an image
  when its `table:table` in `content.xml` has a `draw:frame` with a `draw:image`
  and no `draw:object` or `draw:object-ole` (a chart or OLE object keeps its
  preview in a `draw:image` and is not counted). In XLS and XLSB files
  `calamine` lists the workbook's pictures (`pictures`) but not the sheet that
  holds each one. When it lists any, every table that T0 does not skip gets the
  reason `images unknown (XLS)` or `images unknown (XLSB)` and is T3. `calamine`
  does not list a picture in the `ImData` record (Excel 5 and 95, `xlwt`).
  `src/read.rs` finds these with the `cfb` crate and names their sheet, so only
  that sheet has the reason `images`. A chart in the sheet is not searched. When
  an XLS file cannot be searched, every table that T0 does not skip gets
  `images unknown (XLS)`, also when the file has no picture.
- Dates are written as `YYYY-MM-DD`, or `YYYY-MM-DD HH:MM:SS` when the time is
  not midnight, for XLSX, XLS and XLSB dates and ODS ISO dates alike. A time of
  day without a date, and a duration, are written as `HH:MM:SS`, with `.mmm`
  when the milliseconds are not zero. The hours of a duration can be above 24,
  and a negative duration starts with `-`. With the 1904 date system, a date or
  time on 1904-01-01 is written as a time of day too, because the cell value
  from calamine does not hold the number format. A date stored as ISO text in
  XLSX (`t="d"`) keeps the text of the file, with a space for the `T`, and
  without the time when that is `00:00:00`. Whole numbers are written without a
  decimal point.
- In DOCX, `w:gridSpan` repeats a cell across columns and `w:vMerge` repeats the
  cell above; a vertical merge, or a horizontal one after the header row, is a
  merged data cell. Paragraphs in a cell are joined with line breaks; `w:br`
  becomes a line break and `w:tab` a tab. `w:drawing` or `w:pict` in a table
  marks images.
- In Markdown, `<br>` (any case, with or without `/`) becomes a line break and a
  backslash before ASCII punctuation is removed (`\*` reads as `*`).

## Rules

First match wins (`src/rules.rs`):

1. **T0 skip** — every cell empty; the same content as an earlier table in the
   same run (SHA-256 of the cells), unless this table has meaningful colour; or
   a header where one cell has the word `date` and a different cell has the word
   `author`, `description` or `modification` (whole words, any case).
2. **T1 Markdown** — one visible sheet, no merged data cells, no images, no
   meaningful colour, and within `--max-rows`, `--max-cols` and `--max-cell`.
3. **T2 CSV** — one visible sheet, no merged data cells, no images, no
   meaningful colour, no formulas.
4. **T3 link** — everything else.

For T0, `reasons` says why the table is skipped (`empty`, `duplicate of …`,
`revision history`). For T2 and T3, it lists why the table did not get an
earlier rule. With `import --as`, `reasons` also ends with
`target forced by --as`.

Meaningful colour (XLSX and XLSM) is the T3 reason `colour`:

- 1 data row: any coloured data cell.
- 2 or 3 data rows: different colours within one column.
- 4 or more data rows: any colour that is not a function of (column, row
  parity), or that differs between the parities in some columns only. A
  highlighted total row counts.
- Any conditional format overlapping a data cell.
- A part of the text of a data cell (rich text) with a font colour other than
  automatic, that of style 0 and that of the cell's own style, whatever the
  number of data rows.

Conditional formats are read in both forms: the `sqref` attribute, and the
`<xm:sqref>` element of the Excel 2010 (`x14`) form in `extLst`. A sheet target
that holds `..` is used as written, by `calamine` and by the colour reader, so a
visible sheet with such a target normally cannot be read and the file is
reported as unreadable.

Limits of the colour reader: number-format colour (`[Red]`) is not detected;
cell colour that alternates exactly in every column is read as banding, also
when one of the columns is a status column; a row band that leaves out a used
column can give a false T3; colours equal but encoded differently (`rgb` versus
`theme`) compare as different; a link cell whose blue font is not a link colour
(an `rgb` blue set directly), or a part of a link in the link colour in a cell
with the default font colour, can give a false T3. For a cell with a link font
colour and no Hyperlink cell style, the hyperlink ranges of the sheet are
searched one by one, so many such cells in a sheet with many links take longer.

## Commands

- `classify <file…> [--json]` prints one line per table
  (`T2  csv      a.xlsx#Sheet1  40×2  rows 40 > 30`) and a last line
  `N tables: a T0, b T1, c T2, d T3` (`1 table: …` for one; left out when no
  file can be read). The rule is dim (T0), green (T1, T2) or yellow (T3) when
  stdout is a terminal or `CLICOLOR_FORCE` is set, and never when `NO_COLOR` is
  set. With `--json` it prints the envelope of AD-0005 (schema
  `tblctl/classify/v1`, the objects of AD-0002 in `results`, summary
  `{tables, t0, t1, t2, t3}`). Exit 2 if a file cannot be read, otherwise 0.
- `import <file> [--sheet NAME] [--as md|csv|link] [--compact] [--force] --out PATH [--json]`
  classifies the selected table and writes a Markdown table (T1), CSV (T2) or a
  one-line link stub (T3). `--as` writes the given format instead; the result
  keeps the computed rule and adds the reason `target forced by --as`. `--out`
  must end in `.md` (Markdown, link) or `.csv` (CSV). Without `--as`, T0 writes
  nothing and exits 0; with `--as`, a T0 table is written. An empty table
  ignores `--as`: nothing is written, `target` stays `skip`, `reasons` is
  `["empty"]` and the `--out` extension is not checked. In a Markdown table, a
  line break becomes `<br>` and the characters ``\ | * _ ` [ ] < > & ~`` get a
  backslash, so the text renders as written. Columns are aligned by default:
  each cell is padded to the widest cell of its column, measured in terminal
  columns (East Asian wide characters and emoji count 2, at least 1 per column),
  and the delimiter row has that many dashes. This is the layout `prim` writes,
  so running the formatter afterwards changes nothing. In both modes, a run of
  two or more spaces or tabs in a cell becomes one space (Markdown renders a run
  as one space), before the line break becomes `<br>`. `--compact` writes one
  space on each side of each cell and `---` delimiters instead. The link
  destination is relative to the directory of `--out`, with `%`, `#` and `\`
  percent-encoded, and wrapped in `<>` when it contains spaces, parentheses, `<`
  or `>` (which are percent-encoded). `\`, `[` and `]` in the file and sheet
  names of the label get a backslash. `--sheet` is required when the input holds
  more than one table.
- `export <md|csv> --out x.xlsx [--json]` writes one worksheet per table, named
  `Sheet1` when there is one table and `Table1`, `Table2`, … when there are
  several. `--out` must end in `.xlsx`. A cell is written as a number only when
  the number reads back as the same text, so `007` and `1.50` stay text. The
  creation time is fixed, so the same input gives a byte-identical file.
- `import` and `export` refuse an `--out` that is the input file.
- `import` refuses an existing `.md` file with other content than one table or
  one link stub (`out_exists`), so that a page is not lost. `--force` replaces
  it, but never the input file. An empty file, and an existing `.csv` file, are
  replaced. A link stub that a formatter has changed into an invalid link is
  refused too, because its end is unknown.
- `import` and `export` write their status line
  (`T1  markdown a.xlsx#S  -> out.md`, `2 table(s) -> out.xlsx`) to stderr;
  stdout stays empty in text mode. With `--json`, no status line is written and
  stdout gets the envelope of AD-0005: for `import`, one result
  `{file, table, rule, target, out, reasons}` (`out` is `null` when nothing is
  written) and summary `{written}`; for `export`, one result
  `{table, sheet, rows, columns}` per worksheet and summary `{out, sheets}`
  (`out` is `null` on error).

## Errors

Operational errors are values of `Error` in `src/error.rs`, one variant per
code: `read_failed`, `unsupported_type`, `no_table`, `several_tables`,
`no_such_table`, `wrong_extension`, `same_file`, `out_exists`, `write_failed`.
The text mode message is the `Display` form, written to stderr as
`tblctl: <message>`. With `--json`, `src/output.rs` also writes each error to
the `errors` field of the envelope. `classify` and `check` report each
unreadable file and continue; `import` and `export` stop at the first error.

## Not built

- Colour detection for XLS, XLSB, ODS and DOCX (see Readers).
- OCR of table pictures (out of scope for v0.1).
- Merges in XLSB files, and the sheet of a picture that `calamine` lists in an
  XLS or XLSB file (these tables are T3 unless T0 skips them, see Readers).
- A link stub for a source on another Windows drive than `--out`: the relative
  path is not valid.
