//! The integration tests of the command `search`: each test runs the real binary and the real
//! daemon.

mod common;

use std::sync::Arc;

use common::{
    Daemon, Run, Setup, assert_daemon_files, assert_failed, assert_unavailable, id, seed,
};
use nazarick_app::caller::Caller;
use nazarick_app::clock::SystemClock;
use nazarick_app::dto::SearchInput;
use nazarick_app::use_cases::UseCases;
use nazarick_core::model::{Kind, StatusFilter};
use serde_json::Value;

/// The text of the JSON error form on stderr: the object under `error`.
fn error_object(run: &Run) -> Value {
    let json = common::parse_json(&run.stderr);
    assert_eq!(
        common::keys(&json),
        vec!["error"],
        "the JSON error form: {}",
        run.stderr
    );
    json["error"].clone()
}

/// The JSON `value` with each number rounded to 6 decimals.
fn rounded(value: &Value) -> Value {
    match value {
        Value::Number(number) => {
            let part = number.as_f64().expect("a number") * 1_000_000.0;
            Value::from((part.round() / 1_000_000.0).to_string())
        }
        Value::Array(parts) => Value::Array(parts.iter().map(rounded).collect()),
        Value::Object(parts) => {
            Value::Object(parts.iter().map(|(k, v)| (k.clone(), rounded(v))).collect())
        }
        other => other.clone(),
    }
}

/// The ids of the items of the JSON answer `json`.
fn ids(json: &Value) -> Vec<i64> {
    json["items"]
        .as_array()
        .expect("items is a list")
        .iter()
        .map(|item| item["id"].as_i64().expect("an id"))
        .collect()
}

/// The same request as `nazarick search <query> --kinds <kinds>`, made with a `UseCases` on
/// the store of the test, as JSON with the scores rounded to 6 decimals.
fn direct_json(setup: &Setup, query: &str, kinds: &[Kind]) -> Value {
    let use_cases =
        UseCases::open_configured(setup.config(), Arc::new(SystemClock::new()), "tester")
            .expect("the store opens");
    let results = use_cases
        .search(
            &Caller::HUMAN,
            SearchInput {
                query: query.to_string(),
                kinds: kinds.to_vec(),
                projects: None,
                status: StatusFilter::Active,
                tags: None,
                mentions: None,
                related_to: None,
                updated_after: None,
                updated_before: None,
                limit: 20,
            },
        )
        .expect("the search runs");
    serde_json::to_value(&results).expect("the answer is JSON")
}

