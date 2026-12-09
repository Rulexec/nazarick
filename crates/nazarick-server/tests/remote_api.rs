//! The test of `RemoteApi` against the real router: a call through HTTP gives the same JSON
//! as the same call to `DirectApi`, and the same errors.
//!
//! The router listens on a free port of a task of the runtime. `RemoteApi` sends blocking
//! requests (ureq), thus the calls come from the test and the runtime has two threads.

use std::sync::Arc;
use std::time::{Duration, Instant};

use nazarick_app::api::{Api, Auth, DirectApi, RemoteApi};
use nazarick_app::clock::SystemClock;
use nazarick_app::dto::{
    AskInput, CreateItemRequest, ExportInput, GatesRequest, GetItemRequest, GraphRequest,
    HistoryRequest, IdentityRequest, ImportInput, ItemFormat, ListItemsRequest, LoadSkillRequest,
    PurgeInput, RestoreInput, SearchInput, Sort, StatusFilter, UndoInput, UpdateItemRequest,
};
use nazarick_app::use_cases::UseCases;
use nazarick_core::config::{
    Config, ExportFilter, ExportProfile, Flavor as ProfileFlavor, SourceConfig, SourceFormat,
};
use nazarick_core::error::ErrorCode;
use nazarick_core::model::Kind;
use nazarick_server::auth::AdminToken;
use nazarick_server::router;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::oneshot;

/// The limit of the wait for the first answer of the server.
const LIMIT: Duration = Duration::from_secs(10);

/// The time between two calls of the wait.
const STEP: Duration = Duration::from_millis(20);

/// A temporary directory of a test.
fn tempdir() -> tempfile::TempDir {
    tempfile::tempdir().expect("a temporary directory")
}

/// The request that makes the identity of an agent on the trunk `main`, with no gate.
fn identity_request() -> IdentityRequest {
    IdentityRequest {
        name: "agent-remote".to_string(),
        workspace: "ws".to_string(),
        branch: "main".to_string(),
        project: None,
        gate: None,
    }
}

/// The request that makes a task with two paragraphs and the title `Remote item`. The slug
/// comes from the title and must be unique: the second item needs `slug`.
fn item_request(slug: Option<&str>) -> CreateItemRequest {
    CreateItemRequest {
        kind: Kind::Task,
        title: "Remote item".to_string(),
        project: None,
        status: None,
        slug: slug.map(str::to_string),
        tags: None,
        fields: None,
        markdown: Some("First paragraph.\n\nSecond paragraph.".to_string()),
        relations: None,
        gate: None,
    }
}

/// The request of each item of the kind `Task`.
fn list_request() -> ListItemsRequest {
    ListItemsRequest {
        kind: Kind::Task,
        project: None,
        status: StatusFilter::default(),
        tags: None,
        related_to: None,
        limit: None,
        min_tokens: None,
        sort: Sort::default(),
    }
}

/// The request of the complete history.
fn history_request() -> HistoryRequest {
    HistoryRequest {
        item: None,
        identity: None,
        since: None,
        limit: None,
    }
}

/// The JSON of a value of a call.
fn json_of<T: serde::Serialize>(value: T) -> Value {
    serde_json::to_value(value).expect("the value is JSON")
}

/// The value with each number rounded to 6 decimals.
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

/// The fields of an item that must agree when two calls make the same item: the kind, the
/// title, the status, the version, the number of the blocks, and the `markdown` and `phantom`
/// of each block. The id, the times and the ids of the blocks differ for each new item.
fn stable_view(item: &Value) -> Value {
    let blocks = item["blocks"].as_array().expect("the blocks are a list");
    assert!(!blocks.is_empty(), "the item has its blocks");
    json!({
        "kind": item["kind"],
        "title": item["title"],
        "status": item["status"],
        "version": item["version"],
        "blocks": blocks
            .iter()
            .map(|block| json!({ "markdown": block["markdown"], "phantom": block["phantom"] }))
            .collect::<Vec<_>>(),
    })
}

