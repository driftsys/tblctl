# Classification fixtures

The files directly in this folder are generated test inputs, not files authored
in Excel, LibreOffice or Word. No office application is needed to regenerate
them. The files in `calamine/` and `word/` were saved by office applications
(see below).
`tests/fixtures.rs` runs `tblctl classify --json` on each committed file. It
checks the exact rule, reasons and dimensions, for the generated files also the
target and the summary, and for the file in `word/` also the target. For
`t3-old-picture-second-sheet.xls` it checks the reasons of both tables only. For
some files it also runs `tblctl import --as csv` and checks the cell values.
Normal Rust test runs do not use Python or regenerate files.

## Coverage

Each generated file contains one visible sheet named `Data` or one DOCX table,
except `t3-old-picture-second-sheet`, which has two visible sheets.

| File stem                     | Formats                    | Content                                                          | Rule | Exact reasons                                          |
| ----------------------------- | -------------------------- | ---------------------------------------------------------------- | ---- | ------------------------------------------------------ |
| `t0-revision-history`         | XLS, XLSX, ODS, DOCX, XLSB | Version, date, author and description, with two revision entries | T0   | `revision history`                                     |
| `t1-small`                    | XLS, XLSX, ODS, DOCX       | Two columns and one data row                                     | T1   | Empty array                                            |
| `t2-wide`                     | XLS, XLSX, ODS, DOCX       | Nine columns and one data row                                    | T2   | `columns 9 > 8`                                        |
| `t3-merged`                   | XLS, XLSX, ODS, DOCX       | A horizontal merge across the first data row                     | T3   | `merged data cells`                                    |
| `t1-header-merged`            | XLS                        | A horizontal merge in the header only                            | T1   | Empty array                                            |
| `t3-header-data-merged`       | XLS                        | A vertical merge from the header into the data                   | T3   | `merged data cells`                                    |
| `times`                       | XLS                        | Dates, times of day and durations                                | T1   | Empty array                                            |
| `t3-wide-unknown-merges`      | XLSB                       | The same wide table as `t2-wide`                                 | T3   | `merged cells unknown (XLSB)`, `columns 9 > 8`         |
| `t3-unknown-merges`           | XLSB                       | The same small table as `t1-small`, without merges               | T3   | `merged cells unknown (XLSB)`                          |
| `t0-picture`                  | XLS                        | The same table as `t0-revision-history`, with a picture          | T0   | `revision history`                                     |
| `t3-picture`                  | XLS                        | The same small table as `t1-small`, with a picture               | T3   | `images unknown (XLS)`                                 |
| `t3-picture`                  | XLSB                       | The same small table as `t1-small`, with a picture               | T3   | `merged cells unknown (XLSB)`, `images unknown (XLSB)` |
| `t3-old-picture`              | XLS                        | `t1-small` with a picture in an `ImData` record                  | T3   | `images`                                               |
| `t3-old-picture-book`         | XLS                        | The same, with the stream name of Excel 5 and 95                 | T3   | `images`                                               |
| `t1-hidden-old-picture`       | XLS                        | `t1-small`, with such a picture on a hidden sheet                | T1   | Empty array                                            |
| `t3-old-picture-after-hidden` | XLS                        | The same as `t3-old-picture`, after an empty hidden sheet        | T3   | `images`                                               |
| `t3-old-picture-second-sheet` | XLS                        | Two visible sheets, with such a picture on the second            | T3   | `2 visible sheets`; the second sheet also `images`     |

T1 and T2 are unreachable for XLSB with the current reader: every non-skipped
XLSB table carries the unknown-merge structural reason. The XLSB revision
history fixture checks that T0 takes precedence over that reason.

The revision entries are fictional sample content in actual workbook and DOCX
packages. The DOCX and XLSX fixtures exercise revision-history detection through
the CLI and the file readers.

## Files saved by office applications

`calamine/` holds four files from the test suite of
[calamine](https://github.com/tafia/calamine/tree/v0.38.0/tests) 0.38.0, copied
without changes under its MIT licence (`calamine/LICENSE-MIT.md`):

- `date.xls`, `date.xlsb` and `date.ods`: dates and numbers.
- `merged_range.xls`: merges across rows, columns and both.

`word/tables.docx` was built by a script, then opened, edited in one cell and
saved by Word 16.118 for Mac. It has invented content: a revision history, a
small table, and a table with merges across rows and columns. After Word saved
it, these parts were removed, with the references to them: the sensitivity label
that the Office account adds, and three empty footers. Nothing else was changed.

## Generation

From the repository root:

```bash
python3 -m venv /tmp/tblctl-fixtures-venv
/tmp/tblctl-fixtures-venv/bin/python -m pip install -r tests/fixtures/requirements.txt
/tmp/tblctl-fixtures-venv/bin/python tests/fixtures/generate.py
git diff --exit-code -- tests/fixtures
```

The generator uses Python 3 and the pinned `xlwt` dependency. All data of the
generated files lives in `generate.py`. ZIP entries use fixed timestamps,
permissions and ordering, and are stored without compression to avoid
compression-library differences. Regenerating unchanged inputs produces
identical bytes.

- **XLS:** `xlwt` 1.3.0 writes BIFF8 records in an OLE compound file.
  `write_merge` writes the merged data cells. Each file is 5,632 bytes.
  `t0-picture.xls` and `t3-picture.xls` also have an `MsoDrawingGroup` record,
  which `generate.py` builds, with one PNG in its picture store. No sheet record
  places that picture, because `calamine` reads the store only. In the
  `old-picture` files `xlwt` writes the picture itself, in an `ImData` record of
  the sheet. For `t3-old-picture-book.xls`, `generate.py` then renames the
  `Workbook` stream to `Book`; the records stay BIFF8.
- **XLSX:** Hand-built SpreadsheetML XML with inline strings, workbook and
  worksheet relationships, content types and an `A2:B2` merge when requested.
- **ODS:** Hand-built OpenDocument 1.2 XML. The first ZIP entry is the
  uncompressed `mimetype`; the package also contains its manifest and content.
  Merges use `table:number-columns-spanned` and a covered cell.
- **DOCX:** Hand-built WordprocessingML XML with a document relationship,
  content types, table grid and text runs. Merges use `w:gridSpan`.
- **XLSB:** Hand-built BIFF12 records packed into a ZIP package with content
  types and relationships. `workbook.bin` contains `BrtBeginBook`, the sheet
  collection, `BrtBundleSh` and `BrtEndBook`. `sheet1.bin` contains sheet
  boundaries, `BrtWsDim`, sheet-data boundaries, `BrtRowHdr` with column spans,
  and `BrtCellSt` with UTF-16LE inline strings. Record identifiers and lengths
  use BIFF12 variable-length encoding. There are no macros, formulas, shared
  strings or merge records. `t3-picture.xlsb` also has `xl/media/image1.png`,
  which no drawing part refers to, because `calamine` reads the folder only.

The XLSB layout follows Microsoft's
[MS-XLSB specification](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-xlsb/acc8aa92-1f02-4167-99f5-84f9f676b95a),
including its
[workbook grammar](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-xlsb/be874d90-2b52-4141-b7d7-d33426a615f3)
and
[row header example](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-xlsb/f2852968-7ccb-4249-9ede-dbe39343f79e).
These minimal packages are reader fixtures; opening and saving them in office
applications has not been tested.
