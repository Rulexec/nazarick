//! The integration tests of the commands `export` and `import`: each test runs the real
//! binary and the real daemon.

mod common;

use std::path::{Path, PathBuf};

use common::{Daemon, Run, Setup, assert_unavailable, seed};
use serde_json::Value;

/// The export profile of the config of a test.
const PROFILE: &str = "demo";

/// The second export profile of the config of a test.
const PROFILE_TWO: &str = "demo2";

/// The import source of the config of a test.
const SOURCE: &str = "full";

/// The entries of the temporary directory after the daemon stops, with the directory of the
/// export `demo`.
const ENTRIES_WITH_EXPORT: [&str; 5] =
    ["config.yaml", "daemon.err", "daemon.out", "data", "export"];

/// The entries of the temporary directory after the daemon stops, with no export.
const ENTRIES: [&str; 4] = ["config.yaml", "daemon.err", "daemon.out", "data"];

/// A setup with the config of the transfer: the export profiles `demo` (`<dir>/export`) and
/// `demo2` (`<dir>/export2`), and the source `full` on `source`.
fn transfer_setup(source: &Path) -> Setup {
    let setup = Setup::new();
    let root = setup.dir.path();
    let config = format!(
        "data_dir: '{}'\nserver:\n  port: {}\n  web_port: {}\nlog:\n  file: true\n  level: 'info'\n\
         exports:\n  - name: {PROFILE}\n    flavor: obsidian\n    to: '{}'\n  - name: {PROFILE_TWO}\n    \
         flavor: obsidian\n    to: '{}'\nsources:\n  - name: {SOURCE}\n    format: nazarick-full\n    path: '{}'\n",
        setup.data_dir.display(),
        setup.port,
        setup.web_port,
        root.join("export").display(),
        root.join("export2").display(),
        source.display(),
    );
    std::fs::write(&setup.config_path, config).expect("the config file is written");
    setup
}

/// A setup for the tests of the export only: its source is a directory that has no file.
fn export_setup() -> Setup {
    transfer_setup(Path::new("/nonexistent/nazarick-test"))
}

/// A setup whose source `full` is its own directory of the export.
fn own_source_setup() -> Setup {
    let setup = Setup::new();
    let source = setup.dir.path().join("export");
    transfer_setup_at(&setup, &source);
    setup
}

/// Writes the config of the transfer on `setup`, with one export profile `demo` and the
/// source `full` on `source`.
fn transfer_setup_at(setup: &Setup, source: &Path) {
    let root = setup.dir.path();
    let config = format!(
        "data_dir: '{}'\nserver:\n  port: {}\n  web_port: {}\nlog:\n  file: true\n  level: 'info'\n\
         exports:\n  - name: {PROFILE}\n    flavor: obsidian\n    to: '{}'\nsources:\n  - name: {SOURCE}\n    \
         format: nazarick-full\n    path: '{}'\n",
        setup.data_dir.display(),
        setup.port,
        setup.web_port,
        root.join("export").display(),
        source.display(),
    );
    std::fs::write(&setup.config_path, config).expect("the config file is written");
}

/// The directory of the export `demo` of `setup`.
fn export_dir(setup: &Setup) -> PathBuf {
    setup.dir.path().join("export")
}

/// The names of the files with the extension `.md` under `dir`, at any depth.
fn markdown_files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    fn visit(dir: &Path, names: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).expect("a directory") {
            let entry = entry.expect("an entry");
            if entry.file_type().expect("a type").is_dir() {
                visit(&entry.path(), names);
            } else if entry.file_name().to_string_lossy().ends_with(".md") {
                names.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
    }
    visit(dir, &mut names);
    names.sort();
    names
}

/// Asserts that the temporary directory of `setup` has exactly the entries `entries`.
fn assert_entries(setup: &Setup, entries: &[&str]) {
    let expected: Vec<String> = entries.iter().map(|entry| entry.to_string()).collect();
    assert_eq!(setup.entries(), expected);
}

