//! One session of MCP for the commands `cli` and `load-skill`.
//!
//! The session uses the exchange of the bridge ([`crate::bridge`]): `initialize`, then
//! `notifications/initialized`, then one HTTP request for each request of the client. Thus
//! the subcommands of the binary have one transport only, and the session has the restart of
//! the bridge: when the daemon lost the session, the exchange makes it again.

use serde_json::{Value, json};

use crate::bridge::{self, State, Step};

/// The version of the protocol that `cli` sends to `initialize`.
const PROTOCOL_VERSION: &str = "2025-06-18";

/// The name of the client in `initialize`.
const CLIENT_NAME: &str = "nazarick-cli";

/// A failure of a request of the session.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SessionError {
    /// The daemon is not reachable at its URL.
    Unreachable,
    /// The daemon answered a status that is not an answer, or the transport failed.
    Transport(String),
    /// The answer is not JSON, or it is an error of JSON-RPC, or it has no result.
    Protocol(String),
}

/// One session of MCP with the daemon.
pub(crate) struct Session {
    agent: ureq::Agent,
    url: String,
    state: State,
    /// The id of the next request. The id of `initialize` is 1.
    next_id: u64,
}

impl Session {
    /// Makes the session at `url`: `initialize`, then `notifications/initialized`.
    pub(crate) fn open(url: &str) -> Result<Self, SessionError> {
        let agent = bridge::agent();
        let mut state = State::default();
        let initialize = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": { "name": CLIENT_NAME, "version": "1" }
            }
        })
        .to_string();
        // The daemon answers `initialize` and gives no answer to the notification.
        let _ = exchange(&agent, url, &mut state, &initialize)?;
        let initialized =
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string();
        let _ = exchange(&agent, url, &mut state, &initialized)?;
        Ok(Self {
            agent,
            url: url.to_string(),
            state,
            next_id: 2,
        })
    }

    /// Sends one request and gives its `result`.
    pub(crate) fn request(&mut self, method: &str, params: Value) -> Result<Value, SessionError> {
        let id = self.next_id;
        self.next_id += 1;
        let message =
            json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string();
        let answer = exchange(&self.agent, &self.url, &mut self.state, &message)?;
        let Some(answer) = answer else {
            return Err(SessionError::Protocol(format!(
                "{method}: the daemon gave no answer to the request"
            )));
        };
        let value: Value = serde_json::from_str(&answer).map_err(|_| {
            SessionError::Protocol(format!("{method}: the answer of the daemon is not JSON"))
        })?;
        if let Some(error) = value.get("error") {
            let message = error["message"]
                .as_str()
                .unwrap_or("an error of JSON-RPC without a message");
            return Err(SessionError::Protocol(format!("{method}: {message}")));
        }
        match value.get("result") {
            Some(result) => Ok(result.clone()),
            None => Err(SessionError::Protocol(format!(
                "{method}: the answer of the daemon has no result"
            ))),
        }
    }
}

/// Sends one message through the exchange of the bridge. The result is `None` for a
/// notification (the daemon answers no message), and the answer of a request as one line of
/// JSON.
fn exchange(
    agent: &ureq::Agent,
    url: &str,
    state: &mut State,
    message: &str,
) -> Result<Option<String>, SessionError> {
    match bridge::exchange_sequence(agent, url, state, message) {
        Step::Answer(answer) => Ok(Some(answer)),
        Step::Notification => Ok(None),
        Step::Failed(failure) if failure.unreachable => Err(SessionError::Unreachable),
        Step::Failed(failure) => Err(SessionError::Transport(failure.message(url))),
    }
}
