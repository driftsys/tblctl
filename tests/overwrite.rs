//! `import` replaces a Markdown file only when it holds nothing but one table
//! or one link stub, the two forms that `import` writes, unless `--force`.

use assert_cmd::Command;
use serde_json::Value;
use std::process::Output;
use tempfile::TempDir;

/// Imports a fixture to `out.md`, which holds `before`. Returns the output and
/// the text of `out.md` afterwards.
fn import(fixture: &str, before: &str, options: &[&str]) -> (Output, String) {
    let dir = TempDir::new().unwrap();
    let page = dir.path().join("out.md");
    std::fs::write(&page, before).unwrap();
    let out = Command::cargo_bin("tblctl")
        .unwrap()
        .args(["import", &format!("tests/fixtures/{fixture}"), "--out"])
        .arg(&page)
        .args(options)
        .output()
        .unwrap();
    (out, std::fs::read_to_string(&page).unwrap())
}

const TABLE: &str = "| A | B |\n| - | - |\n| 1 | 2 |\n";
const LINK: &str = "[a.xlsx — S, 6 rows × 4 columns](../att/a.xlsx)\n";

#[test]
fn a_page_with_other_content_is_kept() {
    for page in [
        "# Title\n",
        "Text.\n",
        &format!("# Title\n\n{TABLE}"),
        &format!("{TABLE}\nText.\n"),
        &format!("{TABLE}Text.\n"),
        &format!("{TABLE}\n{TABLE}"),
        &format!("{LINK}\nText.\n"),
        &format!("{LINK}\n{TABLE}"),
        &format!("{} See (b).\n", LINK.trim()),
        "[a link](a.md)\n",
        // Text above a table, or two lines that are not a table.
        &format!("| Note: keep this line\n{TABLE}"),
        "| note one\n| note two\n",
        // Text before, inside and after a link that looks like a stub.
        &format!("[Manual](manual.md)\n{LINK}"),
        &format!("[Manual] {LINK}"),
        &format!("Text {LINK}"),
        &format!("{LINK}{LINK}"),
        "[a table with 4 columns](a.xlsx)\n",
        "[Compare rows × many columns](guide.md)\n",
        "[a.xlsx — S, 6 rows × many columns](a.xlsx)\n",
        "[a.xlsx — S, 6 rows × 4 columns](b.xlsx)\n",
        "[a.xlsx — S, 6 rows × 4 columns](a.xlsx) and (b)\n",
        "[a.xlsx — S, 6 rows × 4 columns](a.xlsx) keep :)\n",
        "[a.xlsx — S, 6 rows × 4 columns](a.xlsx Keep this sentence)\n",
        "[a.xlsx — S, 6 rows × 4 columns](a.xlsx) Text (see docs/a.xlsx)\n",
        "[a.xlsx — S, 6 rows × 4 columns](<a.xlsx>) Text (see <docs/a.xlsx>)\n",
        // `prim` 0.10.0 removes the `<>` that this path needs.
        "[a b.xlsx — S, 6 rows × 4 columns](a b.xlsx)\n",
        // Two backslashes are one literal backslash: the bracket is not escaped.
        "[a.xlsx — \\\\] Keep this text, 6 rows × 4 columns](a.xlsx)\n",
        "[a.xlsx — \\\\[b, 6 rows × 4 columns](a.xlsx)\n",
        "[a.xlsx — S, many rows × 4 columns](a.xlsx)\n",
        "[a.xlsx — S, 6 rows × 4 columns](<a.xlsx> and <b>)\n",
        "[a.xlsx — S, 6 rows × 4 columns](a.xlsx\n",
        "[a.xlsx — [S, 6 rows × 4 columns](a.xlsx)\n",
        "[a.xlsx — S], 6 rows × 4 columns](a.xlsx)\n",
        "[a.xlsx — S, 6 rows ×\n\n4 columns](a.xlsx)\n",
    ] {
        for fixture in ["t1-small.xlsx", "t3-merged.xlsx"] {
            let (out, after) = import(fixture, page, &[]);
            assert_eq!(out.status.code(), Some(2), "{page:?}: {out:?}");
            assert_eq!(after, page);
        }
    }
}

#[test]
fn a_page_that_is_not_utf8_is_kept() {
    let dir = TempDir::new().unwrap();
    let page = dir.path().join("out.md");
    std::fs::write(&page, b"caf\xe9\n").unwrap();
    Command::cargo_bin("tblctl")
        .unwrap()
        .args(["import", "tests/fixtures/t1-small.xlsx", "--out"])
        .arg(&page)
        .assert()
        .code(2);
    assert_eq!(std::fs::read(&page).unwrap(), b"caf\xe9\n");
}

