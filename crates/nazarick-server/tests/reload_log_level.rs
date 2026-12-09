//! The test of the level of the log at a reload of the config: `nazarick-ctl reload` gives
//! the new value of `log.level` to the subscriber.
//!
//! The subscriber of `tracing` is global for one process, thus this test is alone in its test
//! file.

mod common;

use std::path::Path;
use std::time::{Duration, Instant};

use common::{ConfigFile, PROJECT_DEMO, start_with_file_and_log, stop_daemon, wait_for};
use nazarick_app::api::{Api, Auth, RemoteApi};
use nazarick_server::daemon::init_logging;

/// The limit of the wait for a line in the log file.
const LIMIT: Duration = Duration::from_secs(5);

/// The time between two reads of the log file.
const STEP: Duration = Duration::from_millis(20);

/// The pause before the test reads the log file to prove that no line comes.
const QUIET: Duration = Duration::from_millis(300);

/// The text that each call of `describe` puts in the log: the line of `rest` has the field
/// `method` with the name of the route.
const DESCRIBE_CALL: &str = "method=\"describe\"";

/// The number of lines of the log that have the call of `describe`.
fn calls_of_describe(path: &Path) -> usize {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    text.lines()
        .filter(|line| line.contains(DESCRIBE_CALL))
        .count()
}

/// The text that a reload that applies puts in the log, at the level `info` or at the level
/// `warn`.
const RELOAD_LINE: &str = "nazarick-ctl reload path=";

/// The lines of the log that have the line of a reload that applies.
fn lines_of_reload(path: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    text.lines()
        .filter(|line| line.contains(RELOAD_LINE))
        .map(str::to_string)
        .collect()
}

/// Waits until the log has more calls of `describe` than `before`. The result is the new
/// number.
async fn wait_for_a_call(path: &Path, before: usize) -> usize {
    let limit = Instant::now() + LIMIT;
    loop {
        let calls = calls_of_describe(path);
        if calls > before {
            return calls;
        }
        assert!(
            Instant::now() < limit,
            "the log {} has no new call of describe",
            path.display()
        );
        tokio::time::sleep(STEP).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_log_level_changes_at_the_reload() {
    let file = ConfigFile::new();
    let config = file.load();
    let log_level = init_logging(&config).expect("the logging starts");
    assert!(
        log_level.is_some(),
        "no subscriber was in place before the test"
    );

    let (port, data_dir, stop, handle) =
        start_with_file_and_log(file.path.clone(), config, log_level);
    let token_path = data_dir.join("admin.token");
    wait_for(&token_path).await;
    let token = std::fs::read_to_string(&token_path).expect("the admin token");
    let remote =
        RemoteApi::new(&format!("http://127.0.0.1:{port}"), token.trim()).expect("the client");
    let log = data_dir.join("nazarick.log");

    // At the level `info`, each call writes a line.
    remote.describe(&Auth::Human).expect("describe");
    let calls = wait_for_a_call(&log, 0).await;

    // The level `warn` at the reload: the call of `describe` writes no line.
    file.write(PROJECT_DEMO, "warn");
    let report = remote.reload().expect("the reload applies");
    let changed: Vec<&str> = report
        .changed
        .iter()
        .map(|change| change.key.as_str())
        .collect();
    assert_eq!(changed, ["projects.demo", "log.level"], "{changed:?}");
    // The line of this reload is in the log: the level goes down, and the line comes
    // before the change of the level.
    let lines = lines_of_reload(&log);
    assert_eq!(lines.len(), 1, "{}", lines.join("\n"));
    assert!(lines[0].contains(" INFO "), "{}", lines[0]);
    remote.describe(&Auth::Human).expect("describe");
    tokio::time::sleep(QUIET).await;
    assert_eq!(
        calls_of_describe(&log),
        calls,
        "the level `warn` stops the line"
    );

    // The level `info` again: the call of `describe` writes a line again.
    file.write(PROJECT_DEMO, "info");
    let report = remote.reload().expect("the reload applies");
    let changed: Vec<&str> = report
        .changed
        .iter()
        .map(|change| change.key.as_str())
        .collect();
    assert_eq!(changed, ["log.level"], "{changed:?}");
    // The level goes up from `warn`: the line of this reload is a `warn`, because the
    // filter in effect stops `info` when the line comes.
    let lines = lines_of_reload(&log);
    assert_eq!(lines.len(), 2, "{}", lines.join("\n"));
    assert!(lines[1].contains(" WARN "), "{}", lines[1]);
    remote.describe(&Auth::Human).expect("describe");
    wait_for_a_call(&log, calls).await;

    // The line of the reload is in the log too.
    let text = std::fs::read_to_string(&log).expect("the log");
    assert!(
        text.lines()
            .any(|line| line.contains("nazarick-ctl reload")),
        "{text}"
    );

    stop_daemon(stop, handle).await;
}
