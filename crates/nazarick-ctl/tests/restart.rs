//! The tests of `restart` and `status`: the real daemon, and its real replacement.
//!
//! Each test runs the daemon with `Daemon::start`. A restart replaces that process by a new
//! one, with the same 2 listeners. The test calls [`Daemon::take_over`] with the pid of the new
//! process, so that the helper stops it at the end.

mod common;

use std::io::{self, Read, Write};
use std::net::{SocketAddr, SocketAddrV4, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use common::{Daemon, Run, Setup, assert_failed, assert_unavailable, parse_json, seed};
use serde_json::Value;

/// The timeout of a connection of a thread that connects in a loop.
const CONNECT_TIMEOUT: Duration = Duration::from_millis(500);

/// The pause between 2 connections of a thread that connects in a loop.
///
/// The pause is necessary. Each connection stays in the state `TIME_WAIT` of TCP for 30
/// seconds on macOS, and the system has 16384 ephemeral ports. Two loops with no pause use
/// each port in one second. Then each connection of the loopback fails on the machine, in the
/// other tests of this run too.
const CONNECT_PAUSE: Duration = Duration::from_millis(10);

/// The time during which the threads that connect in a loop work after the restart.
const AFTER_RESTART: Duration = Duration::from_millis(300);

/// The smallest number of connections that the 2 threads make during the restart.
const ATTEMPTS_DURING_RESTART: usize = 5;

/// The time that the old daemon gets to end its drain before the test reads a property of
/// the drain.
const DRAIN_PAUSE: Duration = Duration::from_millis(600);

/// Runs `restart --json`. The exit code must be 0. The result is the JSON of stdout. On a
/// failure, the panic shows the log of the daemon.
fn restart_json(daemon: &Daemon, setup: &Setup) -> Value {
    let run = setup.run(&["--json", "restart"]);
    assert_eq!(
        run.code,
        0,
        "the exit code of `restart --json`\n{}\n--- daemon.err ---\n{}",
        run.stderr,
        daemon.err()
    );
    parse_json(&run.stdout)
}

/// Runs `restart --json`. The result is the 2 pids: the old process and the new one.
fn restart(daemon: &Daemon, setup: &Setup) -> (u32, u32) {
    let json = restart_json(daemon, setup);
    let old_pid = json["old_pid"].as_u64().expect("old_pid") as u32;
    let new_pid = json["new_pid"].as_u64().expect("new_pid") as u32;
    (old_pid, new_pid)
}

/// A thread that connects to the port `port` in a loop until `stop` is `true`. The thread
/// counts the refused connections in `refused`, each attempt in `attempts`, and each other
/// error in `other`.
fn connect_in_loop(
    port: u16,
    stop: Arc<AtomicBool>,
    refused: Arc<AtomicUsize>,
    attempts: Arc<AtomicUsize>,
    other: Arc<AtomicUsize>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let address = SocketAddr::V4(SocketAddrV4::new("127.0.0.1".parse().expect("IPv4"), port));
        while !stop.load(Ordering::SeqCst) {
            match TcpStream::connect_timeout(&address, CONNECT_TIMEOUT) {
                Ok(_connection) => {}
                Err(error) if error.kind() == io::ErrorKind::ConnectionRefused => {
                    refused.fetch_add(1, Ordering::SeqCst);
                }
                Err(_) => {
                    other.fetch_add(1, Ordering::SeqCst);
                }
            }
            attempts.fetch_add(1, Ordering::SeqCst);
            thread::sleep(CONNECT_PAUSE);
        }
    })
}

