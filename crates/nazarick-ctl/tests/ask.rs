//! The integration tests of the command `ask`: each test runs the real binary and the real
//! daemon.

mod common;

use common::{Daemon, Run, Setup, assert_daemon_files, assert_failed, seed};

/// The JSON `value` with each number rounded to 6 decimals.
fn rounded(value: &serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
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

/// The text of the JSON error form on stderr: the object under `error`.
fn error_object(run: &Run) -> serde_json::Value {
    let json = common::parse_json(&run.stderr);
    assert_eq!(common::keys(&json), vec!["error"], "{}", run.stderr);
    json["error"].clone()
}

/// The same request as `nazarick ask paragraph --kinds task`, made with a `UseCases` on the
/// store of the test, as JSON with the scores rounded to 6 decimals.
fn direct_json(setup: &Setup) -> serde_json::Value {
    use nazarick_app::caller::Caller;
    use nazarick_app::clock::SystemClock;
    use nazarick_app::dto::AskInput;
    use nazarick_app::use_cases::UseCases;
    use nazarick_core::model::Kind;
    use std::sync::Arc;

    let use_cases =
        UseCases::open_configured(setup.config(), Arc::new(SystemClock::new()), "tester")
            .expect("the store opens");
    let answer = use_cases
        .ask(
            &Caller::HUMAN,
            AskInput {
                question: "paragraph".to_string(),
                kinds: vec![Kind::Task],
                projects: None,
                limit: None,
            },
        )
        .expect("ask runs");
    serde_json::to_value(&answer).expect("the answer is JSON")
}

#[test]
fn ask_gives_the_json_answer_of_the_api_through_the_daemon() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);
    let seed = seed(&setup);

    let run = setup.run(&["ask", "paragraph", "--kinds", "task", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let json = common::parse_json(&run.stdout);
    let mut names = common::keys(&json);
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "blocks",
            "fallback",
            "fallback_reason",
            "items",
            "relations",
            "truncated"
        ],
        "{json}"
    );
    assert_eq!(json["fallback"], true, "{json}");
    assert_eq!(json["fallback_reason"], "no_llm", "{json}");
    // The item `First task` has two paragraphs.
    assert_eq!(json["blocks"], 3, "{json}");
    assert_eq!(json["truncated"], false, "{json}");
    // The relation between the two items of the answer: one entry, with no item outside.
    assert_eq!(
        json["relations"],
        serde_json::json!([{
            "type": "blocked-by",
            "from": seed.second,
            "to": seed.first,
            "outside": null,
        }]),
        "{json}"
    );
    let direct = direct_json(&setup);
    daemon.stop();
    assert_daemon_files(&setup);
    assert_eq!(rounded(&json), rounded(&direct));
}

#[test]
fn ask_gives_the_text_form() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);
    let seed = seed(&setup);

    let run = setup.run(&["ask", "paragraph", "--kinds", "task"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let lines = run.lines();
    assert_eq!(
        lines[0],
        format!("#{} task First task (Initial)", seed.first)
    );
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
    assert!(run.stdout.ends_with("fallback: no_llm\n"), "{}", run.stdout);
    daemon.stop();
    assert_daemon_files(&setup);
}

#[test]
fn ask_reads_its_options_and_has_each_kind_by_default() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);
    let seed = seed(&setup);

    // No kinds: each kind. The query finds the two tasks only.
    let json = setup.json(&["ask", "paragraph"]);
    let items = json["items"].as_array().expect("items is a list");
    assert_eq!(items.len(), 2, "{json}");
    assert!(items.iter().all(|item| item["kind"] == "task"), "{json}");

    // The relation to the item outside the answer: `First task` has the better score, thus
    // `Second task` is outside.
    let json = setup.json(&["ask", "paragraph", "--limit", "1"]);
    assert_eq!(json["blocks"], 1, "{json}");
    assert_eq!(json["truncated"], true, "{json}");
    assert_eq!(json["items"][0]["id"], seed.first, "{json}");
    assert_eq!(
        json["relations"],
        serde_json::json!([{
            "type": "blocked-by",
            "from": seed.second,
            "to": seed.first,
            "outside": {
                "id": seed.second,
                "kind": "task",
                "title": "Second task",
                "status": "Initial",
            },
        }]),
        "{json}"
    );

    let json = setup.json(&["ask", "paragraph", "--kinds", "ticket"]);
    assert_eq!(json["items"], serde_json::json!([]), "{json}");
    assert_eq!(json["relations"], serde_json::json!([]), "{json}");

    let json = setup.json(&["ask", "body", "--kinds", "ticket", "--project", "nope"]);
    assert_eq!(json["items"], serde_json::json!([]), "{json}");
    daemon.stop();
    assert_daemon_files(&setup);
}

#[test]
fn ask_refuses_a_bad_command_line() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);

    let run = setup.run(&["ask", "", "--json"]);
    assert_failed(&run, &["ask", "", "--json"]);
    let error = error_object(&run);
    assert_eq!(error["code"], "invalid_argument", "{error}");
    assert_eq!(error["details"]["field"], "question", "{error}");

    let run = setup.run(&["ask", "   "]);
    assert_failed(&run, &["ask", "   "]);
    assert!(run.stdout.is_empty(), "{}", run.stdout);

    let run = setup.run(&["ask", "paragraph", "--limit", "0", "--json"]);
    assert_failed(&run, &["ask", "paragraph", "--limit", "0", "--json"]);
    let error = error_object(&run);
    assert_eq!(error["code"], "invalid_argument", "{error}");
    assert_eq!(error["details"]["field"], "limit", "{error}");

    let run = setup.run(&["ask", "paragraph", "--kinds", "epic", "--json"]);
    assert_failed(&run, &["ask", "paragraph", "--kinds", "epic", "--json"]);
    assert_eq!(error_object(&run)["code"], "invalid_argument");

    let run = setup.run(&["ask", "paragraph", "--project", "a,", "--json"]);
    assert_failed(&run, &["ask", "paragraph", "--project", "a,", "--json"]);
    assert_eq!(error_object(&run)["code"], "invalid_argument");

    let run = setup.run(&["ask", "paragraph", "--limit", "abc"]);
    assert_failed(&run, &["ask", "paragraph", "--limit", "abc"]);

    // `asks` is not a command of the version 1.
    let run = setup.run(&["asks", "paragraph"]);
    assert_failed(&run, &["asks", "paragraph"]);
    assert!(run.stdout.is_empty(), "{}", run.stdout);
    assert!(
        run.stderr.contains("unrecognized subcommand") && run.stderr.contains("asks"),
        "{}",
        run.stderr
    );
    let run = setup.run(&["asks", "paragraph", "--json"]);
    assert_failed(&run, &["asks", "paragraph", "--json"]);
    daemon.stop();
    assert_daemon_files(&setup);
}

#[test]
fn ask_fails_with_unavailable_when_the_daemon_does_not_run() {
    let setup = Setup::new();
    let run = setup.run(&["ask", "paragraph"]);
    common::assert_unavailable(&run, &["ask", "paragraph"], &setup.address());
}
