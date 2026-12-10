//! `tblctl check`: flags Markdown tables over the T1 limits, and reports
//! REVIEW when a table is over them only for a soft reason (AD-0007).

use crate::error::Error;
use crate::markdown::{self, Table};
use crate::output::{paint, GREEN, RED, YELLOW};
use crate::rules::{self, Limits};
use serde::Serialize;
use serde_json::json;
use std::path::PathBuf;

#[derive(Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Status {
    Pass,
    Fail,
    Review,
}

#[derive(Serialize)]
struct Report {
    file: String,
    line: usize,
    status: Status,
    rule: &'static str,
    rows: usize,
    columns: usize,
    reasons: Vec<String>,
}

/// Evaluates one table. A table within the limits passes, and so does a
/// revision history that matches the T0 rule, which `classify` skips
/// (reason `revision history (T0)`). A table over a limit is REVIEW when a
/// soft reason of AD-0007 applies, and FAIL otherwise:
///
/// - its header looks like a revision history without matching the T0 rule
///   (`rules::is_near_revision_history`), whatever limit it is over;
/// - it is over the cell limit only, and its longest cell is within the limit
///   once markup is removed (`markdown::text_len`).
///
/// Each soft reason that applies is added to the reasons after the limits.
fn evaluate(file: &str, table: Table, limits: &Limits) -> Report {
    let line = table.line;
    let longest_text = std::iter::once(&table.header)
        .chain(&table.rows)
        .flatten()
        .map(|c| markdown::text_len(c))
        .max()
        .unwrap_or(0);
    let grid = crate::read::markdown_grid(file, table);
    let mut reasons = rules::size_reasons(&grid, limits);
    let rows = grid.data_rows();
    let columns = grid.columns();
    let status = if reasons.is_empty() {
        Status::Pass
    } else if rules::is_revision_history(&grid) {
        reasons = vec!["revision history (T0)".to_string()];
        Status::Pass
    } else {
        let mut soft = Vec::new();
        if rules::is_near_revision_history(&grid) {
            soft.push("looks like a revision history".to_string());
        }
        if rows <= limits.max_rows && columns <= limits.max_cols && longest_text <= limits.max_cell
        {
            soft.push(format!(
                "text {longest_text} <= {} without markup",
                limits.max_cell
            ));
        }
        if soft.is_empty() {
            Status::Fail
        } else {
            reasons.extend(soft);
            Status::Review
        }
    };
    Report {
        file: file.to_string(),
        line,
        status,
        rule: "t1",
        rows,
        columns,
        reasons,
    }
}

fn render(r: &Report) -> String {
    let state = match r.status {
        Status::Pass => paint("PASS", GREEN, 8),
        Status::Fail => paint("FAIL", RED, 8),
        Status::Review => paint("REVIEW", YELLOW, 8),
    };
    let mut detail = format!("{}×{}", r.rows, r.columns);
    match r.status {
        Status::Pass if r.reasons.is_empty() => {}
        Status::Pass | Status::Review => detail = format!("{detail} {}", r.reasons.join(", ")),
        Status::Fail => detail = format!("{detail} {}; suggest CSV", r.reasons.join(", ")),
    }
    format!("{state}[T1] {}:{}  {detail}", r.file, r.line)
}

/// Checks every table in `files` and returns the exit code: 2 if any file
/// could not be read, otherwise 1 if any table failed (or, with `strict`, is
/// REVIEW), otherwise 0. `strict` changes only the exit code: the status
/// stays REVIEW in the output.
pub fn run(files: &[PathBuf], limits: &Limits, json: bool, strict: bool) -> i32 {
    let mut reports = Vec::new();
    let mut errors = Vec::new();
    for path in files {
        let name = path.display().to_string();
        match std::fs::read_to_string(path) {
            Ok(text) => {
                for table in markdown::tables(&text) {
                    reports.push(evaluate(&name, table, limits));
                }
            }
            Err(err) => errors.push(Error::ReadFailed {
                message: format!("{name}: {err}"),
                file: name,
            }),
        }
    }
    let count = |status: Status| reports.iter().filter(|r| r.status == status).count();
    let (passed, failed, review) = (
        count(Status::Pass),
        count(Status::Fail),
        count(Status::Review),
    );
    let mut text: String = reports.iter().map(|r| render(r) + "\n").collect();
    // No summary line when every input failed to read: "0 tables" would read
    // as a clean result.
    if errors.len() < files.len() {
        text.push_str(&format!(
            "{}: {passed} passed, {failed} failed, {review} review\n",
            crate::output::tables(reports.len()),
        ));
    }
    let summary = json!({
        "tables": reports.len(),
        "pass": passed,
        "fail": failed,
        "review": review,
    });
    crate::output::finish(
        "check",
        json,
        json!(reports),
        summary,
        &errors,
        &text,
        failed > 0 || (strict && review > 0),
    )
}
