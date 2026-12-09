//! The tests of the command `nazarick skill`: the skill page on stdout, with no daemon, no
//! config and no token.

mod common;

use std::path::PathBuf;

use common::{start, start_with};

/// The skill page: the file of the repository. The manifest directory is `crates/nazarick`:
/// the root of the project is two levels up.
fn stored() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("skills/nazarick/SKILL.md");
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path:?}: {error}"))
}

#[test]
fn skill_prints_the_stored_file_byte_for_byte() {
    // `start` clears the environment: no daemon, no config and no token.
    let run = start(&["skill"]);
    assert_eq!(
        run.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run.stderr), "");
    assert_eq!(run.stdout, stored().as_bytes());
}

#[test]
fn skill_needs_no_environment_and_no_daemon() {
    // A path of config that does not exist, and a token in the environment: the command
    // reads neither.
    let run = start_with(
        &["skill"],
        &[
            ("NAZARICK_CONFIG", "no-such-file/config.yaml"),
            ("NAZARICK_TOKEN", "not-a-token"),
        ],
    );
    assert_eq!(
        run.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(run.stdout, stored().as_bytes());
}

#[test]
fn skill_has_no_option() {
    for line in [
        vec!["skill", "--write"],
        vec!["skill", "--write", "--out", "page.md"],
        vec!["skill", "page.md"],
    ] {
        let run = start(&line);
        assert_eq!(run.status.code(), Some(1), "{line:?}");
        assert!(run.stdout.is_empty(), "{line:?}");
    }
    let run = start(&["skill", "--write"]);
    assert!(
        String::from_utf8_lossy(&run.stderr).starts_with("error: unexpected argument '--write'"),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    // The help of the command is on stdout, with the exit code 0.
    let run = start(&["skill", "--help"]);
    assert_eq!(run.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&run.stdout).contains("Needs no daemon"));
}
