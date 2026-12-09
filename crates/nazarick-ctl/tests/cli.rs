//! The integration tests of the CLI: each test runs the real binary, and the tests of the
//! commands run the real daemon too.

mod common;

use std::io::Read;
use std::process::Stdio;

use common::{
    Daemon, Run, Setup, assert_daemon_files, assert_failed, assert_unavailable,
    assert_unavailable_json, id, keys, parse_json, seed, with_json,
};
use serde_json::Value;

/// The arguments of `identity issue` for an agent of the name `name` on the branch `branch`,
/// with the gate `gate` when it is `Some`.
fn issue(name: &str, branch: &str, gate: Option<&str>) -> Vec<String> {
    let mut args = strings(&[
        "identity",
        "issue",
        "--name",
        name,
        "--workspace",
        "ws-test",
        "--branch",
        branch,
    ]);
    if let Some(gate) = gate {
        args.extend(["--gate".to_string(), gate.to_string()]);
    }
    args
}

/// The arguments `args` as `&str`.
fn texts(args: &[String]) -> Vec<&str> {
    args.iter().map(String::as_str).collect()
}

/// The arguments `args` as `String`.
fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|argument| argument.to_string()).collect()
}

/// Runs `identity issue` with the arguments `args` and gives the token of the answer.
fn issued_token(setup: &Setup, args: &[String]) -> String {
    let args = texts(args);
    let json = setup.json(&args);
    json["token"]
        .as_str()
        .unwrap_or_else(|| panic!("the answer has a token: {json}"))
        .to_string()
}

/// The text of the JSON error form: `{"error": {"code": .., "message": .., "details": ..}}`.
/// The result is the object under `error`.
fn error_object(text: &str) -> Value {
    let json = parse_json(text);
    assert_eq!(keys(&json), vec!["error"], "the JSON error form: {text}");
    let error = json["error"].clone();
    let mut names = keys(&error);
    names.sort_unstable();
    assert_eq!(
        names,
        vec!["code", "details", "message"],
        "the keys of the error: {text}"
    );
    error
}

/// The lines of the text that contain `part`.
fn lines_with<'a>(text: &'a str, part: &str) -> Vec<&'a str> {
    text.lines().filter(|line| line.contains(part)).collect()
}

/// The rows of a table: the lines after the header.
fn rows(text: &str) -> Vec<&str> {
    text.lines().skip(1).collect()
}

#[test]
fn version_prints_the_version_and_makes_nothing() {
    let setup = Setup::new();
    let run = setup.run(&["--version"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "nazarick-ctl 0.1.0\n");
    assert!(
        !setup.data_dir.exists(),
        "`--version` makes no data directory"
    );
}

#[test]
fn the_help_names_nazarick_ctl() {
    let setup = Setup::new();
    let run = setup.run(&["--help"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(
        run.stdout.contains("Usage: nazarick-ctl"),
        "the help of the binary:\n{}",
        run.stdout
    );
    // The bridge is a command of the other binary.
    assert!(!run.stdout.contains("mcp"), "{}", run.stdout);
    setup.assert_no_file_here();
}

#[test]
fn nazarick_ctl_has_no_bridge() {
    let setup = Setup::new();
    let run = setup.run(&["mcp", "--url", "http://127.0.0.1:1/mcp"]);
    assert_failed(&run, &["mcp"]);
    assert!(run.stdout.is_empty(), "{}", run.stdout);
    assert_eq!(
        run.stderr, "error: unrecognized subcommand 'mcp'\n",
        "the stderr of `mcp`"
    );
    setup.assert_no_file_here();
}

#[test]
fn describe_prints_what_nazarick_knows() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);
    let run = setup.run(&["describe"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    for text in ["Kinds:", "Relation types:", "Projects:", "CLI:"] {
        assert!(
            run.stdout.contains(text),
            "the text of `describe` has {text:?}:\n{}",
            run.stdout
        );
    }
    let json = setup.json(&["describe"]);
    assert_eq!(json["version"], "0.1.0", "{json}");
    assert_eq!(json["kinds"].as_array().unwrap().len(), 8, "{json}");
    assert_eq!(json["cli"].as_array().unwrap().len(), 8, "{json}");
    assert_eq!(json["tools"].as_array().unwrap().len(), 17, "{json}");
    daemon.stop();
    assert_daemon_files(&setup);
}

#[test]
fn identity_issue_on_a_trunk_needs_no_gate() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);
    let args = issue("agent1", "main", None);
    let run = setup.run(&texts(&args));
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout.lines().count(),
        1,
        "the text is one line:\n{}",
        run.stdout
    );
    assert_eq!(
        run.stdout.trim_end_matches('\n').chars().count(),
        43,
        "the text is the token:\n{}",
        run.stdout
    );
    let json = setup.json(&texts(&args));
    assert_eq!(
        json["token"].as_str().unwrap().chars().count(),
        43,
        "{json}"
    );
    assert_eq!(json["identity"]["name"], "agent1", "{json}");
    assert_eq!(json["identity"]["branch"], "main", "{json}");
    daemon.stop();
    assert_daemon_files(&setup);
}

