//! The integration tests of the CLI with the real daemon.

mod common;

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use common::{
    Daemon, Run, Seed, Setup, assert_daemon_files, assert_failed, assert_unavailable,
    assert_unavailable_json, id, parse_json, seed,
};
use serde_json::Value;

/// The limit of the wait for the lines of the REST calls in the log of the daemon.
const LOG_LIMIT: Duration = Duration::from_secs(2);

/// The pause between two reads of the log.
const LOG_PAUSE: Duration = Duration::from_millis(20);

/// The number of characters of a token: 32 bytes in base64url.
const TOKEN_CHARS: usize = 43;

/// The number of the checks after the commands. Each one makes at least one call of the
/// REST API.
const REMOTE_CHECKS: usize = 8;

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

/// The token in the JSON answer `json`.
fn token_of(json: &Value) -> String {
    json["token"]
        .as_str()
        .unwrap_or_else(|| panic!("the answer has a token: {json}"))
        .to_string()
}

/// The arguments `args` as `&str`.
fn texts(args: &[String]) -> Vec<&str> {
    args.iter().map(String::as_str).collect()
}

/// The arguments `args` as `String`.
fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|argument| argument.to_string()).collect()
}

/// The arguments `args` with `--json` at the end, as `String`.
fn json_command(args: &[&str]) -> Vec<String> {
    let mut args = strings(args);
    args.push("--json".to_string());
    args
}

/// The commands that the daemon must answer, each with `--json` at the end. `<first>` and `<second>` are the ids of the items of `seed`.
fn commands(seed: &Seed) -> Vec<Vec<String>> {
    let first = id(seed.first);
    let second = id(seed.second);
    [
        json_command(&["describe"]),
        json_command(&["identity", "whoami"]),
        json_command(&["gates"]),
        json_command(&["list", "--kind", "task"]),
        json_command(&["show", &first]),
        json_command(&["show", &first, "--format", "blocks"]),
        json_command(&["show", &first, "--format", "blocks", "--history"]),
        json_command(&["show", &first, "--format", "markdown", "--history"]),
        json_command(&["graph", &second, "--depth", "2"]),
        json_command(&["history"]),
    ]
    .to_vec()
}

/// The JSON answers of the commands `commands`, in their order. Each command ends with
/// `--json`, so the function does what [`Setup::json`] does, without a second `--json`: the
/// exit code must be 0, and the result is the JSON of stdout.
fn values(setup: &Setup, commands: &[Vec<String>]) -> Vec<Value> {
    commands
        .iter()
        .map(|command| {
            let args = texts(command);
            let run = setup.run(&args);
            assert_code_0(&run, &args);
            parse_json(&run.stdout)
        })
        .collect()
}

/// The content of the log of the daemon, `<data_dir>/nazarick.log`.
fn read_log(setup: &Setup) -> String {
    read_file(&setup.data_dir.join("nazarick.log"))
}

/// The content of the file `path`.
fn read_file(path: &Path) -> String {
    fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("the file {} is not read: {error}", path.display()))
}

/// The number of calls of the REST API in the log `log`: each one writes a line that ends
/// with ` rest`.
fn rest_lines(log: &str) -> usize {
    log.lines().filter(|line| line.contains(" rest")).count()
}

/// Waits until the log of the daemon has at least `at_least` lines of calls of the REST API,
/// then gives the log.
fn wait_for_rest_lines(setup: &Setup, at_least: usize) -> String {
    let limit = Instant::now() + LOG_LIMIT;
    loop {
        let log = read_log(setup);
        let count = rest_lines(&log);
        if count >= at_least {
            return log;
        }
        if Instant::now() >= limit {
            panic!(
                "the log has {count} lines of calls of the REST API, not {at_least}, after {LOG_LIMIT:?}:\n{log}"
            );
        }
        std::thread::sleep(LOG_PAUSE);
    }
}

/// Asserts that `run` is the answer of a command that succeeds: the exit code is 0.
fn assert_code_0(run: &Run, args: &[&str]) {
    assert_eq!(run.code, 0, "the exit code of {args:?}\n{}", run.stderr);
}

/// Asserts that the text of `gates --state ..` is one line, and that the line is the gate
/// `label`.
fn assert_one_gate(run: &Run, args: &[&str], label: &str) {
    assert_code_0(run, args);
    let lines = run.lines();
    assert_eq!(lines.len(), 1, "the text of {args:?}:\n{}", run.stdout);
    assert!(
        lines[0].contains(&format!("label={label}")),
        "the text of {args:?}:\n{}",
        run.stdout
    );
}

