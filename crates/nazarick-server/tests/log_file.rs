//! The test of the log file: the daemon writes each call of the REST API to `nazarick.log`,
//! with no secret and no ANSI escape.
//!
//! The subscriber of `tracing` is global for one process, thus this test is alone in its test
//! file.

mod common;

use std::path::Path;
use std::time::{Duration, Instant};

use nazarick_app::api::{Api, Auth, RemoteApi};
use nazarick_app::dto::IdentityRequest;
use nazarick_core::config::Config;
use nazarick_server::daemon::init_logging;

use common::{free_port, start, stop_daemon, tempdir, wait_for};

/// The limit of the wait for the content of the log file.
const LOG_LIMIT: Duration = Duration::from_secs(5);

/// The time between two reads of the log file.
const LOG_STEP: Duration = Duration::from_millis(20);

/// Reads the bytes of the file, or an empty vector when the file does not exist.
fn read_bytes(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap_or_default()
}

/// Waits until the file `path` exists and has the word `word`. The wait is at most 5 seconds.
/// The function gives the bytes of the file.
async fn wait_for_log(path: &Path, word: &str) -> Vec<u8> {
    let limit = Instant::now() + LOG_LIMIT;
    loop {
        let bytes = read_bytes(path);
        if contains(&bytes, word) {
            return bytes;
        }
        assert!(
            Instant::now() < limit,
            "the file {} does not have the word `{word}`",
            path.display()
        );
        tokio::time::sleep(LOG_STEP).await;
    }
}

/// `true` when `bytes` has the bytes of `text` in that order.
fn contains(bytes: &[u8], text: &str) -> bool {
    bytes
        .windows(text.len())
        .any(|window| window == text.as_bytes())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_log_file_has_the_calls_and_no_secret() {
    let dir = tempdir();
    let mut config = Config::default().with_data_dir(dir.path().join("data"));
    config.server.port = free_port();
    config.log.level = "info".to_string();
    config.log.file = true;
    let _log_level = init_logging(&config).expect("the logging starts");

    let (port, data_dir, stop, handle) = start(config);
    let token_path = data_dir.join("admin.token");
    wait_for(&token_path).await;
    let admin = std::fs::read_to_string(&token_path).expect("the admin token");
    let admin = admin.trim();

    let remote =
        RemoteApi::new(&format!("http://127.0.0.1:{port}"), admin).expect("the remote API");
    let token = Api::identity(
        &remote,
        IdentityRequest {
            name: "agent-log".to_string(),
            workspace: "ws".to_string(),
            branch: "main".to_string(),
            project: None,
            gate: None,
        },
    )
    .expect("identity")
    .token;
    Api::whoami(&remote, &Auth::Token(token.clone())).expect("whoami with the token of the agent");
    Api::describe(&remote, &Auth::Human).expect("describe");
    let error = Api::whoami(&remote, &Auth::Token("bad-token".to_string()))
        .expect_err("an unknown token gives an error");
    assert_eq!(error.code, nazarick_core::error::ErrorCode::Unauthorized);

    stop_daemon(stop, handle).await;

    let log_path = data_dir.join("nazarick.log");
    let bytes = wait_for_log(&log_path, "rest").await;
    let text = String::from_utf8_lossy(&bytes).to_string();

    assert!(
        contains(&bytes, "whoami"),
        "the log has the name of a method:\n{text}"
    );
    assert!(
        !bytes.contains(&0x1b),
        "the log has no ANSI escape:\n{text}"
    );
    for (what, secret) in [
        ("the agent token", token.as_str()),
        ("the admin token", admin),
        ("the word `Bearer`", "Bearer"),
        ("the unknown token", "bad-token"),
    ] {
        assert!(!contains(&bytes, secret), "the log has no {what}:\n{text}");
    }
}
