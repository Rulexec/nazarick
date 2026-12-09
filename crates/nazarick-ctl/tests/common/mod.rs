//! The helpers of the integration tests of the CLI: each test runs the real binary, and the
//! tests of the commands run the real daemon `nazarick-ctl serve` too ([`Daemon`]).
//!
//! Each test has its own [`Setup`]: a temporary directory with the config file of the test.
//! The binary and the daemon always run with `NAZARICK_CONFIG`, in that directory, so they
//! never read or write the files of the user.

#![allow(dead_code)]

use std::io;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use assert_cmd::cargo::cargo_bin;
use nazarick_app::caller::Caller;
use nazarick_app::clock::SystemClock;
use nazarick_app::dto::{CreateItemRequest, ItemFull, Operation, UpdateItemRequest};
use nazarick_app::use_cases::UseCases;
use nazarick_core::config::Config;
use nazarick_core::model::{Kind, RelationType};
use serde_json::Value;

/// A temporary directory with the config file of one test.
pub struct Setup {
    pub dir: tempfile::TempDir,
    pub config_path: PathBuf,
    pub data_dir: PathBuf,
    pub port: u16,
    pub web_port: u16,
}

/// The answer of one run of the binary.
pub struct Run {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// The ids of the items that [`seed`] makes.
pub struct Seed {
    pub first: i64,
    pub second: i64,
    pub ticket: i64,
}

/// The time limit of the probe of a port. On the loopback interface, a refused connection is
/// immediate.
const PROBE_TIMEOUT: Duration = Duration::from_millis(100);

/// The pause between two probes of a port.
const PROBE_PAUSE: Duration = Duration::from_millis(1);

/// The number of probes of one port. A port that is not refused after them is in use by
/// another program.
const PROBES: usize = 50;

/// Two ports that are free, and that differ.
///
/// The system gives each port to a listener on port 0, in its range of ephemeral ports; the
/// listener closes at once (see [`free_port`]). So the ports are not the default ports 7411
/// and 7412 of the daemon.
fn free_ports() -> (u16, u16) {
    let port = free_port();
    let mut web_port = free_port();
    while web_port == port {
        web_port = free_port();
    }
    (port, web_port)
}

/// A port that is free: a connection to it is refused.
///
/// The port is the port of a listener on `127.0.0.1` and port 0. The listener closes at
/// once. Then a connection to the port must be refused.
///
/// The probe is necessary: the binary probes the port of the daemon before it reads the
/// admin token (`client.rs`), and a connection that someone accepts makes the command
/// read the token. On macOS, the listener that closed is not gone at once: for some
/// milliseconds, it can still complete a connection, or it can ignore the connection
/// (then the command fails with a timeout). So the function
/// probes the port until the connection is refused. When the port is not refused after
/// [`PROBES`] probes, another program listens on it: the function takes another port.
fn free_port() -> u16 {
    loop {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port of the system");
        let port = listener
            .local_addr()
            .expect("the address of the listener")
            .port();
        drop(listener);
        if refused(port) {
            return port;
        }
    }
}

/// Probes `port`: `true` when a connection to it is refused. While the connection is
/// accepted or is not answered, the function pauses, then it probes the port again.
pub fn refused(port: u16) -> bool {
    let address = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port));
    for _ in 0..PROBES {
        match TcpStream::connect_timeout(&address, PROBE_TIMEOUT) {
            Err(error) if error.kind() == io::ErrorKind::ConnectionRefused => return true,
            _ => std::thread::sleep(PROBE_PAUSE),
        }
    }
    false
}

impl Setup {
    /// Makes a temporary directory with the config file `<dir>/config.yaml`: the data
    /// directory is `<dir>/data`, and the ports are free.
    pub fn new() -> Setup {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let (port, web_port) = free_ports();
        let data_dir = dir.path().join("data");
        let config_path = dir.path().join("config.yaml");
        let config = format!(
            "data_dir: '{}'\nserver:\n  port: {port}\n  web_port: {web_port}\nlog:\n  file: true\n  level: 'info'\n",
            data_dir.display()
        );
        std::fs::write(&config_path, config).expect("the config file is written");
        Setup {
            dir,
            config_path,
            data_dir,
            port,
            web_port,
        }
    }

    /// The command of the binary with the arguments `args`: the environment has
    /// `NAZARICK_CONFIG` and `USER=tester`, and the current directory is the temporary
    /// directory.
    pub fn cmd(&self, args: &[&str]) -> Command {
        let mut command = Command::new(cargo_bin("nazarick-ctl"));
        command
            .args(args)
            .env("NAZARICK_CONFIG", &self.config_path)
            .env("USER", "tester")
            .current_dir(self.dir.path());
        command
    }

