//! The tests of the REST router of the daemon. The router runs in the process: no test needs a
//! port.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Method, Request};
use http_body_util::BodyExt;
use nazarick_app::api::{Api, DirectApi};
use nazarick_app::clock::SystemClock;
use nazarick_app::use_cases::UseCases;
use nazarick_core::config::{
    Config, ExportFilter, ExportProfile, Flavor, ImportKey, LinksRule, MarkdownSource, ProjectRule,
    SourceConfig, SourceFormat, StatusRule, TitleRule,
};
use nazarick_core::error::ErrorCode;
use nazarick_core::model::Kind;
use nazarick_server::auth::AdminToken;
use nazarick_server::router;
use serde_json::{Value, json};
use tower::ServiceExt;

/// The names of the eight kinds of the default schema, as `validate` lists them.
const KINDS: [&str; 8] = [
    "task", "plan", "ticket", "branch", "pr", "memory", "skill", "doc",
];

/// The admin token of the tests.
const ADMIN: &str = "the-admin-token-of-the-tests";

/// A router on a database in a temporary directory. The directory lives as long as the router.
struct Test {
    router: axum::Router,
    _dir: tempfile::TempDir,
}

/// Opens the router on a new database, with the default config.
fn open() -> Test {
    open_with(|_| Config::default())
}

/// Opens the router on a new database in a temporary directory. `config` gets the path of
/// the directory and gives the config; the directory lives as long as the router.
fn open_with(config: impl FnOnce(&std::path::Path) -> Config) -> Test {
    let dir = tempfile::tempdir().unwrap();
    let use_cases = UseCases::open(
        &dir.path().join("nazarick.db"),
        "tester",
        None,
        config(dir.path()),
        Arc::new(SystemClock),
    )
    .unwrap();
    let api: Arc<dyn Api> = Arc::new(DirectApi::new(Arc::new(use_cases)));
    Test {
        router: router(api, AdminToken::new(ADMIN.to_string())),
        _dir: dir,
    }
}

impl Test {
    /// Sends the request. `authorization` is the value of the header `Authorization`. The
    /// function gives the status and the JSON of the body (`null` when the body is not JSON).
    async fn request(
        &self,
        method: Method,
        path: &str,
        authorization: Option<String>,
        body: &str,
    ) -> (u16, Value) {
        let mut request = Request::builder().method(method).uri(path);
        if let Some(authorization) = authorization {
            request = request.header("authorization", authorization);
        }
        let response = self
            .router
            .clone()
            .oneshot(request.body(Body::from(body.to_string())).unwrap())
            .await
            .unwrap();
        let status = response.status().as_u16();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, json)
    }

    /// Sends `POST path` with the bearer `token`, when `token` is `Some`.
    async fn call(&self, path: &str, token: Option<&str>, body: &str) -> (u16, Value) {
        let authorization = token.map(|token| format!("Bearer {token}"));
        self.request(Method::POST, path, authorization, body).await
    }

    /// Sends `POST /v1/<method>` with the bearer `token`. The status must be `200`.
    async fn ok(&self, method: &str, token: &str, body: Value) -> Value {
        let (status, json) = self
            .call(&format!("/v1/{method}"), Some(token), &body.to_string())
            .await;
        assert_eq!(status, 200, "{method}: {json}");
        json
    }

    /// Makes an agent identity that picks the gate `gate`, and gives its token. A trunk cannot
    /// pick a gate: the identity is then on the branch `feature`.
    async fn agent(&self, gate: Option<&str>) -> String {
        let branch = if gate.is_some() { "feature" } else { "main" };
        let mut request = json!({ "name": "agent", "workspace": "ws", "branch": branch });
        if let Some(gate) = gate {
            request["gate"] = json!(gate);
        }
        let (status, response) = self.call("/v1/identity", None, &request.to_string()).await;
        assert_eq!(status, 200, "{response}");
        response["token"]
            .as_str()
            .expect("the token of the identity")
            .to_string()
    }

    /// Makes an item of the kind `memory` and gives its JSON.
    async fn item(&self, token: &str) -> Value {
        self.ok(
            "create_item",
            token,
            json!({ "kind": "memory", "title": "A note" }),
        )
        .await
    }
}

/// The object `error` of the body. It has exactly the keys `code`, `message` and `details`.
fn error_of(body: &Value) -> &Value {
    let error = &body["error"];
    let Some(object) = error.as_object() else {
        panic!("the body has no error object: {body}");
    };
    let keys: BTreeSet<&str> = object.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        BTreeSet::from(["code", "details", "message"]),
        "{body}"
    );
    error
}

/// Checks that the answer is the error of the status `status` and of the code `code`, and gives
/// its object `error`.
fn is_error(answer: (u16, Value), status: u16, code: &str) -> Value {
    assert_eq!(answer.0, status, "{}", answer.1);
    let error = error_of(&answer.1);
    assert_eq!(error["code"], code, "{}", answer.1);
    error.clone()
}

/// The message of the error contains the reason `reason`.
fn has_reason(error: Value, reason: &str) {
    let message = error["message"].as_str().expect("the message of the error");
    assert!(message.contains(reason), "{error}");
}

