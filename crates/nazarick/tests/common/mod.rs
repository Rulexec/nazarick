//! The helpers of the tests of the binary `nazarick`: the fake daemon of MCP, and the ways to
//! start the binary.
//!
//! The fake daemon is an axum server on `127.0.0.1` with port 0. It has `POST /mcp`. It
//! records each request (the headers `Mcp-Session-Id` and `MCP-Protocol-Version`, and the
//! body). It answers `initialize` with the header `Mcp-Session-Id`. It has a mode `json` (the
//! answer as JSON), a mode `sse` (the same answer as one `message` event) and a mode
//! `restart` (the first request with the first session gets 404, then a new `initialize` gets
//! a new session).
//!
//! Each other request gets the name of its method as its result. [`Daemon::start_tools`]
//! starts the daemon with the tools: `tools/list` gives 5 fake tools with their schemas, and
//! `tools/call` gives the arguments of the call. The tests of `nazarick cli` use that. The
//! fake daemon answers the tool `load_skill` too, for the tests of `nazarick load-skill`.

#![allow(dead_code)]

use std::io::Write;
use std::net::TcpListener;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use assert_cmd::cargo::cargo_bin;
use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use serde_json::{Value, json};

/// The version of the protocol that the fake daemon gives to `initialize`.
pub const PROTOCOL_VERSION: &str = "2025-06-18";

/// The first session that the fake daemon gives.
pub const SESSION_1: &str = "s1";

/// The second session, after the mode `restart` refused the first.
pub const SESSION_2: &str = "s2";

/// The token that the fake tool `identity` gives: 43 characters of base64url.
pub const FAKE_TOKEN: &str = "fake_token_fake_token_fake_token_0123456789";

/// The page that the fake tool `load_skill` gives: a heading, a paragraph and a table with
/// one row, as the real tool gives it: no marker line.
pub const SKILL_PAGE: &str = "# A skill\n\nThe instructions.\n\n| a | b |\n|---|---|\n| 1 | 2 |\n";

/// A mode of the fake daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Each answer is a JSON document.
    #[default]
    Json,
    /// Each answer is a `message` event of SSE.
    Sse,
    /// The first request with `s1` gets 404; a new `initialize` gets `s2`.
    Restart,
}

/// A request that the fake daemon got.
#[derive(Debug, Clone)]
pub struct Recorded {
    pub session: Option<String>,
    pub protocol_version: Option<String>,
    pub method: String,
    pub body: Value,
}

#[derive(Default)]
pub struct FakeDaemon {
    mode: Mutex<Mode>,
    requests: Mutex<Vec<Recorded>>,
    /// `true` when the mode `restart` refused the session `s1`.
    restarted: AtomicBool,
    /// `true` when the daemon has the tools (see [`Daemon::start_tools`]).
    tools: AtomicBool,
}

/// The fake daemon: its port and the record of its requests.
pub struct Daemon {
    port: u16,
    state: Arc<FakeDaemon>,
}

impl Daemon {
    /// Starts the fake daemon in the mode `mode`.
    pub fn start(mode: Mode) -> Self {
        Self::start_inner(mode, false)
    }

    /// Starts the fake daemon in the mode `mode`, with the tools.
    pub fn start_tools(mode: Mode) -> Self {
        Self::start_inner(mode, true)
    }

    fn start_inner(mode: Mode, tools: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
        let port = listener.local_addr().expect("the address").port();
        listener
            .set_nonblocking(true)
            .expect("the listener is not blocking");
        let state = Arc::new(FakeDaemon {
            mode: Mutex::new(mode),
            ..FakeDaemon::default()
        });
        state.tools.store(tools, Ordering::SeqCst);
        let router = Router::new()
            .route("/mcp", post(mcp))
            .with_state(state.clone());
        thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("the runtime of the fake daemon");
            runtime.block_on(async move {
                let listener = tokio::net::TcpListener::from_std(listener).expect("the listener");
                axum::serve(listener, router)
                    .await
                    .expect("the fake daemon serves");
            });
        });
        Self { port, state }
    }

    /// The URL of the MCP endpoint of the fake daemon.
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/mcp", self.port)
    }

    /// The requests that the fake daemon got, in their order.
    pub fn requests(&self) -> Vec<Recorded> {
        self.state.requests.lock().expect("the record").clone()
    }

    /// The methods of the requests that the fake daemon got, in their order.
    pub fn methods(&self) -> Vec<String> {
        self.requests()
            .into_iter()
            .map(|request| request.method)
            .collect()
    }

    /// The body of the request number `index`, in the order of the requests.
    pub fn body(&self, index: usize) -> Value {
        self.requests()[index].body.clone()
    }
}

