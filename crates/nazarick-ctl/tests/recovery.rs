//! The integration tests of the commands of the recovery: each test runs the real binary and,
//! except for `restore --snapshot`, the real daemon.

mod common;

use std::path::PathBuf;
use std::sync::Arc;

use common::{Daemon, Run, Setup, assert_failed, parse_json, seed};
use nazarick_app::caller::Caller;
use nazarick_app::clock::SystemClock;
use nazarick_app::dto::{CreateItemRequest, DeleteItemRequest, ItemFull, Kind};
use nazarick_app::use_cases::UseCases;
use serde_json::Value;

/// A time before each write of the tests: the plans cover each entry.
const OLD: &str = "2000-01-01";

/// The object `error` of the JSON error form on stderr.
fn error_object(run: &Run) -> Value {
    let json = parse_json(&run.stderr);
    assert_eq!(common::keys(&json), vec!["error"], "{}", run.stderr);
    json["error"].clone()
}

/// Makes an item of the kind `memory` in the store of the test, as the human identity
/// writes it, while the daemon does not run. The store is closed before the answer.
fn new_item(setup: &Setup, title: &str) -> ItemFull {
    let use_cases = open_store(setup);
    use_cases
        .create_item(
            &Caller::HUMAN,
            CreateItemRequest {
                kind: Kind::Memory,
                title: title.to_string(),
                project: None,
                status: None,
                slug: None,
                tags: None,
                fields: None,
                markdown: Some("The page.".to_string()),
                relations: None,
                gate: None,
            },
        )
        .expect("create_item makes the item")
}

/// Deletes the item `item`, while the daemon does not run.
fn delete_item(setup: &Setup, item: &ItemFull) {
    let use_cases = open_store(setup);
    use_cases
        .delete_item(
            &Caller::HUMAN,
            DeleteItemRequest {
                id: item.id,
                expected_version: item.version,
            },
        )
        .expect("delete_item deletes the item");
}

/// Opens the store of the test, as [`seed`] does. The daemon must not run.
fn open_store(setup: &Setup) -> UseCases {
    UseCases::open_configured(setup.config(), Arc::new(SystemClock::new()), "tester")
        .expect("the store opens")
}

/// The ids of the items of the kind `kind` that `list` gives.
fn listed_ids(setup: &Setup, kind: &str) -> Vec<i64> {
    let answer = setup.json(&["list", "--kind", kind, "--status", "all"]);
    answer["items"]
        .as_array()
        .expect("the list of the items")
        .iter()
        .map(|item| item["id"].as_i64().expect("an id"))
        .collect()
}

