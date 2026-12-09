//! The tests of the command `skill` (FR-58): the skill page on stdout, the file of the
//! repository, and `--write` in a temporary directory.

mod common;

use std::path::PathBuf;

use assert_cmd::cargo::cargo_bin;
use common::{Run, Setup};

/// The lines of the text that start with `part`.
fn headings(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|line| line.starts_with("## "))
        .collect()
}

/// The 6 error codes of Nazarick.
const ERROR_CODES: [&str; 6] = [
    "unauthorized",
    "invalid_argument",
    "not_found",
    "conflict",
    "internal",
    "unavailable",
];

/// The text of the skill page: `nazarick-ctl skill` on a command line that reads no file of the
/// user and needs no daemon.
fn skill_page(setup: &Setup) -> Run {
    let mut command = std::process::Command::new(cargo_bin("nazarick-ctl"));
    command
        .arg("skill")
        .env("NAZARICK_CONFIG", &setup.config_path)
        .env_remove("EDITOR");
    Run::from_output(&command.output().expect("the binary runs"))
}

#[test]
fn skill_prints_the_stored_file_byte_for_byte() {
    let setup = Setup::new();
    let run = skill_page(&setup);
    // The manifest directory is `crates/nazarick`: the root of the project is two levels up.
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("skills/nazarick/SKILL.md");
    let stored = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path:?}: {error}"));
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    // The file ends with one line break; stdout has the same bytes.
    assert_eq!(run.stdout, stored);
}

#[test]
fn skill_has_the_10_sections() {
    let run = skill_page(&Setup::new());
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.starts_with("---\nname: nazarick\ndescription: "));
    assert!(run.stdout.contains("\n---\n\n# Nazarick\n"));
    let headings = headings(&run.stdout);
    assert_eq!(
        headings,
        [
            "## 1. When to use Nazarick",
            "## 2. The identity step",
            "## 3. `search`",
            "## 4. `ask`",
            "## 5. `get_item`",
            "## 6. `update_item`",
            "## 7. How a block is addressed",
            "## 8. The gate",
            "## 9. The error codes",
            "## 10. The tools without MCP",
        ]
    );
}

#[test]
fn skill_has_the_names_of_the_6_error_codes() {
    let run = skill_page(&Setup::new());
    for code in ERROR_CODES {
        assert!(
            run.stdout.contains(&format!("- `{code}`: ")),
            "no line for {code}"
        );
    }
    assert!(run.stdout.contains("comes from the CLI only"));
}

#[test]
fn skill_needs_no_daemon() {
    let setup = Setup::new();
    // No daemon runs: the port of the setup is free.
    let run = skill_page(&setup);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(!run.stdout.contains("unavailable\n"));
    setup.assert_no_file_here();
}

#[test]
fn skill_write_makes_the_same_bytes_in_a_temporary_directory() {
    let setup = Setup::new();
    let printed = skill_page(&setup).stdout;
    let target = setup.dir.path().join("nested/skill.md");
    let run = setup.run(&["skill", "--write", "--out", target.to_str().unwrap()]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, format!("{}\n", target.display()));
    assert_eq!(
        std::fs::read_to_string(&target).expect("the file of --out"),
        printed
    );
}

#[test]
fn skill_write_uses_the_default_path_in_the_current_directory() {
    let setup = Setup::new();
    let work = setup.dir.path().join("work");
    std::fs::create_dir_all(&work).expect("the temporary directory");
    let output = setup
        .cmd(&["skill", "--write"])
        .current_dir(&work)
        .output()
        .expect("the binary runs");
    let run = Run::from_output(&output);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "skills/nazarick/SKILL.md\n");
    let written = std::fs::read_to_string(work.join("skills/nazarick/SKILL.md"))
        .expect("the file of the default path");
    assert_eq!(written, skill_page(&setup).stdout);
}

#[test]
fn skill_write_refuses_a_path_under_a_file() {
    let setup = Setup::new();
    let file = setup.dir.path().join("file");
    std::fs::write(&file, "x").expect("a file");
    let run = setup.run(&[
        "skill",
        "--write",
        "--out",
        file.join("SKILL.md").to_str().unwrap(),
    ]);
    assert_eq!(run.code, 1);
    assert!(
        run.stderr
            .starts_with("error: Cannot make the directory of ")
    );
    assert!(!run.stdout.contains("SKILL.md"));
}
