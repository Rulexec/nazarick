//! The bridge `nazarick mcp` (FR-56): a proxy of the JSON-RPC messages of MCP between the
//! standard input and output of the process and the endpoint `POST /mcp` of the daemon.
//!
//! The bridge uses stdio, `serde_json` and `ureq`; it does not use rmcp. It reads no config
//! file and needs no environment variable: the binary `nazarick` has no config, and it
//! loads none. Its log on stderr has no body, no token and no content.
//!
//! The commands `cli` and `load-skill` use the same exchange: [`agent`], [`State`] and
//! [`exchange_sequence`] are the one transport of the binary.

use std::io::{BufRead, Read, Write};

use serde_json::{Value, json};
use ureq::http::StatusCode;

/// The default URL of the MCP endpoint of the daemon.
pub const DEFAULT_URL: &str = "http://127.0.0.1:7411/mcp";

/// The code of a JSON-RPC error of the transport.
const TRANSPORT_ERROR: i64 = -32000;

/// The agent of the HTTP requests of the bridge and of `cli`. The status codes are not
/// errors: the bridge reads them. The proxy of the environment is off: the daemon is on this
/// computer. Only the connection has a timeout: the daemon answers `ask` when the model
/// answered.
pub(crate) fn agent() -> ureq::Agent {
    ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .http_status_as_error(false)
            .proxy(None)
            .timeout_connect(Some(std::time::Duration::from_secs(5)))
            .build(),
    )
}