/// Waits until the server answers a call of `describe`. The wait is at most 10 seconds. The
/// function gives the JSON of the answer.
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
async fn the_remote_api_gives_the_json_and_the_errors_of_the_direct_api() {
    let dir = tempdir();
    let data = dir.path().join("data");
    let out = data.join("export");
    let app = Arc::new(
        UseCases::open_configured(
            Config {
                exports: vec![ExportProfile {
                    name: "pages".to_string(),
                    flavor: ProfileFlavor::Obsidian,
                    to: out.clone(),
                    where_: ExportFilter::default(),
                    layout: Default::default(),
                    file_name: "{id}-{slug}.md".to_string(),
                }],
                sources: vec![SourceConfig {
                    name: "backup".to_string(),
                    format: SourceFormat::NazarickFull,
                    path: out,
                    glob: "**/*.md".to_string(),
                    exclude: Vec::new(),
                    markdown: None,
                }],
                ..Config::default().with_data_dir(data)
            },
            Arc::new(SystemClock),
            "tester",
        )
        .expect("the use cases"),
    );

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a listener on a free port");
    let port = listener
        .local_addr()
        .expect("the address of the listener")
        .port();
    let admin = AdminToken::new("admin-token-for-test".to_string());
    let app_server = app.clone();
    let admin_server = admin.clone();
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
    let direct = DirectApi::new(app.clone());
    let agent = Auth::Token;

    // 1. The server answers, and `describe` gives the same JSON.
    let describe = wait_for_server(&remote).await;
    assert_eq!(
        describe,
        json_of(Api::describe(&direct, &Auth::Human).expect("describe through DirectApi"))
    );

    // 2. `identity` gives a token, and `whoami` gives the same identity.
    let token = Api::identity(&remote, identity_request())
        .expect("identity through the daemon")
        .token;
    let whoami = Api::whoami(&remote, &agent(token.clone())).expect("whoami through the daemon");
    assert_eq!(
        json_of(whoami),
        json_of(Api::whoami(&direct, &agent(token.clone())).expect("whoami through DirectApi"))
    );

    // 3. `create_item` makes the same item through the two APIs.
    let item = Api::create_item(&remote, &agent(token.clone()), item_request(None))
        .expect("create_item through the daemon");
    let other = Api::create_item(
        &direct,
        &agent(token.clone()),
        item_request(Some("remote-item-2")),
    )
    .expect("create_item through DirectApi");
    assert_eq!(stable_view(&json_of(&item)), stable_view(&json_of(&other)));
    let id = item.id;
    assert_ne!(id, other.id);

    // 4. `list_items` gives the same JSON.
    assert_eq!(
        json_of(Api::list_items(&remote, &Auth::Human, list_request()).expect("list_items")),
        json_of(
            Api::list_items(&direct, &Auth::Human, list_request())
                .expect("list_items through DirectApi")
        )
    );

    // 5. `get_item` gives the same JSON.
    let request = GetItemRequest {
        item: id.to_string(),
        format: ItemFormat::Blocks,
        history: true,
        project: None,
    };
    assert_eq!(
        json_of(Api::get_item(&remote, &Auth::Human, request.clone()).expect("get_item")),
        json_of(Api::get_item(&direct, &Auth::Human, request).expect("get_item through DirectApi"))
    );

    // 6. `graph` gives the same JSON.
    let request = GraphRequest {
        item: id.to_string(),
        depth: Some(2),
        project: None,
    };
    assert_eq!(
        json_of(Api::graph(&remote, &Auth::Human, request.clone()).expect("graph")),
        json_of(Api::graph(&direct, &Auth::Human, request).expect("graph through DirectApi"))
    );

    // 7. `gates` gives the same JSON.
    assert_eq!(
        json_of(Api::gates(&remote, &Auth::Human, GatesRequest::default()).expect("gates")),
        json_of(
            Api::gates(&direct, &Auth::Human, GatesRequest::default())
                .expect("gates through DirectApi")
        )
    );

    // 7b. `search` gives the same JSON. The query finds the blocks of the two items.
    let request = SearchInput {
        query: "paragraph".to_string(),
        kinds: vec![Kind::Task],
        ..serde_json::from_str(r#"{"query":"","kinds":["task"]}"#).unwrap()
    };
    let through = Api::search(&remote, &Auth::Human, request.clone()).expect("search");
    assert!(!through.items.is_empty(), "the answer is not empty");
    // The parser of JSON of the daemon changes the last digits of a score, thus the
    // comparison rounds the numbers to 6 decimals.
    assert_eq!(
        rounded(json_of(through)),
        rounded(json_of(
            Api::search(&direct, &Auth::Human, request).expect("search through DirectApi")
        ))
    );

    // 7c. `ask` gives the same JSON, with its relations and its fallback.
    let request = AskInput {
        question: "paragraph".to_string(),
        kinds: vec![Kind::Task],
        projects: None,
        limit: None,
    };
    let through = Api::ask(&remote, &Auth::Human, request.clone()).expect("ask");
    assert_eq!(through.items.len(), 2, "the answer is not empty");
    assert!(through.fallback);
    assert_eq!(through.fallback_reason.as_deref(), Some("no_llm"));
    assert_eq!(
        rounded(json_of(through)),
        rounded(json_of(
            Api::ask(&direct, &Auth::Human, request).expect("ask through DirectApi")
        ))
    );

    // The same error for an empty question.
    let bad = AskInput {
        question: "  ".to_string(),
        kinds: Vec::new(),
        projects: None,
        limit: None,
    };
    let through = Api::ask(&remote, &Auth::Human, bad.clone()).expect_err("empty");
    let direct_error = Api::ask(&direct, &Auth::Human, bad).expect_err("empty");
    assert_eq!(through.code, ErrorCode::InvalidArgument);
    assert_eq!(
        (
            through.code,
            through.message.clone(),
            through.details.clone()
        ),
        (
            direct_error.code,
            direct_error.message,
            direct_error.details
        )
    );

    // 8. A conflict gives the same error: the code, the message and the details.
    let request = UpdateItemRequest {
        id,
        expected_version: 99,
        ops: vec![],
    };
    let conflict = Api::update_item(&remote, &agent(token.clone()), request.clone())
        .expect_err("version 99 is not the version of the item");
    assert_eq!(
        conflict.code,
        ErrorCode::Conflict,
        "the code of the conflict is `conflict`"
    );
    let same = Api::update_item(&direct, &agent(token.clone()), request)
        .expect_err("version 99 is not the version of the item");
    assert_eq!(conflict.code, same.code);
    assert_eq!(conflict.message, same.message);
    assert_eq!(conflict.details, same.details);

    // 9. An unknown token gives `unauthorized`.
    let error = Api::whoami(&remote, &Auth::Token("bad".to_string()))
        .expect_err("an unknown token gives an error");
    assert_eq!(error.code, ErrorCode::Unauthorized);

    // 10. The token of an agent is not the admin token.
    let remote2 =
        RemoteApi::new(&base, &token).expect("the remote API with the token of the agent");
    let error = Api::history(&remote2, history_request())
        .expect_err("the token of an agent does not open the admin routes");
    assert_eq!(error.code, ErrorCode::Unauthorized);
    assert_eq!(error.details["reason"], json!("not_admin"));

    // 11. The admin methods work with the admin token.
    let history = Api::history(&remote, history_request()).expect("history");
    let history = json_of(history);
    assert!(history["entries"].is_array(), "the history has the entries");
    assert_eq!(
        history,
        json_of(Api::history(&direct, history_request()).expect("history through DirectApi"))
    );

    // 12. `export` gives the same JSON. The export through `DirectApi` writes the files;
    //     the export through the daemon keeps them: the two reports are equal.
    let request = ExportInput {
        profile: "pages".to_string(),
        include_phantom: false,
        prune: false,
        dry_run: false,
    };
    let through = Api::export(&direct, request.clone()).expect("export through DirectApi");
    assert_eq!(through.written.len(), 2, "the export writes the two items");
    let remote_export = Api::export(&remote, request).expect("export through the daemon");
    assert_eq!(remote_export.written.len(), 0, "the files are there");
    assert_eq!(
        remote_export.unchanged.len(),
        through.written.len(),
        "the same files are kept"
    );
    // An unknown profile gives the same error through the two APIs.
    let unknown = || ExportInput {
        profile: "nope".to_string(),
        include_phantom: false,
        prune: false,
        dry_run: false,
    };
    let error = Api::export(&remote, unknown()).expect_err("an unknown profile");
    assert_eq!(error.code, ErrorCode::NotFound);
    assert_eq!(
        error.code,
        Api::export(&direct, unknown())
            .expect_err("an unknown profile through DirectApi")
            .code
    );

    // 13. `import` works through the daemon. The items of the two files exist in this
    //     database: each run finds them, fails on no file, and makes its snapshot.
    let request = ImportInput {
        source: "backup".to_string(),
        dry_run: false,
        replace: false,
    };
    let through = Api::import(&remote, request.clone()).expect("import through the daemon");
    assert_eq!(through.files.len(), 2, "{:?}", through.counts);
    assert_eq!(
        through.counts.failed, 0,
        "the remote import fails on no file"
    );
    assert!(
        through.snapshot.is_some(),
        "the remote import makes a snapshot"
    );
    let same = Api::import(&direct, request).expect("import through DirectApi");
    assert_eq!(
        through.counts, same.counts,
        "the two runs give the same counts"
    );
    assert!(
        same.snapshot.is_some(),
        "the direct import makes a snapshot"
    );
    assert_eq!(json_of(&through)["format"], json!("nazarick-full"));

    // 14. The admin operations of the recovery give the same JSON through the two APIs,
    //     and the same errors. The plans change nothing, thus the two calls are equal.
    let old = "2000-01-01";
    let restore = || RestoreInput {
        to: Some(old.to_string()),
        item: None,
        snapshot: None,
        apply: false,
    };
    assert_eq!(
        json_of(Api::restore(&remote, restore()).expect("restore through the daemon")),
        json_of(Api::restore(&direct, restore()).expect("restore through DirectApi"))
    );
    let undo = || UndoInput {
        identity: "agent-remote".to_string(),
        since: old.to_string(),
        apply: false,
    };
    assert_eq!(
        json_of(Api::undo(&remote, undo()).expect("undo through the daemon")),
        json_of(Api::undo(&direct, undo()).expect("undo through DirectApi"))
    );
    let purge = || PurgeInput { apply: false };
    assert_eq!(
        json_of(Api::purge(&remote, purge()).expect("purge through the daemon")),
        json_of(Api::purge(&direct, purge()).expect("purge through DirectApi"))
    );

    // `snapshot` makes one snapshot through the daemon: the file is there, and the list is
    // the same through the two APIs, with the new snapshot first.
    let before = Api::snapshots(&direct)
        .expect("the list through DirectApi")
        .snapshots
        .len();
    let snapshot = Api::snapshot(&remote).expect("snapshot through the daemon");
    assert_eq!(snapshot.reason, "manual");
    assert!(snapshot.path.is_file(), "the file of the snapshot");
    let through = Api::snapshots(&remote).expect("the list through the daemon");
    let same = Api::snapshots(&direct).expect("the list through DirectApi");
    assert_eq!(json_of(&through), json_of(&same));
    assert_eq!(through.snapshots.len(), before + 1);
    assert_eq!(through.snapshots[0], snapshot);

    // The errors agree: `restore` with `snapshot` gives `conflict`, and a request with
    // neither `to` nor `snapshot` gives `invalid_argument`.
    let with_snapshot = RestoreInput {
        snapshot: Some("/tmp/x.db".to_string()),
        ..restore()
    };
    for (remote_error, direct_error) in [
        (
            Api::restore(&remote, with_snapshot.clone()).expect_err("conflict through the daemon"),
            Api::restore(&direct, with_snapshot).expect_err("conflict through DirectApi"),
        ),
        (
            Api::restore(&remote, RestoreInput::default()).expect_err("invalid through the daemon"),
            Api::restore(&direct, RestoreInput::default()).expect_err("invalid through DirectApi"),
        ),
    ] {
        assert_eq!(remote_error.code, direct_error.code);
        assert_eq!(remote_error.message, direct_error.message);
    }

    // 15. `load_skill` gives the same JSON, and the same error for an unknown skill. The
    //     skill is made here: the export and the import of the steps 12 and 13 count the
    //     items of the database.
    let skill = CreateItemRequest {
        kind: Kind::Skill,
        title: "Remote skill".to_string(),
        project: None,
        status: None,
        slug: Some("remote-skill".to_string()),
        tags: None,
        fields: None,
        markdown: Some("# A skill\n\nThe instructions.".to_string()),
        relations: None,
        gate: None,
    };
    Api::create_item(&direct, &Auth::Human, skill).expect("the skill through DirectApi");
    let load = |skill: &str| LoadSkillRequest {
        skill: skill.to_string(),
        project: None,
    };
    assert_eq!(
        json_of(Api::load_skill(&remote, &Auth::Human, load("remote-skill")).expect("load_skill")),
        json_of(
            Api::load_skill(&direct, &Auth::Human, load("remote-skill"))
                .expect("load_skill through DirectApi")
        )
    );
    assert_eq!(
        json_of(
            Api::load_skill(&remote, &Auth::Human, load("no-such-skill"))
                .expect_err("an unknown skill")
        ),
        json_of(
            Api::load_skill(&direct, &Auth::Human, load("no-such-skill"))
                .expect_err("an unknown skill through DirectApi")
        )
    );

    tx.send(()).expect("the server receives the stop");
    task.await.expect("the task of the server does not panic");
}
