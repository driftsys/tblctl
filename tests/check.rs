use assert_cmd::Command;
use predicates::str::contains;
use std::fmt::Write as _;
use std::path::PathBuf;

/// The binary, with the colour variables of the parent environment removed so
/// that text output is plain unless a test sets them.
fn tblctl() -> Command {
    let mut cmd = Command::cargo_bin("tblctl").unwrap();
    cmd.env_remove("CLICOLOR_FORCE").env_remove("NO_COLOR");
    cmd
}

fn table(rows: usize, cols: usize, cell: &str) -> String {
    let mut s = String::new();
    let header: Vec<String> = (0..cols).map(|c| format!("h{c}")).collect();
    writeln!(s, "| {} |", header.join(" | ")).unwrap();
    writeln!(s, "|{}", "---|".repeat(cols)).unwrap();
    for _ in 0..rows {
        writeln!(s, "| {} |", vec![cell; cols].join(" | ")).unwrap();
    }
    s
}

fn write(dir: &tempfile::TempDir, name: &str, body: &str) -> PathBuf {
    let path = dir.path().join(name);
    std::fs::write(&path, body).unwrap();
    path
}

#[test]
fn small_table_passes_with_exit_0() {
    let dir = tempfile::tempdir().unwrap();
    let md = write(&dir, "a.md", &format!("# Title\n\n{}", table(3, 2, "x")));
    tblctl()
        .arg("check")
        .arg(&md)
        .assert()
        .code(0)
        .stdout(contains("PASS    [T1] "))
        .stdout(contains("a.md:3  3×2"));
}

#[test]
fn too_many_rows_fails_with_exit_1_and_suggests_csv() {
    let dir = tempfile::tempdir().unwrap();
    let md = write(&dir, "a.md", &table(31, 2, "x"));
    tblctl()
        .arg("check")
        .arg(&md)
        .assert()
        .code(1)
        .stdout(contains("FAIL    [T1] "))
        .stdout(contains("a.md:1  31×2 rows 31 > 30; suggest CSV"));
}

#[test]
fn too_many_columns_and_long_cells_are_reported() {
    let dir = tempfile::tempdir().unwrap();
    let long = "y".repeat(121);
    let md = write(&dir, "a.md", &table(1, 9, &long));
    tblctl()
        .arg("check")
        .arg(&md)
        .assert()
        .code(1)
        .stdout(contains("columns 9 > 8"))
        .stdout(contains("cell 121 > 120"));
}

#[test]
fn threshold_flags_override_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let md = write(&dir, "a.md", &table(31, 2, "x"));
    tblctl()
        .args(["check", "--max-rows", "40"])
        .arg(&md)
        .assert()
        .code(0);
    tblctl()
        .args(["check", "--max-cols", "1"])
        .arg(&md)
        .assert()
        .code(1);
    tblctl()
        .args(["check", "--max-cell", "0"])
        .arg(&md)
        .assert()
        .code(1);
}

#[test]
fn tables_in_fenced_code_are_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let md = write(&dir, "a.md", &format!("```\n{}```\n", table(31, 2, "x")));
    tblctl()
        .arg("check")
        .arg(&md)
        .assert()
        .code(0)
        .stdout("0 tables: 0 passed, 0 failed, 0 review\n");
}

#[test]
fn many_files_are_checked_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let a = write(&dir, "a.md", &table(1, 1, "x"));
    let b = write(&dir, "b.md", &table(31, 1, "x"));
    let out = tblctl().arg("check").arg(&a).arg(&b).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stdout = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[2], "2 tables: 1 passed, 1 failed, 0 review");
    assert!(lines[0].starts_with("PASS") && lines[0].contains("a.md:1"));
    assert!(lines[1].starts_with("FAIL") && lines[1].contains("b.md:1"));
}

#[test]
fn unreadable_file_exits_2_and_still_checks_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let a = write(&dir, "a.md", &table(1, 1, "x"));
    tblctl()
        .arg("check")
        .arg(dir.path().join("missing.md"))
        .arg(&a)
        .assert()
        .code(2)
        .stdout(contains("PASS"))
        .stderr(contains("missing.md"));
}