/// Runs the bridge: each line of the input goes to the daemon at `url`, and each answer of a
/// request goes to `out` as one line. The result is `true` when the reader of `out` closed it.
///
/// The end of the input ends the bridge. The bridge stays on after a bad line or a failure of
/// the transport.
pub fn run(url: &str, input: &mut dyn BufRead, out: &mut dyn Write, err: &mut dyn Write) -> bool {
    let agent = agent();
    let mut state = State::default();
    let mut line = String::new();
    let _ = writeln!(
        err,
        "nazarick mcp: the bridge talks with the daemon at {url}"
    );
    loop {
        line.clear();
        match input.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(error) => {
                let _ = writeln!(err, "nazarick mcp: the standard input failed: {error}");
                break;
            }
        }
        let message = line.trim_end();
        if message.is_empty() {
            continue;
        }
        if !is_object(message) {
            let _ = writeln!(
                err,
                "nazarick mcp: a line of the standard input is not a JSON object: {message}"
            );
            continue;
        }
        let message = message.to_string();
        match exchange_sequence(&agent, url, &mut state, &message) {
            Step::Notification => {}
            Step::Answer(answer) => {
                if writeln!(out, "{answer}")
                    .and_then(|()| out.flush())
                    .is_err()
                {
                    return true;
                }
            }
            Step::Failed(failure) => {
                let _ = writeln!(err, "nazarick mcp: {}", failure.log);
                // Only a request gets an answer: a notification has none.
                if let Some(id) = request_id(&message) {
                    let answer = error_answer(&id, &failure.message(url));
                    if writeln!(out, "{answer}")
                        .and_then(|()| out.flush())
                        .is_err()
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// The result of one line of the input.
pub(crate) enum Step {
    /// A notification: nothing goes to the output.
    Notification,
    /// The answer of a request, as one line of JSON.
    Answer(String),
    /// A failure of the transport.
    Failed(Failure),
}

/// A failure of the transport. Its text goes to the log, so it has no body.
pub(crate) struct Failure {
    /// The text of the log.
    log: String,
    /// `true` when the daemon is not reachable at its URL.
    pub(crate) unreachable: bool,
    /// `true` when the daemon answered 400 or 404 to a request that has a session id.
    session_lost: bool,
}

impl Failure {
    /// The text of the failure of a connection.
    fn transport(error: ureq::Error) -> Self {
        let unreachable = matches!(
            error,
            ureq::Error::Io(_) | ureq::Error::ConnectionFailed | ureq::Error::HostNotFound
        );
        Self {
            log: error.to_string(),
            unreachable,
            session_lost: false,
        }
    }

    /// The text of the failure of a status that is not an answer.
    fn status(status: StatusCode) -> Self {
        Self {
            log: format!(
                "the daemon answered the status {}: {}",
                status.as_u16(),
                status.canonical_reason().unwrap_or("")
            ),
            unreachable: false,
            session_lost: false,
        }
    }

    /// The text of another failure of the transport.
    fn other(text: String) -> Self {
        Self {
            log: text,
            unreachable: false,
            session_lost: false,
        }
    }

    /// The message of the JSON-RPC error of the transport, or of the error of `cli`.
    pub(crate) fn message(&self, url: &str) -> String {
        if self.unreachable {
            format!("nazarick daemon is not reachable at {url}: {}", self.log)
        } else {
            format!("nazarick daemon at {url}: {}", self.log)
        }
    }
}

/// What the bridge and `cli` keep between the requests.
#[derive(Default)]
pub(crate) struct State {
    /// The value of the header `Mcp-Session-Id` of the answer of `initialize`.
    session_id: Option<String>,
    /// The `protocolVersion` of the result of `initialize`.
    protocol_version: Option<String>,
    /// The request `initialize` of the client, for the case of a restart of the daemon.
    initialize_request: Option<String>,
}

/// Sends one message of the client. When the daemon has no session for the bridge, the
/// function makes a session again, then sends the message one more time.
pub(crate) fn exchange_sequence(
    agent: &ureq::Agent,
    url: &str,
    state: &mut State,
    message: &str,
) -> Step {
    let is_request = request_id(message).is_some();
    let first = exchange(agent, url, state, message);
    let lost = matches!(&first, Err(failure) if failure.session_lost && is_request);
    if !lost {
        return step_of(first, is_request);
    }
    let initialize = state
        .initialize_request
        .clone()
        .expect("a request that has a session id follows an answer of `initialize`");
    let again = exchange(agent, url, state, &initialize)
        .and_then(|_| {
            exchange(
                agent,
                url,
                state,
                &json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string(),
            )
        })
        .and_then(|_| exchange(agent, url, state, message));
    step_of(again, is_request)
}

/// The step of the result of an exchange: a request gives its answer, a notification gives
/// [`Step::Notification`].
fn step_of(result: Result<Option<String>, Failure>, is_request: bool) -> Step {
    match (result, is_request) {
        (Ok(Some(answer)), true) => Step::Answer(answer),
        (Ok(_), _) => Step::Notification,
        (Err(failure), _) => Step::Failed(failure),
    }
}

/// Sends one HTTP request with the body `message`. The result is the answer of a request as
/// one line of JSON, or `None` for a notification.
fn exchange(
    agent: &ureq::Agent,
    url: &str,
    state: &mut State,
    message: &str,
) -> Result<Option<String>, Failure> {
    let value: Value = serde_json::from_str(message).expect("the line is a JSON object");
    let is_initialize = value["method"] == "initialize";
    let mut request = agent
        .post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream");
    if let Some(id) = &state.session_id {
        request = request.header("Mcp-Session-Id", id.clone());
    }
    if let Some(version) = &state.protocol_version {
        request = request.header("MCP-Protocol-Version", version.clone());
    }
    let response = request
        .send(message.as_bytes())
        .map_err(Failure::transport)?;
    let status = response.status();
    let had_session = state.session_id.is_some();
    if had_session && matches!(status, StatusCode::NOT_FOUND | StatusCode::BAD_REQUEST) {
        return Err(Failure {
            session_lost: true,
            ..Failure::status(status)
        });
    }
    if let Some(id) = response
        .headers()
        .get("Mcp-Session-Id")
        .and_then(|id| id.to_str().ok())
    {
        state.session_id = Some(id.to_string());
    }
    if !status.is_success() {
        return Err(Failure::status(status));
    }
    if is_initialize {
        state.initialize_request = Some(message.to_string());
    }
    if request_id(message).is_none() {
        return Ok(None);
    }
    let mime = response
        .body()
        .mime_type()
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let mut text = String::new();
    response
        .into_body()
        .into_reader()
        .read_to_string(&mut text)
        .map_err(|error| Failure::transport(ureq::Error::Io(error)))?;
    let answer = match mime.as_str() {
        "application/json" => serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|answer| one_line(&answer)),
        "text/event-stream" => message_event(&text, &value["id"]),
        _ => None,
    }
    .ok_or_else(|| {
        Failure::other(format!(
            "the answer of the daemon has no message for the request (content type {mime:?})"
        ))
    })?;
    if is_initialize
        && let Some(version) = serde_json::from_str::<Value>(&answer).ok()
        && let Some(version) = version["result"]["protocolVersion"].as_str()
    {
        state.protocol_version = Some(version.to_string());
    }
    Ok(Some(answer))
}

/// The answer of a JSON-RPC error of the transport.
fn error_answer(id: &Value, message: &str) -> String {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": TRANSPORT_ERROR, "message": message },
    })
    .to_string()
}

/// `true` when the text is a JSON object.
fn is_object(text: &str) -> bool {
    serde_json::from_str::<Value>(text).is_ok_and(|value| value.is_object())
}

/// The `id` of a message: a message that has an `id` is a request.
fn request_id(message: &str) -> Option<Value> {
    let value: Value = serde_json::from_str(message).expect("the line is a JSON object");
    value.get("id").cloned()
}

/// The JSON of a value on one line.
fn one_line(value: &Value) -> Option<String> {
    serde_json::to_string(value).ok()
}

/// The data of the first `message` event of a stream of SSE that has the `id` of the request.
fn message_event(stream: &str, id: &Value) -> Option<String> {
    for event in stream.split("\n\n") {
        let data = event
            .lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .map(|data| data.strip_prefix(' ').unwrap_or(data))
            .collect::<Vec<_>>()
            .join("\n");
        let Ok(value) = serde_json::from_str::<Value>(&data) else {
            continue;
        };
        if value.get("id") == Some(id) {
            return one_line(&value);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_event_gives_the_data_of_the_event_of_the_request() {
        let stream = concat!(
            "event: message\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}\n\n",
            "event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":7,\"result\":{}}\n\n",
            "event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":8,\"result\":{}}\n\n"
        );
        let expected = json!({"jsonrpc": "2.0", "id": 7, "result": {}});
        assert_eq!(
            message_event(stream, &json!(7))
                .map(|answer| serde_json::from_str::<Value>(&answer).unwrap()),
            Some(expected)
        );
        assert_eq!(message_event(stream, &json!(9)), None);
    }

    #[test]
    fn request_id_separates_a_request_from_a_notification() {
        assert_eq!(request_id("{\"id\":3}"), Some(json!(3)));
        assert_eq!(request_id("{\"method\":\"x\"}"), None);
    }

    #[test]
    fn is_object_refuses_a_text_that_is_not_an_object() {
        assert!(is_object("{\"method\":\"x\"}"));
        assert!(!is_object("[1]"));
        assert!(!is_object("not json"));
    }

    #[test]
    fn the_failure_of_a_connection_has_no_body() {
        let failure = Failure::other("the daemon answered the status 404".to_string());
        assert_eq!(
            failure.message("http://127.0.0.1:1/mcp"),
            "nazarick daemon at http://127.0.0.1:1/mcp: the daemon answered the status 404"
        );
        assert!(
            !Failure::transport(ureq::Error::ConnectionFailed)
                .log
                .contains("token")
        );
    }

    #[test]
    fn error_answer_has_the_code_of_the_transport() {
        let answer: Value = serde_json::from_str(&error_answer(&json!(5), "x")).unwrap();
        assert_eq!(answer["error"]["code"], TRANSPORT_ERROR);
        assert_eq!(answer["id"], 5);
    }
}
