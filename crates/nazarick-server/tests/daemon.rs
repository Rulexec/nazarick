//! The tests of the daemon: the admin token, a second `serve`, a request, and the stop.

mod common;

use nazarick_app::api::{Api, Auth, RemoteApi};
use nazarick_app::clock::SystemClock;
use nazarick_server::daemon::{DaemonError, run_daemon_with_shutdown, run_taken_over};
use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use common::{config_under, free_port, start, start_on, stop_daemon, tempdir, wait_for};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_daemon_writes_the_admin_token() {
    let dir = tempdir();
    let (port, data_dir, stop, handle) = start(config_under(dir.path()));
    let path = data_dir.join("admin.token");
    wait_for(&path).await;

    assert!(data_dir.join("nazarick.db").exists());
    let mode = std::fs::metadata(&path)
        .expect("the file of the token")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
    let token = std::fs::read_to_string(&path).expect("the token");
    assert_eq!(token.trim().len(), 43);
    assert!(port > 0);

    stop_daemon(stop, handle).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_second_serve_gives_already_running_and_keeps_the_token() {
    let dir = tempdir();
    let mut config = config_under(dir.path());
    let (port, data_dir, stop, handle) = start(config.clone());
    let path = data_dir.join("admin.token");
    wait_for(&path).await;
    let before = std::fs::read_to_string(&path).expect("the token");

    config.server.port = port;
    let error = run_daemon_with_shutdown(config, Arc::new(SystemClock), std::future::pending())
        .await
        .expect_err("a second serve does not run");
    assert_eq!(error, DaemonError::AlreadyRunning(port));
    assert_eq!(
        error.to_string(),
        format!("nazarick-ctl serve already runs on 127.0.0.1:{port}")
    );

    let after = std::fs::read_to_string(&path).expect("the token");
    assert_eq!(after, before);

    stop_daemon(stop, handle).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_request_gives_the_version_of_nazarick() {
    let dir = tempdir();
    let (port, data_dir, stop, handle) = start(config_under(dir.path()));
    let path = data_dir.join("admin.token");
    wait_for(&path).await;
    let token = std::fs::read_to_string(&path).expect("the token");

    let remote =
        RemoteApi::new(&format!("http://127.0.0.1:{port}"), &token).expect("the remote API");
    let output = Api::describe(&remote, &Auth::Human).expect("describe");
    drop(remote);
    assert_eq!(output.version, env!("CARGO_PKG_VERSION"));

    stop_daemon(stop, handle).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn get_root_gives_404() {
    let dir = tempdir();
    let (port, data_dir, stop, handle) = start(config_under(dir.path()));
    wait_for(&data_dir.join("admin.token")).await;

    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("the daemon accepts the connection");
    stream
        .write_all(b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
        .await
        .expect("the request goes to the daemon");
    let mut answer = Vec::new();
    stream
        .read_to_end(&mut answer)
        .await
        .expect("the answer comes");
    assert!(
        answer.starts_with(b"HTTP/1.1 404".as_slice()),
        "{}",
        String::from_utf8_lossy(&answer)
    );

    stop_daemon(stop, handle).await;
}

/// Sends `GET <path>` to the port `port` of a daemon of a test and reads the whole answer
/// (status line, headers and body).
async fn http_get(port: u16, path: &str) -> Vec<u8> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("the daemon accepts the connection");
    stream
        .write_all(
            format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        )
        .await
        .expect("the request goes to the daemon");
    let mut answer = Vec::new();
    stream
        .read_to_end(&mut answer)
        .await
        .expect("the answer comes");
    answer
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_web_port_gives_503_with_the_short_page_when_the_frontend_is_not_built() {
    let dir = tempdir();
    let port = free_port();
    let mut web_port = free_port();
    while web_port == port {
        web_port = free_port();
    }
    // The default config: the directory `web` of the data directory is absent.
    let (_, data_dir, stop, handle) = start_on(config_under(dir.path()), port, web_port);
    wait_for(&data_dir.join("admin.token")).await;

    let answer = http_get(web_port, "/").await;
    let answer = String::from_utf8(answer).expect("the bytes are UTF-8");
    assert!(answer.starts_with("HTTP/1.1 503"), "{answer}");
    assert!(answer.contains("The frontend is not built"), "{answer}");
    assert!(answer.contains("pnpm --dir web install"), "{answer}");
    assert!(answer.contains("pnpm --dir web build"), "{answer}");
    assert!(
        answer.contains(&data_dir.join("web").display().to_string()),
        "the page names the directory: {answer}"
    );

    // The JSON routes need no frontend.
    let answer = http_get(web_port, "/api/items").await;
    let answer = String::from_utf8(answer).expect("the bytes are UTF-8");
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert!(answer.ends_with(r#"{"items":[]}"#), "{answer}");

    stop_daemon(stop, handle).await;
}

/// Sends `POST <path>` with the headers `headers` and no body to the port `port` of a daemon
/// of a test, and reads the whole answer.
async fn http_post(port: u16, path: &str, headers: &str) -> Vec<u8> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("the daemon accepts the connection");
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n{headers}Content-Length: 0\r\nConnection: close\r\n\r\n"
    );
    stream
        .write_all(request.as_bytes())
        .await
        .expect("the request goes to the daemon");
    let mut answer = Vec::new();
    stream
        .read_to_end(&mut answer)
        .await
        .expect("the answer comes");
    answer
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_admin_route_status_gives_the_pid_of_the_daemon() {
    let dir = tempdir();
    let (port, data_dir, stop, handle) = start(config_under(dir.path()));
    let path = data_dir.join("admin.token");
    wait_for(&path).await;
    let token = std::fs::read_to_string(&path).expect("the token");

    let answer = http_get(port, "/").await;
    assert!(answer.starts_with(b"HTTP/1.1 404".as_slice()));
    let answer = http_post(
        port,
        "/v1/admin/status",
        &format!("Authorization: Bearer {token}\r\n"),
    )
    .await;
    let answer = String::from_utf8(answer).expect("the bytes are UTF-8");
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert!(
        answer.ends_with(&format!(
            "{{\"pid\":{},\"restart\":{{\"state\":\"idle\"}}}}",
            std::process::id()
        )),
        "the body of the answer: {answer}"
    );

    // The admin token is necessary.
    let answer = http_post(port, "/v1/admin/status", "").await;
    let answer = String::from_utf8(answer).expect("the bytes are UTF-8");
    assert!(answer.starts_with("HTTP/1.1 401"), "{answer}");

    stop_daemon(stop, handle).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_taken_over_serve_with_descriptors_that_are_not_listeners_gives_an_error() {
    use std::os::fd::AsRawFd as _;

    let (reader_a, writer_a) = std::io::pipe().expect("a pipe");
    let (reader_b, writer_b) = std::io::pipe().expect("a pipe");
    let option = format!(
        "{},{},{},{}",
        reader_a.as_raw_fd(),
        writer_a.as_raw_fd(),
        reader_b.as_raw_fd(),
        writer_b.as_raw_fd()
    );
    // The daemon takes the ownership of the 4 descriptors.
    std::mem::forget((reader_a, writer_a, reader_b, writer_b));

    let dir = tempdir();
    let error = run_taken_over(
        config_under(dir.path()),
        Arc::new(SystemClock),
        None,
        None,
        &option,
    )
    .await
    .expect_err("a pipe is not a listener");
    match error {
        DaemonError::Start(error) => {
            assert_eq!(error.code, nazarick_core::error::ErrorCode::InvalidArgument);
            assert_eq!(error.details["field"], "handover", "{error:?}");
        }
        other => panic!("The error is not `Start`: {other}"),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_daemon_stops_and_frees_the_port() {
    let dir = tempdir();
    let (port, data_dir, stop, handle) = start(config_under(dir.path()));
    wait_for(&data_dir.join("admin.token")).await;

    stop_daemon(stop, handle).await;

    let listener = std::net::TcpListener::bind(("127.0.0.1", port)).expect("the port is free");
    drop(listener);
}