#[test]
fn summary_is_printed_when_one_file_is_read_and_one_is_missing() {
    let dir = tempfile::tempdir().unwrap();
    let a = write(&dir, "a.md", &table(1, 1, "x"));
    tblctl()
        .arg("check")
        .arg(dir.path().join("missing.md"))
        .arg(&a)
        .assert()
        .code(2)
        .stdout(contains("1 table: 1 passed, 0 failed, 0 review\n"));
}

#[test]
fn json_results_hold_one_object_per_table() {
    let dir = tempfile::tempdir().unwrap();
    let md = write(
        &dir,
        "a.md",
        &format!("{}\n{}", table(1, 1, "x"), table(31, 1, "x")),
    );
    let out = tblctl()
        .args(["check", "--json"])
        .arg(&md)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let arr = v["results"].as_array().unwrap();
    assert_eq!(arr.len(), 2);
    assert_eq!(arr[0]["status"], "pass");
    assert_eq!(arr[0]["rule"], "t1");
    assert_eq!(arr[0]["line"], 1);
    assert_eq!(arr[1]["status"], "fail");
    assert_eq!(arr[1]["rows"], 31);
    assert_eq!(arr[1]["columns"], 1);
    assert_eq!(arr[1]["reasons"][0], "rows 31 > 30");
}

/// A one-cell table whose cell is `body` in bold: 4 characters of markup.
fn bold_cell(body: &str) -> String {
    format!("| h |\n|---|\n| **{body}** |\n")
}

#[test]
fn cell_over_the_limit_only_by_markup_is_review_with_exit_0() {
    let dir = tempfile::tempdir().unwrap();
    let md = write(&dir, "a.md", &bold_cell(&"x".repeat(118)));
    tblctl()
        .arg("check")
        .arg(&md)
        .assert()
        .code(0)
        .stdout(contains(
            "REVIEW  [T1] ".to_string()
                + &md.display().to_string()
                + ":1  1×1 cell 122 > 120, text 118 <= 120 without markup\n",
        ))
        .stdout(contains("1 table: 0 passed, 0 failed, 1 review\n"));
}

#[test]
fn strict_turns_review_into_exit_1() {
    let dir = tempfile::tempdir().unwrap();
    let md = write(&dir, "a.md", &bold_cell(&"x".repeat(118)));
    tblctl()
        .args(["check", "--strict"])
        .arg(&md)
        .assert()
        .code(1)
        .stdout(contains("REVIEW  [T1] "));
}

#[test]
fn strict_keeps_exit_0_without_review() {
    let dir = tempfile::tempdir().unwrap();
    let md = write(&dir, "a.md", &table(1, 1, "x"));
    tblctl()
        .args(["check", "--strict"])
        .arg(&md)
        .assert()
        .code(0);
}

#[test]
fn html_tags_and_entities_are_markup() {
    let dir = tempfile::tempdir().unwrap();
    let cell = format!("<b>{}</b> &amp; <sup>1</sup>", "x".repeat(110));
    let md = write(&dir, "a.md", &format!("| h |\n|---|\n| {cell} |\n"));
    tblctl()
        .arg("check")
        .arg(&md)
        .assert()
        .code(0)
        .stdout(contains("cell 136 > 120, text 114 <= 120 without markup"));
}

#[test]
fn a_cell_over_the_limit_on_its_text_stays_fail() {
    let dir = tempfile::tempdir().unwrap();
    let md = write(&dir, "a.md", &bold_cell(&"x".repeat(121)));
    tblctl()
        .args(["check"])
        .arg(&md)
        .assert()
        .code(1)
        .stdout(contains("FAIL    [T1] "))
        .stdout(contains("1×1 cell 125 > 120; suggest CSV"));
}

#[test]
fn markup_does_not_soften_a_row_or_column_breach() {
    let dir = tempfile::tempdir().unwrap();
    let cell = format!("**{}**", "x".repeat(118));
    let md = write(&dir, "a.md", &table(31, 1, &cell));
    tblctl()
        .arg("check")
        .arg(&md)
        .assert()
        .code(1)
        .stdout(contains("FAIL    [T1] "))
        .stdout(contains("rows 31 > 30, cell 122 > 120; suggest CSV"));
}