/// The JSON error form on stderr: the object under `error`.
fn error_object(run: &Run) -> Value {
    let json = common::parse_json(&run.stderr);
    assert_eq!(common::keys(&json), vec!["error"], "{}", run.stderr);
    json["error"].clone()
}

/// Asserts that `run` is the answer of a command with an unknown name: the exit code 1 and
/// the JSON error `not_found`.
fn assert_not_found(run: &Run) {
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert!(run.stdout.is_empty(), "{}", run.stdout);
    assert_eq!(error_object(run)["code"], "not_found", "{}", run.stderr);
}

#[test]
fn export_gives_the_json_report_and_writes_the_files() {
    let setup = export_setup();
    seed(&setup);
    let daemon = Daemon::start(&setup);

    let run = setup.run(&["export", PROFILE, "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let json = common::parse_json(&run.stdout);
    assert_eq!(
        json["written"].as_array().expect("a list").len(),
        3,
        "{json}"
    );
    assert_eq!(
        json["unchanged"].as_array().expect("a list").len(),
        0,
        "{json}"
    );
    assert_eq!(json["items"], 3, "{json}");
    assert_eq!(json["dry_run"], false, "{json}");
    let dir = export_dir(&setup);
    assert!(
        dir.join("_nazarick").join("manifest.json").is_file(),
        "the manifest is missing"
    );
    let files = markdown_files(&dir);
    assert_eq!(files.len(), 3, "the 3 pages: {files:?}");
    daemon.stop();
    assert_entries(&setup, &ENTRIES_WITH_EXPORT);
}

#[test]
fn export_gives_the_text_form_then_unchanged() {
    let setup = export_setup();
    seed(&setup);
    let daemon = Daemon::start(&setup);

    let run = setup.run(&["export", PROFILE]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let lines = run.lines();
    assert_eq!(lines.len(), 4, "{}", run.stdout);
    assert!(
        lines[..3].iter().all(|line| line.starts_with("written ")),
        "{}",
        run.stdout
    );
    assert_eq!(
        lines[3], "written 3, unchanged 0, pruned 0, skipped items 0",
        "{}",
        run.stdout
    );

    let run = setup.run(&["export", PROFILE]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let lines = run.lines();
    assert_eq!(lines.len(), 4, "{}", run.stdout);
    assert!(
        lines[..3].iter().all(|line| line.starts_with("unchanged ")),
        "{}",
        run.stdout
    );
    assert_eq!(
        lines[3], "written 0, unchanged 3, pruned 0, skipped items 0",
        "{}",
        run.stdout
    );
    daemon.stop();
    assert_entries(&setup, &ENTRIES_WITH_EXPORT);
}

#[test]
fn export_with_dry_run_writes_no_directory() {
    let setup = export_setup();
    seed(&setup);
    let daemon = Daemon::start(&setup);

    let run = setup.run(&["export", PROFILE_TWO, "--dry-run"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.lines()[0], "dry run", "{}", run.stdout);
    assert!(run.lines()[1].starts_with("written "), "{}", run.stdout);
    let second = setup.dir.path().join("export2");
    assert!(!second.exists(), "the dry run made a directory");

    let run = setup.run(&["export", PROFILE_TWO, "--dry-run", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(common::parse_json(&run.stdout)["dry_run"], true);
    assert!(!second.exists(), "the dry run made a directory");
    daemon.stop();
    assert_entries(&setup, &ENTRIES);
}

#[test]
fn import_skips_the_items_that_exist_then_keeps_them_unchanged() {
    let setup = own_source_setup();
    seed(&setup);
    let daemon = Daemon::start(&setup);
    let run = setup.run(&["export", PROFILE]);
    assert_eq!(run.code, 0, "{}", run.stderr);

    let run = setup.run(&["import", SOURCE, "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let json = common::parse_json(&run.stdout);
    let files = json["files"].as_array().expect("a list");
    assert_eq!(files.len(), 3, "{json}");
    for file in files {
        assert_eq!(file["result"], "skipped", "{file}");
        assert_eq!(file["reason"], "exists", "{file}");
    }
    assert_eq!(json["counts"]["skipped"], 3, "{json}");

    let run = setup.run(&["import", SOURCE, "--replace", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let json = common::parse_json(&run.stdout);
    let files = json["files"].as_array().expect("a list");
    assert_eq!(files.len(), 3, "{json}");
    for file in files {
        assert_eq!(file["result"], "unchanged", "{file}");
    }
    assert_eq!(json["counts"]["unchanged"], 3, "{json}");
    daemon.stop();
    assert_entries(&setup, &ENTRIES_WITH_EXPORT);
}

#[test]
fn a_round_trip_from_one_setup_to_another() {
    // The first setup exports its 3 items.
    let first = export_setup();
    seed(&first);
    let daemon = Daemon::start(&first);
    let run = first.run(&["export", PROFILE]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    daemon.stop();
    assert_entries(&first, &ENTRIES_WITH_EXPORT);

    // The second setup imports the directory of the export of the first setup.
    let second = transfer_setup(&export_dir(&first));
    let daemon = Daemon::start(&second);
    let run = second.run(&["import", SOURCE, "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let json = common::parse_json(&run.stdout);
    assert_eq!(json["counts"]["created"], 3, "{json}");
    assert_eq!(json["counts"]["failed"], 0, "{json}");
    let run = second.run(&["list", "--kind", "task", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let json = common::parse_json(&run.stdout);
    assert_eq!(json["items"].as_array().expect("a list").len(), 2, "{json}");
    daemon.stop();
    assert_entries(&second, &ENTRIES);
    assert_entries(&first, &ENTRIES_WITH_EXPORT);
}

#[test]
fn a_file_that_does_not_parse_gives_the_exit_code_1() {
    let setup = own_source_setup();
    seed(&setup);
    let daemon = Daemon::start(&setup);
    let run = setup.run(&["export", PROFILE]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    std::fs::write(
        export_dir(&setup).join("bad.md"),
        "---\nformat: nazarick-full\nformat_version: 2\n---\n\n# Bad\n",
    )
    .expect("the file is written");

    let run = setup.run(&["import", SOURCE]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert!(
        run.stdout
            .lines()
            .any(|line| line == "failed bad.md (line 1: format_version is 2)"),
        "{}",
        run.stdout
    );
    assert!(
        run.stdout
            .ends_with("created 0, updated 0, unchanged 0, archived 0, skipped 3, failed 1\n"),
        "{}",
        run.stdout
    );
    assert!(run.stderr.is_empty(), "{}", run.stderr);

    let run = setup.run(&["import", SOURCE, "--json"]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(common::parse_json(&run.stdout)["counts"]["failed"], 1);
    daemon.stop();
    assert_entries(&setup, &ENTRIES_WITH_EXPORT);
}

#[test]
fn an_unknown_profile_or_source_gives_not_found() {
    let setup = export_setup();
    let daemon = Daemon::start(&setup);

    let run = setup.run(&["export", "nope", "--json"]);
    assert_not_found(&run);
    let run = setup.run(&["import", "nope", "--json"]);
    assert_not_found(&run);
    daemon.stop();
    assert_entries(&setup, &ENTRIES);
}

#[test]
fn export_fails_with_unavailable_when_the_daemon_does_not_run() {
    let setup = export_setup();
    let run = setup.run(&["export", PROFILE]);
    assert_unavailable(&run, &["export", PROFILE], &setup.address());
    let run = setup.run(&["import", SOURCE]);
    assert_unavailable(&run, &["import", SOURCE], &setup.address());
}

/// The source `md` of the tests of the format `markdown`: `<dir>/md`.
const MARKDOWN_SOURCE: &str = "md";

/// A setup with the source `md` on `<dir>/md` and the files `files` below it. `files` are
/// the pairs of a relative path and the bytes of the file. The source has no rule but its
/// kind: the title comes from the first heading, and the key is the path.
fn markdown_setup(files: &[(&str, &[u8])]) -> Setup {
    let setup = Setup::new();
    let root = setup.dir.path();
    let source = root.join("md");
    for (relative, bytes) in files {
        let path = source.join(relative);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
        std::fs::write(&path, bytes).expect("the file is written");
    }
    let config = format!(
        "data_dir: '{}'\nserver:\n  port: {}\n  web_port: {}\nlog:\n  file: true\n  level: 'info'\n\
         sources:\n  - name: {MARKDOWN_SOURCE}\n    format: markdown\n    path: '{}'\n    kind: memory\n",
        setup.data_dir.display(),
        setup.port,
        setup.web_port,
        source.display(),
    );
    std::fs::write(&setup.config_path, config).expect("the config file is written");
    setup
}

#[test]
fn import_reads_a_markdown_source_through_the_daemon() {
    let setup = markdown_setup(&[
        ("one.md", b"# One\n\nThe first page.\n"),
        (
            "sub/two.md",
            b"---\nowner: ada\n---\n# Two\n\nThe second page.\n",
        ),
    ]);
    let daemon = Daemon::start(&setup);

    // The text output.
    let run = setup.run(&["import", MARKDOWN_SOURCE]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.lines(),
        [
            "created one.md",
            "created sub/two.md",
            "created 2, updated 0, unchanged 0, archived 0, skipped 0, failed 0",
        ],
        "{}",
        run.stdout
    );
    assert!(run.stderr.is_empty(), "{}", run.stderr);

    // The second run changes nothing, and the report names the format.
    let run = setup.run(&["import", MARKDOWN_SOURCE, "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let json = common::parse_json(&run.stdout);
    assert_eq!(json["format"], "markdown", "{json}");
    assert_eq!(json["source"], MARKDOWN_SOURCE, "{json}");
    assert_eq!(json["counts"]["unchanged"], 2, "{json}");
    assert_eq!(json["counts"]["failed"], 0, "{json}");
    assert_eq!(json["files"][0]["notes"], serde_json::json!([]), "{json}");

    let run = setup.run(&["list", "--kind", "memory", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let json = common::parse_json(&run.stdout);
    assert_eq!(json["items"].as_array().expect("a list").len(), 2, "{json}");
    daemon.stop();
}

#[test]
fn import_gives_the_exit_code_1_for_a_file_that_is_not_utf8() {
    let setup = markdown_setup(&[
        ("one.md", b"# One\n\nThe first page.\n"),
        ("bad.md", b"# Bad\n\n\xff\xfe not text.\n"),
    ]);
    let daemon = Daemon::start(&setup);

    let run = setup.run(&["import", MARKDOWN_SOURCE]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    let lines = run.lines();
    assert!(
        lines.contains(&"failed bad.md (unreadable encoding)"),
        "{}",
        run.stdout
    );
    assert!(
        lines.contains(&"created one.md"),
        "the other file imports: {}",
        run.stdout
    );
    assert!(
        run.stdout
            .ends_with("created 1, updated 0, unchanged 0, archived 0, skipped 0, failed 1\n"),
        "{}",
        run.stdout
    );

    // A file that is gone is `missing`, and that is not a failure.
    std::fs::remove_file(setup.dir.path().join("md/one.md")).expect("the file is gone");
    std::fs::write(
        setup.dir.path().join("md/bad.md"),
        "# Bad\n\nNow it is text.\n",
    )
    .expect("the file is written");
    let run = setup.run(&["import", MARKDOWN_SOURCE]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.lines().contains(&"missing one.md"), "{}", run.stdout);
    daemon.stop();
}