    /// Runs the binary with the arguments `args` and reads its answer.
    pub fn run(&self, args: &[&str]) -> Run {
        let output = self.cmd(args).output().expect("the binary runs");
        Run::from_output(&output)
    }

    /// Runs the binary with the arguments `args` and `--json`. The exit code must be 0. The
    /// result is the JSON of stdout.
    pub fn json(&self, args: &[&str]) -> Value {
        let run = self.run(&with_json(args));
        assert_eq!(
            run.code, 0,
            "the exit code of {args:?} --json\n{}",
            run.stderr
        );
        parse_json(&run.stdout)
    }

    /// The config of the test, as the binary reads it.
    pub fn config(&self) -> Config {
        Config::load(&self.config_path).expect("the config file of the test is valid")
    }

    /// The address of the daemon of the test: `127.0.0.1:<port>`.
    pub fn address(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }

    /// The names of the entries of the temporary directory, in the alphabetical order.
    pub fn entries(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.dir.path())
            .expect("the temporary directory")
            .map(|entry| {
                entry
                    .expect("an entry of the temporary directory")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    /// Asserts that the temporary directory has the config file, the data directory when the
    /// binary made it, and nothing else: the binary made no file in its current directory.
    pub fn assert_no_file_here(&self) {
        let names = self.entries();
        assert!(
            names
                .iter()
                .all(|name| name == "config.yaml" || name == "data"),
            "the binary made a file in its current directory: {names:?}"
        );
        assert!(names.contains(&"config.yaml".to_string()), "{names:?}");
    }

    /// The admin token of the daemon of the test: the content of `<data_dir>/admin.token`,
    /// without white space at the ends.
    pub fn admin_token(&self) -> String {
        self.try_admin_token()
            .expect("the daemon wrote the file of the admin token")
    }

    /// The content of the file of the admin token, when the daemon wrote it.
    fn try_admin_token(&self) -> io::Result<String> {
        let token = std::fs::read_to_string(self.data_dir.join(ADMIN_TOKEN_FILE))?;
        Ok(token.trim().to_string())
    }
}

/// The name of the file of the admin token, in the data directory.
const ADMIN_TOKEN_FILE: &str = "admin.token";

/// The number of characters of a token: 32 bytes in base64url.
const TOKEN_CHARS: usize = 43;

/// The limit of the wait for the daemon: its port that serves and its admin token, then its
/// port that closes.
const DAEMON_LIMIT: Duration = Duration::from_secs(10);

/// The pause between two probes of the daemon.
const DAEMON_PAUSE: Duration = Duration::from_millis(20);

/// The daemon `nazarick-ctl serve` of a test. A test stops it with [`Daemon::stop`]. When the
/// test ends in another way, the daemon is killed.
///
/// After a restart ([`Daemon::take_over`]), the daemon is the new process of the restart: it is
/// not a child of the test. The helper stops that process with the command `kill`.
pub struct Daemon {
    child: Child,
    port: u16,
    out_path: PathBuf,
    err_path: PathBuf,
    exited: bool,
    /// The pid of the process that the test started.
    pid: u32,
    /// The pid of the new process of a restart, when the test called [`Daemon::take_over`].
    successor: Option<u32>,
}

impl Daemon {
    /// Starts the daemon of `setup`, then waits until it serves: it answers on its port,
    /// and its admin token is in the data directory. A start after a stop waits for the
    /// port too: the file of the token of the first run is still there, so the token is not
    /// the sign that the daemon serves. The daemon writes the token after the bind, so the
    /// start returns only when the daemon answers and the token is in the data directory.
    ///
    /// The standard output and the standard error of the daemon go to the files
    /// `<dir>/daemon.out` and `<dir>/daemon.err` of the temporary directory.
    pub fn start(setup: &Setup) -> Daemon {
        let out_path = setup.dir.path().join("daemon.out");
        let err_path = setup.dir.path().join("daemon.err");
        let out = std::fs::File::create(&out_path).expect("the file daemon.out is made");
        let err = std::fs::File::create(&err_path).expect("the file daemon.err is made");
        let mut command = setup.cmd(&["serve"]);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::from(out))
            .stderr(Stdio::from(err));
        let child = command.spawn().expect("the daemon starts");
        // The daemon runs from here: `Drop` kills it on each exit path of the test.
        let daemon = Daemon {
            pid: child.id(),
            successor: None,
            child,
            port: setup.port,
            out_path,
            err_path,
            exited: false,
        };
        let limit = Instant::now() + DAEMON_LIMIT;
        loop {
            let serves = !refused(setup.port)
                && matches!(setup.try_admin_token(), Ok(token) if token.len() == TOKEN_CHARS);
            if serves {
                return daemon;
            }
            if Instant::now() >= limit {
                let err = std::fs::read_to_string(&daemon.err_path).unwrap_or_default();
                let out = std::fs::read_to_string(&daemon.out_path).unwrap_or_default();
                panic!(
                    "the daemon does not serve on port {} in {DAEMON_LIMIT:?}\n--- daemon.err ---\n{err}\n--- daemon.out ---\n{out}",
                    setup.port
                );
            }
            std::thread::sleep(DAEMON_PAUSE);
        }
    }

    /// The pid of the process that the test started.
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// The content of the file `daemon.err`: the standard error of the daemon, thus its log.
    pub fn err(&self) -> String {
        std::fs::read_to_string(&self.err_path).expect("the file daemon.err")
    }

    /// Waits for the end of the process that the test started. The result is its exit status.
    /// The wait is at most [`DAEMON_LIMIT`].
    pub fn wait_exit(&mut self) -> std::process::ExitStatus {
        let limit = Instant::now() + DAEMON_LIMIT;
        loop {
            match self.child.try_wait().expect("the status of the daemon") {
                Some(status) => {
                    self.exited = true;
                    return status;
                }
                None if Instant::now() >= limit => {
                    panic!(
                        "the daemon does not stop in {DAEMON_LIMIT:?}\n--- daemon.err ---\n{}",
                        self.err()
                    );
                }
                None => std::thread::sleep(DAEMON_PAUSE),
            }
        }
    }

    /// Says that a restart replaced the process of the test by the process `successor`. The
    /// helper stops that process at the end of the test.
    pub fn take_over(&mut self, successor: u32) {
        self.successor = Some(successor);
    }

    /// Stops the daemon, then waits until its port refuses a connection: from then on, a
    /// command of the CLI gives `unavailable`. The new process of a restart stops first.
    pub fn stop(mut self) {
        self.stop_successor();
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.exited = true;
        self.wait_for_closed_port();
    }

    /// `true` when the process that the test started did not stop yet.
    pub fn is_alive(&mut self) -> bool {
        self.child
            .try_wait()
            .expect("the status of the daemon")
            .is_none()
    }

    /// Stops the new process of a restart, then waits until the port of the daemon refuses a
    /// connection.
    fn stop_successor(&mut self) {
        if let Some(successor) = self.successor.take() {
            let _ = Command::new("kill")
                .args(["-9", &successor.to_string()])
                .output();
            self.wait_for_closed_port();
        }
    }

    /// Waits until the port of the daemon refuses a connection: from then on, no process of
    /// the daemon listens on it.
    fn wait_for_closed_port(&self) {
        let limit = Instant::now() + DAEMON_LIMIT;
        while !refused(self.port) {
            if Instant::now() >= limit {
                panic!(
                    "the port {} of the daemon still accepts a connection {DAEMON_LIMIT:?} after its end\n--- daemon.err ---\n{}",
                    self.port,
                    self.err()
                );
            }
            std::thread::sleep(DAEMON_PAUSE);
        }
    }
}

impl Drop for Daemon {
    /// Kills the daemon when the test did not stop it.
    fn drop(&mut self) {
        if !self.exited {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        self.stop_successor();
    }
}

impl Run {
    /// The answer of a process that ended.
    pub fn from_output(output: &Output) -> Run {
        Run {
            code: output.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        }
    }

