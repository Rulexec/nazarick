//! The test of the bridge `nazarick mcp`: the real binary on stdio, and a fake daemon.
//!
//! The binary `nazarick` has the 2 subcommands `mcp` and `cli`. The tests of its command
//! line are here too: each command of `nazarick-ctl` is refused. The tests of `cli` are in
//! `cli.rs`.

mod common;

use serde_json::{Value, json};

use common::*;

#[test]
fn session() {
    let daemon = Daemon::start(Mode::Json);
    let input = [
        initialize(),
        initialized(),
        request(2, "tools/list", json!({})),
    ];
    let output = bridge(&daemon.url(), &input);
    let stdout = lines(&output, "stdout");
    let stderr = lines(&output, "stderr");
    assert_eq!(
        stdout.len(),
        2,
        "two answers on stdout:\nstdout: {stdout:?}\nstderr: {stderr:?}"
    );
    let first: Value = serde_json::from_str(&stdout[0]).expect("the first answer is JSON");
    let second: Value = serde_json::from_str(&stdout[1]).expect("the second answer is JSON");
    assert_eq!(first["id"], 1);
    assert_eq!(second["id"], 2);
    assert_eq!(second["result"]["method"], "tools/list");
    let requests = daemon.requests();
    assert_eq!(
        daemon.methods(),
        vec!["initialize", "notifications/initialized", "tools/list"]
    );
    assert_eq!(requests[0].session.as_deref(), None);
    assert_eq!(requests[0].protocol_version.as_deref(), None);
    assert_eq!(requests[1].session.as_deref(), Some(SESSION_1));
    assert_eq!(requests[2].session.as_deref(), Some(SESSION_1));
    assert_eq!(
        requests[1].protocol_version.as_deref(),
        Some(PROTOCOL_VERSION)
    );
    assert_eq!(
        requests[2].protocol_version.as_deref(),
        Some(PROTOCOL_VERSION)
    );
}

#[test]
fn sse() {
    let daemon = Daemon::start(Mode::Sse);
    let input = [
        initialize(),
        initialized(),
        request(2, "tools/list", json!({})),
    ];
    let output = bridge(&daemon.url(), &input);
    let stdout = lines(&output, "stderr");
    assert!(!stdout.is_empty(), "the bridge logs its start on stderr");
    let stdout = lines(&output, "stdout");
    assert_eq!(stdout.len(), 2, "two answers on stdout: {stdout:?}");
    assert_eq!(
        stdout[1],
        json!({ "jsonrpc": "2.0", "id": 2, "result": { "method": "tools/list" } }).to_string()
    );
}

#[test]
fn restart() {
    let daemon = Daemon::start(Mode::Restart);
    let input = [
        initialize(),
        initialized(),
        request(2, "tools/list", json!({})),
    ];
    let output = bridge(&daemon.url(), &input);
    let stdout = lines(&output, "stdout");
    assert_eq!(stdout.len(), 2, "two answers on stdout: {stdout:?}");
    let second: Value = serde_json::from_str(&stdout[1]).expect("the second answer is JSON");
    assert_eq!(second["id"], 2);
    assert_eq!(
        daemon.methods(),
        vec![
            "initialize",
            "notifications/initialized",
            "tools/list",
            "initialize",
            "notifications/initialized",
            "tools/list",
        ]
    );
    let requests = daemon.requests();
    assert_eq!(requests[2].session.as_deref(), Some(SESSION_1));
    assert_eq!(requests[3].session.as_deref(), Some(SESSION_1));
    assert_eq!(requests[4].session.as_deref(), Some(SESSION_2));
    assert_eq!(requests[5].session.as_deref(), Some(SESSION_2));
    assert_eq!(
        requests[3].body, requests[0].body,
        "the saved request of the client"
    );
    assert_eq!(requests[5].body, requests[2].body);
}

#[test]
fn unreachable() {
    let port = closed_port();
    let url = format!("http://127.0.0.1:{port}/mcp");
    let input = [request(4, "tools/list", json!({}))];
    let output = bridge(&url, &input);
    assert_eq!(
        output.status.code(),
        Some(0),
        "the bridge ends with the code 0"
    );
    let stdout = lines(&output, "stdout");
    assert_eq!(stdout.len(), 1, "one answer on stdout: {stdout:?}");
    let answer: Value = serde_json::from_str(&stdout[0]).expect("the answer is JSON");
    assert_eq!(answer["id"], 4);
    assert_eq!(answer["error"]["code"], -32000);
    let message = answer["error"]["message"].as_str().expect("the message");
    assert!(
        message.contains("nazarick daemon is not reachable"),
        "{message}"
    );
    assert!(message.contains(&url), "{message}");
}