/// The handler of `POST /mcp` of the fake daemon.
async fn mcp(State(state): State<Arc<FakeDaemon>>, headers: HeaderMap, body: Bytes) -> Response {
    let body: Value = serde_json::from_slice(&body).expect("the body is JSON");
    let session = headers
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let protocol_version = headers
        .get("mcp-protocol-version")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let method = body["method"].as_str().unwrap_or_default().to_string();
    let mode = *state.mode.lock().expect("the mode");
    let id = body["id"].clone();
    state.requests.lock().expect("the record").push(Recorded {
        session: session.clone(),
        protocol_version,
        method: method.clone(),
        body: body.clone(),
    });
    if method == "initialize" {
        let session = if state.restarted.load(Ordering::SeqCst) {
            SESSION_2
        } else {
            SESSION_1
        };
        return answer(
            mode,
            &id,
            &initialize_result(&body),
            &[(header::HeaderName::from_static("mcp-session-id"), session)],
        );
    }
    if body.get("id").is_none() {
        return (
            StatusCode::ACCEPTED,
            [(header::CONTENT_TYPE, "application/json")],
            "",
        )
            .into_response();
    }
    if mode == Mode::Restart && session.as_deref() == Some(SESSION_1) {
        state.restarted.store(true, Ordering::SeqCst);
        return (StatusCode::NOT_FOUND, "no session").into_response();
    }
    if state.tools.load(Ordering::SeqCst) {
        if method == "tools/list" {
            return answer(mode, &id, &tools_result(), &[]);
        }
        if method == "tools/call" {
            return answer(mode, &id, &call_result(&body["params"]), &[]);
        }
    }
    // The result has the name of the method only: the arguments stay in the record.
    let result = json!({ "method": method });
    answer(mode, &id, &result, &[])
}

/// The result that the fake daemon gives to `initialize`: the version of the protocol and
/// the name of a server.
fn initialize_result(request: &Value) -> Value {
    json!({
        "protocolVersion": PROTOCOL_VERSION,
        "capabilities": {},
        "serverInfo": { "name": "fake", "version": "1" },
        "echo": request["params"],
    })
}

/// The 5 fake tools of `tools/list`. Their schemas have each form that the command `cli`
/// reads: a text, a list of texts, an integer or `null`, an object or `null`, a text or a
/// list, a boolean or `null`, and a property with no type.
fn tools_result() -> Value {
    json!({ "tools": [
        {
            "name": "identity",
            "description": "Makes the identity of an agent and gives its token.\nThe token is shown one time.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "workspace": { "type": "string" },
                    "branch": { "type": "string" },
                    "project": { "type": ["string", "null"] },
                    "gate": { "type": ["string", "null"] }
                },
                "required": ["name", "workspace", "branch"]
            }
        },
        {
            "name": "search",
            "description": "Searches the items with a lexical query.\n`query` is the text of the query.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "token": { "type": "string" },
                    "query": { "type": "string", "description": "The text of the query." },
                    "kinds": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "The kinds of the items."
                    },
                    "limit": { "type": ["integer", "null"], "description": "The maximum number." },
                    "related_to": {
                        "type": ["object", "null"],
                        "properties": { "id": { "type": "integer" } },
                        "required": ["id"]
                    },
                    "status": {
                        "anyOf": [
                            { "anyOf": [
                                { "type": "string" },
                                { "type": "array", "items": { "type": "string" } }
                            ] },
                            { "type": "null" }
                        ]
                    },
                    "history": { "type": ["boolean", "null"] },
                    "note": { "description": "A property with no type." }
                },
                // As the real daemon: the token is optional on a tool of a read.
                "required": ["query", "kinds"]
            }
        },
        {
            "name": "fail",
            "description": "A tool that answers an error of Nazarick.",
            "inputSchema": {
                "type": "object",
                "properties": { "token": { "type": "string" } },
                "required": ["token"]
            }
        },
        {
            // The subject `item`: it is also a positional argument.
            "name": "get_item",
            "description": "Reads one item.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "token": { "type": "string" },
                    "item": { "type": "string", "description": "The id or the slug." },
                    "history": { "type": ["boolean", "null"] },
                    "project": { "type": ["string", "null"], "description": "The name of a project." }
                },
                // As the real daemon: the token is optional on `get_item`.
                "required": ["item"]
            }
        },
        {
            // The property `markdown`: a value that starts with `@` is a file.
            "name": "create_item",
            "description": "Makes an item.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "token": { "type": "string" },
                    "kind": { "type": "string" },
                    "title": { "type": "string" },
                    "markdown": { "type": "string", "description": "The page." }
                },
                "required": ["token", "kind", "title"]
            }
        }
    ] })
}