/// A table with `header` and 31 data rows.
fn long_table(header: &[&str]) -> String {
    let mut s = format!("| {} |\n", header.join(" | "));
    writeln!(s, "|{}", "---|".repeat(header.len())).unwrap();
    for i in 0..31 {
        writeln!(s, "| {} |", vec![i.to_string(); header.len()].join(" | ")).unwrap();
    }
    s
}

#[test]
fn near_revision_history_over_a_limit_is_review() {
    let dir = tempfile::tempdir().unwrap();
    for header in [&["Date", "Changes"][..], &["Rev", "Description"][..]] {
        let md = write(&dir, "a.md", &long_table(header));
        tblctl()
            .arg("check")
            .arg(&md)
            .assert()
            .code(0)
            .stdout(contains(
                "REVIEW  [T1] ".to_string()
                    + &md.display().to_string()
                    + ":1  31×2 rows 31 > 30, looks like a revision history\n",
            ));
    }
}

#[test]
fn full_revision_history_over_a_limit_passes_as_t0() {
    let dir = tempfile::tempdir().unwrap();
    for header in [&["Date", "Author"][..], &["Modification", "Date"][..]] {
        let md = write(&dir, "a.md", &long_table(header));
        tblctl()
            .args(["check", "--strict"])
            .arg(&md)
            .assert()
            .code(0)
            .stdout(contains(
                "PASS    [T1] ".to_string()
                    + &md.display().to_string()
                    + ":1  31×2 revision history (T0)\n",
            ))
            .stdout(contains("1 table: 1 passed, 0 failed, 0 review"));
    }
}

#[test]
fn full_revision_history_json_keeps_the_reason() {
    let dir = tempfile::tempdir().unwrap();
    let md = write(&dir, "a.md", &long_table(&["Date", "Author"]));
    let out = tblctl()
        .args(["check", "--json"])
        .arg(&md)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["results"][0]["status"], "pass");
    assert_eq!(v["results"][0]["reasons"][0], "revision history (T0)");
}

#[test]
fn other_headers_over_a_limit_stay_fail() {
    let dir = tempfile::tempdir().unwrap();
    for header in [&["Date", "Change"][..], &["Version", "Description"][..]] {
        let md = write(&dir, "a.md", &long_table(header));
        tblctl()
            .arg("check")
            .arg(&md)
            .assert()
            .code(1)
            .stdout(contains("FAIL    [T1] "))
            .stdout(contains("31×2 rows 31 > 30; suggest CSV"));
    }
}

#[test]
fn fail_wins_over_review_without_strict() {
    let dir = tempfile::tempdir().unwrap();
    let body = format!("{}\n{}", bold_cell(&"x".repeat(118)), table(31, 1, "x"));
    let md = write(&dir, "a.md", &body);
    tblctl()
        .arg("check")
        .arg(&md)
        .assert()
        .code(1)
        .stdout(contains("2 tables: 0 passed, 1 failed, 1 review\n"));
}

#[test]
fn an_error_wins_over_review_with_strict() {
    let dir = tempfile::tempdir().unwrap();
    let md = write(&dir, "a.md", &bold_cell(&"x".repeat(118)));
    for strict in [false, true] {
        let mut cmd = tblctl();
        cmd.arg("check");
        if strict {
            cmd.arg("--strict");
        }
        cmd.arg(dir.path().join("missing.md"))
            .arg(&md)
            .assert()
            .code(2)
            .stdout(contains("REVIEW  [T1] "));
    }
}

#[test]
fn clicolor_force_colours_review_yellow_with_the_same_padding() {
    let dir = tempfile::tempdir().unwrap();
    let md = write(&dir, "a.md", &bold_cell(&"x".repeat(118)));
    let out = tblctl()
        .arg("check")
        .arg(&md)
        .env("CLICOLOR_FORCE", "1")
        .output()
        .unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("\x1b[33mREVIEW\x1b[0m  [T1] "), "{text:?}");
}