#[test]
fn search_gives_the_json_answer_of_the_api() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);
    seed(&setup);

    let run = setup.run(&["search", "paragraph", "--kinds", "task", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let json = common::parse_json(&run.stdout);
    let mut names = common::keys(&json);
    names.sort_unstable();
    assert_eq!(names, vec!["blocks", "items", "truncated"], "{json}");
    assert_eq!(json["truncated"], false, "{json}");
    let items = json["items"].as_array().expect("items is a list");
    assert_eq!(items.len(), 2, "{json}");
    for item in items {
        let mut names = common::keys(item);
        names.sort_unstable();
        assert_eq!(
            names,
            [
                "blocks", "id", "kind", "project", "score", "slug", "status", "title"
            ],
            "{item}"
        );
        assert_eq!(item["kind"], "task", "{item}");
        for block in item["blocks"].as_array().expect("blocks is a list") {
            let mut names = common::keys(block);
            names.sort_unstable();
            assert_eq!(
                names,
                [
                    "gate",
                    "heading_path",
                    "id",
                    "matched",
                    "origin",
                    "phantom",
                    "phantom_for_you",
                    "score",
                    "snippet",
                    "truncated",
                ],
                "{block}"
            );
        }
    }
    let direct = direct_json(&setup, "paragraph", &[Kind::Task]);
    daemon.stop();
    assert_daemon_files(&setup);
    assert_eq!(rounded(&json), rounded(&direct));
}

#[test]
fn search_gives_the_text_form() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);
    let seed = seed(&setup);

    let run = setup.run(&["search", "paragraph", "--kinds", "task"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let lines = run.lines();
    assert_eq!(
        lines[0],
        format!("#{} task First task (Initial)", seed.first),
        "{}",
        run.stdout
    );
    // The line of the block: the score with 2 decimals, the id of the block, the heading path.
    let block = lines[1].split("  ").collect::<Vec<_>>();
    assert_eq!(block.len(), 4, "{}", run.stdout);
    assert_eq!(block[0], "", "{}", run.stdout);
    let decimals = block[1].rsplit('.').next().expect("a decimal part");
    assert_eq!(decimals.len(), 2, "{}", run.stdout);
    assert!(!block[2].is_empty(), "{}", run.stdout);
    // The heading path has the text of the heading, with no `#` marks.
    assert_eq!(block[3], "Heading", "{}", run.stdout);
    // The snippet of the block that has the paragraph, with the marks of the match.
    assert!(
        lines[2].starts_with("    ") && lines[2].contains("First ==paragraph==."),
        "{}",
        run.stdout
    );
    assert!(
        run.stdout
            .contains(&format!("#{} task Second task", seed.second)),
        "{}",
        run.stdout
    );
    daemon.stop();
    assert_daemon_files(&setup);
}

#[test]
fn search_reads_the_filters() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);
    let seed = seed(&setup);

    // The page of the ticket has the word `body`; the pages of the tasks do not have it.
    let json = setup.json(&["search", "body", "--kinds", "ticket"]);
    assert_eq!(ids(&json), vec![seed.ticket], "{json}");
    assert_eq!(json["items"][0]["kind"], "ticket", "{json}");

    let json = setup.json(&["search", "paragraph", "--kinds", "task,plan"]);
    assert_eq!(ids(&json).len(), 2, "{json}");

    let run = setup.run(&[
        "search",
        "paragraph",
        "--kinds",
        "task",
        "--project",
        "nope",
    ]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "no results\n", "{}", run.stdout);

    let json = setup.json(&["search", "paragraph", "--kinds", "task", "--limit", "1"]);
    assert_eq!(json["blocks"], 1, "{json}");
    assert_eq!(json["truncated"], true, "{json}");
    assert_eq!(ids(&json).len(), 1, "{json}");

    let json = setup.json(&["search", "paragraph", "--kinds", "task", "--tag", "cli"]);
    assert_eq!(ids(&json), vec![seed.first], "{json}");

    let first = id(seed.first);
    let json = setup.json(&[
        "search",
        "paragraph",
        "--kinds",
        "task",
        "--related-to",
        &first,
    ]);
    assert_eq!(ids(&json), vec![seed.second], "{json}");
    daemon.stop();
    assert_daemon_files(&setup);
}

#[test]
fn search_finds_a_phrase() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);
    let seed = seed(&setup);

    let json = setup.json(&["search", "only one", "--kinds", "task"]);
    assert_eq!(ids(&json), vec![seed.second], "{json}");
    daemon.stop();
    assert_daemon_files(&setup);
}

#[test]
fn search_refuses_a_bad_command_line() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);

    let run = setup.run(&["search", "x"]);
    assert_failed(&run, &["search", "x"]);
    assert!(run.stderr.contains("--kinds"), "{}", run.stderr);

    let run = setup.run(&["search", "x", "--kinds", "epic", "--json"]);
    assert_failed(&run, &["search", "x", "--kinds", "epic", "--json"]);
    assert_eq!(error_object(&run)["code"], "invalid_argument");

    let run = setup.run(&["search", "x", "--kinds", "task,", "--json"]);
    assert_failed(&run, &["search", "x", "--kinds", "task,", "--json"]);
    assert_eq!(error_object(&run)["code"], "invalid_argument");

    let run = setup.run(&["search", "x", "--kinds", "task", "--limit", "0"]);
    assert_failed(&run, &["search", "x", "--kinds", "task", "--limit", "0"]);
    let run = setup.run(&["search", "x", "--kinds", "task", "--limit", "abc"]);
    assert_failed(&run, &["search", "x", "--kinds", "task", "--limit", "abc"]);

    let run = setup.run(&["search", "", "--kinds", "task", "--json"]);
    assert_failed(&run, &["search", "", "--kinds", "task", "--json"]);
    let error = error_object(&run);
    assert_eq!(error["code"], "invalid_argument", "{error}");
    assert_eq!(error["details"]["field"], "query", "{error}");
    daemon.stop();
    assert_daemon_files(&setup);
}

#[test]
fn search_fails_with_unavailable_when_the_daemon_does_not_run() {
    let setup = Setup::new();
    let run = setup.run(&["search", "paragraph", "--kinds", "task"]);
    assert_unavailable(
        &run,
        &["search", "paragraph", "--kinds", "task"],
        &setup.address(),
    );
}
