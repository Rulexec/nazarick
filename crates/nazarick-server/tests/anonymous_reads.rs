//! The reads without an identity through [`RemoteApi`] and the daemon: the credential
//! [`Auth::Anonymous`] sends no header, the daemon answers as `DirectApi` does, and each
//! method that is not a read gives `unauthorized` with the reason `missing`.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use nazarick_app::api::{Api, Auth, DirectApi, RemoteApi};
use nazarick_app::clock::SystemClock;
use nazarick_app::dto::{
    AskInput, CreateItemRequest, DeleteItemRequest, DiscardGateRequest, GatesRequest,
    GetItemRequest, GetItemResponse, GraphRequest, ListItemsRequest, LoadSkillRequest,
    ReleaseGateRequest, RenameGateRequest, SearchInput, StatusFilter, UndeleteItemRequest,
    UpdateItemRequest,
};
use nazarick_app::use_cases::UseCases;
use nazarick_core::config::{Config, ProjectConfig};
use nazarick_core::error::{ErrorCode, Result};
use nazarick_core::model::Kind;
use nazarick_server::auth::AdminToken;
use nazarick_server::router;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::oneshot;

/// The time limit for the start of the daemon.
const LIMIT: Duration = Duration::from_secs(10);

/// The time between two calls that wait for the daemon.
const STEP: Duration = Duration::from_millis(20);

/// The config of the test: the project `open` accepts the reads without an identity, and the
/// project `secret` refuses them.
fn config() -> Config {
    let mut projects = BTreeMap::new();
    for (name, anonymous_reads) in [("open", true), ("secret", false)] {
        projects.insert(
            name.to_string(),
            ProjectConfig {
                trunk: "main".to_string(),
                workspaces: Vec::new(),
                anonymous_reads,
                ..ProjectConfig::default()
            },
        );
    }
    Config {
        projects,
        ..Config::default()
    }
}

/// A request of `create_item` for a memory of the project `project`.
fn memory(project: &str) -> CreateItemRequest {
    CreateItemRequest {
        kind: Kind::Memory,
        title: format!("The {project} memory"),
        project: Some(project.to_string()),
        status: None,
        slug: None,
        tags: None,
        fields: None,
        markdown: Some(format!("The body of the {project} memory.")),
        relations: None,
        gate: None,
    }
}

/// The request of each memory.
fn list() -> ListItemsRequest {
    ListItemsRequest {
        kind: Kind::Memory,
        project: None,
        status: StatusFilter::All,
        tags: None,
        related_to: None,
        limit: None,
        min_tokens: None,
        sort: Default::default(),
    }
}

/// The request of `get_item` or `graph` for the item `item`.
fn of(item: &str) -> (GetItemRequest, GraphRequest) {
    (
        GetItemRequest {
            item: item.to_string(),
            format: Default::default(),
            history: false,
            project: None,
        },
        GraphRequest {
            item: item.to_string(),
            depth: None,
            project: None,
        },
    )
}