#[test]
fn the_commands_of_the_recovery_answer_through_the_daemon() {
    let setup = Setup::new();
    let seed = seed(&setup);
    let ticket = new_item(&setup, "To purge");
    let ticket_id = ticket.id.0;
    let daemon = Daemon::start(&setup);

    // `restore --to <an old time>`: the plan, not applied.
    let plan = setup.json(&["restore", "--to", OLD]);
    assert_eq!(plan["applied"], false, "{plan}");
    assert!(plan["to"].as_str().unwrap().starts_with("2000-01-01"));
    assert!(plan["items"].is_array(), "{plan}");
    assert!(plan.get("result").is_none(), "{plan}");
    // With `--item`: one item.
    let plan = setup.json(&["restore", "--to", OLD, "--item", &seed.first.to_string()]);
    let items = plan["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{plan}");
    assert_eq!(items[0]["item_id"], seed.first, "{plan}");
    // The text form has one line for each item.
    let run = setup.run(&["restore", "--to", OLD, "--item", &seed.first.to_string()]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.lines().len(), 2, "{}", run.stdout);
    assert!(
        run.lines()[1].starts_with(&format!("#{} ", seed.first)),
        "{}",
        run.stdout
    );
    assert!(
        run.lines()[1].contains("blocks to insert,"),
        "{}",
        run.stdout
    );

    // `undo --identity <name>`: the plan of the human identity, not applied.
    let plan = setup.json(&["undo", "--identity", "tester", "--since", OLD]);
    assert_eq!(plan["identity"], "tester", "{plan}");
    assert_eq!(plan["applied"], false, "{plan}");
    assert!(!plan["steps"].as_array().unwrap().is_empty(), "{plan}");
    assert!(plan.get("result").is_none(), "{plan}");
    let run = setup.run(&["undo", "--identity", "tester", "--since", OLD]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.lines()[0].starts_with("reverse "), "{}", run.stdout);

    // `snapshot`: the path, and the file exists.
    let snapshot = setup.json(&["snapshot"]);
    let path = PathBuf::from(snapshot["path"].as_str().expect("the path of the snapshot"));
    assert_eq!(snapshot["reason"], "manual", "{snapshot}");
    assert!(
        path.is_file(),
        "the file of the snapshot: {}",
        path.display()
    );
    assert!(snapshot["size"].as_u64().unwrap() > 0, "{snapshot}");
    assert!(!snapshot["at"].as_str().unwrap().is_empty(), "{snapshot}");

    // `snapshots`: the list has it, the newest first. The text form has one line for it.
    let list = setup.json(&["snapshots"]);
    let snapshots = list["snapshots"].as_array().expect("the list");
    assert_eq!(snapshots[0], snapshot, "{list}");
    let run = setup.run(&["snapshots"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.lines().len() >= 2, "{}", run.stdout);
    assert!(
        run.lines()[1..]
            .iter()
            .any(|line| line.contains(&path.display().to_string()) && line.contains("manual")),
        "{}",
        run.stdout
    );

    // `purge` without `--apply`: the counts of an empty plan, and nothing changes.
    let plan = setup.json(&["purge"]);
    assert_eq!(plan["applied"], false, "{plan}");
    assert_eq!(plan["items"].as_array().unwrap().len(), 0, "{plan}");
    assert_eq!(plan["blocks"], 0, "{plan}");
    assert_eq!(plan["history_rows"], 0, "{plan}");
    assert!(listed_ids(&setup, "memory").contains(&ticket_id));
    // A deleted item: the plan has it and changes nothing; `--apply` purges it.
    daemon.stop();
    delete_item(&setup, &ticket);
    let daemon = Daemon::start(&setup);
    let plan = setup.json(&["purge"]);
    assert_eq!(plan["items"].as_array().unwrap().len(), 1, "{plan}");
    assert!(plan["blocks"].as_u64().unwrap() > 0, "{plan}");
    assert!(plan["history_rows"].as_u64().unwrap() > 0, "{plan}");
    let snapshots_before = setup.json(&["snapshots"])["snapshots"]
        .as_array()
        .unwrap()
        .len();
    let applied = setup.json(&["purge", "--apply"]);
    assert_eq!(applied["applied"], true, "{applied}");
    assert_eq!(applied["result"]["purged"], 1, "{applied}");
    assert_eq!(
        applied["result"]["snapshot"]["reason"], "manual",
        "{applied}"
    );
    assert!(
        setup.json(&["snapshots"])["snapshots"]
            .as_array()
            .unwrap()
            .len()
            > snapshots_before
    );
    let run = setup.run(&["show", &ticket_id.to_string()]);
    assert_failed(&run, &["show"]);
    // The text form gives the counts.
    let run = setup.run(&["purge"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.lines(),
        ["items 0, blocks 0, history rows 0"],
        "{}",
        run.stdout
    );

    // The token of an agent is not for the admin commands of the CLI.
    let agent = setup.json(&[
        "identity",
        "issue",
        "--name",
        "agent",
        "--workspace",
        "ws",
        "--branch",
        "main",
    ]);
    let token_file = setup.data_dir.join("admin.token");
    let admin = std::fs::read_to_string(&token_file).expect("the file of the admin token");
    std::fs::write(&token_file, agent["token"].as_str().unwrap()).expect("the token of the agent");
    for args in [
        vec!["restore", "--to", OLD],
        vec!["undo", "--identity", "tester", "--since", OLD],
        vec!["snapshot"],
        vec!["snapshots"],
        vec!["purge"],
    ] {
        let run = setup.run(&common::with_json(&args));
        assert_failed(&run, &args);
        let error = error_object(&run);
        assert_eq!(error["code"], "unauthorized", "{args:?}: {error}");
        assert_eq!(error["details"]["reason"], "not_admin", "{args:?}: {error}");
    }
    std::fs::write(&token_file, admin).expect("the admin token is back");
    daemon.stop();
}

#[test]
fn restore_of_a_snapshot_needs_the_daemon_to_be_stopped() {
    let setup = Setup::new();
    seed(&setup);

    // With the daemon: `snapshot` makes the snapshot, and `restore --snapshot` refuses with
    // `conflict` and the exit code 1.
    let daemon = Daemon::start(&setup);
    let before = listed_ids(&setup, "task");
    assert_eq!(before.len(), 2, "{before:?}");
    let snapshot = setup.json(&["snapshot"]);
    let path = PathBuf::from(snapshot["path"].as_str().unwrap());
    let path_text = path.display().to_string();
    let args = ["restore", "--snapshot", &path_text];
    let run = setup.run(&args);
    assert_failed(&run, &args);
    assert!(
        run.stdout.is_empty(),
        "the stdout of {args:?}: {}",
        run.stdout
    );
    assert_eq!(
        run.stderr,
        format!(
            "error: The daemon runs on {}. Stop it and run the command again.\n",
            setup.address()
        )
    );
    let run = setup.run(&common::with_json(&args));
    assert_failed(&run, &args);
    let error = error_object(&run);
    assert_eq!(error["code"], "conflict", "{error}");
    assert_eq!(
        error["message"],
        format!(
            "The daemon runs on {}. Stop it and run the command again.",
            setup.address()
        )
    );
    daemon.stop();

    // A new item, then the restore with the daemon stopped: the answer gives the paths and
    // the maximum `seq`.
    let new = new_item(&setup, "After the snapshot");
    let result = setup.json(&args);
    assert_eq!(result["snapshot"].as_str().unwrap(), path_text, "{result}");
    let before_restore = PathBuf::from(result["before_restore"].as_str().unwrap());
    assert!(before_restore.is_file(), "the snapshot before the restore");
    assert!(result["max_seq"].as_i64().unwrap() > 0, "{result}");
    assert!(result["at"].as_str().is_some(), "{result}");

    // The daemon sees the restored database: the new item is gone, the others are there.
    let daemon = Daemon::start(&setup);
    assert_eq!(listed_ids(&setup, "task"), before);
    let run = setup.run(&["list", "--kind", "memory"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(
        listed_ids(&setup, "memory").is_empty(),
        "the new item is gone"
    );
    let run = setup.run(&["show", &new.id.0.to_string()]);
    assert_failed(&run, &["show"]);
    // The text form, with a second snapshot while the daemon runs.
    let snapshot = setup.json(&["snapshot"]);
    let path = snapshot["path"].as_str().unwrap().to_string();
    daemon.stop();
    let run = setup.run(&["restore", "--snapshot", &path]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(
        run.stdout
            .starts_with(&format!("restored {path}; before: ")),
        "{}",
        run.stdout
    );
    assert!(run.stdout.contains("; max seq "), "{}", run.stdout);
}

#[test]
fn restore_of_a_snapshot_without_a_file_is_not_found() {
    let setup = Setup::new();
    seed(&setup);
    let args = ["restore", "--snapshot", "/nonexistent/nazarick-snapshot.db"];
    let run = setup.run(&args);
    assert_failed(&run, &args);
    assert!(
        run.stderr.starts_with("error: snapshot not found: "),
        "{}",
        run.stderr
    );
}

#[test]
fn a_config_file_with_a_relative_path_gives_absolute_paths() {
    // The paths of the config must not depend on the current directory of a process: a
    // config read through a relative path resolves its relative paths against the directory
    // of the config file, and the result is absolute.
    let setup = Setup::new();
    let sub = setup.dir.path().join("sub");
    std::fs::create_dir_all(&sub).expect("the directory of the test");
    let config = format!(
        "data_dir: 'data'\nserver:\n  port: {}\n  web_port: {}\n",
        setup.port, setup.web_port
    );
    std::fs::write(sub.join("relative.yaml"), config).expect("the config file of the test");
    // `restore --snapshot` is the command that runs without the daemon: it reads the config,
    // then it looks for the database in the data directory of the config. The database does
    // not exist, and the error has its path.
    let args = [
        "--config",
        "sub/relative.yaml",
        "restore",
        "--snapshot",
        "/nonexistent/nazarick-snapshot.db",
    ];
    let run = Run::from_output(&setup.cmd(&args).output().unwrap());
    assert_failed(&run, &args);
    // The current directory of the command is the path as the system reports it: the
    // canonical form of the directory of the config file.
    let sub = std::fs::canonicalize(&sub).expect("the directory of the test is readable");
    assert!(
        run.stderr.starts_with(&format!(
            "error: database not found: {}",
            sub.join("data").join("nazarick.db").display()
        )),
        "{}",
        run.stderr
    );
    // The command made no data directory in its current directory.
    assert!(!setup.dir.path().join("data").exists());
}
