//! Writes a table as Markdown, CSV, a link stub or XLSX.

use crate::table::Grid;
use anyhow::Result;
use std::path::{Component, Path, PathBuf};

/// Escapes a cell for a pipe table: Markdown punctuation that would change
/// how the text renders gets a backslash, and a line break becomes `<br>`.
/// A run of two or more spaces or tabs becomes one space first (Markdown
/// renders a run as one space), so spaces around a line break collapse too.
fn md_cell(cell: &str) -> String {
    let mut out = String::new();
    let mut run = String::new();
    let mut text = String::new();
    for c in cell.trim().replace("\r\n", "\n").chars() {
        if c == ' ' || c == '\t' {
            run.push(c);
            continue;
        }
        flush_blanks(&mut run, &mut text);
        text.push(c);
    }
    flush_blanks(&mut run, &mut text);
    for c in text.chars() {
        match c {
            '\n' => out.push_str("<br>"),
            '\\' | '|' | '*' | '_' | '`' | '[' | ']' | '<' | '>' | '&' | '~' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// Appends the pending run of spaces and tabs to `text`: a run of one stays
/// as it is, a longer run becomes one space.
fn flush_blanks(run: &mut String, text: &mut String) {
    match run.len() {
        0 => {}
        1 => text.push_str(run),
        _ => text.push(' '),
    }
    run.clear();
}

/// Renders `grid` as a GFM pipe table. The first row is the header.
///
/// With `align`, each column is padded to its widest cell, measured in
/// terminal columns (East Asian wide characters and emoji count 2, at least
/// 1 per column), and the delimiter row has that many dashes. This is the
/// layout `prim` writes, so formatting the file again changes nothing.
/// A run of two or more spaces or tabs in a cell becomes one space in both modes.
/// Without `align`, cells get one space on each side and the delimiter is
/// `---`.
pub fn markdown(grid: &Grid, align: bool) -> String {
    use unicode_width::UnicodeWidthStr;
    let rows: Vec<Vec<String>> = grid
        .rows
        .iter()
        .map(|r| r.iter().map(|c| md_cell(c)).collect())
        .collect();
    let columns = rows.first().map_or(0, Vec::len);
    let widths: Vec<usize> = if align {
        (0..columns)
            .map(|c| {
                rows.iter()
                    .map(|r| r.get(c).map_or(0, |s| s.width()))
                    .max()
                    .unwrap_or(0)
                    .max(1)
            })
            .collect()
    } else {
        Vec::new()
    };
    let line = |cells: Vec<String>| format!("| {} |\n", cells.join(" | "));
    let pad = |s: &str, w: usize| format!("{s}{}", " ".repeat(w.saturating_sub(s.width())));
    let mut out = String::new();
    for (i, row) in rows.iter().enumerate() {
        out.push_str(&line(if align {
            row.iter().zip(&widths).map(|(s, w)| pad(s, *w)).collect()
        } else {
            row.clone()
        }));
        if i == 0 {
            if align {
                out.push_str(&line(widths.iter().map(|w| "-".repeat(*w)).collect()));
            } else {
                out.push_str(&format!("|{}\n", "---|".repeat(columns)));
            }
        }
    }
    out
}

/// Renders `grid` as CSV (RFC 4180, `\n` line endings).
pub fn csv(grid: &Grid) -> Result<String> {
    let mut w = csv::WriterBuilder::new()
        .terminator(csv::Terminator::Any(b'\n'))
        .from_writer(Vec::new());
    for row in &grid.rows {
        w.write_record(row)?;
    }
    Ok(String::from_utf8(w.into_inner()?)?)
}

/// Renders a one-line Markdown link to the source file, with a summary.
/// `out` is the path the stub is written to; the link is relative to it.
pub fn link_stub(grid: &Grid, source: &Path, out: &Path) -> Result<String> {
    let target = relative_link(source, out)?;
    let label = source
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| grid.file.clone());
    let escape = |s: &str| {
        s.replace('\\', "\\\\")
            .replace('[', "\\[")
            .replace(']', "\\]")
    };
    let label = escape(&label);
    let sheet = escape(&grid.name);
    let target = target.replace('%', "%25").replace('#', "%23");
    let target = target.replace('\\', "%5C");
    let target = if target.contains([' ', '(', ')', '<', '>']) {
        format!("<{}>", target.replace('<', "%3C").replace('>', "%3E"))
    } else {
        target
    };
    Ok(format!(
        "[{label} — {sheet}, {} rows × {} columns]({target})\n",
        grid.data_rows(),
        grid.columns()
    ))
}

/// Whether `text` is only one link stub, as `link_stub` writes it or wrote it
/// up to 0.3.0; a formatter can have wrapped it. An older stub with a bracket
/// after a backslash can be refused. The label of a stub starts with the name
/// of the file that it links. A path that needs `<>` and has lost them is not a
/// stub: the end of such a link is unknown, so text after it could be lost.
pub fn is_link_stub(text: &str) -> bool {
    if text.lines().any(|l| l.trim().is_empty()) {
        return false;
    }
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let Some((label, target)) = text
        .strip_prefix('[')
        .and_then(|t| t.strip_suffix(')'))
        .and_then(|t| t.split_once(" columns]("))
    else {
        return false;
    };
    // An unescaped bracket ends the label, so other text can follow it. A
    // backslash that is itself escaped does not escape the bracket after it.
    let mut escaped = false;
    let bare_bracket = label.chars().any(|c| {
        let bare = !escaped && matches!(c, '[' | ']');
        escaped = c == '\\' && !escaped;
        bare
    });
    let label = unescape(label);
    let (target, ends) = match target.strip_prefix('<') {
        Some(t) => match t.strip_suffix('>') {
            Some(t) => (t, !t.contains(['<', '>'])),
            None => return false,
        },
        None => (target, !target.contains([' ', '(', ')', '<', '>'])),
    };
    let name = target.rsplit('/').next().unwrap_or(target);
    // Up to 0.3.0 a backslash was written as it is, in the label too.
    let name = unescape(name).replace("%5C", "\\");
    let name = name.replace("%3C", "<").replace("%3E", ">");
    let name = name.replace("%23", "#").replace("%25", "%");
    let number = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    let sized = label
        .rsplit_once(", ")
        .and_then(|(_, size)| size.split_once(" rows × "))
        .is_some_and(|(rows, columns)| number(rows) && number(columns));
    sized && ends && !bare_bracket && label.starts_with(&format!("{name} — "))
}

/// Removes the backslash of each Markdown escape.
fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match chars.peek() {
            Some(next) if c == '\\' && next.is_ascii_punctuation() => out.extend(chars.next()),
            _ => out.push(c),
        }
    }
    out
}

