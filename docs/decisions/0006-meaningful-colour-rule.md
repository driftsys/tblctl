# AD-0006: Meaningful cell colour makes a table T3

## Context

Some XLSX attachments carry meaning in cell colour, for example a red, amber or
green status cell. Converting such a table to Markdown or CSV loses the meaning
without a warning. Issue #1 requires "colour not meaningful" for T1 and T2.
tblctl must decide which colour is meaningful. A false T3 only keeps a table as
XLSX; a missed case loses information. The rule therefore prefers a false T3 to
a missed case.

## Options

- A. Any variation: two or more different colours on data cells give T3. Simple,
  but striped rows also become T3. Rejected: banding is common and carries no
  meaning.
- B. Variation that is not decoration: ignore the header, whole-column colour
  and alternating row bands; count any other variation and any conditional
  format on data cells. Chosen.
- C. A REVIEW state instead of T3. Rejected for now: it depends on issue #10,
  whose REVIEW trigger is not decided.
- Within B, a banding rule based on row parity at every table size. Rejected
  after review: it missed status tables of 1 to 3 data rows.

## Decision

For XLSX and XLSM, a table is T3 with the reason `colour` when its data cells
carry meaningful colour. The header (the first row of the used range) is
ignored.

- The colour of a data cell is the pair (fill, font) as written in
  `xl/styles.xml`. Themes are not resolved to RGB. A row or cell without an `r`
  attribute takes the next position. A `<c>` element without `s` uses style 0. A
  cell with no `<c>` element uses the row style (with `customFormat`), else the
  column style, else style 0. A cell whose colour equals the colour of style 0
  counts as uncoloured, because writers give the default font an explicit theme
  colour.
- A link cell takes the font colour of style 0 when its font colour is a link
  colour; its fill is kept. A link cell is a cell inside the `ref` range of a
  `<hyperlink>` element of the sheet, or a cell whose style is based on the
  built-in Hyperlink or Followed Hyperlink cell style (`builtinId` 8 or 9),
  which covers `HYPERLINK()` formula cells. A link colour is the theme hyperlink
  colour (`theme` 10 or 11 without `tint`) or the font colour of those built-in
  cell styles. Writers give a link this blue font, so it carries no meaning. A
  link cell with a fill or another font colour (for example red) still counts,
  and so does a blue font on a cell that is not a link.
- 1 data row: any coloured data cell is meaningful.
- 2 or 3 data rows: different colours within one column are meaningful.
- 4 or more data rows: colour is decorative if and only if it depends only on
  the column and the parity of the row, and the two parities differ in every
  column or in none. Any other variation is meaningful, so a highlighted total
  row is meaningful.
- Colour on a part of the text of a data cell (rich text) is meaningful,
  whatever the number of data rows, unless it is automatic, the colour of the
  default font or the colour of the cell's own font. A cell whose whole text is
  one such part counts too.
- A gradient fill is a fill, known by the colours of its stops.
- A table with meaningful colour is not skipped as a duplicate (T0) of a table
  with the same text.
- Any conditional format whose range overlaps a data cell is meaningful,
  including one stored only in the Excel 2010 (`x14`) extension block.
- Excel table styles do not use cell styles and are ignored.
- XLS, XLSB, ODS and DOCX are not checked for colour.

## Consequences

- Colours that are equal but encoded differently (for example `rgb` and `theme`)
  compare as different, which can give a false T3.
- Known limits, accepted: number-format colour (`[Red]`) is not detected,
  because it normally follows from the value, which is kept; cell colour that
  alternates exactly in every column is read as banding, also when it is a
  status colour on whole rows or a status column in a table with row bands; a
  row band that leaves out a used column gives a false T3; a link cell whose
  blue font is written as a colour other than a link colour (for example an
  `rgb` blue set directly instead of the Hyperlink cell style) can give a false
  T3, and so can a part of a link in the link colour when the cell's own font
  has the default colour. When a colour part cannot be read, the file is still
  classified, with no colour detected for the affected sheet (or for the whole
  file when the workbook, relationships or styles part is unreadable; without
  the shared strings, only the colour on a part of a shared text is not
  detected), so such a table can be T1 or T2.
- Also accepted: a sheet target that holds `..` is not normalised, so a visible
  sheet with such a target normally cannot be read and the file is reported as
  unreadable.
- Moving to a REVIEW state later (option C) is a new decision tied to issue #10.

Satisfies: [issue #8](https://github.com/driftsys/tblctl/issues/8),
[issue #1](https://github.com/driftsys/tblctl/issues/1) Related: AD-0002