#[test]
fn identity_issue_outside_a_trunk_needs_a_gate() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);
    let args = issue("agent1", "feature", None);
    let run = setup.run(&texts(&args));
    assert_failed(&run, &texts(&args));
    assert!(run.stderr.starts_with("error: "), "{}", run.stderr);
    assert!(run.stdout.is_empty(), "{}", run.stdout);

    let run = setup.run(&with_json(&texts(&args)));
    assert_failed(&run, &texts(&args));
    assert!(run.stdout.is_empty(), "{}", run.stdout);
    let error = error_object(&run.stderr);
    assert_eq!(error["code"], "invalid_argument", "{error}");
    assert!(error["message"].is_string(), "{error}");

    let run = setup.run(&texts(&issue("agent1", "feature", Some("g1"))));
    assert_eq!(run.code, 0, "{}", run.stderr);
    daemon.stop();
    assert_daemon_files(&setup);
}

#[test]
fn identity_whoami_shows_the_human_and_an_agent() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);
    let run = setup.run(&["identity", "whoami"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("name=tester"), "{}", run.stdout);
    assert!(run.stdout.contains("workspace=host"), "{}", run.stdout);
    let json = setup.json(&["identity", "whoami"]);
    assert_eq!(json["workspace"], "host", "{json}");

    let token = issued_token(&setup, &issue("agent1", "feature", Some("g1")));
    let run = setup.run(&["identity", "whoami", "--token", &token]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    for text in ["name=agent1", "branch=feature", "gate=g1"] {
        assert!(
            run.stdout.contains(text),
            "the text of `whoami` has {text:?}:\n{}",
            run.stdout
        );
    }

    // A token is base64url, so it can start with a hyphen: the parser reads it as the value
    // of `--token`, not as an option. A token that does not exist gives `unauthorized`.
    let run = setup.run(&["identity", "whoami", "--token", "-Dabc", "--json"]);
    assert_failed(&run, &["identity", "whoami", "--token", "-Dabc", "--json"]);
    let error = error_object(&run.stderr);
    assert_eq!(error["code"], "unauthorized", "{error}");
    daemon.stop();
    assert_daemon_files(&setup);
}

#[test]
fn identity_release_releases_the_identities_of_a_name() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);
    let token = issued_token(&setup, &issue("agent1", "feature", Some("g1")));
    let run = setup.run(&["identity", "release", "agent1"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "released 1 identities\n");

    let run = setup.run(&["identity", "whoami", "--token", &token]);
    assert_failed(&run, &["identity", "whoami", "--token", ".."]);
    let run = setup.run(&["identity", "whoami", "--token", &token, "--json"]);
    assert_failed(&run, &["identity", "whoami", "--token", "..", "--json"]);
    assert!(run.stdout.is_empty(), "{}", run.stdout);
    let error = error_object(&run.stderr);
    assert_eq!(error["code"], "unauthorized", "{error}");
    daemon.stop();
    assert_daemon_files(&setup);
}