#[test]
fn bad_line() {
    let daemon = Daemon::start(Mode::Json);
    let input = [
        "this is not json".to_string(),
        "[1, 2]".to_string(),
        request(5, "tools/list", json!({})),
    ];
    let output = bridge(&daemon.url(), &input);
    let stdout = lines(&output, "stdout");
    assert_eq!(stdout.len(), 1, "one answer on stdout: {stdout:?}");
    let answer: Value = serde_json::from_str(&stdout[0]).expect("the answer is JSON");
    assert_eq!(answer["id"], 5);
    let stderr = lines(&output, "stderr");
    assert!(
        stderr.iter().any(|line| line.contains("this is not json")),
        "{stderr:?}"
    );
    assert!(
        stderr.iter().any(|line| line.contains("[1, 2]")),
        "{stderr:?}"
    );
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn no_leak() {
    let daemon = Daemon::start(Mode::Json);
    let token = "token-5f1a-SECRET-value-9c2b";
    let input = [
        initialize(),
        initialized(),
        request(
            3,
            "tools/call",
            json!({ "name": "whoami", "arguments": { "token": token } }),
        ),
    ];
    let output = bridge(&daemon.url(), &input);
    // The daemon got the token in the body of the call.
    assert_eq!(daemon.body(2)["params"]["arguments"]["token"], token);
    assert_eq!(
        daemon.methods(),
        ["initialize", "notifications/initialized", "tools/call"]
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!stderr.contains(token), "the token is on stderr: {stderr}");
    assert!(!stdout.contains(token), "the token is on stdout: {stdout}");
}

/// The commands of `nazarick-ctl` that the binary `nazarick` must refuse. (`skill` is a
/// command of the two binaries, with two forms: see `tests/skill.rs`.)
const CTL_COMMANDS: [&[&str]; 5] = [
    &["serve"],
    &["list", "--kind", "task"],
    &["purge", "--apply"],
    &["identity", "issue"],
    &["snapshot"],
];

#[test]
fn the_help_lists_the_3_subcommands() {
    let output = start(&["--help"]);
    assert_eq!(output.status.code(), Some(0));
    let help = String::from_utf8_lossy(&output.stdout);
    for command in ["mcp", "cli", "skill"] {
        assert!(
            help.contains(command),
            "no `{command}` in the help:\n{help}"
        );
    }
    for command in [
        "serve", "reload", "list", "purge", "identity", "import", "snapshot",
    ] {
        assert!(
            !help.contains(command),
            "`{command}` is in the help:\n{help}"
        );
    }
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
}

#[test]
fn the_help_of_mcp_has_the_url() {
    let output = start(&["mcp", "--help"]);
    assert_eq!(output.status.code(), Some(0));
    let help = String::from_utf8_lossy(&output.stdout);
    assert!(
        help.contains("--url <URL>"),
        "no `--url` in the help:\n{help}"
    );
}

#[test]
fn version_prints_the_name_of_the_binary() {
    let output = start(&["--version"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("nazarick {}\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn the_bridge_refuses_the_commands_of_nazarick_ctl() {
    for arguments in CTL_COMMANDS {
        let output = start(arguments);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{arguments:?}: {stderr}");
        assert!(
            output.stdout.is_empty(),
            "{arguments:?}: stdout is not empty"
        );
        assert!(
            stderr.starts_with("error: unrecognized subcommand"),
            "{arguments:?}: {stderr}"
        );
    }
}

#[test]
fn nazarick_without_a_subcommand_is_a_usage_error() {
    let output = start(&[]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(output.stdout.is_empty(), "stdout is not empty: {stderr}");
    assert_eq!(
        stderr,
        "error: a command is necessary. Try: nazarick skill, nazarick load-skill <slug> --help, or nazarick mcp --help\n"
    );
}

#[test]
fn the_bridge_reads_no_config() {
    let daemon = Daemon::start(Mode::Json);
    // The path has no file. A command of `nazarick-ctl` would stop with an error on it.
    let config = std::env::temp_dir().join("nazarick-has-no-file-here/config.yaml");
    let input = [
        initialize(),
        initialized(),
        request(2, "tools/list", json!({})),
    ];
    let output = bridge_with(
        &daemon.url(),
        &input,
        &[("NAZARICK_CONFIG", config.to_str().expect("a path in UTF-8"))],
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    assert_eq!(lines(&output, "stdout").len(), 2, "{stderr}");
    assert_eq!(
        daemon.methods(),
        ["initialize", "notifications/initialized", "tools/list"]
    );
    assert!(!config.exists(), "the bridge made a file");
}

#[test]
fn no_environment() {
    let daemon = Daemon::start(Mode::Json);
    let input = [
        initialize(),
        initialized(),
        request(2, "tools/list", json!({})),
    ];
    let output = bridge(&daemon.url(), &input);
    assert_eq!(output.status.code(), Some(0));
    let stdout = lines(&output, "stdout");
    assert_eq!(stdout.len(), 2, "two answers on stdout: {stdout:?}");
}