/// The result of `tools/call`. The tool `fail` and the tool `load_skill` with the slug
/// `no-such-skill` give an error of Nazarick. The tool `identity` gives the arguments and a
/// token. The tool `load_skill` gives the row of a skill and its page. Each other tool gives
/// its name and its arguments.
fn call_result(params: &Value) -> Value {
    let name = params["name"].as_str().unwrap_or_default().to_string();
    let arguments = params["arguments"].clone();
    let structured = if name == "fail" {
        json!({ "error": {
            "code": "unauthorized",
            "message": "Unauthorized: unknown",
            "details": { "reason": "unknown" }
        } })
    } else if name == "identity" {
        json!({ "identity": arguments, "token": FAKE_TOKEN })
    } else if name == "load_skill" {
        load_skill_result(&arguments)
    } else {
        json!({ "name": name, "arguments": arguments })
    };
    json!({
        "content": [{ "type": "text", "text": structured.to_string() }],
        "isError": structured.get("error").is_some(),
        "structuredContent": structured
    })
}

/// The result of the tool `load_skill`: an error for the slug `no-such-skill`, else the row
/// of a skill and its page. The page of the slug `long` has 100,000 letters in addition: it
/// is larger than the buffer of a pipe, for the test of a reader that closes it.
fn load_skill_result(arguments: &Value) -> Value {
    let skill = arguments["skill"].as_str().unwrap_or_default();
    if skill == "no-such-skill" {
        return json!({ "error": {
            "code": "not_found",
            "message": "skill not found: no-such-skill",
            "details": { "what": "skill", "id": "no-such-skill" }
        } });
    }
    let page = if skill == "long" {
        format!("{SKILL_PAGE}{}", "x".repeat(100_000))
    } else {
        SKILL_PAGE.to_string()
    };
    json!({
        "item": { "id": 7, "slug": skill, "title": "A skill" },
        "markdown": page
    })
}

/// The answer to a request: the JSON document, or the `message` event of SSE. A notification
/// of progress comes first in the stream, as the real daemon can send.
pub fn answer(
    mode: Mode,
    id: &Value,
    result: &Value,
    headers: &[(header::HeaderName, &str)],
) -> Response {
    let message = json!({ "jsonrpc": "2.0", "id": id, "result": result });
    let mut response = match mode {
        Mode::Json => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/json")],
            serde_json::to_string_pretty(&message).expect("the JSON"),
        )
            .into_response(),
        Mode::Sse | Mode::Restart => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "text/event-stream")],
            format!(
                "event: message\ndata: {}\n\nevent: message\ndata: {}\n\n",
                json!({ "jsonrpc": "2.0", "method": "notifications/progress" }),
                message
            ),
        )
            .into_response(),
    };
    for (name, value) in headers {
        response
            .headers_mut()
            .insert(name, value.parse().expect("a value of a header"));
    }
    response
}

/// A client of the bridge: a request with an id.
pub fn request(id: i64, method: &str, params: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string()
}