    /// The lines of stdout, without the empty lines at the ends.
    pub fn lines(&self) -> Vec<&str> {
        self.stdout.lines().collect()
    }
}

/// The arguments `args` with `--json` at the end.
pub fn with_json<'a>(args: &[&'a str]) -> Vec<&'a str> {
    let mut args = args.to_vec();
    args.push("--json");
    args
}

/// Parses the JSON text `text`.
pub fn parse_json(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|error| panic!("the text is not JSON: {error}"))
}

/// The keys of the JSON object `value`, in the order of the text.
pub fn keys(value: &Value) -> Vec<&str> {
    value
        .as_object()
        .unwrap_or_else(|| panic!("the value is not an object: {value}"))
        .keys()
        .map(String::as_str)
        .collect()
}

/// Asserts that the temporary directory has the config file, the two files of the output of
/// the daemon, the data directory, and nothing else.
pub fn assert_daemon_files(setup: &Setup) {
    let expected: Vec<String> = ["config.yaml", "daemon.err", "daemon.out", "data"]
        .iter()
        .map(|entry| entry.to_string())
        .collect();
    assert_eq!(setup.entries(), expected);
}

/// The message of the `unavailable` error: no daemon runs on `address`.
pub fn unavailable_message(address: &str) -> String {
    format!("nazarick-ctl serve does not run on {address}. Start it with: nazarick-ctl serve")
}

