//! Classification and imported values of committed files. Python is only needed
//! to regenerate the generated ones; the files in `calamine/` are copies,
//! and Word saved the file in `word/`.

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

#[test]
fn an_xls_or_xlsb_workbook_with_a_picture_has_unknown_images() {
    classify(
        "t3-picture.xls",
        "t3",
        "link",
        &["images unknown (XLS)"],
        1,
        2,
    );
    classify(
        "t3-picture.xlsb",
        "t3",
        "link",
        &["merged cells unknown (XLSB)", "images unknown (XLSB)"],
        1,
        2,
    );
}

/// `Book` is the stream name of Excel 5 and 95.
#[test]
fn a_picture_in_an_old_xls_record_marks_its_sheet() {
    for name in [
        "t3-old-picture.xls",
        "t3-old-picture-book.xls",
        "t3-old-picture-after-hidden.xls",
    ] {
        classify(name, "t3", "link", &["images"], 1, 2);
    }
    classify("t1-hidden-old-picture.xls", "t1", "markdown", &[], 1, 2);
}

/// The sheet does not start with a `BOF` record here. calamine still reads its cells.
#[test]
fn an_xls_file_that_cannot_be_searched_has_unknown_images() {
    let mut file = include_bytes!("fixtures/t1-small.xls").to_vec();
    let bof = file.windows(2).rposition(|w| w == [0x09, 0x08]).unwrap();
    file[bof] = 0xFF;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("damaged.xls");
    std::fs::write(&path, file).unwrap();
    classify(
        path.to_str().unwrap(),
        "t3",
        "link",
        &["images unknown (XLS)"],
        1,
        2,
    );
}

/// The reasons of each table of an XLS file with two visible sheets.
fn reasons_of_two_sheets(file: &[u8]) -> [Value; 2] {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("two.xls");
    std::fs::write(&path, file).unwrap();
    let out = Command::cargo_bin("tblctl")
        .unwrap()
        .args(["classify", "--json"])
        .arg(&path)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["results"].as_array().unwrap().len(), 2, "{v}");
    [0, 1].map(|i| v["results"][i]["reasons"].clone())
}

#[test]
fn an_old_picture_marks_only_its_sheet_and_a_damaged_file_marks_every_sheet() {
    let mut file = include_bytes!("fixtures/t3-old-picture-second-sheet.xls").to_vec();
    let sheets = "2 visible sheets";
    assert_eq!(
        reasons_of_two_sheets(&file),
        [json!([sheets]), json!([sheets, "images"])]
    );
    // The last sheet does not start with a `BOF` record. calamine still reads
    // the cells.
    let bof = file.windows(2).rposition(|w| w == [0x09, 0x08]).unwrap();
    file[bof] = 0xFF;
    let unknown = json!([sheets, "images unknown (XLS)"]);
    assert_eq!(reasons_of_two_sheets(&file), [unknown.clone(), unknown]);
}

#[test]
fn import_links_to_a_workbook_with_an_old_picture() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("a.xls");
    std::fs::write(&source, include_bytes!("fixtures/t3-old-picture.xls")).unwrap();
    let out = dir.path().join("a.md");
    Command::cargo_bin("tblctl")
        .unwrap()
        .arg("import")
        .arg(&source)
        .arg("--out")
        .arg(&out)
        .assert()
        .success();
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(text.contains("](a.xls)") && !text.contains('|'), "{text}");
}

#[test]
fn a_revision_history_with_a_picture_is_skipped() {
    let file = include_bytes!("fixtures/t0-picture.xls");
    assert!(file.windows(8).any(|w| w == b"\x89PNG\r\n\x1a\n"));
    classify("t0-picture.xls", "t0", "skip", &["revision history"], 2, 4);
}

#[test]
fn xlsb_over_the_size_limits_still_reports_unknown_merges() {
    classify(
        "t3-wide-unknown-merges.xlsb",
        "t3",
        "link",
        &["merged cells unknown (XLSB)", "columns 9 > 8"],
        1,
        9,
    );
}

#[test]
fn xls_header_only_merge_is_not_a_data_merge() {
    classify("t1-header-merged.xls", "t1", "markdown", &[], 1, 2);
    // The repeated value shows that the reader saw the merge.
    assert_eq!(
        import("t1-header-merged.xls", "Data"),
        ["Shared,Shared", "Limit,10"]
    );
}

#[test]
fn xls_merge_from_the_header_into_the_data_is_a_data_merge() {
    classify(
        "t3-header-data-merged.xls",
        "t3",
        "link",
        &["merged data cells"],
        1,
        2,
    );
}

