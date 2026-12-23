//! Keeps `skills/tblctl/SKILL.md` in step with the command line: runs its
//! commands, and compares the options, rules and limits that it names.

use assert_cmd::Command;
use std::path::Path;
use tempfile::TempDir;

const SKILL: &str = include_str!("../skills/tblctl/SKILL.md");

/// A project with a small source table and a page that has text.
fn project() -> TempDir {
    let dir = TempDir::new().unwrap();
    for sub in ["att", "docs"] {
        std::fs::create_dir(dir.path().join(sub)).unwrap();
    }
    let source = dir.path().join("att/limits.xlsx");
    std::fs::copy("tests/fixtures/t1-small.xlsx", source).unwrap();
    std::fs::write(dir.path().join("docs/spec.md"), "| A |\n| - |\n| 1 |\n").unwrap();
    dir
}

/// Runs a `tblctl` command line without quotes in `dir`; returns its exit code
/// and stdout.
fn run(dir: &Path, line: &str) -> (i32, String) {
    let args = line.strip_prefix("tblctl ").expect(line);
    let out = Command::cargo_bin("tblctl")
        .unwrap()
        .args(args.split_whitespace())
        .current_dir(dir)
        .output()
        .unwrap();
    (
        out.status.code().unwrap(),
        String::from_utf8(out.stdout).unwrap(),
    )
}

/// The options that the help of `command` defines, without its examples.
fn options(command: &str) -> Vec<String> {
    let (code, help) = run(Path::new("."), &format!("tblctl {command} --help"));
    assert_eq!(code, 0, "no command {command}");
    help.lines()
        .map(|line| line.trim().trim_start_matches("-h, "))
        .filter(|line| line.starts_with("--"))
        .map(|line| line.split_whitespace().next().unwrap().to_string())
        .collect()
}

#[test]
fn commands_of_the_steps_pass_on_a_small_table() {
    let lines: Vec<&str> = SKILL
        .split("```sh")
        .skip(1)
        .map(|block| block.split("```").next().unwrap().trim())
        .collect();
    // The import must not write to the page that the last step checks.
    let expected = [
        "tblctl classify att/limits.xlsx",
        "tblctl import att/limits.xlsx --out docs/limits.md",
        "tblctl check docs/spec.md",
    ];
    assert_eq!(lines, expected);
    let dir = project();
    for line in lines {
        let (code, out) = run(dir.path(), line);
        assert_eq!(code, 0, "{line}\n{out}");
    }
}

#[test]
fn commands_and_options_in_the_skill_exist() {
    let commands = ["classify", "import", "check", "export"];
    let mut options_seen = Vec::new();
    for part in SKILL.split(['`', '\n']).map(str::trim) {
        let first = part.strip_prefix("tblctl ").unwrap_or(part);
        let first = first.split(' ').next().unwrap();
        let known = if part.starts_with("tblctl ") || commands.contains(&first) {
            options(first)
        } else if first.starts_with("--") && first != "---" {
            options_seen.push(first);
            commands.map(options).concat()
        } else {
            continue;
        };
        for option in part.split(' ').filter(|word| word.starts_with("--")) {
            assert!(known.iter().any(|k| k == option), "{part}: {option}");
        }
    }
    // A single word in a code span is a command, or one of the other words.
    let text: String = SKILL.split("```").step_by(2).collect();
    for word in text.split('`').skip(1).step_by(2) {
        if word.chars().all(|c| c.is_ascii_lowercase()) {
            let other = ["tblctl", "colour"].contains(&word);
            assert!(other || commands.contains(&word), "no command {word}");
        }
    }
    for option in ["--as", "--sheet", "--strict", "--max-rows"] {
        assert!(options_seen.contains(&option), "{option} not found");
    }
}

/// `import` keeps an existing page, as the skill says, and `--force` does not.
#[test]
fn import_keeps_an_existing_page() {
    let dir = project();
    let page = dir.path().join("docs/spec.md");
    let skill = SKILL.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(skill.contains("`import` refuses a page that holds anything else than one table"));
    assert!(skill.contains("`--force` deletes its content"));
    std::fs::write(&page, "# Text to keep\n").unwrap();
    let import = "tblctl import att/limits.xlsx --out docs/spec.md";
    assert_eq!(run(dir.path(), import).0, 2);
    assert!(std::fs::read_to_string(&page).unwrap().contains("keep"));
    assert_eq!(run(dir.path(), &format!("{import} --force")).0, 0);
    assert!(!std::fs::read_to_string(&page).unwrap().contains("keep"));
}

/// A `T2` table needs the `.csv` path that the skill gives.
#[test]
fn a_large_table_needs_the_csv_path() {
    let dir = project();
    let source = dir.path().join("att/limits.xlsx");
    std::fs::copy("tests/fixtures/t2-wide.xlsx", source).unwrap();
    let import = "tblctl import att/limits.xlsx";
    assert!(SKILL.contains("For the rule `T2`, use `--out docs/limits.csv`."));
    let (code, _) = run(dir.path(), &format!("{import} --out docs/limits.csv"));
    assert_eq!(code, 0);
    let (code, _) = run(dir.path(), &format!("{import} --out docs/limits.md"));
    assert_eq!(code, 2);
}

/// `import` writes a table that `classify` reports as a duplicate.
#[test]
fn import_writes_a_duplicate() {
    let dir = project();
    std::fs::copy(
        "tests/fixtures/t1-small.xlsx",
        dir.path().join("att/b.xlsx"),
    )
    .unwrap();
    let (_, out) = run(dir.path(), "tblctl classify att/limits.xlsx att/b.xlsx");
    assert!(out.contains("duplicate of att/limits.xlsx"), "{out}");
    let (code, _) = run(dir.path(), "tblctl import att/b.xlsx --out docs/b.md");
    assert_eq!(code, 0);
    assert!(dir.path().join("docs/b.md").exists());
    assert!(SKILL.contains("Do not import a duplicate: `import` can write it."));
}

#[test]
fn rules_and_limits_match_the_tool() {
    let mut real: Vec<String> = Vec::new();
    for (file, target, action) in [
        ("t0-revision-history.xlsx", "skip", "Leave the table out"),
        ("t1-small.xlsx", "markdown", "Copy the table"),
        ("t2-wide.xlsx", "csv", "Keep the `.csv` file"),
        ("t3-merged.xlsx", "link", "Copy the link"),
    ] {
        let line = format!("tblctl classify tests/fixtures/{file}");
        let (_, out) = run(Path::new("."), &line);
        let mut words = out.split_whitespace();
        let rule = words.next().unwrap();
        let row = SKILL
            .lines()
            .find(|l| l.starts_with(&format!("| `{rule}`")));
        assert!(row.unwrap().contains(action), "{rule}: {row:?}");
        real.push(rule.to_string());
        assert_eq!(words.next(), Some(target), "{file}");
    }
    let listed: Vec<&str> = SKILL
        .lines()
        .filter_map(|line| line.strip_prefix("| `")?.split('`').next())
        .collect();
    assert_eq!(listed, real);

    let help = run(Path::new("."), "tblctl check --help").1;
    let limits = SKILL.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(limits.contains("30 rows, 8 columns or 120 characters"));
    for limit in ["30", "8", "120"] {
        assert!(help.contains(&format!("[default: {limit}]")), "{limit}");
    }
}