#[test]
fn the_daemon_answers_each_command() {
    let setup = Setup::new();
    let seed = seed(&setup);

    // The daemon.
    let daemon = Daemon::start(&setup);
    let admin = setup.admin_token();
    assert_eq!(admin.len(), TOKEN_CHARS, "the admin token");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let path = setup.data_dir.join("admin.token");
        let mode = fs::metadata(&path)
            .expect("the file of the admin token")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "the mode of {}", path.display());
    }

    // Each command gives the exit code 0 and JSON.
    let agent1 = token_of(&setup.json(&texts(&issue("agent1", "feature", Some("g1")))));
    assert_eq!(agent1.len(), TOKEN_CHARS, "the token of agent1");
    let commands = commands(&seed);
    let answers = values(&setup, &commands);
    assert_eq!(answers.len(), commands.len());
    for (command, answer) in commands.iter().zip(&answers) {
        assert!(answer.is_object(), "the answer of {command:?}: {answer}");
    }
    let log = wait_for_rest_lines(&setup, commands.len() + 1);
    assert!(log.contains("method=\"list_items\""), "the log:\n{log}");

    // The other checks.
    let json = setup.json(&texts(&issue("agent2", "main", None)));
    let agent2 = token_of(&json);
    assert_eq!(agent2.len(), TOKEN_CHARS, "the token of agent2");
    assert_eq!(json["identity"]["branch"], "main", "{json}");

    let run = setup.run(&["identity", "release", "agent2"]);
    assert_code_0(&run, &["identity", "release", "agent2"]);
    assert_eq!(run.lines(), vec!["released 1 identities"], "{}", run.stdout);

    let run = setup.run(&["release", "g1"]);
    assert_code_0(&run, &["release", "g1"]);
    let lines = run.lines();
    assert_eq!(lines.len(), 2, "the text of `release g1`:\n{}", run.stdout);
    assert!(
        lines
            .iter()
            .any(|line| line.contains("label=g1") && line.contains("state=released")),
        "the text of `release g1`:\n{}",
        run.stdout
    );
    assert!(
        lines.contains(&"blocks changed=0"),
        "the text of `release g1`:\n{}",
        run.stdout
    );

    let agent3 = token_of(&setup.json(&texts(&issue("agent3", "feature", Some("g2")))));
    assert_eq!(agent3.len(), TOKEN_CHARS, "the token of agent3");

    // `rename-gate` prints the new label of the gate, and nothing else.
    let run = setup.run(&["rename-gate", "g2", "g3"]);
    assert_code_0(&run, &["rename-gate", "g2", "g3"]);
    assert_eq!(run.lines(), vec!["g3"], "{}", run.stdout);

    let run = setup.run(&["discard", "g3"]);
    assert_code_0(&run, &["discard", "g3"]);
    assert_eq!(
        run.lines(),
        vec!["dry run: 0 blocks would be deleted"],
        "{}",
        run.stdout
    );

    let run = setup.run(&["gates", "--state", "released"]);
    assert_one_gate(&run, &["gates", "--state", "released"], "g1");
    let run = setup.run(&["gates", "--state", "open"]);
    assert_one_gate(&run, &["gates", "--state", "open"], "g3");

    // No secret in the files of the daemon.
    wait_for_rest_lines(&setup, rest_lines(&log) + REMOTE_CHECKS);
    let files = [
        ("nazarick.log", read_log(&setup)),
        (
            "daemon.out",
            read_file(&setup.dir.path().join("daemon.out")),
        ),
        (
            "daemon.err",
            read_file(&setup.dir.path().join("daemon.err")),
        ),
    ];
    for (name, token) in [
        ("admin", &admin),
        ("agent1", &agent1),
        ("agent2", &agent2),
        ("agent3", &agent3),
    ] {
        for (file, text) in &files {
            assert!(
                !text.contains(token.as_str()),
                "the file {file} has the token of {name}"
            );
        }
    }

    daemon.stop();
    assert_daemon_files(&setup);
}

#[test]
fn a_second_serve_exits_with_code_1() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);
    let before = setup.admin_token();

    let run = setup.run(&["serve"]);
    assert_failed(&run, &["serve"]);
    assert!(
        run.stderr.contains(&format!(
            "nazarick-ctl serve already runs on 127.0.0.1:{}",
            setup.port
        )),
        "the text of the second `serve`:\n{}",
        run.stderr
    );
    assert!(run.stdout.is_empty(), "{}", run.stdout);

    assert!(
        setup.admin_token() == before,
        "the second `serve` changed the admin token of the daemon that runs"
    );

    daemon.stop();
    assert_daemon_files(&setup);
}

#[test]
fn after_the_daemon_stops_a_command_fails_with_unavailable() {
    let setup = Setup::new();
    seed(&setup);

    let daemon = Daemon::start(&setup);
    let json = setup.json(&["list", "--kind", "task"]);
    assert_eq!(json["items"].as_array().map(Vec::len), Some(2), "{json}");
    wait_for_rest_lines(&setup, 1);

    daemon.stop();

    // The file of the admin token stays, and no daemon answers: the command fails.
    let token = setup.data_dir.join("admin.token");
    assert!(token.is_file(), "{} stays", token.display());
    let run = setup.run(&["list", "--kind", "task"]);
    assert_unavailable(&run, &["list", "--kind", "task"], &setup.address());
    let run = setup.run(&["list", "--kind", "task", "--json"]);
    assert_unavailable_json(
        &run,
        &["list", "--kind", "task", "--json"],
        &setup.address(),
    );
    assert_daemon_files(&setup);
}