#[test]
fn office_authored_files_are_classified() {
    let merged = ["2 visible sheets", "merged data cells"];
    let unknown = ["merged cells unknown (XLSB)"];
    // File, then rule, rows, columns and reasons of each table.
    type Table<'a> = (&'a str, u64, u64, &'a [&'a str]);
    let cases: [(&str, &[Table]); 4] = [
        ("date.xls", &[("t1", 2, 2, &[])]),
        ("date.xlsb", &[("t3", 2, 2, &unknown)]),
        ("date.ods", &[("t1", 3, 2, &[])]),
        (
            "merged_range.xls",
            &[("t3", 3, 8, &merged), ("t3", 3, 6, &merged)],
        ),
    ];
    for (file, tables) in cases {
        let out = Command::cargo_bin("tblctl")
            .unwrap()
            .args(["classify", "--json"])
            .arg(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("tests/fixtures/calamine")
                    .join(file),
            )
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0), "{file}: {out:?}");
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        let found: Vec<Value> = v["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| json!([t["rule"], t["rows"], t["columns"], t["reasons"]]))
            .collect();
        let expected: Vec<Value> = tables.iter().map(|t| json!(t)).collect();
        assert_eq!(found, expected, "{file}");
    }
}

/// Rows of `sheet` after `import --as csv`.
fn import(name: &str, sheet: &str) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out.csv");
    Command::cargo_bin("tblctl")
        .unwrap()
        .arg("import")
        .arg(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures")
                .join(name),
        )
        .args(["--sheet", sheet, "--as", "csv", "--out"])
        .arg(&out)
        .assert()
        .success();
    let text = std::fs::read_to_string(out).unwrap();
    text.lines().map(str::to_string).collect()
}

#[test]
fn office_authored_dates_and_numbers_are_read() {
    for file in ["calamine/date.xls", "calamine/date.xlsb"] {
        assert_eq!(
            import(file, "Sheet1"),
            ["2021-01-01,15", "2021-01-02,16", "255:10:10,17"],
            "{file}"
        );
    }
    assert_eq!(
        import("calamine/date.ods", "Sheet1"),
        [
            "2021-01-01,15",
            "2021-01-01 10:10:10,16",
            "10:10:10,17",
            "10:10:10.123,18",
        ]
    );
}

#[test]
fn generated_xls_dates_times_and_durations_are_read() {
    classify("times.xls", "t1", "markdown", &[], 6, 2);
    assert_eq!(
        import("times.xls", "Data"),
        [
            "Case,Value",
            "date,2021-01-01",
            "date and time,2021-01-01 10:20:30",
            "time of day,08:30:00",
            "midnight,00:00:00",
            "duration,01:30:00",
            "whole days,48:00:00",
        ]
    );
}

#[test]
fn office_authored_xls_merges_cover_the_right_cells() {
    // Merges span rows, columns and both. The first cell of each merge holds
    // its own address, so a repeated address shows the merged range. The merge
    // F1:H4 of Sheet2 is clipped to the used range A1:F4, so its end column is
    // not checked.
    assert_eq!(
        import("calamine/merged_range.xls", "Sheet1"),
        [
            "A1,B1,C1,C1,E1,F1,G1,H1",
            "A1,B1,C1,C1,E1,F1,G1,H1",
            "A3,B3,C3,C3,E3,F3,G3,H3",
            "A4,B4,C4,C4,E4,F4,G4,H4",
        ]
    );
    assert_eq!(
        import("calamine/merged_range.xls", "Sheet2"),
        [
            "A1,B1,C1,C1,E1,F1",
            "A1,B1,C1,C1,E1,F1",
            "A1,B3,C3,C3,E3,F1",
            "A1,B4,C3,C3,E4,F1",
        ]
    );
}

#[test]
fn generated_xls_and_xlsb_cell_values_are_read() {
    assert_eq!(
        import("t3-merged.xls", "Data"),
        ["Item,Value", "Shared,Shared", "Limit,10"]
    );
    assert_eq!(
        import("t3-unknown-merges.xlsb", "Data"),
        ["Item,Value", "Limit,10"]
    );
}

#[test]
fn docx_saved_by_word() {
    let path = "tests/fixtures/word/tables.docx";
    let out = Command::cargo_bin("tblctl")
        .unwrap()
        .args(["classify", "--json", path])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    let table = |name, rule, target, columns, reasons: &[&str]| {
        json!({
            "file": path, "table": name, "rule": rule, "target": target,
            "rows": 2, "columns": columns, "reasons": reasons,
        })
    };
    assert_eq!(
        v["results"],
        json!([
            table("table 1", "t0", "skip", 4, &["revision history"]),
            table("table 2", "t1", "markdown", 3, &[]),
            table("table 3", "t3", "link", 3, &["merged data cells"]),
        ])
    );
    assert_eq!(
        import("word/tables.docx", "table 2"),
        ["Name,Unit,Limit", "Speed,km/h,120", "Force,kN,12.5"]
    );
    // "Result" spans two columns, and "Cold" spans two rows.
    assert_eq!(
        import("word/tables.docx", "table 3"),
        ["Test,Result,Result", "Cold,Start,Pass", "Cold,Stop,Fail"]
    );
}
