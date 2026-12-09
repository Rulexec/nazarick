//! The tests of the reload of the config: the daemon reads its config file again while it
//! runs (`nazarick-ctl reload`).
//!
//! The log level at a reload has its own file, `reload_log_level.rs`: the subscriber of
//! `tracing` is global for one process.

mod common;

use common::{
    ConfigFile, PROJECT_DEMO, config_under, free_port, start, start_with_file, stop_daemon,
    tempdir, wait_for,
};
use nazarick_app::api::{Api, Auth, RemoteApi};
use nazarick_app::dto::{CreateItemRequest, IdentityRequest};
use nazarick_core::error::ErrorCode;
use nazarick_core::model::Kind;
use tokio::net::TcpStream;
use tokio::task::JoinHandle;

/// Starts a daemon from the file `file`, waits for the admin token, and gives the client,
/// the sender that stops the daemon, and the task of the daemon.
async fn daemon(
    file: &ConfigFile,
) -> (
    RemoteApi,
    tokio::sync::oneshot::Sender<()>,
    JoinHandle<common::DaemonResult>,
) {
    let (port, data_dir, stop, handle) = start_with_file(file.path.clone(), file.load());
    let token_path = data_dir.join("admin.token");
    wait_for(&token_path).await;
    let token = std::fs::read_to_string(&token_path).expect("the admin token");
    let remote =
        RemoteApi::new(&format!("http://127.0.0.1:{port}"), token.trim()).expect("the client");
    (remote, stop, handle)
}

/// The request of `identity` for the project `demo`, on a trunk.
fn identity_for_demo() -> IdentityRequest {
    IdentityRequest {
        name: "nova".to_string(),
        workspace: "/ws/demo".to_string(),
        branch: "main".to_string(),
        project: Some("demo".to_string()),
        gate: None,
    }
}

/// The keys of a list of changes.
fn keys(changes: &[nazarick_core::config::ConfigChange]) -> Vec<&str> {
    changes.iter().map(|change| change.key.as_str()).collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_project_is_unknown_then_known_after_the_reload() {
    let file = ConfigFile::new();
    let (remote, stop, handle) = daemon(&file).await;

    // The project `demo` is not configured.
    let error = remote.identity(identity_for_demo()).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(error.details["field"], "project");

    file.write(PROJECT_DEMO, "info");
    let report = remote.reload().expect("the reload applies");
    assert_eq!(report.path, file.path.display().to_string());
    assert_eq!(keys(&report.changed), ["projects.demo"]);
    assert_eq!(report.changed[0].old, None);
    assert!(report.restart.is_empty(), "{:?}", report.restart);

    let response = remote
        .identity(identity_for_demo())
        .expect("the project is known");
    assert_eq!(response.identity.project.as_deref(), Some("demo"));
    let described = remote.describe(&Auth::Human).expect("describe");
    assert_eq!(described.projects.len(), 1);
    assert_eq!(described.projects[0].name, "demo");
    assert_eq!(described.projects[0].trunk, "main");

    // A second reload with the same file changes no key.
    let report = remote.reload().expect("the reload applies");
    assert!(report.changed.is_empty(), "{:?}", report.changed);

    stop_daemon(stop, handle).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_bad_file_changes_nothing() {
    let file = ConfigFile::new();
    file.write(PROJECT_DEMO, "info");
    let (remote, stop, handle) = daemon(&file).await;

    // The trunk is empty: `Config::load` refuses the file.
    file.write("projects:\n  demo:\n    trunk: ''\n", "info");
    let error = remote.reload().expect_err("the bad file is refused");
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert!(
        error.message.contains(&file.path.display().to_string())
            && error.message.contains("projects.demo.trunk"),
        "{}",
        error.message
    );
    // The daemon keeps its config: the project `demo` is still known.
    remote
        .identity(identity_for_demo())
        .expect("the daemon keeps its config");

    // A file that is not valid YAML is refused too.
    std::fs::write(&file.path, "projects: [").expect("the config file is written");
    let error = remote.reload().expect_err("the bad file is refused");
    assert!(
        error.message.contains(&file.path.display().to_string()),
        "{}",
        error.message
    );
    remote
        .identity(identity_for_demo())
        .expect("the daemon keeps its config");

    // A good file after that applies.
    file.write("projects:\n  demo:\n    trunk: trunk\n", "info");
    let report = remote.reload().expect("the reload applies");
    assert_eq!(keys(&report.changed), ["projects.demo.trunk"]);

    stop_daemon(stop, handle).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_that_removes_a_project_in_use_is_refused() {
    let file = ConfigFile::new();
    file.write(PROJECT_DEMO, "info");
    let (remote, stop, handle) = daemon(&file).await;

    let item = remote
        .create_item(
            &Auth::Human,
            CreateItemRequest {
                kind: Kind::Doc,
                title: "A document".to_string(),
                project: Some("demo".to_string()),
                status: None,
                slug: None,
                tags: None,
                fields: None,
                markdown: None,
                relations: None,
                gate: None,
            },
        )
        .expect("the item is created");

    file.write("", "info");
    let error = remote.reload().expect_err("the file is refused");
    assert_eq!(error.code, ErrorCode::Conflict);
    assert!(
        error
            .message
            .starts_with("The config removes values that the items use."),
        "{}",
        error.message
    );
    assert_eq!(
        error.details["in_use"],
        serde_json::json!({
            "projects": [{ "name": "demo", "count": 1 }],
            "statuses": [],
            "fields": [],
            "relation_types": [],
        })
    );
    let described = remote.describe(&Auth::Human).expect("describe");
    assert_eq!(described.projects.len(), 1);
    assert_eq!(item.project.as_deref(), Some("demo"));

    stop_daemon(stop, handle).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_key_of_the_start_is_reported_and_does_not_change() {
    let file = ConfigFile::new();
    let (remote, stop, handle) = daemon(&file).await;

    // Another web port in the file. The daemon keeps the port of its start.
    let mut other = free_port();
    while other == file.port || other == file.web_port {
        other = free_port();
    }
    file.write_on_web_port("", "info", other);
    let report = remote.reload().expect("the reload applies");
    assert!(report.changed.is_empty(), "{:?}", report.changed);
    assert_eq!(keys(&report.restart), ["server.web_port"]);
    let other_text = other.to_string();
    assert_eq!(report.restart[0].new.as_deref(), Some(other_text.as_str()));

    // The daemon still listens on the port of its start, and not on the new port.
    TcpStream::connect(("127.0.0.1", file.web_port))
        .await
        .expect("the web port of the start accepts a connection");
    assert!(
        TcpStream::connect(("127.0.0.1", other)).await.is_err(),
        "the new web port refuses the connection"
    );

    stop_daemon(stop, handle).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_daemon_with_no_config_file_gives_not_found_for_the_reload() {
    let dir = tempdir();
    let (port, data_dir, stop, handle) = start(config_under(dir.path()));
    let token_path = data_dir.join("admin.token");
    wait_for(&token_path).await;
    let token = std::fs::read_to_string(&token_path).expect("the admin token");
    let remote =
        RemoteApi::new(&format!("http://127.0.0.1:{port}"), token.trim()).expect("the client");

    let error = remote.reload().expect_err("the daemon has no config file");
    assert_eq!(error.code, ErrorCode::NotFound);
    assert!(error.message.contains("reload"), "{}", error.message);

    stop_daemon(stop, handle).await;
}