fn absolute(p: &Path) -> Result<PathBuf> {
    let p = if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir()?.join(p)
    };
    // Resolve `.` and `..` without touching the file system.
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    Ok(out)
}

/// Path from the directory of `out` to `source`, with `/` separators.
fn relative_link(source: &Path, out: &Path) -> Result<String> {
    let source = absolute(source)?;
    let out = absolute(out)?;
    let from: Vec<_> = out
        .parent()
        .map(|d| d.components().collect())
        .unwrap_or_default();
    let to: Vec<_> = source.components().collect();
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut parts: Vec<String> = vec!["..".to_string(); from.len() - common];
    parts.extend(
        to[common..]
            .iter()
            .map(|c| c.as_os_str().to_string_lossy().into_owned()),
    );
    Ok(parts.join("/"))
}

/// Returns the number in `cell` if writing it as a number and reading it
/// back gives the same text (so `007` and `1.50` stay text).
fn number(cell: &str) -> Option<f64> {
    let n: f64 = cell.parse().ok()?;
    let back = if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    };
    (n.is_finite() && back == cell).then_some(n)
}

/// The name of worksheet `i` of `n`: `Sheet1` when there is one, otherwise
/// `Table1`, `Table2`, ...
pub fn sheet_name(i: usize, n: usize) -> String {
    if n > 1 {
        format!("Table{}", i + 1)
    } else {
        "Sheet1".into()
    }
}