#[test]
fn no_connection_is_refused_during_the_restart() {
    let setup = Setup::new();
    let mut daemon = Daemon::start(&setup);

    let stop = Arc::new(AtomicBool::new(false));
    let refused = Arc::new(AtomicUsize::new(0));
    let attempts = Arc::new(AtomicUsize::new(0));
    let other = Arc::new(AtomicUsize::new(0));
    let threads = [setup.port, setup.web_port].map(|port| {
        connect_in_loop(
            port,
            stop.clone(),
            refused.clone(),
            attempts.clone(),
            other.clone(),
        )
    });

    let before = attempts.load(Ordering::SeqCst);
    // A request in progress keeps the old daemon in its drain. During the drain, the old daemon
    // accepts no connection: the connections of the 2 threads wait in the queue of the
    // listeners.
    let mut held = TcpStream::connect(("127.0.0.1", setup.web_port)).expect("the web port");
    held.write_all(b"GET /api/describe HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n")
        .expect("the start of the request");
    let mut command = setup.cmd(&["--json", "restart"]);
    let restart_thread = thread::spawn(move || command.output().expect("the command restart"));
    thread::sleep(DRAIN_PAUSE);
    held.write_all(b"\r\n").expect("the end of the request");
    let mut held_answer = Vec::new();
    held.read_to_end(&mut held_answer).expect("the answer");
    let output = restart_thread.join().expect("the thread of the command");
    let during = attempts.load(Ordering::SeqCst) - before;
    assert!(
        held_answer.starts_with(b"HTTP/1.1 200"),
        "the old daemon answers the request in progress:\n{}",
        String::from_utf8_lossy(&held_answer)
    );
    let run = Run {
        code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8(output.stdout).expect("the stdout is UTF-8"),
        stderr: String::from_utf8(output.stderr).expect("the stderr is UTF-8"),
    };
    assert_eq!(
        run.code,
        0,
        "{}\n--- daemon.err ---\n{}",
        run.stderr,
        daemon.err()
    );
    let answer = parse_json(&run.stdout);
    let new_pid = answer["new_pid"].as_u64().expect("new_pid") as u32;
    daemon.take_over(new_pid);
    // The threads connect to the new daemon too.
    thread::sleep(AFTER_RESTART);
    stop.store(true, Ordering::SeqCst);
    for thread in threads {
        thread.join().expect("the thread of the connections");
    }

    assert_eq!(
        refused.load(Ordering::SeqCst),
        0,
        "a connection was refused"
    );
    assert_eq!(
        other.load(Ordering::SeqCst),
        0,
        "a connection failed for another cause: the test shows nothing then"
    );
    assert!(
        during >= ATTEMPTS_DURING_RESTART,
        "the threads made {during} connections during the restart: too few to show the result"
    );
    daemon.stop();
}

