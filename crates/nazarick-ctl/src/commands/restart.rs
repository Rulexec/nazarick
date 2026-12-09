//! The commands on the process of the daemon: `restart` and `status`.
//!
//! A restart of the daemon closes no port: the daemon that runs starts its replacement on its
//! two listeners (`crates/nazarick-server/src/handover.rs`). `restart` waits until the new daemon
//! serves. `status` gives the pid of the daemon and the state of its last restart.

use std::io::Write;
use std::time::{Duration, Instant};

use nazarick_app::api::Api;
use nazarick_app::dto::RestartState;
use nazarick_core::error::{Error, ErrorCode, Result};
use serde_json::json;

use crate::commands::print_answer;

/// The limit of the wait for the new daemon after the route `restart` answered.
const WAIT_LIMIT: Duration = Duration::from_secs(120);

/// The time between 2 calls of `status`.
const PAUSE: Duration = Duration::from_millis(100);

/// The time during which a failure of the connection is not the end of the restart. The old
/// daemon stops its servers, and the new daemon does not accept connections yet: a connection
/// can fail in that interval.
const CONNECTION_GRACE: Duration = Duration::from_secs(3);

/// Restarts the daemon. The command gives its answer when the new daemon serves.
///
/// The route answers with the 2 pids when the new process has its config and its listeners.
/// Then the old process stops. The command calls `status` until the pid is the new one:
///
/// - the new pid: the restart is complete;
/// - the old pid and the state `failed`: the new process did not start, and the old daemon
///   continues to serve. The command gives the cause;
/// - no daemon answers for [`CONNECTION_GRACE`]: the old process stopped after a failure of the
///   new one. The cause is in the log of the daemon;
/// - the limit of [`WAIT_LIMIT`]: the cause is in the log of the daemon.
pub fn restart(api: &dyn Api, out: &mut dyn Write, json: bool) -> Result<()> {
    let answer = api.restart()?;
    let started = Instant::now();
    let mut failing_since: Option<Instant> = None;
    let outcome = loop {
        let status = api.status();
        match status {
            Ok(status) if status.pid == answer.new_pid => break Ok(()),
            Ok(status) if status.restart.state == RestartState::Failed => {
                break Err(Error::new(
                    ErrorCode::Internal,
                    format!(
                        "The restart failed: {}. The daemon that runs is still pid {}.",
                        status.restart.error.as_deref().unwrap_or("no cause"),
                        answer.old_pid
                    ),
                    json!({ "old_pid": answer.old_pid, "new_pid": answer.new_pid }),
                ));
            }
            Ok(_) => {
                // The old daemon still answers: its servers did not stop yet.
                failing_since = None;
            }
            Err(error) => {
                let since = *failing_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= CONNECTION_GRACE {
                    break Err(Error::new(
                        ErrorCode::Unavailable,
                        "The daemon stopped during the restart and no daemon answers. \
                         Read the log of the daemon in the data directory.",
                        json!({ "old_pid": answer.old_pid, "new_pid": answer.new_pid,
                                "last_error": error.message }),
                    ));
                }
            }
        }
        if started.elapsed() >= WAIT_LIMIT {
            break Err(Error::new(
                ErrorCode::Internal,
                format!(
                    "The restart does not end in {} seconds. Read the log of the daemon in the data directory.",
                    WAIT_LIMIT.as_secs()
                ),
                json!({ "old_pid": answer.old_pid, "new_pid": answer.new_pid }),
            ));
        }
        std::thread::sleep(PAUSE);
    };
    outcome?;
    print_answer(&answer, restart_text, json, out)
}

/// Shows the pid of the daemon and the state of its last restart.
pub fn status(api: &dyn Api, out: &mut dyn Write, json: bool) -> Result<()> {
    let answer = api.status()?;
    print_answer(&answer, status_text, json, out)
}

/// The text form of the answer of `restart`.
pub fn restart_text(answer: &nazarick_app::dto::RestartAnswer) -> String {
    format!(
        "restarted: pid {} is now pid {}",
        answer.old_pid, answer.new_pid
    )
}

/// The text form of the answer of `status`: the pid, the state, then the cause of a failure.
pub fn status_text(answer: &nazarick_app::dto::StatusAnswer) -> String {
    let mut text = format!("pid {}, restart {}", answer.pid, state_name(answer));
    if let Some(error) = &answer.restart.error {
        text.push_str(": ");
        text.push_str(error);
    }
    text
}

/// The name of the state in the text form: `idle`, `in progress` or `failed`.
fn state_name(answer: &nazarick_app::dto::StatusAnswer) -> &'static str {
    match answer.restart.state {
        RestartState::Idle => "idle",
        RestartState::InProgress => "in progress",
        RestartState::Failed => "failed",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nazarick_app::dto::{RestartAnswer, RestartView, StatusAnswer};

    #[test]
    fn restart_text_gives_the_two_pids() {
        let answer = RestartAnswer {
            old_pid: 10,
            new_pid: 20,
        };
        assert_eq!(restart_text(&answer), "restarted: pid 10 is now pid 20");
    }

    #[test]
    fn status_text_gives_the_pid_and_the_state() {
        let answer = StatusAnswer {
            pid: 20,
            restart: RestartView {
                state: RestartState::Idle,
                error: None,
            },
        };
        assert_eq!(status_text(&answer), "pid 20, restart idle");
        let answer = StatusAnswer {
            pid: 20,
            restart: RestartView {
                state: RestartState::InProgress,
                error: None,
            },
        };
        assert_eq!(status_text(&answer), "pid 20, restart in progress");
        let answer = StatusAnswer {
            pid: 20,
            restart: RestartView {
                state: RestartState::Failed,
                error: Some("the config is bad".to_string()),
            },
        };
        assert_eq!(
            status_text(&answer),
            "pid 20, restart failed: the config is bad"
        );
    }
}