/// Writes each grid as one worksheet of an XLSX file. Output is
/// deterministic: the document creation time is fixed.
pub fn xlsx(grids: &[Grid], out: &Path) -> Result<()> {
    use rust_xlsxwriter::{DocProperties, ExcelDateTime, Workbook};
    let mut wb = Workbook::new();
    let created = ExcelDateTime::from_ymd(2000, 1, 1)?;
    wb.set_properties(&DocProperties::new().set_creation_datetime(&created));
    for (i, g) in grids.iter().enumerate() {
        let ws = wb.add_worksheet();
        if grids.len() > 1 {
            ws.set_name(sheet_name(i, grids.len()))?;
        }
        for (r, row) in g.rows.iter().enumerate() {
            for (c, cell) in row.iter().enumerate() {
                match number(cell) {
                    Some(n) => {
                        ws.write_number(r as u32, c as u16, n)?;
                    }
                    None if !cell.is_empty() => {
                        ws.write_string(r as u32, c as u16, cell)?;
                    }
                    None => {}
                }
            }
        }
    }
    wb.save(out)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(rows: &[&[&str]]) -> Grid {
        Grid {
            file: "a.xlsx".into(),
            name: "Sheet1".into(),
            rows: rows
                .iter()
                .map(|r| r.iter().map(|c| c.to_string()).collect())
                .collect(),
            ..Grid::default()
        }
    }

    #[test]
    fn aligned_markdown_matches_prim() {
        // Expected strings are `prim` 0.9.1 output for the same tables.
        let g = grid(&[
            &["Signal", "Unit", "Max"],
            &["Speed", "km/h", "250"],
            &["Torque", "Nm", "400"],
        ]);
        assert_eq!(
            markdown(&g, true),
            "| Signal | Unit | Max |\n| ------ | ---- | --- |\n| Speed  | km/h | 250 |\n| Torque | Nm   | 400 |\n"
        );
        let g = grid(&[
            &["a", "Long header"],
            &["x", "1"],
            &["漢字", "é | b"],
            &["", "y\nz"],
        ]);
        assert_eq!(
            markdown(&g, true),
            "| a    | Long header |\n| ---- | ----------- |\n| x    | 1           |\n| 漢字 | é \\| b      |\n|      | y<br>z      |\n"
        );
        let g = grid(&[&["😀", "b"], &["1", "2"]]);
        assert_eq!(markdown(&g, true), "| 😀 | b |\n| -- | - |\n| 1  | 2 |\n");
        let g = grid(&[&["", ""], &["", ""]]);
        assert_eq!(markdown(&g, true), "|   |   |\n| - | - |\n|   |   |\n");
    }

    #[test]
    fn runs_of_spaces_collapse_to_one_space() {
        // Expected strings are `prim` 0.9.1 output for the same tables
        // (`prim` collapses a run of spaces and measures the result).
        let g = grid(&[&["h"], &["a  b"], &["a  \n  b"]]);
        assert_eq!(
            markdown(&g, true),
            "| h        |\n| -------- |\n| a b      |\n| a <br> b |\n"
        );
        assert_eq!(markdown(&g, false), "| h |\n|---|\n| a b |\n| a <br> b |\n");
    }

    #[test]
    fn runs_of_tabs_and_mixed_whitespace_collapse_to_one_space() {
        // `prim` 0.9.1 leaves tabs alone; tblctl collapses them so the
        // width of a padded column does not depend on how a tab is measured.
        let g = grid(&[&["h"], &["a\t\tb"], &["a \t b"]]);
        assert_eq!(markdown(&g, false), "| h |\n|---|\n| a b |\n| a b |\n");
    }

    #[test]
    fn markdown_escapes_pipes_and_line_breaks() {
        let g = grid(&[&["a", "b"], &["x|y", "1\n2"]]);
        assert_eq!(
            markdown(&g, false),
            "| a | b |\n|---|---|\n| x\\|y | 1<br>2 |\n"
        );
    }

    #[test]
    fn markdown_escapes_punctuation_that_changes_rendering() {
        let g = grid(&[&["a"], &["<v> *r* _u_ `c` [l] a\\b &amp; ~s~"]]);
        assert_eq!(
            markdown(&g, false),
            "| a |\n|---|\n| \\<v\\> \\*r\\* \\_u\\_ \\`c\\` \\[l\\] a\\\\b \\&amp; \\~s\\~ |\n"
        );
    }

    #[test]
    fn csv_quotes_when_needed() {
        let g = grid(&[&["a", "b"], &["x,y", "z"]]);
        assert_eq!(csv(&g).unwrap(), "a,b\n\"x,y\",z\n");
    }

    #[test]
    fn only_canonical_numbers_are_numbers() {
        assert_eq!(number("12"), Some(12.0));
        assert_eq!(number("-1.5"), Some(-1.5));
        assert_eq!(number("007"), None);
        assert_eq!(number("1.50"), None);
        assert_eq!(number("NaN"), None);
        assert_eq!(number(""), None);
    }

    #[test]
    fn link_with_spaces_is_wrapped_in_angle_brackets() {
        let g = grid(&[&["a"], &["1"]]);
        let s = link_stub(&g, Path::new("/r/Plan (v2).xlsx"), Path::new("/r/t.md")).unwrap();
        assert_eq!(
            s,
            "[Plan (v2).xlsx — Sheet1, 1 rows × 1 columns](<Plan (v2).xlsx>)\n"
        );
    }

    /// On Windows a backslash separates folders.
    #[cfg(unix)]
    #[test]
    fn a_backslash_in_a_path_is_escaped_and_read_back() {
        for (file, label, target) in [
            (r"a\b.xlsx", r"a\\b.xlsx", "a%5Cb.xlsx"),
            (r"a\_b.xlsx", r"a\\_b.xlsx", "a%5C_b.xlsx"),
            (r"a\[1].xlsx", r"a\\\[1\].xlsx", "a%5C[1].xlsx"),
            (r"a\\b%5C.xlsx", r"a\\\\b%5C.xlsx", "a%5C%5Cb%255C.xlsx"),
            (r"a\ b.xlsx", r"a\\ b.xlsx", "<a%5C b.xlsx>"),
            (r"d\e/a.xlsx", "a.xlsx", "d%5Ce/a.xlsx"),
        ] {
            let g = grid(&[&["a"], &["1"]]);
            let s = link_stub(&g, &Path::new("/r").join(file), Path::new("/r/t.md")).unwrap();
            let expected = format!("[{label} — Sheet1, 1 rows × 1 columns]({target})\n");
            assert_eq!(s, expected);
            assert!(is_link_stub(&s), "{s}");
        }
    }

    #[test]
    fn a_backslash_in_a_sheet_name_is_escaped_and_read_back() {
        let mut g = grid(&[&["a"], &["1"]]);
        g.name = r"S\".into();
        let s = link_stub(&g, Path::new("/r/a.xlsx"), Path::new("/r/t.md")).unwrap();
        assert_eq!(s, "[a.xlsx — S\\\\, 1 rows × 1 columns](a.xlsx)\n");
        assert!(is_link_stub(&s), "{s}");
    }

    /// The first four stubs have the form of 0.3.0 and earlier, which wrote a
    /// backslash as it is.
    #[test]
    fn a_stub_links_the_file_that_its_label_names() {
        for (label, target, stub) in [
            (r"a\b.xlsx — S", r"a\b.xlsx", true),
            (r"a\_b.xlsx — S", r"a\_b.xlsx", true),
            (r"a\_b c.xlsx — S", r"<a\_b c.xlsx>", true),
            (r"a.xlsx — S\", "a.xlsx", true),
            (r"a\b.xlsx — S", "a%5Cb.xlsx", true),
            (r"a\\\\b%5C.xlsx — S", "a%5C%5Cb%255C.xlsx", true),
            (r"a\_b.xlsx — S", "a_b.xlsx", true),
            (r"a\_b.xlsx — S", "a%5C_b.xlsx", false),
            (r"ab.xlsx — S", "a%5Cb.xlsx", false),
            (r"ab.xlsx — S", r"a\b.xlsx", false),
            (r"a\\[1\].xlsx — S", r"a\[1].xlsx", false),
            (r"a.xlsx — S\\[1\]", "a.xlsx", false),
            ("Keep this. a.xlsx — S", "a.xlsx", false),
            ("a.xlsx Keep this. S", "a.xlsx", false),
        ] {
            let s = format!("[{label}, 1 rows × 1 columns]({target})\n");
            assert_eq!(is_link_stub(&s), stub, "{s}");
        }
    }

    #[test]
    fn link_encodes_hash_and_percent_and_escapes_the_sheet_name() {
        let mut g = grid(&[&["a"], &["1"]]);
        g.name = "A]".into();
        let s = link_stub(&g, Path::new("/r/req#1 50%.xlsx"), Path::new("/r/t.md")).unwrap();
        assert_eq!(
            s,
            "[req#1 50%.xlsx — A\\], 1 rows × 1 columns](<req%231 50%25.xlsx>)\n"
        );
    }

    #[test]
    fn link_escapes_an_opening_bracket_in_the_sheet_name() {
        let mut g = grid(&[&["a"], &["1"]]);
        g.name = "[A".into();
        let s = link_stub(&g, Path::new("/r/a.xlsx"), Path::new("/r/t.md")).unwrap();
        assert_eq!(s, "[a.xlsx — \\[A, 1 rows × 1 columns](a.xlsx)\n");
    }

    #[test]
    fn link_is_relative_to_the_output_file() {
        let g = grid(&[&["a"], &["1"], &["2"]]);
        let s = link_stub(
            &g,
            Path::new("/r/att/a.xlsx"),
            Path::new("/r/docs/spec/t.md"),
        )
        .unwrap();
        assert_eq!(
            s,
            "[a.xlsx — Sheet1, 2 rows × 1 columns](../../att/a.xlsx)\n"
        );
    }
}