#[test]
fn the_new_daemon_serves_the_same_database() {
    let setup = Setup::new();
    let items = seed(&setup);
    let mut daemon = Daemon::start(&setup);

    let (_old_pid, new_pid) = restart(&daemon, &setup);
    daemon.take_over(new_pid);

    let run = setup.run(&["list", "--kind", "task"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("First task"), "{}", run.stdout);
    assert!(run.stdout.contains("Second task"), "{}", run.stdout);
    let run = setup.run(&["show", &items.ticket.to_string()]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(
        run.stdout.contains("The body of the ticket."),
        "{}",
        run.stdout
    );
    daemon.stop();
}

#[test]
fn restart_gives_the_two_pids_in_the_text_form() {
    let setup = Setup::new();
    let mut daemon = Daemon::start(&setup);

    let run = setup.run(&["restart"]);
    assert_eq!(
        run.code,
        0,
        "{}\n--- daemon.err ---\n{}",
        run.stderr,
        daemon.err()
    );
    let old_pid = daemon.pid();
    let text = run.stdout.trim_end();
    let new_pid = text
        .rsplit_once(' ')
        .expect("the text ends with the new pid")
        .1
        .parse::<u32>()
        .expect("the new pid");
    assert_eq!(
        text,
        format!("restarted: pid {old_pid} is now pid {new_pid}")
    );
    assert_ne!(old_pid, new_pid);
    daemon.take_over(new_pid);
    daemon.stop();
}

#[test]
fn the_old_process_exits_and_the_new_one_serves() {
    let setup = Setup::new();
    let mut daemon = Daemon::start(&setup);

    let (old_pid, new_pid) = restart(&daemon, &setup);
    assert_eq!(old_pid, daemon.pid());
    daemon.take_over(new_pid);

    let status = daemon.wait_exit();
    assert!(
        status.success(),
        "the exit status of the old daemon: {status}"
    );
    assert_eq!(status.code(), Some(0));

    let status = setup.json(&["status"]);
    assert_eq!(status["pid"], new_pid, "{status}");
    assert_eq!(status["restart"]["state"], "idle", "{status}");
    assert!(status["restart"].get("error").is_none(), "{status}");
    daemon.stop();
}

#[test]
fn the_admin_token_does_not_change() {
    let setup = Setup::new();
    let mut daemon = Daemon::start(&setup);
    let before = setup.admin_token();

    let (_old_pid, new_pid) = restart(&daemon, &setup);
    daemon.take_over(new_pid);
    daemon.wait_exit();

    assert_eq!(setup.admin_token(), before);
    // The command reads the token again at each run: the new daemon accepts it.
    let run = setup.run(&["list", "--kind", "task"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    daemon.stop();
}

#[test]
fn the_store_is_closed_before_the_new_process_opens_it() {
    let setup = Setup::new();
    let mut daemon = Daemon::start(&setup);

    let (_old_pid, new_pid) = restart(&daemon, &setup);
    daemon.take_over(new_pid);
    daemon.wait_exit();

    let err = daemon.err();
    let closed = err
        .rfind("closes the database")
        .expect("the old daemon closes its database");
    let after = &err[closed..];
    assert!(
        after.contains("opens the database"),
        "the new process opens the database after the close:\n{after}"
    );
    assert!(
        after.contains(&format!("hands over to pid {new_pid}")),
        "the old daemon logs the handover:\n{after}"
    );
    daemon.stop();
}

#[test]
fn a_restart_with_a_bad_config_file_gives_the_error_of_the_config() {
    // The command `restart` reads the config file: it gives the error before it calls the
    // daemon. The daemon does not change.
    let setup = Setup::new();
    let mut daemon = Daemon::start(&setup);
    let good = std::fs::read_to_string(&setup.config_path).expect("the config file of the test");

    std::fs::write(&setup.config_path, "server: [not closed\n").expect("a bad config file");
    let run = setup.run(&["restart"]);
    assert_failed(&run, &["restart"]);
    assert!(run.stdout.is_empty(), "{}", run.stdout);
    assert!(
        run.stderr.contains("the file is not valid YAML"),
        "the error is the error of the config:\n{}",
        run.stderr
    );
    assert!(daemon.is_alive(), "the daemon does not change");

    std::fs::write(&setup.config_path, good).expect("the good config file");
    daemon.stop();
}

#[test]
fn the_old_daemon_serves_again_when_the_new_process_does_not_start() {
    let setup = Setup::new();
    let mut daemon = Daemon::start(&setup);
    let good = std::fs::read_to_string(&setup.config_path).expect("the config file of the test");
    let old_pid = daemon.pid();

    // The daemon opens its log file when it starts. A directory at the path of the file stops
    // the new process. The command `restart` does not open that file: it calls the daemon that
    // runs. The old daemon keeps its file open under its old descriptor.
    let log = setup.data_dir.join("nazarick.log");
    let moved = setup.dir.path().join("old-nazarick.log");
    std::fs::rename(&log, &moved).expect("the log file moves");
    std::fs::create_dir(&log).expect("a directory at the path of the log file");
    let run = setup.run(&["restart"]);
    let _ = std::fs::remove_dir(&log);
    assert_failed(&run, &["restart"]);
    assert!(run.stdout.is_empty(), "{}", run.stdout);
    assert!(
        run.stderr.contains("did not start"),
        "the error says that the new process did not start:\n{}",
        run.stderr
    );
    assert!(daemon.is_alive(), "the old daemon continues to serve");

    let status = setup.json(&["status"]);
    assert_eq!(status["pid"], old_pid, "{status}");
    assert_eq!(status["restart"]["state"], "failed", "{status}");
    assert!(
        status["restart"]["error"]
            .as_str()
            .is_some_and(|error| error.contains("did not start")),
        "{status}"
    );
    let run = setup.run(&["list", "--kind", "task"]);
    assert_eq!(run.code, 0, "the old daemon serves:\n{}", run.stderr);

    // With the good file, the restart succeeds.
    std::fs::write(&setup.config_path, good).expect("the good config file");
    let (old, new_pid) = restart(&daemon, &setup);
    assert_eq!(old, old_pid);
    daemon.take_over(new_pid);
    daemon.stop();
}

#[test]
fn the_old_daemon_exits_when_the_new_process_fails_after_go() {
    let setup = Setup::new();
    let mut daemon = Daemon::start(&setup);
    let database = setup.data_dir.join("nazarick.db");
    let mode = std::fs::metadata(&database)
        .expect("the database file")
        .permissions()
        .mode();

    // The old daemon has its store open. The new process cannot open the file.
    std::fs::set_permissions(&database, std::fs::Permissions::from_mode(0o000))
        .expect("the mode of the database file");
    let run = setup.run(&["restart"]);
    let _ = std::fs::set_permissions(&database, std::fs::Permissions::from_mode(mode));
    assert_failed(&run, &["restart"]);
    assert!(
        run.stderr.contains("no daemon answers"),
        "the command says that no daemon answers:\n{}",
        run.stderr
    );
    assert!(
        run.stderr.contains("Read the log of the daemon"),
        "the command names the log:\n{}",
        run.stderr
    );

    let status = daemon.wait_exit();
    assert_eq!(
        status.code(),
        Some(1),
        "the old daemon exits with 1: {status}"
    );
    assert!(
        daemon.err().contains("did not take over"),
        "the log has the failure:\n{}",
        daemon.err()
    );
    // On macOS, a listener that closed can still complete a connection for some milliseconds.
    let limit = std::time::Instant::now() + Duration::from_secs(5);
    while !common::refused(setup.port) && std::time::Instant::now() < limit {
        thread::sleep(Duration::from_millis(20));
    }
    assert!(common::refused(setup.port), "no daemon listens on the port");
    daemon.stop();
}

#[test]
fn a_request_in_progress_ends_before_the_old_process_exits() {
    let setup = Setup::new();
    let mut daemon = Daemon::start(&setup);
    let mut stream = TcpStream::connect(("127.0.0.1", setup.web_port)).expect("the web port");
    // The request has no last line: it is in progress for the daemon.
    stream
        .write_all(b"GET /api/describe HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n")
        .expect("the start of the request");

    // The command `restart` runs in a thread: it waits until the new daemon serves, and the
    // new daemon serves after the request in progress.
    let mut command = setup.cmd(&["--json", "restart"]);
    let (sent, received) = mpsc::channel();
    let thread = thread::spawn(move || {
        let output = command.output().expect("the command restart");
        let _ = sent.send((
            output.status.code(),
            String::from_utf8(output.stdout).expect("the stdout is UTF-8"),
        ));
    });

    // The old daemon waits for the request in progress. It did not stop.
    thread::sleep(DRAIN_PAUSE);
    assert!(
        daemon.is_alive(),
        "the old daemon waits for the request in progress"
    );

    // The end of the request: the old daemon answers, then it stops.
    stream.write_all(b"\r\n").expect("the end of the request");
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).expect("the answer");
    let answer = String::from_utf8(answer).expect("the answer is UTF-8");
    assert!(
        answer.starts_with("HTTP/1.1 200"),
        "the old daemon answers the request:\n{answer}"
    );
    thread.join().expect("the thread of the command");
    let (code, stdout) = received
        .recv_timeout(Duration::from_secs(1))
        .expect("the answer of the command");
    assert_eq!(code, Some(0));
    let new_pid = parse_json(&stdout)["new_pid"].as_u64().expect("new_pid") as u32;
    daemon.take_over(new_pid);
    let status = daemon.wait_exit();
    assert!(
        status.success(),
        "the exit status of the old daemon: {status}"
    );
    daemon.stop();
}

#[test]
fn status_gives_the_pid_of_the_daemon_that_runs() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);
    let pid = daemon.pid();

    let json = setup.json(&["status"]);
    assert_eq!(
        json,
        serde_json::json!({ "pid": pid, "restart": { "state": "idle" } })
    );
    let run = setup.run(&["status"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, format!("pid {pid}, restart idle\n"));
    daemon.stop();
}

#[test]
fn restart_and_status_with_no_daemon_give_unavailable() {
    let setup = Setup::new();
    let run = setup.run(&["restart"]);
    assert_unavailable(&run, &["restart"], &setup.address());
    let run = setup.run(&["status"]);
    assert_unavailable(&run, &["status"], &setup.address());
}

/// The config file of the test with the keys `keys` at the end. The ports are those of the
/// setup. The form is the form of `tests/reload.rs`.
fn write_config(setup: &Setup, keys: &str) {
    let config = format!(
        "data_dir: '{}'\nserver:\n  port: {}\n  web_port: {}\nlog:\n  file: true\n  \
         level: 'info'\n{keys}",
        setup.data_dir.display(),
        setup.port,
        setup.web_port,
    );
    std::fs::write(&setup.config_path, config).expect("the config file is written");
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

/// Restarts the daemon of the test. The result is the pid of the new daemon: it is the daemon
/// of the test from then on.
fn restarted(setup: &Setup) -> (Daemon, u32) {
    let mut daemon = Daemon::start(setup);
    let (_old_pid, new_pid) = restart(&daemon, setup);
    daemon.take_over(new_pid);
    daemon.wait_exit();
    (daemon, new_pid)
}

#[test]
fn the_new_daemon_reloads_its_config() {
    let setup = Setup::new();
    let (daemon, new_pid) = restarted(&setup);

    // The file gets a project. The new daemon has the path of the file: it reads it again.
    write_config(&setup, "projects:\n  demo:\n    trunk: main\n");
    let report = setup.json(&["reload"]);
    assert_eq!(
        report["path"],
        setup.config_path.display().to_string(),
        "{report}"
    );
    assert!(
        keys(&report, "changed")
            .iter()
            .any(|key| key.starts_with("projects.demo")),
        "the reload applied the project: {report}"
    );
    assert_eq!(report["restart"], serde_json::json!([]), "{report}");
    assert_eq!(setup.json(&["status"])["pid"], new_pid, "the new daemon");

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
    daemon.stop();
}

#[test]
fn the_new_daemon_changes_the_level_of_its_log_at_a_reload() {
    let setup = Setup::new();
    let (daemon, new_pid) = restarted(&setup);

    // The level of the log changes with the handle of the log of the process. The new daemon
    // has its own handle: without it, the report puts `log.level` in the list `restart`.
    write_config(&setup, "");
    let good = std::fs::read_to_string(&setup.config_path).expect("the config file of the test");
    std::fs::write(
        &setup.config_path,
        good.replace("level: 'info'", "level: 'debug'"),
    )
    .expect("the config file with the level debug");
    let report = setup.json(&["reload"]);
    assert!(
        keys(&report, "changed").contains(&"log.level"),
        "the reload applied the level: {report}"
    );
    assert_eq!(report["restart"], serde_json::json!([]), "{report}");
    assert_eq!(setup.json(&["status"])["pid"], new_pid, "the new daemon");
    daemon.stop();
}