#[test]
fn gates_release_rename_gate_and_discard() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);
    issued_token(&setup, &issue("agent1", "feature", Some("g1")));
    issued_token(&setup, &issue("agent2", "feature", Some("g2")));

    // `gates` lists each gate with its state.
    let run = setup.run(&["gates"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    for label in ["g1", "g2"] {
        let lines = lines_with(&run.stdout, &format!("label={label}"));
        assert_eq!(lines.len(), 1, "the line of {label}:\n{}", run.stdout);
        assert!(
            lines[0].contains("state=open"),
            "the state of {label}:\n{}",
            run.stdout
        );
    }
    let run = setup.run(&["gates", "--state", "open"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(lines_with(&run.stdout, "label=").len(), 2, "{}", run.stdout);
    let run = setup.run(&["gates", "--state", "released"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("no gates"), "{}", run.stdout);
    let json = setup.json(&["gates"]);
    assert_eq!(json["gates"].as_array().map(Vec::len), Some(2), "{json}");
    let json = setup.json(&["gates", "--state", "open"]);
    assert_eq!(json["gates"].as_array().map(Vec::len), Some(2), "{json}");
    let json = setup.json(&["gates", "--state", "released"]);
    assert_eq!(json["gates"].as_array().map(Vec::len), Some(0), "{json}");

    // A state that does not exist is an error.
    let run = setup.run(&["gates", "--state", "bad"]);
    assert_failed(&run, &["gates", "--state", "bad"]);
    assert!(run.stderr.starts_with("error: "), "{}", run.stderr);

    // `rename-gate` prints the new label. A label that was the label of a gate is `merged`
    // for good: the gate never takes it back. So the JSON form renames the gate to a new
    // label first, and the text form gives it the label `g3`.
    let json = setup.json(&["rename-gate", "g2", "g5"]);
    assert_eq!(json["gate"]["label"], "g5", "{json}");
    let run = setup.run(&["rename-gate", "g5", "g3"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("g3"), "{}", run.stdout);

    // `release` releases the gate; a gate that is not open is an error.
    let run = setup.run(&["release", "g1"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("state=released"), "{}", run.stdout);
    assert!(run.stdout.contains("blocks changed=0"), "{}", run.stdout);
    let run = setup.run(&["release", "g1"]);
    assert_failed(&run, &["release", "g1"]);
    assert!(run.stderr.starts_with("error: "), "{}", run.stderr);

    // A third gate gives the JSON form of `release` a gate that is open.
    issued_token(&setup, &issue("agent3", "feature", Some("g4")));
    let json = setup.json(&["release", "g4"]);
    assert_eq!(json["gates"][0]["label"], "g4", "{json}");
    assert_eq!(json["gates"][0]["state"], "released", "{json}");
    assert_eq!(json["blocks_changed"], 0, "{json}");

    // `discard` lists the blocks, or deletes them. A gate that is discarded is no longer
    // open, so the JSON form of `--apply` has its own gate.
    let json = setup.json(&["discard", "g3"]);
    assert_eq!(json["dry_run"], true, "{json}");
    assert_eq!(json["deleted"], 0, "{json}");
    let run = setup.run(&["discard", "g3"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(
        run.stdout.contains("dry run: 0 blocks would be deleted"),
        "{}",
        run.stdout
    );
    let run = setup.run(&["discard", "g3", "--apply"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("deleted 0 blocks"), "{}", run.stdout);
    issued_token(&setup, &issue("agent4", "feature", Some("g6")));
    let json = setup.json(&["discard", "g6", "--apply"]);
    assert_eq!(json["dry_run"], false, "{json}");
    assert_eq!(json["deleted"], 0, "{json}");
    daemon.stop();
    assert_daemon_files(&setup);
}

#[test]
fn list_lists_the_items_of_a_kind() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);
    let seed = seed(&setup);
    let first = id(seed.first);

    let run = setup.run(&["list", "--kind", "task"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.lines()[0].split_whitespace().collect::<Vec<_>>(),
        [
            "id", "kind", "title", "status", "project", "tokens", "updated"
        ],
        "{}",
        run.stdout
    );
    assert_eq!(rows(&run.stdout).len(), 2, "{}", run.stdout);
    assert!(run.stdout.contains("First task"), "{}", run.stdout);
    assert!(!run.stdout.contains("A ticket"), "{}", run.stdout);

    // The order by the count of the tokens, and the minimum of tokens.
    let run = setup.run(&[
        "list",
        "--kind",
        "task",
        "--status",
        "all",
        "--sort",
        "tokens_desc",
        "--min-tokens",
        "1",
    ]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(rows(&run.stdout).len(), 2, "{}", run.stdout);
    let run = setup.run(&[
        "list",
        "--kind",
        "task",
        "--status",
        "all",
        "--sort",
        "tokens_desc",
        "--min-tokens",
        "1000000",
    ]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "no items\n", "{}", run.stdout);
    let run = setup.run(&["list", "--kind", "task", "--sort", "tokens"]);
    assert_eq!(run.code, 1, "{}", run.stdout);

    let run = setup.run(&["list", "--kind", "task", "--tag", "cli"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("First task"), "{}", run.stdout);
    assert!(!run.stdout.contains("Second task"), "{}", run.stdout);

    let run = setup.run(&[
        "list",
        "--kind",
        "task",
        "--status",
        "all",
        "--sort",
        "title_asc",
    ]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let lines = rows(&run.stdout);
    assert_eq!(lines.len(), 2, "{}", run.stdout);
    assert!(lines[0].contains("First task"), "{}", run.stdout);
    assert!(lines[1].contains("Second task"), "{}", run.stdout);

    let run = setup.run(&["list", "--kind", "task", "--related-to", &first]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(rows(&run.stdout).len(), 1, "{}", run.stdout);
    assert!(run.stdout.contains("Second task"), "{}", run.stdout);

    let run = setup.run(&[
        "list",
        "--kind",
        "task",
        "--sort",
        "title_asc",
        "--limit",
        "1",
    ]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(rows(&run.stdout).len(), 1, "{}", run.stdout);
    assert!(run.stdout.contains("First task"), "{}", run.stdout);

    // Without `--kind`, the command line is a usage error.
    let run = setup.run(&["list"]);
    assert_failed(&run, &["list"]);
    assert!(run.stderr.starts_with("error: "), "{}", run.stderr);
    assert!(run.stdout.is_empty(), "{}", run.stdout);

    let run = setup.run(&["list", "--kind", "bad"]);
    assert_failed(&run, &["list", "--kind", "bad"]);
    assert!(run.stderr.contains("kind"), "{}", run.stderr);

    let json = setup.json(&["list", "--kind", "task"]);
    assert_eq!(json["items"].as_array().map(Vec::len), Some(2), "{json}");
    daemon.stop();
    assert_daemon_files(&setup);
}

#[test]
fn show_shows_an_item_with_its_page() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);
    let seed = seed(&setup);
    let first = id(seed.first);
    let header = format!("#{} task first-task", seed.first);

    // The default format is `markdown`: the row of the item, then its page.
    let run = setup.run(&["show", &first]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.lines()[0], header, "{}", run.stdout);

    // The format `blocks` has the tags (joined with a comma) and the ids of the blocks.
    let run = setup.run(&["show", &first, "--format", "blocks"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.lines()[0], header, "{}", run.stdout);
    assert!(run.stdout.contains("tags=cli,seed"), "{}", run.stdout);
    assert!(run.stdout.contains('['), "{}", run.stdout);

    let run = setup.run(&["show", &first, "--format", "markdown"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    for text in ["# Heading", "<!-- nz:", "First paragraph."] {
        assert!(
            run.stdout.contains(text),
            "the Markdown has {text:?}:\n{}",
            run.stdout
        );
    }

    // The format `clean` gives the same page with no marker line.
    let run = setup.run(&["show", &first, "--format", "clean"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("# Heading"), "{}", run.stdout);
    assert!(run.stdout.contains("First paragraph."), "{}", run.stdout);
    assert!(!run.stdout.contains("<!-- nz:"), "{}", run.stdout);

    let run = setup.run(&["show", &first, "--history", "--format", "markdown"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("History:"), "{}", run.stdout);

    // The slug gives the same item.
    let run = setup.run(&["show", "first-task"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.lines()[0], header, "{}", run.stdout);

    // An item that does not exist is an error.
    let run = setup.run(&["show", "999999"]);
    assert_failed(&run, &["show", "999999"]);
    assert!(run.stderr.starts_with("error: "), "{}", run.stderr);
    assert!(run.stdout.is_empty(), "{}", run.stdout);

    // The JSON of the format `blocks` is the full item: its blocks, its version and its
    // tags. The JSON of the format `markdown` is the row of the item and the Markdown.
    let json = setup.json(&["show", &first, "--format", "blocks"]);
    let blocks = json["blocks"]
        .as_array()
        .unwrap_or_else(|| panic!("{json}"));
    assert!(blocks.len() >= 3, "{json}");
    assert_eq!(json["version"], 1, "{json}");
    assert!(json["tags"].is_array(), "{json}");
    let json = setup.json(&["show", &first]);
    assert!(
        json["markdown"].as_str().unwrap().contains("# Heading"),
        "{json}"
    );
    daemon.stop();
    assert_daemon_files(&setup);
}

#[test]
fn show_and_graph_take_the_project_of_a_slug_that_is_in_two_projects() {
    // A config with two projects.
    let setup = Setup::new();
    let mut config = std::fs::read_to_string(&setup.config_path).unwrap();
    config.push_str("projects:\n  nazarick:\n    trunk: main\n  sample_app:\n    trunk: main\n");
    std::fs::write(&setup.config_path, config).unwrap();
    let daemon = Daemon::start(&setup);

    // Two docs with the same slug, one in each project.
    let use_cases = nazarick_app::use_cases::UseCases::open_configured(
        setup.config(),
        std::sync::Arc::new(nazarick_app::clock::SystemClock::new()),
        "tester",
    )
    .expect("the store opens");
    let make = |project: &str| {
        use_cases
            .create_item(
                &nazarick_app::caller::Caller::HUMAN,
                nazarick_app::dto::CreateItemRequest {
                    kind: nazarick_core::model::Kind::Doc,
                    title: "The list".to_string(),
                    project: Some(project.to_string()),
                    status: None,
                    slug: Some("todo-list".to_string()),
                    tags: None,
                    fields: None,
                    markdown: Some("# The list".to_string()),
                    relations: None,
                    gate: None,
                },
            )
            .expect("create_item makes the item")
    };
    let in_nazarick = make("nazarick");
    let in_sample_app = make("sample_app");

    // The slug alone is an error, and the JSON error gives the two candidates.
    let run = setup.run(&["show", "todo-list"]);
    assert_failed(&run, &["show", "todo-list"]);
    assert!(run.stderr.contains("the slug of 2 items"), "{}", run.stderr);
    let run = setup.run(&["show", "todo-list", "--json"]);
    assert_failed(&run, &["show", "todo-list", "--json"]);
    // The JSON error form is on stderr, and stdout is empty.
    assert!(run.stdout.is_empty(), "{}", run.stdout);
    let error = error_object(&run.stderr);
    assert_eq!(error["code"], "invalid_argument", "{error}");
    assert_eq!(
        error["details"]["candidates"],
        serde_json::json!([
            { "id": in_nazarick.id, "project": "nazarick" },
            { "id": in_sample_app.id, "project": "sample_app" },
        ]),
        "{error}"
    );

    // `--project` gives the item of that project.
    for (project, item) in [("nazarick", &in_nazarick), ("sample_app", &in_sample_app)] {
        let run = setup.run(&["show", "todo-list", "--project", project]);
        assert_eq!(run.code, 0, "{}", run.stderr);
        let header = format!("#{} doc todo-list", item.id);
        assert_eq!(run.lines()[0], header, "{}", run.stdout);
        assert!(
            run.stdout.contains(&format!("project={project}")),
            "no `project={project}` in:\n{}",
            run.stdout
        );
        let run = setup.run(&["graph", "todo-list", "--project", project, "--json"]);
        assert_eq!(run.code, 0, "{}", run.stderr);
        let json = parse_json(&run.stdout);
        assert_eq!(
            json["items"][0]["id"],
            serde_json::json!(item.id),
            "{project}: {json}"
        );
    }

    // A project that does not have the slug gives `not_found`.
    let run = setup.run(&["show", "todo-list", "--project", "journal"]);
    assert_failed(&run, &["show", "todo-list", "--project", "journal"]);
    assert!(
        run.stderr.contains("in the project journal"),
        "{}",
        run.stderr
    );
    daemon.stop();
    assert_daemon_files(&setup);
}

#[test]
fn graph_shows_the_items_that_are_reachable() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);
    let seed = seed(&setup);
    let second = id(seed.second);

    let run = setup.run(&["graph", &second, "--depth", "2"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("First task"), "{}", run.stdout);
    assert!(run.stdout.contains("Edges:"), "{}", run.stdout);
    let edge = format!("{second}  blocked-by  {}", seed.first);
    assert_eq!(lines_with(&run.stdout, &edge).len(), 1, "{}", run.stdout);

    let json = setup.json(&["graph", &second, "--depth", "2"]);
    assert_eq!(json["items"].as_array().map(Vec::len), Some(2), "{json}");
    assert_eq!(json["edges"].as_array().map(Vec::len), Some(1), "{json}");
    daemon.stop();
    assert_daemon_files(&setup);
}

#[test]
fn history_prints_the_entries() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);
    seed(&setup);

    let run = setup.run(&["history"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.lines()[0].split_whitespace().collect::<Vec<_>>(),
        ["seq", "at", "identity", "item", "operation"],
        "{}",
        run.stdout
    );
    assert!(!rows(&run.stdout).is_empty(), "{}", run.stdout);

    let run = setup.run(&["history", "--identity", "tester"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(!rows(&run.stdout).is_empty(), "{}", run.stdout);
    assert!(
        rows(&run.stdout).iter().all(|line| line.contains("tester")),
        "{}",
        run.stdout
    );

    let run = setup.run(&["history", "--identity", "nobody"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("no history"), "{}", run.stdout);

    let json = setup.json(&["history"]);
    assert!(!json["entries"].as_array().unwrap().is_empty(), "{json}");

    // A date is a time.
    let run = setup.run(&["history", "--since", "2026-11-26"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    daemon.stop();
    assert_daemon_files(&setup);
}

#[test]
fn a_bad_config_is_an_error() {
    let setup = Setup::new();
    let bad = setup.dir.path().join("bad.yaml");
    std::fs::write(
        &bad,
        format!("data_dir: '{}'\nbad_key: 1\n", setup.data_dir.display()),
    )
    .expect("the bad config file is written");
    let path = bad.display().to_string();

    let run = setup.run(&["--config", &path, "describe"]);
    assert_failed(&run, &["--config", "<bad.yaml>", "describe"]);
    assert!(run.stderr.contains("bad_key"), "{}", run.stderr);
    assert!(run.stderr.contains(&path), "{}", run.stderr);
    assert!(run.stdout.is_empty(), "{}", run.stdout);
    assert!(!setup.data_dir.exists(), "the data directory is not made");
}

#[test]
fn a_missing_config_is_an_error() {
    let setup = Setup::new();
    let nope = setup.dir.path().join("nope.yaml");
    let path = nope.display().to_string();

    // This one command has no `NAZARICK_CONFIG`: the argument gives the path.
    let mut command = setup.cmd(&["--config", &path, "describe"]);
    command.env_remove("NAZARICK_CONFIG");
    let run = Run::from_output(&command.output().expect("the binary runs"));
    assert_failed(&run, &["--config", "<nope.yaml>", "describe"]);
    assert!(run.stderr.contains(&path), "{}", run.stderr);
    assert!(run.stdout.is_empty(), "{}", run.stdout);
    assert!(!setup.data_dir.exists(), "the data directory is not made");
}

#[test]
fn a_usage_error_with_json_is_the_json_error_form() {
    let setup = Setup::new();
    let run = setup.run(&["list", "--json"]);
    assert_failed(&run, &["list", "--json"]);
    assert!(run.stdout.is_empty(), "{}", run.stdout);
    let error = error_object(&run.stderr);
    assert!(
        error["message"].as_str().unwrap().contains("--kind"),
        "{error}"
    );
    assert!(!setup.data_dir.exists(), "the data directory is not made");
}

#[test]
fn a_closed_pipe_is_not_a_failure() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);
    let mut child = setup
        .cmd(&["describe"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the binary starts");
    // The read end of the pipe of stdout closes at once: the pipe is closed.
    drop(child.stdout.take());
    let mut stderr = child.stderr.take().expect("the pipe of stderr");
    let status = child.wait().expect("the binary ends");
    let mut text = String::new();
    stderr
        .read_to_string(&mut text)
        .expect("the text of stderr");
    assert_eq!(status.code(), Some(0), "stderr: {text:?}");
    assert_eq!(text, "");
    daemon.stop();
    assert_daemon_files(&setup);
}
#[test]
fn the_binary_makes_no_file_in_its_current_directory() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);
    let seed = seed(&setup);
    let first = id(seed.first);
    let second = id(seed.second);
    let commands: Vec<Vec<String>> = vec![
        strings(&["describe"]),
        issue("agent1", "feature", Some("g1")),
        issue("agent2", "feature", Some("g2")),
        strings(&["identity", "whoami"]),
        strings(&["gates"]),
        strings(&["rename-gate", "g2", "g3"]),
        strings(&["release", "g1"]),
        strings(&["discard", "g3", "--apply"]),
        strings(&["identity", "release", "agent2"]),
        strings(&["list", "--kind", "task"]),
        strings(&["show", &first, "--format", "blocks"]),
        strings(&["show", &first, "--history"]),
        strings(&["graph", &second, "--depth", "2"]),
        strings(&["history"]),
    ];
    for command in &commands {
        let args = texts(command);
        let run = setup.run(&args);
        assert_eq!(run.code, 0, "the exit code of {args:?}\n{}", run.stderr);
    }
    daemon.stop();
    assert_daemon_files(&setup);
    assert!(
        setup.entries().contains(&"data".to_string()),
        "the commands made the data directory"
    );
}

#[test]
fn a_command_fails_with_unavailable_when_the_daemon_does_not_run() {
    let setup = Setup::new();
    let run = setup.run(&["describe"]);
    assert_unavailable(&run, &["describe"], &setup.address());
    assert!(
        !setup.data_dir.exists(),
        "`describe` makes no data directory when the daemon does not run"
    );
    assert_eq!(setup.entries(), vec!["config.yaml".to_string()]);
}

#[test]
fn a_command_fails_with_unavailable_in_json_when_the_daemon_does_not_run() {
    let setup = Setup::new();
    let run = setup.run(&["list", "--kind", "task", "--json"]);
    let args = ["list", "--kind", "task", "--json"];
    let error = assert_unavailable_json(&run, &args, &setup.address());
    assert!(error.is_object(), "{error}");
    assert!(
        !setup.data_dir.exists(),
        "`list` makes no data directory when the daemon does not run"
    );
    assert_eq!(setup.entries(), vec!["config.yaml".to_string()]);
}