#[test]
fn an_earlier_import_or_an_empty_file_is_replaced() {
    let bom = format!("\u{feff}{TABLE}");
    let bom_link = format!("\u{feff}{LINK}");
    let wrapped = LINK.replace("× 4", "×\n4");
    let crlf = TABLE.replace('\n', "\r\n");
    for before in [
        "", "\n", TABLE, &crlf, &bom, LINK, &wrapped, &bom_link, "\u{feff}",
    ] {
        for fixture in ["t1-small.xlsx", "t3-merged.xlsx"] {
            let (out, after) = import(fixture, before, &[]);
            assert_eq!(out.status.code(), Some(0), "{before:?}: {out:?}");
            assert_ne!(after, before);
            // The new output is an earlier import for the next run.
            assert_eq!(import(fixture, &after, &[]).0.status.code(), Some(0));
        }
    }
}

#[test]
fn the_page_is_kept_with_each_format_option_unless_forced() {
    for options in [
        &["--compact"][..],
        &["--as", "md"],
        &["--as", "link"],
        &["--as", "md", "--compact"],
        &[],
    ] {
        let (out, after) = import("t1-small.xlsx", "# Title\n", options);
        assert_eq!(out.status.code(), Some(2), "{options:?}: {out:?}");
        assert_eq!(after, "# Title\n");
        let forced = [options, &["--force"]].concat();
        let (out, after) = import("t1-small.xlsx", "# Title\n", &forced);
        assert_eq!(out.status.code(), Some(0), "{options:?}: {out:?}");
        let start = match options.last() {
            Some(&"link") => "[t1-small.xlsx",
            Some(&"--compact") => "| Item | Value |\n|---|---|",
            _ => "| Item  | Value |",
        };
        assert!(after.starts_with(start), "{options:?}: {after}");
        // The output of each option is an earlier import for the next run.
        let (out, _) = import("t1-small.xlsx", &after, options);
        assert_eq!(out.status.code(), Some(0), "{options:?}: {out:?}");
    }
}

/// A link to a source with an unusual name can be written again.
#[test]
fn a_link_to_an_unusual_file_name_is_replaced() {
    let mut names = vec![
        "a b",
        "a(b)",
        "a (b) c",
        "a [1] c",
        "a](b)",
        "50% #1 — x, y",
    ];
    // On Windows a backslash separates folders.
    if cfg!(unix) {
        names.extend([r"a\b", r"a\_b", r"a\[1]"]);
    }
    for name in names {
        let dir = TempDir::new().unwrap();
        let source = dir.path().join(format!("{name}.xlsx"));
        std::fs::copy("tests/fixtures/t3-merged.xlsx", &source).unwrap();
        for _ in 0..2 {
            Command::cargo_bin("tblctl")
                .unwrap()
                .arg("import")
                .arg(&source)
                .arg("--out")
                .arg(dir.path().join("out.md"))
                .assert()
                .code(0);
        }
    }
}

#[test]
fn an_existing_csv_file_is_replaced() {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("out.csv");
    std::fs::write(&file, "other,data\n").unwrap();
    Command::cargo_bin("tblctl")
        .unwrap()
        .args(["import", "tests/fixtures/t2-wide.xlsx", "--out"])
        .arg(&file)
        .assert()
        .code(0);
    assert!(!std::fs::read_to_string(&file).unwrap().contains("other"));
}

#[test]
fn force_does_not_replace_the_input() {
    let dir = TempDir::new().unwrap();
    let page = dir.path().join("a.md");
    let text = format!("# Title\n\n{TABLE}");
    std::fs::write(&page, &text).unwrap();
    let out = Command::cargo_bin("tblctl")
        .unwrap()
        .args(["import", "--force", "--json"])
        .arg(&page)
        .arg("--out")
        .arg(&page)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["errors"][0]["code"], "same_file");
    assert_eq!(std::fs::read_to_string(&page).unwrap(), text);
}

#[test]
fn the_error_has_a_code_and_a_hint() {
    let (out, _) = import("t1-small.xlsx", "# Title\n", &["--json"]);
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    let error = &v["errors"][0];
    assert_eq!(error["code"], "out_exists");
    assert!(error["file"].as_str().unwrap().ends_with("out.md"));
    assert!(error["message"]
        .as_str()
        .unwrap()
        .contains("earlier import"));
    let hint = error["hint"].as_str().unwrap();
    assert!(
        hint.contains("new file") && hint.contains("--force"),
        "{hint}"
    );
    assert_eq!(v["summary"]["written"], 0);
}