/// Asserts that `run` is the answer of the command `args` when the daemon does not run on
/// `address`: the exit code is 1, stderr is the text form of the error, and stdout is empty.
pub fn assert_unavailable(run: &Run, args: &[&str], address: &str) {
    assert_failed(run, args);
    assert!(
        run.stdout.is_empty(),
        "the stdout of {args:?}: {}",
        run.stdout
    );
    assert_eq!(
        run.stderr,
        format!("error: {}\n", unavailable_message(address)),
        "the stderr of {args:?}"
    );
}

/// Asserts that `run` is the answer of the command `args` with `--json` when the daemon does
/// not run on `address`: the exit code is 1, stdout is empty, and stderr is the JSON error
/// form of the code `unavailable`. The result is the object under `error`.
pub fn assert_unavailable_json(run: &Run, args: &[&str], address: &str) -> Value {
    assert_failed(run, args);
    assert!(
        run.stdout.is_empty(),
        "the stdout of {args:?}: {}",
        run.stdout
    );
    let json = parse_json(&run.stderr);
    assert_eq!(
        keys(&json),
        vec!["error"],
        "the JSON error form: {}",
        run.stderr
    );
    let error = json["error"].clone();
    let mut names = keys(&error);
    names.sort_unstable();
    assert_eq!(
        names,
        vec!["code", "details", "message"],
        "the keys of the error: {error}"
    );
    assert_eq!(error["code"], "unavailable", "{error}");
    assert_eq!(
        error["details"],
        serde_json::json!({ "address": address }),
        "{error}"
    );
    assert_eq!(error["message"], unavailable_message(address), "{error}");
    error
}

/// Makes three items in the store of the test, as the human identity writes them:
///
/// - a task `First task` with a heading, two paragraphs and the tags `cli` and `seed`;
/// - a task `Second task` with one paragraph and a relation `blocked-by` to `First task`;
/// - a ticket `A ticket`.
///
/// The store is closed before the answer. The project of each item is `None`.
pub fn seed(setup: &Setup) -> Seed {
    let use_cases =
        UseCases::open_configured(setup.config(), Arc::new(SystemClock::new()), "tester")
            .expect("the store opens");
    let make = |kind: Kind, title: &str, markdown: &str, tags: Option<Vec<&str>>| -> ItemFull {
        use_cases
            .create_item(
                &Caller::HUMAN,
                CreateItemRequest {
                    kind,
                    title: title.to_string(),
                    project: None,
                    status: None,
                    slug: None,
                    tags: tags.map(|tags| tags.iter().map(|tag| tag.to_string()).collect()),
                    fields: None,
                    markdown: Some(markdown.to_string()),
                    relations: None,
                    gate: None,
                },
            )
            .expect("create_item makes the item")
    };
    let first = make(
        Kind::Task,
        "First task",
        "# Heading\n\nFirst paragraph.\n\nSecond paragraph.",
        Some(vec!["cli", "seed"]),
    );
    let second = make(Kind::Task, "Second task", "Only one paragraph.", None);
    let ticket = make(Kind::Ticket, "A ticket", "The body of the ticket.", None);
    use_cases
        .update_item(
            &Caller::HUMAN,
            UpdateItemRequest {
                id: second.id,
                expected_version: second.version,
                ops: vec![Operation::AddRelation {
                    type_: RelationType("blocked-by".to_string()),
                    to: first.id.to_string(),
                }],
            },
        )
        .expect("update_item adds the relation");
    drop(use_cases);
    Seed {
        first: first.id.0,
        second: second.id.0,
        ticket: ticket.id.0,
    }
}

/// Asserts that `code` is the exit code of a failed command: 1.
pub fn assert_failed(run: &Run, args: &[&str]) {
    assert_eq!(run.code, 1, "the exit code of {args:?}\n{}", run.stderr);
}

/// The item `id` as an argument of the command line.
pub fn id(id: i64) -> String {
    id.to_string()
}