#[tokio::test]
async fn get_item_with_project_gives_the_item_of_that_project_and_a_slug_of_two_projects_is_invalid()
 {
    // Two projects with the same slug.
    let test = open_with(|_| {
        let mut config = Config::default();
        for project in ["nazarick", "sample_app", "journal"] {
            config.projects.insert(
                project.to_string(),
                nazarick_core::config::ProjectConfig {
                    trunk: "main".to_string(),
                    ..Default::default()
                },
            );
        }
        config
    });
    let token = test.agent(None).await;
    let make = |project: &str| {
        json!({
            "kind": "doc", "title": "List", "slug": "todo-list", "project": project,
            "markdown": "# List",
        })
    };
    let first = test.ok("create_item", &token, make("nazarick")).await;
    let second = test.ok("create_item", &token, make("sample_app")).await;
    assert_ne!(first["id"], second["id"]);

    // The slug alone is in two projects: the error gives the candidates.
    let answer = test
        .call("/v1/get_item", Some(&token), r#"{"item":"todo-list"}"#)
        .await;
    let error = is_error(answer, 400, "invalid_argument");
    assert_eq!(
        error["details"],
        json!({
            "field": "item",
            "candidates": [
                { "id": first["id"], "project": "nazarick" },
                { "id": second["id"], "project": "sample_app" },
            ],
        }),
        "{error}"
    );

    // `project` selects the item of that project.
    for (project, item) in [("nazarick", &first), ("sample_app", &second)] {
        let body = json!({ "item": "todo-list", "project": project });
        let found = test.ok("get_item", &token, body).await;
        assert_eq!(found["id"], item["id"], "{project}");
        assert_eq!(found["project"], project, "{project}");
    }
    // A project that does not have the slug gives `not_found`.
    let answer = test
        .call(
            "/v1/get_item",
            Some(&token),
            r#"{"item":"todo-list","project":"journal"}"#,
        )
        .await;
    let error = is_error(answer, 404, "not_found");
    assert_eq!(
        error["details"],
        json!({ "what": "item", "id": "todo-list", "project": "journal" }),
        "{error}"
    );
    assert_eq!(
        error["message"], "item not found: todo-list in the project journal",
        "{error}"
    );
}

#[tokio::test]
async fn each_method_gives_200() {
    let test = open();
    // An identity that picks a gate makes the gate. A trunk cannot pick a gate.
    let gated = test.agent(Some("review")).await;
    let token = test.agent(None).await;
    let item = test.item(&token).await;
    let slug = item["slug"].clone();

    test.ok("whoami", &token, json!({})).await;
    test.ok("describe", &token, json!({})).await;
    test.ok("list_items", &token, json!({ "kind": "memory" }))
        .await;
    test.ok("get_item", &token, json!({ "item": slug })).await;
    test.ok("graph", &token, json!({ "item": slug })).await;
    let skill = test
        .ok(
            "create_item",
            &token,
            json!({ "kind": "skill", "title": "A skill", "slug": "a-skill" }),
        )
        .await;
    test.ok("load_skill", &token, json!({ "skill": skill["slug"] }))
        .await;

    let id = item["id"].clone();
    let updated = test
        .ok(
            "update_item",
            &token,
            json!({ "id": id, "expected_version": item["version"], "ops": [] }),
        )
        .await;
    test.ok(
        "delete_item",
        &token,
        json!({ "id": id, "expected_version": updated["version"] }),
    )
    .await;
    test.ok("undelete_item", &token, json!({ "id": id })).await;

    let gates = test.ok("gates", &gated, json!({})).await;
    assert_eq!(gates["gates"][0]["label"], "review", "{gates}");
    test.ok(
        "rename_gate",
        &gated,
        json!({ "from": "review", "to": "draft" }),
    )
    .await;
    let discarded = test
        .ok("discard_gate", &gated, json!({ "gates": ["draft"] }))
        .await;
    assert_eq!(discarded["dry_run"], true, "{discarded}");
    test.ok("release_gate", &gated, json!({ "gates": ["draft"] }))
        .await;

    let history = test.ok("admin/history", ADMIN, json!({})).await;
    assert!(
        !history["entries"]
            .as_array()
            .expect("the entries")
            .is_empty()
    );
    // The release of an identity closes its token.
    let released = test
        .ok("admin/identity_release", ADMIN, json!({ "target": token }))
        .await;
    assert_eq!(released["released"], 1, "{released}");
    let answer = test.call("/v1/whoami", Some(&token), "{}").await;
    is_error(answer, 401, "unauthorized");
}

#[tokio::test]
async fn search_gives_the_answer_and_refuses_a_bad_request() {
    let test = open();
    let token = test.agent(None).await;
    test.ok(
        "create_item",
        &token,
        json!({
            "kind": "task",
            "title": "Workforce filter",
            "markdown": "The workforceFilterStore keeps the filters.",
        }),
    )
    .await;
    // An item that the query does not find.
    test.item(&token).await;

    // The answer has the block that has the word.
    let answer = test
        .ok(
            "search",
            &token,
            json!({ "query": "workforce", "kinds": ["task"] }),
        )
        .await;
    assert_eq!(answer["items"].as_array().unwrap().len(), 1, "{answer}");
    let item = &answer["items"][0];
    assert_eq!(item["title"], "Workforce filter", "{answer}");
    assert_eq!(item["blocks"].as_array().unwrap().len(), 1, "{answer}");
    assert_eq!(item["blocks"][0]["matched"][0]["how"], "exact", "{answer}");

    // The human identity searches with the admin token.
    let answer = test
        .ok(
            "search",
            ADMIN,
            json!({ "query": "workforce", "kinds": ["task"] }),
        )
        .await;
    assert_eq!(answer["items"].as_array().unwrap().len(), 1, "{answer}");

    // A body without a kind gives `invalid_argument` with the list of the kinds.
    let answer = test
        .call("/v1/search", Some(&token), r#"{"query":"workforce"}"#)
        .await;
    let error = is_error(answer, 400, "invalid_argument");
    assert_eq!(error["details"]["kinds"], json!(KINDS), "{error}");

    let answer = test
        .call(
            "/v1/search",
            Some(&token),
            r#"{"query":"workforce","kinds":[]}"#,
        )
        .await;
    let error = is_error(answer, 400, "invalid_argument");
    assert_eq!(error["details"]["kinds"], json!(KINDS), "{error}");

    // No header is a read without an identity: the same answer as with the token.
    let answer = test
        .call(
            "/v1/search",
            None,
            r#"{"query":"workforce","kinds":["task"]}"#,
        )
        .await;
    assert_eq!(answer.0, 200, "{}", answer.1);
}

#[tokio::test]
async fn the_reads_without_an_identity_accept_no_header() {
    let test = open();
    let token = test.agent(None).await;
    test.ok(
        "create_item",
        &token,
        json!({ "kind": "memory", "title": "A memory", "markdown": "A block." }),
    )
    .await;
    let id = test
        .ok("list_items", &token, json!({ "kind": "memory" }))
        .await["items"][0]["id"]
        .as_i64()
        .expect("the id of the item")
        .to_string();
    for (method, body) in [
        ("describe", json!({})),
        ("list_items", json!({ "kind": "memory" })),
        ("get_item", json!({ "item": id })),
        ("graph", json!({ "item": id })),
        ("search", json!({ "query": "block", "kinds": ["memory"] })),
        ("ask", json!({ "question": "block" })),
    ] {
        let anonymous = test
            .call(&format!("/v1/{method}"), None, &body.to_string())
            .await;
        assert_eq!(anonymous.0, 200, "{method}: {}", anonymous.1);
        let anonymous = anonymous.1;
        let agent = test.ok(method, &token, body.clone()).await;
        // The same items; the flags of the blocks are those of the human.
        assert_eq!(
            serde_json::to_value(&anonymous).unwrap()["items"],
            serde_json::to_value(&agent).unwrap()["items"],
            "{method}"
        );
    }
    // A method of a write with no header: `unauthorized`, and the database has no change.
    let answer = test
        .call(
            "/v1/create_item",
            None,
            r#"{"kind":"memory","title":"No identity"}"#,
        )
        .await;
    has_reason(is_error(answer, 401, "unauthorized"), "missing");
    let items = test
        .ok(
            "list_items",
            &token,
            json!({ "kind": "memory", "status": "all" }),
        )
        .await["items"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(items, 1);
}
#[tokio::test]
async fn ask_gives_the_answer_and_refuses_a_bad_request() {
    let test = open();
    let token = test.agent(None).await;
    let first = test
        .ok(
            "create_item",
            &token,
            json!({
                "kind": "task",
                "title": "Workforce filter",
                "markdown": "The workforceFilterStore keeps the filters.",
            }),
        )
        .await;
    let second = test
        .ok(
            "create_item",
            &token,
            json!({
                "kind": "plan",
                "title": "Workforce note",
                "markdown": "The workforce store is the same.",
            }),
        )
        .await;
    let mut ops = serde_json::Map::new();
    ops.insert("op".to_string(), json!("add_relation"));
    ops.insert("type".to_string(), json!("has-plan"));
    ops.insert("to".to_string(), json!(second["id"].to_string()));
    test.ok(
        "update_item",
        &token,
        json!({ "id": first["id"], "expected_version": first["version"], "ops": [ops] }),
    )
    .await;

    // The answer finds the items of two kinds with no `kinds`, and is a fallback.
    let answer = test
        .ok("ask", &token, json!({ "question": "workforce" }))
        .await;
    let items = answer["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{answer}");
    // The plan has the word `workforce` alone, the task has it inside `workforceFilterStore`.
    assert_eq!(items[0]["title"], "Workforce note", "{answer}");
    assert_eq!(items[0]["kind"], "plan", "{answer}");
    assert_eq!(items[1]["title"], "Workforce filter", "{answer}");
    assert_eq!(answer["fallback"], true, "{answer}");
    assert_eq!(answer["fallback_reason"], "no_llm", "{answer}");
    let relations = answer["relations"].as_array().unwrap();
    assert_eq!(relations.len(), 1, "{answer}");
    assert_eq!(relations[0]["type"], "has-plan", "{answer}");
    assert_eq!(relations[0]["from"], first["id"], "{answer}");
    assert_eq!(relations[0]["to"], second["id"], "{answer}");
    assert_eq!(relations[0]["outside"], json!(null), "{answer}");

    // The human identity asks with the admin token.
    let answer = test
        .ok(
            "ask",
            ADMIN,
            json!({ "question": "workforce", "kinds": ["task"] }),
        )
        .await;
    assert_eq!(answer["items"].as_array().unwrap().len(), 1, "{answer}");
    assert_eq!(answer["items"][0]["kind"], "task", "{answer}");

    // An empty question gives `invalid_argument`.
    let answer = test
        .call("/v1/ask", Some(&token), r#"{"question":"  "}"#)
        .await;
    let error = is_error(answer, 400, "invalid_argument");
    assert_eq!(error["details"]["field"], "question", "{error}");

    // A limit of 0 gives `invalid_argument`.
    let answer = test
        .call(
            "/v1/ask",
            Some(&token),
            r#"{"question":"workforce","limit":0}"#,
        )
        .await;
    let error = is_error(answer, 400, "invalid_argument");
    assert_eq!(error["details"]["field"], "limit", "{error}");

    // A body without a question is not a request.
    let answer = test
        .call("/v1/ask", Some(&token), r#"{"kinds":["task"]}"#)
        .await;
    is_error(answer, 400, "invalid_argument");
    let answer = test
        .call(
            "/v1/ask",
            Some(&token),
            r#"{"question":"workforce","other":1}"#,
        )
        .await;
    is_error(answer, 400, "invalid_argument");

    // No header is a read without an identity: the same answer as with the token.
    let answer = test
        .call("/v1/ask", None, r#"{"question":"workforce"}"#)
        .await;
    assert_eq!(answer.0, 200, "{}", answer.1);
}

#[tokio::test]
async fn the_credential_is_necessary() {
    let test = open();
    let token = test.agent(None).await;

    let answer = test.call("/v1/whoami", None, "{}").await;
    has_reason(is_error(answer, 401, "unauthorized"), "missing");

    // A header that is not the form `Bearer <token>`.
    for authorization in ["Basic abc", "Bearer", "Bearer ", "bearer abc"] {
        let answer = test
            .request(
                Method::POST,
                "/v1/whoami",
                Some(authorization.to_string()),
                "{}",
            )
            .await;
        is_error(answer, 401, "unauthorized");
    }

    // An unknown token.
    let answer = test.call("/v1/whoami", Some("not-a-token"), "{}").await;
    is_error(answer, 401, "unauthorized");

    // A method of a write with no credential gives `unauthorized` after the read of the body:
    // the body is the error when it is not JSON, and the credential is the error when it is.
    let answer = test.call("/v1/create_item", None, "not json").await;
    is_error(answer, 400, "invalid_argument");
    let answer = test
        .call(
            "/v1/create_item",
            None,
            r#"{"kind":"memory","title":"No identity"}"#,
        )
        .await;
    has_reason(is_error(answer, 401, "unauthorized"), "missing");

    // `identity` needs no credential: the call above made the identity.
    let whoami = test.ok("whoami", &token, json!({})).await;
    assert_eq!(whoami["workspace"], "ws");
}

#[tokio::test]
async fn the_admin_routes_accept_only_the_admin_token() {
    let test = open();
    let token = test.agent(None).await;
    let released = test.agent(None).await;

    for path in [
        "/v1/admin/history",
        "/v1/admin/identity_release",
        "/v1/admin/export",
        "/v1/admin/import",
        "/v1/admin/restore",
        "/v1/admin/undo",
        "/v1/admin/snapshot",
        "/v1/admin/snapshots",
        "/v1/admin/purge",
    ] {
        let answer = test.call(path, Some(&token), "{}").await;
        has_reason(is_error(answer, 401, "unauthorized"), "not_admin");

        let answer = test.call(path, None, "{}").await;
        has_reason(is_error(answer, 401, "unauthorized"), "missing");

        let answer = test.call(path, Some("not-a-token"), "{}").await;
        is_error(answer, 401, "unauthorized");
    }

    test.ok("admin/history", ADMIN, json!({})).await;
    let answer = test
        .ok(
            "admin/identity_release",
            ADMIN,
            json!({ "target": released }),
        )
        .await;
    assert_eq!(answer["released"], 1, "{answer}");
}

/// The keys of the report of an export.
const EXPORT_KEYS: [&str; 10] = [
    "profile",
    "flavor",
    "to",
    "dry_run",
    "written",
    "unchanged",
    "pruned",
    "skipped_items",
    "items",
    "blocks",
];

/// The keys of the report of an import.
const IMPORT_KEYS: [&str; 6] = ["source", "format", "dry_run", "files", "counts", "snapshot"];

/// The keys of an object of JSON, in the order of the names.
fn keys_of(value: &Value) -> BTreeSet<&str> {
    value
        .as_object()
        .unwrap_or_else(|| panic!("the value is not an object: {value}"))
        .keys()
        .map(String::as_str)
        .collect()
}

#[tokio::test]
async fn export_and_import_give_their_reports_with_the_admin_token() {
    // The export profile `pages` writes in `export`, and the source `backup` reads it.
    let test = open_with(|dir| {
        let out = dir.join("export");
        Config {
            exports: vec![ExportProfile {
                name: "pages".to_string(),
                flavor: Flavor::Obsidian,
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
            ..Config::default().with_data_dir(dir.join("data"))
        }
    });
    let token = test.agent(None).await;
    test.ok(
        "create_item",
        &token,
        json!({ "kind": "memory", "title": "A note", "markdown": "One paragraph." }),
    )
    .await;

    // The export: the report has its keys, and one file is written.
    let export = test
        .ok(
            "admin/export",
            ADMIN,
            json!({ "profile": "pages", "prune": true }),
        )
        .await;
    assert_eq!(keys_of(&export), EXPORT_KEYS.into(), "{export}");
    assert_eq!(export["profile"], "pages", "{export}");
    assert_eq!(export["flavor"], "obsidian", "{export}");
    assert_eq!(export["dry_run"], false, "{export}");
    assert_eq!(export["written"].as_array().unwrap().len(), 1, "{export}");
    assert_eq!(export["items"], 1, "{export}");

    // The import: the report has its keys, and the snapshot is in it.
    let import = test
        .ok("admin/import", ADMIN, json!({ "source": "backup" }))
        .await;
    assert_eq!(keys_of(&import), IMPORT_KEYS.into(), "{import}");
    assert_eq!(import["source"], "backup", "{import}");
    assert_eq!(import["format"], "nazarick-full", "{import}");
    assert_eq!(import["dry_run"], false, "{import}");
    assert_eq!(import["files"].as_array().unwrap().len(), 1, "{import}");
    assert_eq!(import["counts"]["failed"], 0, "{import}");
    assert!(import["snapshot"].is_string(), "{import}");

    // A dry run changes nothing: the file is there, the item is the same.
    let dry = test
        .ok(
            "admin/import",
            ADMIN,
            json!({ "source": "backup", "dry_run": true }),
        )
        .await;
    assert_eq!(dry["dry_run"], true, "{dry}");
    assert_eq!(dry["snapshot"], Value::Null, "{dry}");

    // An unknown profile and an unknown source give `not_found`.
    let answer = test
        .call("/v1/admin/export", Some(ADMIN), r#"{"profile":"nope"}"#)
        .await;
    is_error(answer, 404, "not_found");
    let answer = test
        .call("/v1/admin/import", Some(ADMIN), r#"{"source":"nope"}"#)
        .await;
    is_error(answer, 404, "not_found");

    // A body without the name gives `invalid_argument`.
    let answer = test
        .call("/v1/admin/export", Some(ADMIN), r#"{"dry_run":true}"#)
        .await;
    is_error(answer, 400, "invalid_argument");
    let answer = test
        .call("/v1/admin/import", Some(ADMIN), r#"{"replace":true}"#)
        .await;
    is_error(answer, 400, "invalid_argument");
    // The token of an agent gives `unauthorized`.
    for path in ["/v1/admin/export", "/v1/admin/import"] {
        let answer = test.call(path, Some(&token), "{}").await;
        has_reason(is_error(answer, 401, "unauthorized"), "not_admin");
    }
}

#[tokio::test]
async fn the_admin_routes_of_the_recovery_answer_with_the_admin_token() {
    let test = open_with(|dir| Config::default().with_data_dir(dir.join("data")));
    let token = test.agent(None).await;
    let item = test
        .ok(
            "create_item",
            &token,
            json!({ "kind": "memory", "title": "A note", "markdown": "One paragraph." }),
        )
        .await;

    // `restore`: the plan for one item, not applied.
    let answer = test
        .ok(
            "admin/restore",
            ADMIN,
            json!({ "to": "2000-01-01", "item": item["id"] }),
        )
        .await;
    assert_eq!(answer["applied"], false, "{answer}");
    assert!(answer["to"].as_str().unwrap().starts_with("2000-01-01"));
    assert_eq!(answer["items"].as_array().unwrap().len(), 1, "{answer}");
    assert_eq!(answer["result"], Value::Null, "{answer}");

    // `undo`: the plan of the agent, not applied.
    let answer = test
        .ok(
            "admin/undo",
            ADMIN,
            json!({ "identity": "agent", "since": "2000-01-01" }),
        )
        .await;
    assert_eq!(answer["identity"], "agent", "{answer}");
    assert_eq!(answer["applied"], false, "{answer}");
    assert!(!answer["steps"].as_array().unwrap().is_empty(), "{answer}");

    // `snapshot`: the path, the time, the size and the reason.
    let snapshot = test.ok("admin/snapshot", ADMIN, json!({})).await;
    assert_eq!(
        keys_of(&snapshot),
        BTreeSet::from(["at", "path", "reason", "size"])
    );
    assert_eq!(snapshot["reason"], "manual", "{snapshot}");
    let path = snapshot["path"].as_str().expect("the path of the snapshot");
    assert!(
        std::path::Path::new(path).is_file(),
        "the file of the snapshot"
    );

    // `snapshots` accepts an empty body and `{}`: the newest first.
    for body in ["", "{}"] {
        let (status, list) = test.call("/v1/admin/snapshots", Some(ADMIN), body).await;
        assert_eq!(status, 200, "{list}");
        let snapshots = list["snapshots"].as_array().expect("the list");
        assert_eq!(snapshots[0], snapshot, "the newest is first");
    }

    // `purge`: the plan changes nothing; with `apply`, the deleted item is gone.
    let answer = test.ok("admin/purge", ADMIN, json!({})).await;
    assert_eq!(answer["applied"], false, "{answer}");
    assert_eq!(answer["items"].as_array().unwrap().len(), 0, "{answer}");
    assert_eq!(answer["blocks"], 0, "{answer}");
    assert_eq!(answer["history_rows"], 0, "{answer}");
    test.ok(
        "delete_item",
        &token,
        json!({ "id": item["id"], "expected_version": item["version"] }),
    )
    .await;
    let answer = test.ok("admin/purge", ADMIN, json!({})).await;
    assert_eq!(answer["items"].as_array().unwrap().len(), 1, "{answer}");
    assert_eq!(answer["items"][0]["id"], item["id"], "{answer}");
    assert!(answer["blocks"].as_u64().unwrap() > 0, "{answer}");
    assert!(answer["history_rows"].as_u64().unwrap() > 0, "{answer}");
    let answer = test
        .ok("admin/purge", ADMIN, json!({ "apply": true }))
        .await;
    assert_eq!(answer["applied"], true, "{answer}");
    assert_eq!(answer["result"]["purged"], 1, "{answer}");
    assert_eq!(answer["result"]["snapshot"]["reason"], "manual", "{answer}");

    // The errors: neither `to` nor `snapshot`, and both, give `invalid_argument`;
    // `snapshot` gives `conflict`, because the daemon runs.
    for body in [
        json!({}),
        json!({ "to": "2000-01-01", "snapshot": "/tmp/x.db" }),
    ] {
        let answer = test
            .call("/v1/admin/restore", Some(ADMIN), &body.to_string())
            .await;
        is_error(answer, 400, "invalid_argument");
    }
    let answer = test
        .call(
            "/v1/admin/restore",
            Some(ADMIN),
            r#"{"snapshot":"/tmp/x.db"}"#,
        )
        .await;
    is_error(answer, 409, "conflict");
}

#[tokio::test]
async fn the_import_of_a_markdown_source_gives_the_report_of_its_files() {
    // The source `notes` imports two markdown files, with their links as relations.
    let test = open_with(|dir| {
        let notes = dir.join("notes");
        std::fs::create_dir(&notes).expect("the directory of the source");
        std::fs::write(
            notes.join("one.md"),
            b"# One\n\nThe first note links to [Two](two.md).\n",
        )
        .expect("the file is written");
        std::fs::write(notes.join("two.md"), b"# Two\n\nThe second note.\n")
            .expect("the file is written");
        Config {
            sources: vec![SourceConfig {
                name: "notes".to_string(),
                format: SourceFormat::Markdown,
                path: notes,
                glob: "**/*.md".to_string(),
                exclude: Vec::new(),
                markdown: Some(MarkdownSource {
                    kind: Kind::Task,
                    key: ImportKey::Path,
                    title: TitleRule::FirstH1,
                    project: ProjectRule::None,
                    status: StatusRule::Default,
                    fields: BTreeMap::new(),
                    links: LinksRule::Relations,
                    archive_missing: false,
                }),
            }],
            ..Config::default().with_data_dir(dir.join("data"))
        }
    });

    let import = test
        .ok("admin/import", ADMIN, json!({ "source": "notes" }))
        .await;
    assert_eq!(keys_of(&import), IMPORT_KEYS.into(), "{import}");
    assert_eq!(import["source"], "notes", "{import}");
    assert_eq!(import["format"], "markdown", "{import}");
    assert_eq!(import["dry_run"], false, "{import}");
    let files = import["files"].as_array().expect("the files");
    assert_eq!(files.len(), 2, "{import}");
    for file in files {
        assert!(file["notes"].is_array(), "{file}");
        assert!(file["unresolved_links"].is_array(), "{file}");
    }
    assert_eq!(import["counts"]["created"], 2, "{import}");
    assert_eq!(import["counts"]["failed"], 0, "{import}");
}

#[tokio::test]
async fn the_admin_token_is_the_human_identity() {
    let test = open();

    let human = test.ok("whoami", ADMIN, json!({})).await;
    assert_eq!(human["workspace"], "host", "{human}");

    let item = test
        .ok(
            "create_item",
            ADMIN,
            json!({ "kind": "memory", "title": "By the human" }),
        )
        .await;
    assert_eq!(item["title"], "By the human", "{item}");

    let token = test.agent(None).await;
    let agent = test.ok("whoami", &token, json!({})).await;
    assert_eq!(agent["workspace"], "ws", "{agent}");
    assert_eq!(agent["name"], "agent", "{agent}");
}

#[tokio::test]
async fn load_skill_on_rest_gives_the_page_and_the_errors() {
    let test = open();
    let token = test.agent(None).await;
    test.ok(
        "create_item",
        &token,
        json!({
            "kind": "skill",
            "title": "A skill",
            "slug": "a-skill",
            "markdown": "# A skill",
        }),
    )
    .await;

    // The route of a read accepts no header: the call is a read without an identity.
    let (status, body) = test
        .call("/v1/load_skill", None, r#"{"skill":"a-skill"}"#)
        .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["item"]["slug"], "a-skill", "{body}");
    assert_eq!(body["markdown"], "# A skill\n", "{body}");
    let (status, agent) = test
        .call("/v1/load_skill", Some(&token), r#"{"skill":"a-skill"}"#)
        .await;
    assert_eq!(status, 200, "{agent}");
    assert_eq!(agent, body);

    // An unknown slug gives `404` and `not_found` for `skill`.
    let answer = test
        .call("/v1/load_skill", None, r#"{"skill":"no-such-skill"}"#)
        .await;
    let error = is_error(answer, 404, "not_found");
    assert_eq!(
        error["details"],
        json!({ "what": "skill", "id": "no-such-skill" }),
        "{error}"
    );

    // An incorrect slug gives `400`, and the field is `skill`.
    let answer = test
        .call("/v1/load_skill", Some(&token), r#"{"skill":"Bad_Slug"}"#)
        .await;
    let error = is_error(answer, 400, "invalid_argument");
    assert_eq!(error["details"]["field"], "skill", "{error}");

    // A project that is not configured gives `400`, and the field is `project`.
    let answer = test
        .call(
            "/v1/load_skill",
            None,
            r#"{"skill":"a-skill","project":"no-such-project"}"#,
        )
        .await;
    let error = is_error(answer, 400, "invalid_argument");
    assert_eq!(error["details"]["field"], "project", "{error}");
}

#[tokio::test]
async fn a_bad_body_gives_400() {
    let test = open();
    let token = test.agent(None).await;
    let item = test.item(&token).await;

    // Not JSON.
    let answer = test.call("/v1/create_item", Some(&token), "not json").await;
    let error = is_error(answer, 400, "invalid_argument");
    assert_eq!(error["details"]["field"], "body", "{error}");

    // An empty body is `{}`: the request has no `kind` and no `title`.
    let answer = test.call("/v1/create_item", Some(&token), "").await;
    is_error(answer, 400, "invalid_argument");

    // An unknown key.
    let answer = test
        .call(
            "/v1/create_item",
            Some(&token),
            r#"{"kind":"memory","title":"x","color":"red"}"#,
        )
        .await;
    let error = is_error(answer, 400, "invalid_argument");
    assert_eq!(error["details"]["field"], "body", "{error}");

    // An unknown operation in `update_item`: the index and the name of the operation.
    let answer = test
        .call(
            "/v1/update_item",
            Some(&token),
            &json!({ "id": item["id"], "expected_version": 1, "ops": [{ "op": "explode" }] })
                .to_string(),
        )
        .await;
    let error = is_error(answer, 400, "invalid_argument");
    assert_eq!(error["details"]["field"], "body", "{error}");
    assert_eq!(error["details"]["index"], 0, "{error}");
    assert_eq!(error["details"]["op"], "explode", "{error}");

    // The methods without a request ignore the body.
    test.ok("whoami", &token, json!("not json")).await;
    test.ok("describe", &token, json!({ "nope": 1 })).await;

    // An admin route has the same body rules.
    let answer = test
        .call("/v1/admin/history", Some(ADMIN), "not json")
        .await;
    let error = is_error(answer, 400, "invalid_argument");
    assert_eq!(error["details"]["field"], "body", "{error}");
    let answer = test
        .call("/v1/admin/history", Some(ADMIN), r#"{"nope":1}"#)
        .await;
    is_error(answer, 400, "invalid_argument");
}

#[tokio::test]
async fn a_block_id_with_the_prefix_nz_names_the_block_on_rest() {
    let test = open();
    let token = test.agent(None).await;
    // An item with a page of 2 blocks.
    let item = test
        .ok(
            "create_item",
            &token,
            json!({ "kind": "memory", "title": "A note", "markdown": "First.\n\nSecond." }),
        )
        .await;
    let id = item["id"].clone();

    // The format `blocks` gives the id of the first block.
    let read = test
        .ok("get_item", &token, json!({ "item": id.to_string() }))
        .await;
    let blocks = read["blocks"].as_array().expect("the blocks of the item");
    let block = format!(
        "nz:{}",
        blocks[0]["id"].as_str().expect("the id of the block")
    );

    // The prefix `nz:` of the marker line of the format `markdown` is accepted.
    let updated = test
        .ok(
            "update_item",
            &token,
            json!({
                "id": id,
                "expected_version": item["version"],
                "ops": [{ "op": "replace_block", "block_id": block, "markdown": "Changed." }]
            }),
        )
        .await;
    let blocks = updated["blocks"]
        .as_array()
        .expect("the blocks of the item");
    assert_eq!(blocks[0]["markdown"], "Changed.", "{updated}");

    // An id that no block has gives the error, and the message has no prefix.
    let answer = test
        .call(
            "/v1/update_item",
            Some(&token),
            &json!({
                "id": id,
                "expected_version": updated["version"],
                "ops": [{ "op": "replace_block", "block_id": "nz:zzzzzzzz", "markdown": "X" }]
            })
            .to_string(),
        )
        .await;
    let error = is_error(answer, 400, "invalid_argument");
    assert_eq!(error["details"]["field"], "block_id", "{error}");
    assert_eq!(error["details"]["index"], 0, "{error}");
    assert_eq!(error["details"]["op"], "replace_block", "{error}");
    assert_eq!(
        error["message"],
        format!("The block zzzzzzzz is not a block of the item {id}."),
        "{error}"
    );
}

#[tokio::test]
async fn an_unknown_path_gives_404() {
    let test = open();
    let token = test.agent(None).await;
    let authorization = Some(format!("Bearer {token}"));

    let paths = [
        "/v1/nope",
        "/v1/whoami",
        "/v1/identity",
        "/v1/admin",
        "/v1/admin/nope",
        "/",
    ];
    for path in paths {
        for method in [Method::GET, Method::PUT, Method::DELETE] {
            let answer = test
                .request(method.clone(), path, authorization.clone(), "{}")
                .await;
            is_error(answer, 404, "not_found");
        }
    }
    let answer = test
        .request(Method::POST, "/v1/nope", authorization, "{}")
        .await;
    is_error(answer, 404, "not_found");

    // A token in a URL is not a credential.
    let answer = test.call("/v1/whoami?token=abc", None, "{}").await;
    is_error(answer, 401, "unauthorized");
    let answer = test
        .call(&format!("/v1/whoami?token={token}"), None, "{}")
        .await;
    is_error(answer, 401, "unauthorized");
}

#[tokio::test]
async fn an_error_of_the_use_case_gives_its_status() {
    let test = open();
    let token = test.agent(None).await;
    let item = test.item(&token).await;

    // A wrong version of the item gives `conflict` (FR-26).
    let answer = test
        .call(
            "/v1/delete_item",
            Some(&token),
            &json!({ "id": item["id"], "expected_version": -1 }).to_string(),
        )
        .await;
    is_error(answer, 409, "conflict");

    // An unknown item gives `not_found`.
    let answer = test
        .call("/v1/get_item", Some(&token), r#"{"item":"no-such-item"}"#)
        .await;
    is_error(answer, 404, "not_found");

    // An empty name gives `invalid_argument`.
    let answer = test.call("/v1/identity", None, "{}").await;
    is_error(answer, 400, "invalid_argument");
}

#[test]
fn a_generated_token_has_43_characters() {
    let token = AdminToken::generate().unwrap();
    assert_eq!(token.as_str().len(), 43);
    let other = AdminToken::generate().unwrap();
    assert_ne!(token.as_str(), other.as_str());

    assert!(token.verify(token.as_str()));
    assert!(!token.verify(other.as_str()));
    assert!(!token.verify(""));
    assert!(!token.verify(""));
    assert!(!token.verify(""));

    // The comparison is on the exact bytes of the candidate.
    let token = AdminToken::new("abc".to_string());
    assert!(token.verify("abc"));
    assert!(!token.verify("abcd"));
}

#[test]
fn the_token_file_has_the_token_only() {
    let dir = tempfile::tempdir().unwrap();
    let token = AdminToken::generate().unwrap();
    let path = dir.path().join("data").join("admin.token");

    // The function makes the directory. The file has the token, without a line break.
    token.write_file(&path).unwrap();
    assert_eq!(
        AdminToken::read_file(&path).unwrap().as_str(),
        token.as_str()
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), token.as_str());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode =
            |path: &std::path::Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path), 0o600);

        // A file with another mode gets the mode `0600` again.
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        token.write_file(&path).unwrap();
        assert_eq!(mode(&path), 0o600);
    }

    // A line break at the end is trimmed.
    std::fs::write(&path, format!("{}\n", token.as_str())).unwrap();
    assert_eq!(
        AdminToken::read_file(&path).unwrap().as_str(),
        token.as_str()
    );

    // A missing file gives an error with the path.
    let missing = dir.path().join("missing").join("admin.token");
    let Err(error) = AdminToken::read_file(&missing) else {
        panic!("the file does not exist");
    };
    assert_eq!(error.code, ErrorCode::NotFound);
    let path = missing.display().to_string();
    assert!(error.message.contains(&path), "{}", error.message);
    assert_eq!(error.details["path"], path, "{}", error.details);
}

#[tokio::test]
async fn list_items_sorts_by_the_tokens_and_refuses_a_negative_minimum() {
    let test = open();
    let token = test.agent(None).await;
    for (slug, lines) in [("short", 1), ("long", 200)] {
        test.ok(
            "create_item",
            &token,
            json!({
                "kind": "memory",
                "title": slug,
                "slug": slug,
                "markdown": format!(
                    "# Title\n\n{}",
                    "One line of plain English text.\n\n".repeat(lines)
                ),
            }),
        )
        .await;
    }

    let slugs = |value: &Value| -> Vec<String> {
        value["items"]
            .as_array()
            .expect("the items")
            .iter()
            .map(|row| row["slug"].as_str().expect("a slug").to_string())
            .collect()
    };
    let all = test
        .ok(
            "list_items",
            &token,
            json!({ "kind": "memory", "sort": "tokens_desc" }),
        )
        .await;
    assert_eq!(slugs(&all), ["long", "short"], "{all}");
    let counts: Vec<i64> = all["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["token_count"].as_i64().expect("token_count"))
        .collect();
    assert!(counts[0] > counts[1] && counts[1] > 0, "{all}");

    // A negative minimum is not a whole number: `invalid_argument`. REST names the body.
    let answer = test
        .call(
            "/v1/list_items",
            Some(&token),
            r#"{"kind":"memory","min_tokens":-1}"#,
        )
        .await;
    let error = is_error(answer, 400, "invalid_argument");
    assert_eq!(error["details"]["field"], "body", "{error}");
    has_reason(error, "expected u32");
}
