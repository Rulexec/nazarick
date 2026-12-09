//! The integration tests of the command `reload`: the real binary and the real daemon. The
//! daemon reads its config file again while it runs.

mod common;

use std::net::{TcpListener, TcpStream};

use common::{Daemon, Run, Setup, assert_daemon_files, assert_failed, refused};
use serde_json::Value;

/// The config file of the test with the keys `keys` at the end. The ports are those of the
/// setup.
fn write_config(setup: &Setup, keys: &str) {
    write_config_on(setup, keys, setup.web_port);
}

/// [`write_config`] with another port for the web page.
fn write_config_on(setup: &Setup, keys: &str, web_port: u16) {
    let config = format!(
        "data_dir: '{}'\nserver:\n  port: {}\n  web_port: {web_port}\nlog:\n  file: true\n  \
         level: 'info'\n{keys}",
        setup.data_dir.display(),
        setup.port,
    );
    std::fs::write(&setup.config_path, config).expect("the config file is written");
}

/// The project `demo` with the trunk `main`, for [`write_config`].
const PROJECT_DEMO: &str = "projects:\n  demo:\n    trunk: main\n";

/// A port that is free: the port of a listener that closes at once.
fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a listener on a free port");
    listener.local_addr().expect("the address").port()
}

/// Runs `identity issue` for the project `demo`.
fn issue_for_demo(setup: &Setup) -> Run {
    setup.run(&[
        "identity",
        "issue",
        "--name",
        "nova",
        "--workspace",
        "/ws/demo",
        "--branch",
        "main",
        "--project",
        "demo",
    ])
}

/// The names of the projects that `describe --json` gives.
fn projects(setup: &Setup) -> Vec<String> {
    let described = setup.json(&["describe"]);
    described["projects"]
        .as_array()
        .expect("the list of the projects")
        .iter()
        .map(|project| project["name"].as_str().expect("a name").to_string())
        .collect()
}

/// The keys of the list `list` of the report of a reload.
fn keys<'a>(report: &'a Value, list: &str) -> Vec<&'a str> {
    report[list]
        .as_array()
        .unwrap_or_else(|| panic!("the list `{list}`: {report}"))
        .iter()
        .map(|change| change["key"].as_str().expect("a key"))
        .collect()
}