/// The request `initialize` of the client.
pub fn initialize() -> String {
    request(
        1,
        "initialize",
        json!({ "protocolVersion": PROTOCOL_VERSION, "clientInfo": { "name": "test" } }),
    )
}

/// The notification `notifications/initialized`.
pub fn initialized() -> String {
    json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string()
}

/// The lines of the answer of the bridge on stdout or on stderr (`kind` is `stdout` or
/// `stderr`).
pub fn lines(output: &Output, kind: &str) -> Vec<String> {
    let text = match kind {
        "stdout" => String::from_utf8_lossy(&output.stdout),
        _ => String::from_utf8_lossy(&output.stderr),
    };
    text.lines().map(str::to_string).collect()
}

/// Starts the bridge with the lines `input` on stdin. The environment has only `PATH`.
pub fn bridge(url: &str, input: &[String]) -> Output {
    bridge_with(url, input, &[])
}

/// [`bridge`] with the environment variables `variables` in addition to `PATH`.
pub fn bridge_with(url: &str, input: &[String], variables: &[(&str, &str)]) -> Output {
    let mut command = Command::new(cargo_bin("nazarick"));
    command
        .args(["mcp", "--url", url])
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (name, value) in variables {
        command.env(name, value);
    }
    let mut child = command.spawn().expect("the bridge starts");
    let mut stdin = child
        .stdin
        .take()
        .expect("the standard input of the bridge");
    // The input is small, but the writer is in a thread: the bridge can answer before the
    // end of the input.
    let input = input.to_vec();
    let writer = thread::spawn(move || {
        for line in input {
            if writeln!(stdin, "{line}").is_err() {
                break;
            }
        }
    });
    let output = child.wait_with_output().expect("the bridge ends");
    writer.join().expect("the writer ends");
    output
}

/// Starts the binary `nazarick` with the arguments `arguments`, an environment with only
/// `PATH`, and an empty standard input. The result is its output.
pub fn start(arguments: &[&str]) -> Output {
    start_with(arguments, &[])
}

/// [`start`] with the environment variables `variables` in addition to `PATH`.
pub fn start_with(arguments: &[&str], variables: &[(&str, &str)]) -> Output {
    let mut command = Command::new(cargo_bin("nazarick"));
    command
        .args(arguments)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (name, value) in variables {
        command.env(name, value);
    }
    command.output().expect("the binary runs")
}

/// [`start`] with the text `input` on the standard input of the binary.
pub fn start_with_input(arguments: &[&str], input: &str) -> Output {
    let mut command = Command::new(cargo_bin("nazarick"));
    command
        .args(arguments)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().expect("the binary runs");
    // The binary reads its standard input to its end before it answers: the text goes from
    // another thread, then this thread waits.
    let text = input.to_string();
    let mut stdin = child.stdin.take().expect("the standard input is a pipe");
    let writer = std::thread::spawn(move || {
        use std::io::Write;
        stdin
            .write_all(text.as_bytes())
            .expect("the text goes to the binary");
    });
    let output = child.wait_with_output().expect("the binary ends");
    writer.join().expect("the writer ends");
    output
}

/// [`start`] with a reader of stdout that closes it at once, before it reads. The output
/// has the stderr and the exit code of the binary, and no stdout.
///
/// The answer of the binary must be larger than the buffer of a pipe (64 KiB at most): else
/// the binary can write all of it before the reader closes, and the write is a success.
pub fn start_with_closed_stdout(arguments: &[&str]) -> Output {
    let mut command = Command::new(cargo_bin("nazarick"));
    command
        .args(arguments)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().expect("the binary runs");
    // The only reader of the pipe of stdout goes: the next write of the binary gives a closed
    // pipe.
    drop(child.stdout.take());
    child.wait_with_output().expect("the binary ends")
}

/// A port that nobody listens on: the number of a port of a listener that closed.
pub fn closed_port() -> u16 {
    loop {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
        let port = listener.local_addr().expect("the address").port();
        listener
            .set_nonblocking(true)
            .expect("the listener is not blocking");
        drop(listener);
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
            return port;
        }
    }
}
