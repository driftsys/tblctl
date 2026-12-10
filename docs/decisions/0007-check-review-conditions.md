# AD-0007: When `check` reports REVIEW

## Context

[AD-0001](0001-check-output-and-exit-codes.md) defines three `check` states:
PASS, FAIL and REVIEW. REVIEW means that a human must decide; it exits 0, and 1
with `--strict`. Until this decision no check produced REVIEW, so `--strict` had
no effect.

`check` has one check: a Markdown table fails when its data rows, its columns or
its longest cell exceed `--max-rows`, `--max-cols` or `--max-cell`
([AD-0004](0004-thresholds-as-flags.md)). The cell length is measured as
rendered for links (`[text](url)` counts as `text`), backslash escapes and
`<br>`, but other markup counts as written.

The maintainer decided in issue #10 that a table gets REVIEW, not FAIL, when it
misses the T1 limits only for a soft reason, and that any real breach stays
FAIL. The issue names two soft reasons: a table that looks like a revision
history without fully matching the T0 rule, and a table that is over a limit
only because of markup. This record defines both precisely.

## Options

- Revision history, broad near-match: any header with a `date` word, or with an
  `author`, `description` or `modification` word. Rejected: most time series and
  many data tables have a `Date` column, so real breaches would exit 0.
- Revision history, narrow near-match: two different header cells, as in the T0
  rule, with an inflected or common variant of its words. Chosen.
- Markup: REVIEW for any cell breach of a table that holds markup. Rejected: a
  cell over the limit on its text alone is a real breach.
- Markup: REVIEW when the table is over the cell limit only and every cell is
  within it once markup is removed. Chosen.
- Merged data cells written as HTML: not applicable to `check`. A pipe table
  cannot merge cells, and an HTML `<table>` is not a pipe table, so `check` does
  not see it.
- Meaningful colour ([AD-0006](0006-meaningful-colour-rule.md), option C): not
  applicable. `check` reads Markdown, which has no cell colour; `classify` keeps
  T3 for colour.

## Decision

A table within the limits is PASS. A table over a limit is REVIEW when at least
one of these conditions holds, and FAIL otherwise. Each condition that holds
adds a reason after the exceeded limits.

1. **Near-match of a revision history** (reason
   `looks like a revision history`). The header does not match the T0 rule (a
   cell with the word `date` and a different cell with `author`, `description`
   or `modification`), but one header cell has the word `date`, `dates`, `rev`,
   `revision` or `revisions`, and a different header cell has the word `author`,
   `authors`, `description`, `descriptions`, `modification`, `modifications` or
   `changes`. Words are whole words in any case, as in the T0 rule. Any exceeded
   limit qualifies: a revision history is not data to move to CSV, and a human
   must decide whether to keep, shorten or remove it.
2. **Markup only** (reason `text N <= MAX without markup`, where `N` is the
   longest cell measured as text). The table is within `--max-rows` and
   `--max-cols`, is over `--max-cell`, and every cell, header included, is
   within `--max-cell` when measured as text: the current measure, minus
   - inline HTML tags (`<b>`, `</span>`, `<td colspan="2">`) and HTML comments;
     `<br>` still counts as 1 character;
   - the backticks of a code span and the one space that pads each side;
   - emphasis and strikethrough delimiters (`*`, `**`, `***`, `_`, `__`, `___`,
     `~`, `~~`) when an opening run is matched by a closing run of the same
     character and length (an opening run is followed by a non-space, a closing
     run follows a non-space, and `_` does not open or close inside a word);
   - inside link text, the same markup;

   and with a numeric character reference (`&#8212;`, `&#x2014;`) or a common
   named entity (`&amp;`, `&nbsp;`, `&mdash;` and others in `src/markdown.rs`)
   counted as 1 character. Text the measure does not recognise as markup counts
   as text, so the text measure errs towards a FAIL.

Kept FAIL on purpose:

- A table over `--max-rows` or `--max-cols`, unless condition 1 holds. Markup
  never adds rows or columns.
- A cell over `--max-cell` on its text, even if it also holds markup.
- A header that fully matches the T0 rule (for example `Date | Author`). The
  maintainer's soft reason names a near-match only; how `check` should treat a
  full T0 match is left open (see Consequences).
- Near-matches that are common outside revision histories: `Date | Change`
  (price tables), `Date | Comment(s)`, `Version | Description` (dependency
  lists), and two words in one cell (`Date of changes`).
- Reference links (`[text][ref]`): the label is hidden only if the reference is
  defined, which `check` does not resolve.

Output and exit code:

- Text: `REVIEW  [T1] file:line  rows×columns reasons`, without `suggest CSV`.
  `REVIEW` is yellow on a terminal, as `PASS` is green and `FAIL` red
  ([AD-0005](0005-json-envelope-and-human-output.md)). The summary line becomes
  `N tables: P passed, F failed, R review`, as in pixctl.
- JSON: `status` is `"review"`, and `summary` gains the key `review`:
  `{tables, pass, fail, review}`. `--strict` changes only the exit code; the
  status stays `review`, as in pixctl.
- Exit: 2 if any input cannot be read; otherwise 1 if any table is FAIL, or is
  REVIEW with `--strict`; otherwise 0.
- The schema stays `tblctl/check/v1`. The change is additive: every v1 field
  keeps its name, type and meaning, `review` is the state AD-0001 already
  reserved, and pixctl's `check/v1` carries the same `review` key and value. A
  consumer that rejects unknown status values must accept `review`.

## Consequences

- A table that fails today can become REVIEW and exit 0. CI that must block it
  runs `check --strict`.
- A revision history that fully matches T0 and is over a limit still FAILs with
  `suggest CSV`, while a near-match is REVIEW. Whether `check` should skip a
  full T0 match, or report it as REVIEW too, is an open question for a later
  decision.
- The near-match word lists and the markup measure are heuristics. Widening them
  turns more FAIL into REVIEW and needs a change to this record.
- `classify` and `import` are unchanged: a near-match is still T1 or T2, and
  their cell length still counts markup other than links, escapes and `<br>`.

Satisfies: [issue #10](https://github.com/driftsys/tblctl/issues/10) Related:
AD-0001, AD-0004, AD-0005, AD-0006
