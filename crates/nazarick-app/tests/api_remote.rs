//! The tests of [`RemoteApi`] that need no daemon: the constructor, and the error of a refused
//! connection on each form of request, and a connection that closes at once.

mod common;

use std::net::{Shutdown, TcpListener};

use common::identity_request;
use nazarick_app::api::{Api, Auth, RemoteApi};
use nazarick_app::dto::{HistoryRequest, IdentityReleaseRequest, RenameGateRequest};
use nazarick_core::error::{Error, ErrorCode};
use serde_json::json;

/// The number of the port of a socket that nobody listens on. The test binds a socket to port
/// 0, reads the number of the port, then closes the socket.
fn closed_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    port
}

#[test]
fn new_removes_the_slash_at_the_end_of_the_base_url() {
    let api = RemoteApi::new("http://127.0.0.1:8080/", "secret").unwrap();
    assert_eq!(api.base_url(), "http://127.0.0.1:8080");
    let api = RemoteApi::new("http://127.0.0.1:8080", "secret").unwrap();
    assert_eq!(api.base_url(), "http://127.0.0.1:8080");
}

#[test]
fn new_rejects_a_base_url_that_is_not_the_local_daemon() {
    let refused = [
        "",
        "http://localhost:8080",
        "https://127.0.0.1:8080",
        "http://127.0.0.1",
        "http://127.0.0.1:not-a-port",
        "http://127.0.0.1:8080/nazarick",
        "http://127.0.0.2:8080",
        "http://example.com:8080",
    ];
    for base_url in refused {
        let error = RemoteApi::new(base_url, "secret")
            .err()
            .expect("the base URL must be refused");
        assert_eq!(error.code, ErrorCode::InvalidArgument, "{base_url}");
        assert_eq!(error.details, json!({ "field": "base_url" }), "{base_url}");
    }
}

#[test]
fn a_refused_connection_is_an_unavailable_error() {
    let base_url = format!("http://127.0.0.1:{}", closed_port());
    let api = RemoteApi::new(&base_url, "secret-admin-token").unwrap();
    let human = Auth::Human;
    let agent = Auth::Token("secret-agent-token".to_string());
    let calls: Vec<(&str, Result<(), Error>)> = vec![
        (
            "identity (no header)",
            api.identity(identity_request("ada", "ws-naz", "stable"))
                .map(|_| ()),
        ),
        ("whoami (human, empty body)", api.whoami(&human).map(|_| ())),
        (
            "rename_gate (agent, JSON body)",
            api.rename_gate(
                &agent,
                RenameGateRequest {
                    from: "gate-a".to_string(),
                    to: "gate-b".to_string(),
                },
            )
            .map(|_| ()),
        ),
        (
            "history (admin, no filter)",
            api.history(HistoryRequest {
                item: None,
                identity: None,
                since: None,
                limit: None,
            })
            .map(|_| ()),
        ),
        (
            "identity_release (admin, JSON body)",
            api.identity_release(IdentityReleaseRequest {
                target: "ada".to_string(),
            })
            .map(|_| ()),
        ),
    ];
    assert_eq!(calls.len(), 5);
    for (name, result) in calls {
        let error = result.expect_err(name);
        assert_eq!(error.code, ErrorCode::Unavailable, "{name}: {error}");
        let address = base_url.strip_prefix("http://").unwrap();
        assert_eq!(
            error.details,
            json!({ "address": address }),
            "{name}: {error}"
        );
        assert!(
            error.message.starts_with(&format!(
                "nazarick-ctl serve does not answer on {address}: "
            )),
            "{name}: {error}"
        );
        assert!(
            error
                .message
                .ends_with(". Start it with: nazarick-ctl serve"),
            "{name}: {error}"
        );
        // The message has no token of a header of the request.
        assert!(!error.message.contains("secret"), "{name}: {error}");
    }
}
#[test]
fn a_connection_that_closes_at_once_is_an_unavailable_error() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let accept = std::thread::spawn(move || {
        let (connection, _) = listener.accept().expect("the request of the API");
        connection.shutdown(Shutdown::Both).ok();
    });
    let base_url = format!("http://127.0.0.1:{port}");
    let api = RemoteApi::new(&base_url, "secret-admin-token").unwrap();
    let result = api.whoami(&Auth::Human);
    accept.join().expect("the thread of the listener");
    let error = result.expect_err("the daemon closed the connection");
    assert_eq!(error.code, ErrorCode::Unavailable, "{error}");
    assert_eq!(
        error.details,
        json!({ "address": format!("127.0.0.1:{port}") })
    );
    assert!(!error.message.contains("secret"), "{error}");
}