#[test]
fn extra_body_cells_do_not_add_columns() {
    let dir = tempfile::tempdir().unwrap();
    let md = write(
        &dir,
        "a.md",
        "| a | b |\n|---|---|\n| 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 |\n",
    );
    tblctl()
        .arg("check")
        .arg(&md)
        .assert()
        .code(0)
        .stdout(contains("1×2"));
}

#[test]
fn closed_stdout_does_not_panic() {
    let dir = tempfile::tempdir().unwrap();
    let md = write(&dir, "a.md", &table(31, 1, "x").repeat(2000));
    let mut child = std::process::Command::new(assert_cmd::cargo::cargo_bin("tblctl"))
        .arg("check")
        .arg(&md)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(!String::from_utf8_lossy(&out.stderr).contains("panicked"));
}

#[test]
fn a_link_counts_as_its_text_only() {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("https://example.com/{}", "a".repeat(130));
    let md = write(&dir, "a.md", &format!("| h |\n|---|\n| [spec]({url}) |\n"));
    tblctl().arg("check").arg(&md).assert().code(0);
    tblctl()
        .args(["classify", "--json"])
        .arg(&md)
        .assert()
        .code(0)
        .stdout(contains("\"rule\": \"t1\""));
}

#[test]
fn escaped_characters_count_as_rendered() {
    let dir = tempfile::tempdir().unwrap();
    let stars = "\\*".repeat(120);
    let md = write(&dir, "s.md", &format!("| {stars} |\n|---|\n| x |\n"));
    tblctl().arg("check").arg(&md).assert().code(0);
}

#[test]
fn an_escaped_bracket_does_not_open_a_link() {
    let dir = tempfile::tempdir().unwrap();
    let md = write(&dir, "e.md", "| \\[a](bcdef) |\n|---|\n| x |\n");
    tblctl()
        .arg("check")
        .arg(&md)
        .arg("--max-cell")
        .arg("5")
        .assert()
        .code(1)
        .stdout(contains("cell 10 > 5"));
}

#[test]
fn clicolor_force_colours_the_state_word_with_the_same_padding() {
    let dir = tempfile::tempdir().unwrap();
    let md = write(
        &dir,
        "a.md",
        &format!("{}\n{}", table(1, 1, "x"), table(31, 1, "x")),
    );
    let out = tblctl()
        .arg("check")
        .arg(&md)
        .env("CLICOLOR_FORCE", "1")
        .env_remove("NO_COLOR")
        .output()
        .unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("\x1b[32mPASS\x1b[0m    [T1] "), "{text:?}");
    assert!(text.contains("\x1b[31mFAIL\x1b[0m    [T1] "), "{text:?}");
}

#[test]
fn no_color_wins_over_clicolor_force() {
    let dir = tempfile::tempdir().unwrap();
    let md = write(&dir, "a.md", &table(1, 1, "x"));
    let out = tblctl()
        .arg("check")
        .arg(&md)
        .env("CLICOLOR_FORCE", "1")
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(!text.contains('\x1b'), "{text:?}");
    assert!(text.starts_with("PASS    [T1] "));
}

#[test]
fn summary_uses_singular_for_one_table() {
    let dir = tempfile::tempdir().unwrap();
    let md = write(&dir, "a.md", &table(1, 1, "x"));
    tblctl()
        .arg("check")
        .arg(&md)
        .assert()
        .code(0)
        .stdout(contains("1 table: 1 passed, 0 failed, 0 review\n"));
}

#[test]
fn missing_workbook_error_does_not_repeat_the_cause() {
    let dir = tempfile::tempdir().unwrap();
    let out = tblctl()
        .arg("classify")
        .arg(dir.path().join("missing.xlsx"))
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        err.matches("No such file").count() + err.matches("cannot find").count(),
        1,
        "{err}"
    );
}

#[test]
fn closed_stderr_does_not_panic_and_the_envelope_is_written() {
    let dir = tempfile::tempdir().unwrap();
    // The read end is dropped before the child starts, so every write to
    // stderr fails.
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let out = std::process::Command::new(assert_cmd::cargo::cargo_bin("tblctl"))
        .args(["classify", "--json"])
        .arg(dir.path().join("missing.md"))
        .stdout(std::process::Stdio::piped())
        .stderr(writer)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["errors"][0]["code"], "read_failed");
}
