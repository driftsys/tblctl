# tblctl

A hermetic, cross-platform CLI for tables in Markdown docs (GitLab, GitHub,
mdbook): it classifies tables from XLSX/XLS/XLSB/ODS/DOCX/CSV/Markdown sources,
imports them as a Markdown table, a diffable CSV or a link stub, checks Markdown
tables against size limits, and exports back to XLSX.

> **Status: early development.** All four commands work. Scope and rules are
> tracked in **[#1](https://github.com/driftsys/tblctl/issues/1)**.

Siblings: [`diagctl`](https://github.com/driftsys/diagctl) (SVG diagrams) and
[`pixctl`](https://github.com/driftsys/pixctl) (raster images).

Exit codes: `0` clean · `1` ≥1 check failed · `2` operational error (an
unreadable file, a wrong `--out`, an argument error).

## Install

From the latest GitHub release (macOS, Linux; checksum-verified):

```sh
curl -fsSL https://raw.githubusercontent.com/driftsys/tblctl/main/install.sh | sh
```

Windows (PowerShell):

```powershell
irm https://raw.githubusercontent.com/driftsys/tblctl/main/install.ps1 | iex
```

`TBLCTL_INSTALL_DIR` (default `~/.local/bin`) and `TBLCTL_VERSION` (default
latest) override the defaults.

Manual download:

```sh
gh release download -R driftsys/tblctl -p 'tblctl-<target>*'
```

From source:

```sh
cargo install tblctl
```

## Agent skill

[`skills/tblctl/SKILL.md`](skills/tblctl/SKILL.md) tells a coding agent when to
run `tblctl` and how to react to each result. To use it in a project, copy the
`skills/tblctl` directory into the skills directory of your agent, for example
`.claude/skills/` for Claude Code.

## Usage

Inputs: XLSX, XLSM, XLS, XLSB, ODS, DOCX, CSV and Markdown.

```sh
tblctl classify att/*.xlsx att/*.docx     # which rule applies to each table
tblctl import att/limits.xlsx --sheet Limits --out docs/limits.md
tblctl check docs/*.md                    # lint Markdown tables
tblctl export docs/limits.md --out limits.xlsx
```

Rules, first match wins:

| Rule | Target   | When                                                                                                 |
| ---- | -------- | ---------------------------------------------------------------------------------------------------- |
| T0   | skip     | empty, duplicate of an earlier table (a table with meaningful colour is kept), or a revision history |
| T1   | Markdown | within the size limits, one visible sheet, no merged data cells, no images, no colour                |
| T2   | CSV      | larger, one visible sheet, no merged data cells, no images, no colour, no formulas                   |
| T3   | link     | everything else: a one-line link to the source with sheet and size                                   |

`classify` prints one line per table and a summary line, except when no input
could be read:

```text
T1  markdown docs/spec.md#line 1  1×2
T2  csv      att/limits.xlsx#Limits  40×2  rows 40 > 30
2 tables: 0 T0, 1 T1, 1 T2, 0 T3
```

`import` writes the format the rule selects; `--as md|csv|link` forces a format
instead (an empty table is never written). Markdown tables are written with
aligned columns, the layout `prim` writes; `--compact` writes them without
padding. `--out` must end in `.md` (Markdown or link) or `.csv` (CSV). `--sheet`
selects a table when the input has several (a sheet name, `line N` for Markdown,
`table N` for DOCX). `import` replaces an existing `.md` file only when it is
empty or holds nothing but one table or one link, as `import` or an earlier
version of it writes it; `--force` replaces any `.md` file except the input. An
existing `.csv` file is always replaced. `import` and `export` write their
status line (`T1  markdown a.xlsx#S  -> out.md`) to stderr; their output is the
file, so stdout stays empty.

`check` prints one line per pipe table outside code blocks and HTML comments:

```text
PASS    [T1] docs/spec.md:12  3×4
FAIL    [T1] docs/spec.md:40  45×6 rows 45 > 30; suggest CSV
REVIEW  [T1] docs/spec.md:90  4×3 cell 131 > 120, text 96 <= 120 without markup
3 tables: 1 passed, 1 failed, 1 review
```

The summary line is omitted when no input could be read.

A table whose header fully matches the T0 revision-history rule (for example
`Date | Author`) passes whatever its size, with the reason
`revision history (T0)`, because `classify` skips it.

`REVIEW` means a human must decide. A table over a limit is `REVIEW` instead of
`FAIL` only for a soft reason
([AD-0007](docs/decisions/0007-check-review-conditions.md)):

- its header looks like a revision history without matching the T0 rule, for
  example `Date | Changes` or `Rev | Description`
  (`looks like a revision history`);
- or only its longest cell is over `--max-cell`, and it is within the limit once
  markup is left out: inline HTML tags, code span backticks, `**bold**`,
  `_emphasis_` and `~~strikethrough~~` delimiters, and entities such as `&amp;`
  counted as one character (`text 96 <= 120 without markup`).

`REVIEW` exits 0; `--strict` makes it exit 1. A `FAIL` exits 1 and an unreadable
input exits 2 in both cases.

`export` writes each table of a Markdown or CSV file to one sheet of an XLSX
file. The output is byte-identical for the same input.

Merged data cells are detected in XLSX, XLS, ODS and DOCX. They cannot be read
from XLSB, so every XLSB table that T0 does not skip is T3 (link) with the
reason `merged cells
unknown (XLSB)`. Images are detected in XLSX, ODS and DOCX,
and in XLS when they use the picture record of Excel 5 and 95. For other
pictures in XLS and XLSB, `calamine` lists them but not their sheet, so every
table of a workbook that holds such pictures, except one that T0 skips, is T3
with the reason `images unknown (XLS)` or `images unknown (XLSB)`. An XLS file
that cannot be searched for pictures gets the same reason. In XLSX, only the
pictures that `calamine` reports count as images, and in ODS only pictures
(`draw:image`); charts and shapes are not detected as images.

Meaningful cell colour is detected in XLSX and XLSM and makes a table T3 with
the reason `colour`. Meaningful colour is fills and font colours that are not
header-only, whole-column or alternating bands of whole rows (bands are counted
only from 4 data rows), and any conditional format on data cells. With one data
row, any data cell whose colour differs from the colour of the default cell
style is meaningful. Colour on a part of the text of a data cell (rich text) is
meaningful, unless it is automatic, the colour of the default font or the colour
of the cell's own font. Colour is not detected when it comes from a number
format such as `[Red]0`, or when the colour of whole cells alternates exactly
from row to row in every column, which looks like bands. Bands that leave out a
used column, and equal colours that the file writes in different ways, can make
a table T3 although the colour has no meaning. Colour is not detected in XLS,
XLSB, ODS or DOCX.

On a terminal, `PASS` is green, `FAIL` red, `REVIEW` yellow, and the `classify`
rule is dim (T0), green (T1, T2) or yellow (T3). Set `NO_COLOR` to a non-empty
value to turn colour off, or `CLICOLOR_FORCE` to turn it on when the output is
not a terminal. `NO_COLOR` wins when both are set.

The T1 limits are 30 data rows, 8 columns and 120 characters per cell. In
Markdown, a link counts as its text only. `--max-rows`, `--max-cols` and
`--max-cell` change the limits on `classify`, `import` and `check`.

## JSON output

With `--json`, every command prints one JSON object on stdout, also when an
error occurs ([AD-0005](docs/decisions/0005-json-envelope-and-human-output.md)):

```sh
tblctl classify --json spec.md missing.xlsx
```

```json
{
  "schema": "tblctl/classify/v1",
  "results": [
    {
      "file": "spec.md",
      "table": "line 1",
      "rule": "t1",
      "target": "markdown",
      "rows": 1,
      "columns": 2,
      "reasons": []
    }
  ],
  "summary": {
    "tables": 1,
    "t0": 0,
    "t1": 1,
    "t2": 0,
    "t3": 0
  },
  "errors": [
    {
      "code": "read_failed",
      "message": "missing.xlsx: Xlsx error: I/O error: No such file or directory (os error 2)",
      "file": "missing.xlsx"
    }
  ]
}
```

| Command    | `results`, one object per                                                                   | `summary`                          |
| ---------- | ------------------------------------------------------------------------------------------- | ---------------------------------- |
| `classify` | table: `file`, `table`, `rule`, `target`, `rows`, `columns`, `reasons`                      | `tables`, `t0`, `t1`, `t2`, `t3`   |
| `check`    | table: `file`, `line`, `status`, `rule`, `rows`, `columns`, `reasons`                       | `tables`, `pass`, `fail`, `review` |
| `import`   | imported table: `file`, `table`, `rule`, `target`, `out` (`null` if not written), `reasons` | `written` (0 or 1)                 |
| `export`   | worksheet: `table`, `sheet`, `rows`, `columns`                                              | `out` (`null` on error), `sheets`  |

Each error has `code`, `message`, `file`, a `hint` when there is one, and the
fields of its code. Codes: `read_failed`, `unsupported_type`, `no_table`,
`several_tables` (with `tables`), `no_such_table` (with `tables`),
`wrong_extension` (with `expected`), `same_file`, `out_exists`, `write_failed`.
Errors are also written to stderr as `tblctl: <message>`. An argument error (an
unknown flag, a missing argument) is printed as text on stderr by the argument
parser, with exit 2 and no JSON.

## License

MIT

<!-- git-std:bootstrap -->

## Post-clone setup

Run `./bootstrap` after `git clone` or `git worktree add`.