/// The request of a search or of `ask` for the word `memory`.
fn question() -> (SearchInput, AskInput) {
    (
        serde_json::from_str(r#"{"query":"memory","kinds":["memory"]}"#).unwrap(),
        AskInput {
            question: "memory".to_string(),
            kinds: vec![Kind::Memory],
            projects: None,
            limit: None,
        },
    )
}

fn json_of<T: serde::Serialize>(value: T) -> Value {
    serde_json::to_value(value).expect("the value is JSON")
}

/// The value with each number rounded to 6 decimals: the parser of JSON of the daemon changes
/// the last digits of a score.
fn rounded(value: Value) -> Value {
    match value {
        Value::Number(number) => number
            .as_f64()
            .map(|float| json!((float * 1e6).round() / 1e6))
            .unwrap_or(Value::Number(number)),
        Value::Array(values) => Value::Array(values.into_iter().map(rounded).collect()),
        Value::Object(values) => {
            Value::Object(values.into_iter().map(|(k, v)| (k, rounded(v))).collect())
        }
        value => value,
    }
}

/// Waits for the daemon and gives the JSON of its `describe` for the human.
async fn wait_for_server(remote: &RemoteApi) -> Value {
    let limit = Instant::now() + LIMIT;
    loop {
        if let Ok(output) = Api::describe(remote, &Auth::Human) {
            return json_of(output);
        }
        assert!(Instant::now() < limit, "the server does not answer");
        tokio::time::sleep(STEP).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_reads_without_an_identity_through_the_daemon_are_the_reads_of_the_direct_api() {
    let dir = tempfile::tempdir().unwrap();
    let app = Arc::new(
        UseCases::open(
            &dir.path().join("nazarick.db"),
            "tester",
            None,
            config(),
            Arc::new(SystemClock),
        )
        .expect("the use cases"),
    );
    let direct = DirectApi::new(app.clone());
    let open = Api::create_item(&direct, &Auth::Human, memory("open"))
        .expect("the item of `open`")
        .id;
    let open_text = open.0.to_string();
    let secret = Api::create_item(&direct, &Auth::Human, memory("secret"))
        .expect("the item of `secret`")
        .id
        .0
        .to_string();

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a listener on a free port");
    let port = listener.local_addr().expect("the address").port();
    let admin = AdminToken::new("admin-token-for-test".to_string());
    let admin_server = admin.clone();
    let app_server = app.clone();
    let (tx, rx) = oneshot::channel::<()>();
    let task = tokio::spawn(async move {
        axum::serve(
            listener,
            router(Arc::new(DirectApi::new(app_server)), admin_server),
        )
        .with_graceful_shutdown(async {
            rx.await.ok();
        })
        .await
        .expect("the server runs until the stop");
    });
    let base = format!("http://127.0.0.1:{port}");
    let remote = RemoteApi::new(&base, admin.as_str()).expect("the remote API");
    let describe = wait_for_server(&remote).await;
    let anonymous = Auth::Anonymous;

    // 1. `describe` with no token: the same answer through the two APIs.
    assert_eq!(
        json_of(Api::describe(&remote, &anonymous).expect("describe with no token")),
        describe
    );

    // 2. The 5 other reads with no token: the same JSON through the two APIs. The answer
    // has the item of `open` and no item of `secret`.
    let (get_open, graph_open) = of(&open_text);
    let (get_secret, _) = of(&secret);
    let (search, ask) = question();
    for (method, through, local) in [
        (
            "list_items",
            json_of(Api::list_items(&remote, &anonymous, list()).expect("list_items")),
            json_of(Api::list_items(&direct, &anonymous, list()).expect("list_items")),
        ),
        (
            "get_item",
            json_of(Api::get_item(&remote, &anonymous, get_open.clone()).expect("get_item")),
            json_of(Api::get_item(&direct, &anonymous, get_open).expect("get_item")),
        ),
        (
            "graph",
            json_of(Api::graph(&remote, &anonymous, graph_open.clone()).expect("graph")),
            json_of(Api::graph(&direct, &anonymous, graph_open).expect("graph")),
        ),
        (
            "search",
            json_of(Api::search(&remote, &anonymous, search.clone()).expect("search")),
            json_of(Api::search(&direct, &anonymous, search).expect("search")),
        ),
        (
            "ask",
            json_of(Api::ask(&remote, &anonymous, ask.clone()).expect("ask")),
            json_of(Api::ask(&direct, &anonymous, ask).expect("ask")),
        ),
    ] {
        assert_eq!(rounded(through), rounded(local.clone()), "{method}");
        assert!(!local.to_string().contains("secret"), "{method}: {local}");
        assert!(local.to_string().contains(&open_text), "{method}: {local}");
    }
    // The hidden item is not there through the daemon: the error of an unknown item.
    let error =
        Api::get_item(&remote, &anonymous, get_secret).expect_err("the hidden item is not there");
    assert_eq!(error.code, ErrorCode::NotFound, "{error:?}");

    // 2b. `load_skill` with no token: the same JSON through the two APIs for a skill of the
    // project `open`. A skill of the project `secret` gives the error of an unknown slug.
    let skill = |slug: &str, project: &str| CreateItemRequest {
        kind: Kind::Skill,
        title: format!("The {project} skill"),
        project: Some(project.to_string()),
        status: None,
        slug: Some(slug.to_string()),
        tags: None,
        fields: None,
        markdown: Some("# A skill".to_string()),
        relations: None,
        gate: None,
    };
    Api::create_item(&direct, &Auth::Human, skill("open-skill", "open"))
        .expect("the skill of `open`");
    Api::create_item(&direct, &Auth::Human, skill("secret-skill", "secret"))
        .expect("the skill of `secret`");
    let load = |slug: &str| LoadSkillRequest {
        skill: slug.to_string(),
        project: None,
    };
    assert_eq!(
        json_of(Api::load_skill(&remote, &anonymous, load("open-skill")).expect("load_skill")),
        json_of(
            Api::load_skill(&direct, &anonymous, load("open-skill"))
                .expect("load_skill through DirectApi")
        )
    );
    let error = Api::load_skill(&remote, &anonymous, load("secret-skill"))
        .expect_err("the hidden skill is not there");
    assert_eq!(error.code, ErrorCode::NotFound, "{error:?}");
    assert_eq!(
        error.details,
        json!({ "what": "skill", "id": "secret-skill" })
    );
    // The human reads it through the daemon.
    Api::get_item(
        &remote,
        &Auth::Human,
        GetItemRequest {
            item: secret,
            format: Default::default(),
            history: false,
            project: None,
        },
    )
    .expect("the human reads the hidden item");

    // A slug that is in the hidden project and in `open`: a read without an identity gets
    // the item of `open`, and the hidden candidate is not in the answers.
    let mut shared = memory("open");
    shared.slug = Some("shared".to_string());
    let shared_open = Api::create_item(&direct, &Auth::Human, shared.clone())
        .expect("the item of `open`")
        .id;
    shared.project = Some("secret".to_string());
    let shared_secret = Api::create_item(&direct, &Auth::Human, shared)
        .expect("the item of `secret`")
        .id;
    let by_slug = GetItemRequest {
        item: "shared".to_string(),
        format: Default::default(),
        history: false,
        project: None,
    };
    let item = Api::get_item(&remote, &anonymous, by_slug.clone()).expect("the item of `open`");
    let GetItemResponse::Full(item) = item else {
        panic!("the format is `blocks`");
    };
    assert_eq!(item.id, shared_open);
    let error = Api::get_item(
        &remote,
        &anonymous,
        GetItemRequest {
            project: Some("secret".to_string()),
            ..by_slug.clone()
        },
    )
    .expect_err("the hidden project is not an answer");
    assert_eq!(error.code, ErrorCode::NotFound, "{error:?}");
    let error = Api::get_item(&remote, &Auth::Human, by_slug).expect_err("two candidates");
    assert_eq!(error.code, ErrorCode::InvalidArgument, "{error:?}");
    let candidates = error.details["candidates"]
        .as_array()
        .expect("the candidates");
    assert_eq!(
        candidates
            .iter()
            .map(|candidate| candidate["id"].clone())
            .collect::<Vec<_>>(),
        [json!(shared_open), json!(shared_secret)],
        "{error:?}"
    );

    // 3. Each method that is not a read gives `unauthorized` with the reason `missing`.
    let open_id = open;
    let version = 1;
    let calls: Vec<(&str, Result<()>)> = vec![
        ("whoami", Api::whoami(&remote, &anonymous).map(|_| ())),
        (
            "create_item",
            Api::create_item(&remote, &anonymous, memory("open")).map(|_| ()),
        ),
        (
            "update_item",
            Api::update_item(
                &remote,
                &anonymous,
                UpdateItemRequest {
                    id: open_id,
                    expected_version: version,
                    ops: vec![],
                },
            )
            .map(|_| ()),
        ),
        (
            "delete_item",
            Api::delete_item(
                &remote,
                &anonymous,
                DeleteItemRequest {
                    id: open_id,
                    expected_version: version,
                },
            )
            .map(|_| ()),
        ),
        (
            "undelete_item",
            Api::undelete_item(&remote, &anonymous, UndeleteItemRequest { id: open_id })
                .map(|_| ()),
        ),
        (
            "gates",
            Api::gates(&remote, &anonymous, GatesRequest::default()).map(|_| ()),
        ),
        (
            "release_gate",
            Api::release_gate(
                &remote,
                &anonymous,
                ReleaseGateRequest {
                    gates: vec!["g1".to_string()],
                },
            )
            .map(|_| ()),
        ),
        (
            "discard_gate",
            Api::discard_gate(
                &remote,
                &anonymous,
                DiscardGateRequest {
                    gates: vec!["g1".to_string()],
                    dry_run: true,
                },
            )
            .map(|_| ()),
        ),
        (
            "rename_gate",
            Api::rename_gate(
                &remote,
                &anonymous,
                RenameGateRequest {
                    from: "g1".to_string(),
                    to: "g2".to_string(),
                },
            )
            .map(|_| ()),
        ),
    ];
    for (method, result) in calls {
        let error = result.expect_err("the method refuses the credential without a token");
        assert_eq!(error.code, ErrorCode::Unauthorized, "{method}: {error:?}");
        assert_eq!(error.details["reason"], "missing", "{method}: {error:?}");
    }
    // The database has no change: the four items are there, with their version.
    let items = Api::list_items(&remote, &Auth::Human, list())
        .expect("list_items")
        .items;
    assert_eq!(items.len(), 4);

    tx.send(()).expect("the server stops");
    task.await.expect("the server stops");
}
