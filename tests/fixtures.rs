//! Classification of committed files. Python is only needed to regenerate them.

use assert_cmd::Command;
use serde_json::{json, Value};
use std::path::Path;

fn classify(name: &str, rule: &str, target: &str, reasons: &[&str], rows: u64, columns: u64) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    // Run each file separately so identical content in different formats is
    // classified on its own properties rather than as a duplicate.
    let out = Command::cargo_bin("tblctl")
        .unwrap()
        .env_remove("CLICOLOR_FORCE")
        .env_remove("NO_COLOR")
        .args(["classify", "--json"])
        .arg(&path)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{name}: {out:?}");
    assert!(out.stderr.is_empty(), "{name}: {out:?}");
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["schema"], "tblctl/classify/v1", "{name}");
    assert_eq!(v["errors"], json!([]), "{name}");
    assert_eq!(v["results"].as_array().unwrap().len(), 1, "{name}: {v}");
    let table = if name.ends_with(".docx") {
        "table 1"
    } else {
        "Data"
    };
    assert_eq!(
        v["results"][0],
        json!({
            "file": path.display().to_string(), "table": table,
            "rule": rule, "target": target, "rows": rows, "columns": columns,
            "reasons": reasons,
        }),
        "{name}"
    );
    let mut summary = json!({"tables": 1, "t0": 0, "t1": 0, "t2": 0, "t3": 0});
    summary[rule] = json!(1);
    assert_eq!(v["summary"], summary, "{name}");
}

fn all_rules(extension: &str) {
    classify(
        &format!("t0-revision-history.{extension}"),
        "t0",
        "skip",
        &["revision history"],
        2,
        4,
    );
    classify(
        &format!("t1-small.{extension}"),
        "t1",
        "markdown",
        &[],
        1,
        2,
    );
    classify(
        &format!("t2-wide.{extension}"),
        "t2",
        "csv",
        &["columns 9 > 8"],
        1,
        9,
    );
    classify(
        &format!("t3-merged.{extension}"),
        "t3",
        "link",
        &["merged data cells"],
        2,
        2,
    );
}

#[test]
fn xls_rules_include_merged_data_cells() {
    all_rules("xls");
}

#[test]
fn ods_rules_include_merged_data_cells() {
    all_rules("ods");
}

#[test]
fn docx_rules_include_revision_history() {
    all_rules("docx");
}

#[test]
fn xlsx_rules_include_revision_history() {
    all_rules("xlsx");
}

#[test]
fn xlsb_reports_unknown_merges_but_skips_revision_history() {
    classify(
        "t3-unknown-merges.xlsb",
        "t3",
        "link",
        &["merged cells unknown (XLSB)"],
        1,
        2,
    );
    classify(
        "t0-revision-history.xlsb",
        "t0",
        "skip",
        &["revision history"],
        2,
        4,
    );
}