#[test]
fn reload_makes_a_new_project_known() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);

    // The project `demo` is not configured.
    let run = issue_for_demo(&setup);
    assert_failed(&run, &["identity", "issue"]);
    assert!(
        run.stderr.contains("`demo` is not a configured project"),
        "{}",
        run.stderr
    );

    // The file gets the project, and the daemon reads it again.
    write_config(&setup, PROJECT_DEMO);
    let run = setup.run(&["reload"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(
        run.stdout.contains(&format!(
            "The daemon read the config file {} again.",
            setup.config_path.display()
        )),
        "{}",
        run.stdout
    );
    assert!(run.stdout.contains("Changed keys:\n"), "{}", run.stdout);
    assert!(run.stdout.contains("projects.demo"), "{}", run.stdout);
    assert!(!run.stdout.contains("restart"), "{}", run.stdout);

    let issued = setup.json(&[
        "identity",
        "issue",
        "--name",
        "nova",
        "--workspace",
        "/ws/demo",
        "--branch",
        "main",
        "--project",
        "demo",
    ]);
    assert_eq!(issued["identity"]["project"], "demo", "{issued}");
    assert_eq!(projects(&setup), ["demo"]);

    // A second reload with the same file changes no key.
    let report = setup.json(&["reload"]);
    assert_eq!(common::keys(&report), vec!["changed", "path", "restart"]);
    assert_eq!(
        report["path"],
        setup.config_path.display().to_string(),
        "{report}"
    );
    assert_eq!(report["changed"], serde_json::json!([]), "{report}");
    assert_eq!(report["restart"], serde_json::json!([]), "{report}");
    let run = setup.run(&["reload"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("No key changed."), "{}", run.stdout);

    daemon.stop();
    assert_daemon_files(&setup);
}

#[test]
fn reload_with_a_bad_file_fails_and_changes_nothing() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);
    write_config(&setup, PROJECT_DEMO);
    setup.json(&["reload"]);
    assert_eq!(projects(&setup), ["demo"]);

    // The trunk is empty: the load of the file refuses it.
    write_config(&setup, "projects:\n  demo:\n    trunk: ''\n");
    let run = setup.run(&["reload"]);
    assert_failed(&run, &["reload"]);
    let expected = format!(
        "error: {}: projects.demo.trunk: the trunk is empty\n",
        setup.config_path.display()
    );
    assert_eq!(run.stderr, expected);
    assert!(run.stdout.is_empty(), "{}", run.stdout);
    // The JSON form of the error.
    let run = setup.run(&["--json", "reload"]);
    assert_failed(&run, &["--json", "reload"]);
    let error = common::parse_json(&run.stderr);
    assert_eq!(common::keys(&error), vec!["error"]);
    assert_eq!(error["error"]["code"], "invalid_argument", "{error}");
    assert_eq!(
        error["error"]["details"]["key"], "projects.demo.trunk",
        "{error}"
    );

    // The daemon keeps its config. Each command of the CLI reads the config file: the test
    // puts the project back in the file first.
    write_config(&setup, PROJECT_DEMO);
    assert_eq!(projects(&setup), ["demo"]);

    // A good file after that applies.
    write_config(&setup, "projects:\n  demo:\n    trunk: trunk\n");
    let report = setup.json(&["reload"]);
    assert_eq!(keys(&report, "changed"), ["projects.demo.trunk"]);
    assert_eq!(report["changed"][0]["new"], "\"trunk\"", "{report}");
    let described = setup.json(&["describe"]);
    assert_eq!(described["projects"][0]["trunk"], "trunk", "{described}");

    daemon.stop();
    assert_daemon_files(&setup);
}

#[test]
fn reload_reports_a_key_that_needs_a_restart() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);

    // Another web port in the file. The command reads the file: the port of the API is the
    // same, thus it finds the daemon.
    let mut other = free_port();
    while other == setup.port || other == setup.web_port {
        other = free_port();
    }
    write_config_on(&setup, "", other);
    let report = setup.json(&["reload"]);
    assert!(keys(&report, "changed").is_empty(), "{report}");
    assert_eq!(keys(&report, "restart"), ["server.web_port"]);
    let run = setup.run(&["reload"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(
        run.stdout
            .contains("A restart of the daemon is necessary for these keys:"),
        "{}",
        run.stdout
    );
    assert!(
        run.stdout
            .contains(&format!("server.web_port  {}  {other}", setup.web_port)),
        "{}",
        run.stdout
    );

    // The daemon keeps the port of its start.
    assert!(TcpStream::connect(("127.0.0.1", setup.web_port)).is_ok());
    assert!(refused(other));

    daemon.stop();
    assert_daemon_files(&setup);
}

#[test]
fn reload_with_no_daemon_gives_unavailable_with_the_advice() {
    let setup = Setup::new();
    let run = setup.run(&["reload"]);
    assert_failed(&run, &["reload"]);
    assert!(run.stdout.is_empty(), "{}", run.stdout);
    // The advice is a new sentence: a period separates it from the message of the base.
    let expected = format!(
        "error: {}. A change of server.port or data_dir in the config file is the usual cause: \
         the daemon keeps its old values. Stop the daemon and start it again.\n",
        common::unavailable_message(&setup.address())
    );
    assert_eq!(run.stderr, expected);

    // The JSON form keeps the code and the details, and has the message with the advice.
    let run = setup.run(&["--json", "reload"]);
    assert_failed(&run, &["--json", "reload"]);
    let error = common::parse_json(&run.stderr);
    assert_eq!(error["error"]["code"], "unavailable", "{error}");
    assert_eq!(
        error["error"]["details"]["address"],
        setup.address(),
        "{error}"
    );
    assert!(
        error["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("server.port")),
        "{error}"
    );
    setup.assert_no_file_here();
}
