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
    let wrapped = LINK.replace("× 4", "×\n4");
    let spaced = LINK.replace("../att/a.xlsx", "<../att/a b.xlsx>");
    let crlf = TABLE.replace('\n', "\r\n");
    for before in ["", "\n", TABLE, &crlf, LINK, &wrapped, &spaced] {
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
fn force_replaces_a_page() {
    let (out, after) = import("t1-small.xlsx", "# Title\n", &["--force"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(after.starts_with("| Item "), "{after}");
}

#[test]
fn the_error_has_a_code_and_a_hint() {
    let (out, _) = import("t1-small.xlsx", "# Title\n", &["--json"]);
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["errors"][0]["code"], "out_exists");
    assert!(v["errors"][0]["hint"].as_str().unwrap().contains("--force"));
    assert_eq!(v["summary"]["written"], 0);
}
