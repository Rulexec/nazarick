//! The tests of the web port of the daemon (FR-61): the JSON routes `/api/...` and the files
//! of the frontend. The routers run in the process: no test needs a port.

use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, header};
use http_body_util::BodyExt;
use nazarick_app::api::{Api, DirectApi};
use nazarick_app::caller::Caller;
use nazarick_app::clock::SystemClock;
use nazarick_app::dto::{
    CreateItemRequest, IdentityRequest, ItemFull, Operation, RelationInput, UpdateItemRequest,
};
use nazarick_app::use_cases::UseCases;
use nazarick_core::config::{Config, ProjectConfig};
use nazarick_core::model::{Kind, RelationType, Status};
use nazarick_server::auth::AdminToken;
use nazarick_server::router;
use nazarick_server::web::web_router;
use serde_json::{Value, json};
use tower::ServiceExt;

/// The content of `index.html` of the frontend of a test.
const INDEX_HTML: &str = "<!doctype html><html><body><div id=\"app\"></div><script type=\"module\" src=\"/assets/app.js\"></script></body></html>";

/// The content of `assets/app.js` of the frontend of a test.
const APP_JS: &str = "console.log(\"nazarick frontend\");\n";

/// The two routers of the daemon on one database in a temporary directory. The directories
/// live as long as the test.
struct Test {
    use_cases: Arc<UseCases>,
    web: Router,
    api: Router,
    _dir: tempfile::TempDir,
    _frontend: Option<tempfile::TempDir>,
}

/// Opens the two routers on a new database, with the default config and no frontend: the
/// directory `web` of the data directory is absent.
fn open() -> Test {
    open_with(|_| Config::default())
}

/// Opens the two routers on a new database in a temporary directory, with no frontend.
/// `config` gets the path of the directory and gives the config.
fn open_with(config: impl FnOnce(&Path) -> Config) -> Test {
    open_on(config, None)
}

/// Opens the two routers on a new database in a temporary directory, with a frontend: the
/// directory has `index.html` and `assets/app.js`. `config` gets the path of the data
/// directory and gives the config.
fn open_with_frontend(config: impl FnOnce(&Path) -> Config) -> Test {
    let frontend = tempfile::tempdir().unwrap();
    std::fs::write(frontend.path().join("index.html"), INDEX_HTML).unwrap();
    std::fs::create_dir_all(frontend.path().join("assets")).unwrap();
    std::fs::write(frontend.path().join("assets/app.js"), APP_JS).unwrap();
    open_on(config, Some(frontend))
}

/// Opens the two routers on a new database in a temporary directory. `config` gets the path
/// of the directory and gives the config. `frontend` is the directory of the files of the
/// frontend, or `None` for the default (`<data dir>/web`, which is absent).
fn open_on(config: impl FnOnce(&Path) -> Config, frontend: Option<tempfile::TempDir>) -> Test {
    let dir = tempfile::tempdir().unwrap();
    let config = config(dir.path());
    let web_dir = frontend.as_ref().map_or_else(
        || config.web_dir(),
        |frontend| frontend.path().to_path_buf(),
    );
    let use_cases = Arc::new(
        UseCases::open(
            &dir.path().join("nazarick.db"),
            "tester",
            None,
            config,
            Arc::new(SystemClock),
        )
        .unwrap(),
    );
    let api: Arc<dyn Api> = Arc::new(DirectApi::new(use_cases.clone()));
    Test {
        web: web_router(use_cases.clone(), web_dir),
        api: router(
            api,
            AdminToken::new("the-admin-token-of-the-tests".to_string()),
        ),
        use_cases,
        _dir: dir,
        _frontend: frontend,
    }
}

impl Test {
    /// Sends the request `method path` to the router of the web port. The function gives
    /// the status, the headers, and the body as text.
    async fn send(&self, method: Method, path: &str) -> (u16, HeaderMap, String) {
        self.send_to(&self.web, method, path).await
    }

    /// Sends the request `method path` to one router. The function gives the status, the
    /// headers, and the body as text.
    async fn send_to(
        &self,
        router: &Router,
        method: Method,
        path: &str,
    ) -> (u16, HeaderMap, String) {
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            headers,
            String::from_utf8(bytes.to_vec()).expect("The body is UTF-8"),
        )
    }

    /// Sends `GET path` to the router of the web page. The function gives the status, the
    /// value of the header `Content-Type`, and the body as text.
    async fn get(&self, path: &str) -> (u16, String, String) {
        let (status, headers, body) = self.send(Method::GET, path).await;
        let content_type = content_type(&headers);
        (status, content_type, body)
    }

    /// Sends `GET path` to the router of the web port and reads the body as JSON. The
    /// function gives the status and the JSON.
    async fn get_json(&self, path: &str) -> (u16, Value) {
        let (status, headers, body) = self.send(Method::GET, path).await;
        let content_type = content_type(&headers);
        assert!(
            content_type.starts_with("application/json"),
            "{path}: {content_type}: {body}"
        );
        let json: Value = serde_json::from_str(&body)
            .unwrap_or_else(|error| panic!("{path}: the body is not JSON: {error}: {body}"));
        (status, json)
    }

    /// Makes an item as the human identity, and gives it.
    fn item(&self, request: CreateItemRequest) -> ItemFull {
        self.use_cases
            .create_item(&Caller::HUMAN, request)
            .expect("The item is created")
    }

    /// Makes an item of the kind `kind` with the title `title`, the status `status` and the
    /// project `project`.
    fn simple_item(
        &self,
        kind: Kind,
        title: &str,
        status: Option<&str>,
        project: Option<&str>,
    ) -> ItemFull {
        self.item(CreateItemRequest {
            kind,
            title: title.to_string(),
            project: project.map(str::to_string),
            status: status.map(|value| Status(value.to_string())),
            slug: None,
            tags: None,
            fields: None,
            markdown: None,
            relations: None,
            gate: None,
        })
    }

    /// Makes an item of the kind `memory` with the title `title`, the slug `slug` and the
    /// page `markdown`, as the human identity.
    fn page(&self, title: &str, slug: &str, markdown: &str) -> ItemFull {
        self.page_in(title, slug, markdown, None)
    }

    /// Makes an item of the kind `memory` with the title `title`, the slug `slug`, the page
    /// `markdown` and the project `project`, as the human identity.
    fn page_in(&self, title: &str, slug: &str, markdown: &str, project: Option<&str>) -> ItemFull {
        self.item(CreateItemRequest {
            kind: Kind::Memory,
            title: title.to_string(),
            project: project.map(str::to_string),
            status: None,
            slug: Some(slug.to_string()),
            tags: None,
            fields: None,
            markdown: Some(markdown.to_string()),
            relations: None,
            gate: None,
        })
    }

    /// Deletes the item.
    fn delete(&self, item: &ItemFull) {
        self.use_cases
            .delete_item(
                &Caller::HUMAN,
                nazarick_app::dto::DeleteItemRequest {
                    id: item.id,
                    expected_version: item.version,
                },
            )
            .expect("The item is deleted");
    }

    /// Makes an identity of an agent with the name `name` (no gate), and gives its caller.
    fn agent(&self, name: &str) -> Caller {
        let token = self
            .use_cases
            .identity(IdentityRequest {
                name: name.to_string(),
                workspace: "ws".to_string(),
                branch: "main".to_string(),
                project: None,
                gate: None,
            })
            .expect("The identity is made")
            .token;
        nazarick_app::use_cases::auth::authenticate(&self.use_cases, &token)
            .expect("The token is valid")
    }
}

/// The value of the header `Content-Type`, or an empty string.
fn content_type(headers: &HeaderMap) -> String {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string()
}

/// The sorted titles of the items in the JSON of `GET /api/items`.
fn titles(body: &Value) -> Vec<String> {
    let mut titles: Vec<String> = body["items"]
        .as_array()
        .unwrap_or_else(|| panic!("the answer has the key `items` with an array: {body}"))
        .iter()
        .map(|row| row["title"].as_str().expect("a title").to_string())
        .collect();
    titles.sort();
    titles
}

/// Asserts that `body` is the JSON of an error: `{error: {code, message, details}}` with
/// the code `code`.
fn assert_error(body: &str, code: &str) -> Value {
    let json: Value =
        serde_json::from_str(body).unwrap_or_else(|error| panic!("not JSON: {error}: {body}"));
    assert_eq!(json["error"]["code"], code, "{body}");
    assert!(json["error"]["message"].is_string(), "{body}");
    assert!(json["error"]["details"].is_object(), "{body}");
    assert_eq!(json.as_object().unwrap().len(), 1, "{body}");
    json
}

/// The field of the error in the body of a `400`.
fn assert_field(body: &str, field: &str) {
    let json = assert_error(body, "invalid_argument");
    assert_eq!(json["error"]["details"]["field"], field, "{body}");
}

#[tokio::test]
async fn api_items_gives_the_rows_with_the_filters() {
    let test = open();
    let task = test.simple_item(Kind::Task, "A task", None, None);
    test.simple_item(Kind::Memory, "A note", None, None);
    let deleted = test.simple_item(Kind::Doc, "A deleted doc", None, None);
    test.delete(&deleted);

    let (status, body) = test.get_json("/api/items").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(titles(&body), ["A note", "A task"], "{body}");
    let row = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["title"] == "A task")
        .expect("the row of the task");
    assert_eq!(row["id"], json!(task.id));
    assert_eq!(row["kind"], "task");
    assert_eq!(row["status"], "Initial");
    assert!(row["deleted"].is_boolean(), "{body}");
    assert!(row["updated_at"].is_string(), "{body}");
    assert!(!body.to_string().contains("A deleted doc"), "{body}");

    let mut config = Config::default();
    config.projects.insert(
        "nazarick".to_string(),
        ProjectConfig {
            trunk: "main".to_string(),
            workspaces: vec!["ws".to_string()],
            ..ProjectConfig::default()
        },
    );
    let test = open_with(|_| config);
    test.simple_item(Kind::Task, "Task one", None, Some("nazarick"));
    test.simple_item(Kind::Task, "Task two", None, None);
    test.simple_item(Kind::Memory, "Note one", None, Some("nazarick"));
    test.simple_item(Kind::Task, "Done task", Some("Completed"), None);
    test.simple_item(Kind::Doc, "Archived doc", Some("Archived"), None);
    let gone = test.simple_item(Kind::Doc, "Gone", None, None);
    test.delete(&gone);

    // `active` is the default.
    let (status, body) = test.get_json("/api/items?kind=task").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(titles(&body), ["Task one", "Task two"], "{body}");

    let (status, body) = test.get_json("/api/items?project=nazarick").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(titles(&body), ["Note one", "Task one"], "{body}");

    let (status, body) = test.get_json("/api/items?status=archived").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(titles(&body), ["Archived doc", "Done task"], "{body}");

    let (status, body) = test.get_json("/api/items?status=all&kind=doc").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(titles(&body), ["Archived doc", "Gone"], "{body}");

    // Only `status=all` has the deleted items.
    let (status, body) = test.get_json("/api/items").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        titles(&body),
        ["Note one", "Task one", "Task two"],
        "{body}"
    );
    let (status, body) = test.get_json("/api/items?status=all").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        titles(&body),
        [
            "Archived doc",
            "Done task",
            "Gone",
            "Note one",
            "Task one",
            "Task two"
        ],
        "{body}"
    );

    // The last change is first. Items made in the same millisecond tie: then the smaller
    // id comes first.
    let rows = body["items"].as_array().unwrap();
    let gone = rows
        .iter()
        .find(|row| row["title"] == "Gone")
        .expect("the deleted item is in the list for `status=all`");
    assert_eq!(gone["deleted"], true, "{body}");
    for pair in rows.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        let in_order = a["updated_at"].as_str() > b["updated_at"].as_str()
            || (a["updated_at"] == b["updated_at"] && a["id"].as_i64() < b["id"].as_i64());
        assert!(in_order, "{} comes after {}", a["title"], b["title"]);
    }

    // An unknown kind or status gives `400` with the field.
    let (status, _, body) = test.get("/api/items?kind=nope").await;
    assert_eq!(status, 400, "{body}");
    assert_field(&body, "kind");
    let (status, _, body) = test.get("/api/items?status=nope").await;
    assert_eq!(status, 400, "{body}");
    assert_field(&body, "status");
}

/// The slugs of the items in the JSON of `GET /api/items`, in the order of the answer.
fn slugs(body: &Value) -> Vec<String> {
    body["items"]
        .as_array()
        .unwrap_or_else(|| panic!("the answer has the key `items` with an array: {body}"))
        .iter()
        .map(|row| row["slug"].as_str().expect("a slug").to_string())
        .collect()
}

/// A page of a memory with `lines` paragraphs of plain English.
fn page_of(lines: usize) -> String {
    format!(
        "# Title\n\n{}",
        "One line of plain English text.\n\n".repeat(lines)
    )
}

#[tokio::test]
async fn api_items_sorts_by_the_tokens_and_keeps_the_items_above_a_minimum() {
    let test = open();
    let short = test.page("Short", "short", &page_of(1));
    test.page("Medium", "medium", &page_of(20));
    let long = test.page("Long", "long", &page_of(200));
    let bare = test.simple_item(Kind::Memory, "No page", None, None);
    assert!(short.token_count > 0 && long.token_count > short.token_count);

    // The default order is the last change: the item with no page is there, with 0 tokens.
    let (status, body) = test.get_json("/api/items?kind=memory").await;
    assert_eq!(status, 200, "{body}");
    let bare_row = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == json!(bare.id))
        .expect("the row of the item with no page");
    assert_eq!(bare_row["token_count"], 0, "{body}");
    let short_row = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == json!(short.id))
        .expect("the row of the short page");
    assert_eq!(short_row["token_count"].as_i64(), Some(short.token_count));

    // The two orders by the count of the tokens.
    for (sort, expected) in [
        ("tokens_desc", ["long", "medium", "short", "no-page"]),
        ("tokens_asc", ["no-page", "short", "medium", "long"]),
    ] {
        let (status, body) = test.get_json(&format!("/api/items?sort={sort}")).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(slugs(&body), expected, "{sort}: {body}");
    }

    // The minimum of tokens keeps the items at or above the value.
    let (status, body) = test
        .get_json(&format!("/api/items?min_tokens={}", short.token_count))
        .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(slugs(&body), ["long", "medium", "short"], "{body}");
    let (status, body) = test
        .get_json(&format!(
            "/api/items?sort=tokens_asc&min_tokens={}",
            long.token_count
        ))
        .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(slugs(&body), ["long"], "{body}");

    // `min_tokens=0` keeps each item, in the order of the last change.
    let (status, body) = test
        .get_json("/api/items?min_tokens=0&sort=tokens_desc")
        .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        slugs(&body),
        ["long", "medium", "short", "no-page"],
        "{body}"
    );

    // An unknown sort, or a minimum that is not a whole number, gives `400` with the field.
    let (status, _, body) = test.get("/api/items?sort=nope").await;
    assert_eq!(status, 400, "{body}");
    assert_field(&body, "sort");
    for value in ["abc", "-1"] {
        let (status, _, body) = test.get(&format!("/api/items?min_tokens={value}")).await;
        assert_eq!(status, 400, "{value}: {body}");
        assert_field(&body, "min_tokens");
    }
}

#[tokio::test]
async fn api_item_gives_the_item_and_its_history_with_the_flag() {
    let test = open();
    let item = test.page("Plain", "plain", "First <b>\n\nSecond");

    let (status, body) = test.get_json(&format!("/api/items/{}", item.id)).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["id"], json!(item.id));
    assert_eq!(body["title"], "Plain");
    assert_eq!(body["slug"], "plain");
    assert_eq!(body["kind"], "memory");
    assert_eq!(body["version"], 1);
    assert_eq!(body["blocks"].as_array().unwrap().len(), 2, "{body}");
    assert_eq!(body["blocks"][0]["markdown"], "First <b>", "{body}");
    assert!(
        body["history"].is_null(),
        "no flag: `history` is null: {body}"
    );

    // The slug gives the same item.
    let (status, body) = test.get_json("/api/items/plain").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["id"], json!(item.id));
    assert!(body["history"].is_null(), "{body}");

    // The flag `history=1` adds the history, the newest entry first.
    test.use_cases
        .update_item(
            &Caller::HUMAN,
            UpdateItemRequest {
                id: item.id,
                expected_version: item.version,
                ops: vec![Operation::SetTitle {
                    title: "Renamed".to_string(),
                }],
            },
        )
        .expect("The title changes");
    let (status, body) = test
        .get_json(&format!("/api/items/{}?history=1", item.id))
        .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["title"], "Renamed", "{body}");
    let history = body["history"].as_array().expect("the history is an array");
    assert!(history.len() >= 4, "{body}");
    assert_eq!(history[0]["operation"], "set_title", "{body}");
    assert_eq!(
        history.last().unwrap()["operation"],
        "item_create",
        "{body}"
    );
    let entries: Vec<i64> = history
        .iter()
        .map(|entry| entry["entry"].as_i64().unwrap())
        .collect();
    let mut newest_first = entries.clone();
    newest_first.sort();
    newest_first.reverse();
    assert_eq!(entries, newest_first, "{body}");

    // An unknown item gives `404` with the error shape.
    let (status, _, body) = test.get("/api/items/99999").await;
    assert_eq!(status, 404, "{body}");
    assert_error(&body, "not_found");
    let (status, _, body) = test.get("/api/items/no-such-slug").await;
    assert_eq!(status, 404, "{body}");
    assert_error(&body, "not_found");

    // Another value of the flag gives `400` with the field.
    let (status, _, body) = test
        .get(&format!("/api/items/{}?history=true", item.id))
        .await;
    assert_eq!(status, 400, "{body}");
    assert_field(&body, "history");
}

#[tokio::test]
async fn api_children_gives_the_item_and_its_children() {
    let test = open();
    let named = test.page("Named", "named", "The page that the root names.");
    let third = test.simple_item(Kind::Memory, "Third", None, None);
    let root = test.item(CreateItemRequest {
        kind: Kind::Memory,
        title: "Root".to_string(),
        project: None,
        status: None,
        slug: Some("root".to_string()),
        tags: None,
        fields: None,
        markdown: Some("See `named` and `nowhere`.".to_string()),
        relations: Some(vec![RelationInput {
            type_: RelationType("see-also".to_string()),
            to: third.id.0.to_string(),
        }]),
        gate: None,
    });

    // The digits of the id give the item and its two children.
    let (status, body) = test
        .get_json(&format!("/api/items/{}/children", root.id))
        .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["item"]["id"], json!(root.id));
    assert_eq!(body["item"]["slug"], "root", "{body}");
    let children = body["children"].as_array().expect("`children` is an array");
    // The order is by change date: `Third` is created after `Named`, thus it is first.
    assert_eq!(children.len(), 2, "{body}");
    assert_eq!(children[0]["item"]["id"], json!(third.id), "{body}");
    assert_eq!(children[0]["relations"], json!(["see-also"]), "{body}");
    assert_eq!(children[0]["named"], false, "{body}");
    assert_eq!(children[1]["item"]["id"], json!(named.id), "{body}");
    assert_eq!(children[1]["relations"], json!([]), "{body}");
    assert_eq!(children[1]["named"], true, "{body}");

    // The slug gives the same answer.
    let (status, by_slug) = test.get_json("/api/items/root/children").await;
    assert_eq!(status, 200, "{by_slug}");
    assert_eq!(by_slug, body, "{by_slug}");

    // The route accepts `GET` only.
    let (status, _, body) = test.send(Method::POST, "/api/items/root/children").await;
    assert_eq!(status, 404, "{body}");
    assert_error(&body, "not_found");
}

#[tokio::test]
async fn api_items_rows_gives_the_rows_in_the_order_of_the_request() {
    let test = open();
    let first = test.page("The first memory", "first", "The page.");
    let second = test.simple_item(Kind::Task, "A task", None, None);
    let third = test.simple_item(Kind::Doc, "A deleted doc", None, None);
    test.delete(&third);
    let path = format!(
        "/api/items/rows?ids={},{},{}",
        third.id, first.id, second.id
    );

    // The order is the order of the request. A deleted item is in the answer.
    let (status, body) = test.get_json(&path).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body.as_object().unwrap().len(), 1, "{body}");
    let items = body["items"].as_array().expect("`items` is an array");
    let ids: Vec<Value> = items.iter().map(|row| row["id"].clone()).collect();
    assert_eq!(
        ids,
        [json!(third.id), json!(first.id), json!(second.id)],
        "{body}"
    );
    assert_eq!(items[0]["deleted"], true, "{body}");
    assert_eq!(items[0]["title"], "A deleted doc", "{body}");
    assert_eq!(items[1]["deleted"], false, "{body}");
    assert_eq!(items[1]["slug"], "first", "{body}");
    assert_eq!(items[1]["kind"], "memory", "{body}");
    assert_eq!(items[1].as_object().unwrap().len(), 10, "{items:?}");

    // The spaces around an id are not a part of it. A second occurrence and an unknown id
    // give no row.
    let path = format!(
        "/api/items/rows?ids=%20{}%20,%2099999,%20{}%20",
        first.id, first.id
    );
    let (status, body) = test.get_json(&path).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["items"].as_array().map(Vec::len), Some(1), "{body}");
    assert_eq!(body["items"][0]["id"], json!(first.id), "{body}");

    // The key that is absent, and the key that is empty, give an empty answer.
    for path in ["/api/items/rows", "/api/items/rows?ids="] {
        let (status, body) = test.get_json(path).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body, json!({"items": []}), "{body}");
    }

    // The path is static: `rows` is not the id of an item.
    let (status, _, body) = test.get("/api/items/no-such-item").await;
    assert_eq!(status, 404, "{body}");
    assert_error(&body, "not_found");

    // A value that is not the id of an item gives `400` with the field.
    for value in ["abc", "0", "-3", "1,,2", "1.5"] {
        let path = format!("/api/items/rows?ids={value}");
        let (status, _, body) = test.get(&path).await;
        assert_eq!(status, 400, "{value}: {body}");
        assert_field(&body, "ids");
    }

    // More than 1000 ids gives `400` with the field. 1000 ids are accepted: the answer has
    // the rows of the items of the database, in the order of the request.
    let ids = (1..=1001)
        .map(|id| id.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let (status, _, body) = test.get(&format!("/api/items/rows?ids={ids}")).await;
    assert_eq!(status, 400, "{body}");
    assert_field(&body, "ids");
    let ids = (1..=1000)
        .map(|id| id.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let (status, body) = test.get_json(&format!("/api/items/rows?ids={ids}")).await;
    assert_eq!(status, 200, "{body}");
    let ids: Vec<Value> = body["items"]
        .as_array()
        .expect("`items` is an array")
        .iter()
        .map(|row| row["id"].clone())
        .collect();
    assert_eq!(
        ids,
        [json!(first.id), json!(second.id), json!(third.id)],
        "{body}"
    );

    // The route accepts `GET` only.
    let (status, _, body) = test.send(Method::POST, "/api/items/rows?ids=1").await;
    assert_eq!(status, 404, "{body}");
    assert_error(&body, "not_found");
}

#[tokio::test]
async fn api_tree_roots_gives_the_roots_and_the_missing_values() {
    let mut config = Config::default();
    for (name, root_items) in [
        ("one", vec!["99999".to_string()]),
        ("two", vec!["a".to_string(), "b".to_string()]),
    ] {
        config.projects.insert(
            name.to_string(),
            ProjectConfig {
                trunk: "main".to_string(),
                workspaces: vec![format!("ws-{name}")],
                root_items,
                ..ProjectConfig::default()
            },
        );
    }
    let test = open_with(|_| config);
    // A slug of `root_items` gives the item of the project of the config: the pages are in
    // the project `two`.
    test.page_in("A", "a", "The page a.", Some("two"));
    test.page_in("B", "b", "The page b.", Some("two"));

    let (status, body) = test.get_json("/api/tree/roots").await;

    assert_eq!(status, 200, "{body}");
    let roots = body["roots"].as_array().expect("`roots` is an array");
    // The item that changed last is first: `b` is created after `a`.
    assert_eq!(roots.len(), 2, "{body}");
    assert_eq!(roots[0]["slug"], "b", "{body}");
    assert_eq!(roots[1]["slug"], "a", "{body}");
    assert_eq!(
        body["missing"],
        json!([{"project": "one", "value": "99999"}]),
        "{body}"
    );

    // The route accepts `GET` only.
    let (status, _, body) = test.send(Method::POST, "/api/tree/roots").await;
    assert_eq!(status, 404, "{body}");
    assert_error(&body, "not_found");
}

#[tokio::test]
async fn api_graph_gives_the_nodes_and_the_edges_with_the_filters() {
    let mut config = Config::default();
    config.projects.insert(
        "nazarick".to_string(),
        ProjectConfig {
            trunk: "main".to_string(),
            workspaces: vec!["ws".to_string()],
            ..ProjectConfig::default()
        },
    );
    let test = open_with(|_| config);
    let plan = test.simple_item(Kind::Plan, "A plan", None, None);
    let task = test.item(CreateItemRequest {
        kind: Kind::Task,
        title: "A task".to_string(),
        project: None,
        status: None,
        slug: None,
        tags: None,
        fields: None,
        markdown: None,
        relations: Some(vec![RelationInput {
            type_: RelationType("has-plan".to_string()),
            to: plan.id.0.to_string(),
        }]),
        gate: None,
    });
    let note = test.simple_item(Kind::Memory, "A note", None, None);
    let old_plan = test.simple_item(Kind::Plan, "An old plan", Some("Archived"), None);
    let in_project = test.simple_item(Kind::Memory, "In the project", None, Some("nazarick"));
    // A relation in the two directions between two nodes: two arrows.
    test.use_cases
        .update_item(
            &Caller::HUMAN,
            UpdateItemRequest {
                id: plan.id,
                expected_version: plan.version,
                ops: vec![Operation::AddRelation {
                    type_: RelationType("see-also".to_string()),
                    to: task.id.0.to_string(),
                }],
            },
        )
        .expect("The relation is added");
    let deleted = test.item(CreateItemRequest {
        kind: Kind::Doc,
        title: "A deleted doc".to_string(),
        project: None,
        status: None,
        slug: None,
        tags: None,
        fields: None,
        markdown: None,
        relations: Some(vec![RelationInput {
            type_: RelationType("see-also".to_string()),
            to: note.id.0.to_string(),
        }]),
        gate: None,
    });
    test.delete(&deleted);

    // No filter: each item that is not deleted, in the order of the ids.
    let (status, body) = test.get_json("/api/graph").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body.as_object().unwrap().len(), 2, "{body}");
    let nodes = body["nodes"].as_array().expect("`nodes` is an array");
    let ids: Vec<i64> = nodes
        .iter()
        .map(|node| node["id"].as_i64().expect("an id"))
        .collect();
    let mut expected: Vec<i64> = [plan.id, task.id, note.id, old_plan.id, in_project.id]
        .iter()
        .map(|id| id.0)
        .collect();
    expected.sort();
    assert_eq!(ids, expected, "{body}");
    let row = &nodes[0];
    assert_eq!(row.as_object().unwrap().len(), 10, "{row}");
    assert_eq!(row["kind"], "plan");
    assert!(row["slug"].is_string(), "{row}");
    assert_eq!(row["title"], "A plan");
    assert_eq!(row["status"], "Draft");
    assert_eq!(row["project"], json!(null));
    assert_eq!(row["deleted"], false);
    assert!(row["priority"].is_null(), "{row}");
    // The count of the tokens is a whole number: a page with no content has 0.
    assert!(row["token_count"].is_i64(), "{row}");
    assert!(row["updated_at"].is_string(), "{row}");

    // Each relation between two nodes gives one arrow, in the order of the from item, the
    // type and the to item.
    let edges = body["edges"].as_array().expect("`edges` is an array");
    assert_eq!(
        serde_json::to_value(edges).unwrap(),
        json!([
            {"from": plan.id, "type": "see-also", "to": task.id},
            {"from": task.id, "type": "has-plan", "to": plan.id},
        ]),
        "{body}"
    );
    assert_eq!(edges[0].as_object().unwrap().len(), 3, "{edges:?}");

    // The kinds: the nodes of the other kinds go, and the arrows go with them.
    let (status, body) = test.get_json("/api/graph?kind=plan").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["nodes"].as_array().unwrap().len(), 2, "{body}");
    assert!(body["edges"].as_array().unwrap().is_empty(), "{body}");

    // `active` leaves out the statuses that are terminal.
    let (status, body) = test.get_json("/api/graph?kind=plan&status=active").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["nodes"].as_array().unwrap().len(), 1, "{body}");
    assert_eq!(body["nodes"][0]["title"], "A plan", "{body}");
    let (status, body) = test.get_json("/api/graph?kind=plan&status=Archived").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["nodes"][0]["title"], "An old plan", "{body}");

    // The project.
    let (status, body) = test.get_json("/api/graph?project=nazarick").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["nodes"][0]["title"], "In the project", "{body}");
    assert!(body["edges"].as_array().unwrap().is_empty(), "{body}");

    // The type: the arrows of the type, and the nodes that they touch only.
    let (status, body) = test.get_json("/api/graph?type=has-plan").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["nodes"].as_array().unwrap().len(), 2, "{body}");
    assert_eq!(body["edges"].as_array().unwrap().len(), 1, "{body}");
    assert_eq!(body["edges"][0]["type"], "has-plan", "{body}");
    let (status, body) = test.get_json("/api/graph?type=see-also").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["nodes"].as_array().unwrap().len(), 2, "{body}");
    // The arrow of the deleted doc is not in the answer.
    assert_eq!(body["edges"].as_array().unwrap().len(), 1, "{body}");

    // A bad value gives `400` with the field.
    let (status, _, body) = test.get("/api/graph?kind=nope").await;
    assert_eq!(status, 400, "{body}");
    assert_field(&body, "kind");
    let (status, _, body) = test.get("/api/graph?kind=task,").await;
    assert_eq!(status, 400, "{body}");
    assert_field(&body, "kind");
    let (status, _, body) = test.get("/api/graph?type=nope").await;
    assert_eq!(status, 400, "{body}");
    assert_field(&body, "type");
    let (status, _, body) = test.get("/api/graph?status=Initial,").await;
    assert_eq!(status, 400, "{body}");
    assert_field(&body, "status");

    // The route accepts `GET` only.
    let (status, _, body) = test.send(Method::POST, "/api/graph").await;
    assert_eq!(status, 404, "{body}");
    assert_error(&body, "not_found");
}

#[tokio::test]
async fn api_tree_roots_gives_the_root_of_the_project_of_the_config() {
    let mut config = Config::default();
    for name in ["one", "two"] {
        config.projects.insert(
            name.to_string(),
            ProjectConfig {
                trunk: "main".to_string(),
                workspaces: vec![format!("ws-{name}")],
                root_items: vec!["shared".to_string()],
                ..ProjectConfig::default()
            },
        );
    }
    let test = open_with(|_| config);
    let in_one = test.page_in("One", "shared", "The page of one.", Some("one"));
    let in_two = test.page_in("Two", "shared", "The page of two.", Some("two"));

    let (status, body) = test.get_json("/api/tree/roots").await;

    // Each project gets its own item: the slug gives the item of that project.
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        body["roots"]
            .as_array()
            .expect("`roots` is an array")
            .iter()
            .map(|row| (
                row["id"].as_i64(),
                row["slug"].as_str(),
                row["project"].as_str()
            ))
            .collect::<Vec<_>>(),
        [
            (Some(in_two.id.0), Some("shared"), Some("two")),
            (Some(in_one.id.0), Some("shared"), Some("one")),
        ],
        "{body}"
    );
    assert_eq!(body["missing"], json!([]), "{body}");
}

#[tokio::test]
async fn api_children_gives_404_for_an_unknown_item() {
    let test = open();

    for path in [
        "/api/items/99999/children",
        "/api/items/no-such-slug/children",
    ] {
        let (status, _, body) = test.get(path).await;
        assert_eq!(status, 404, "{path}: {body}");
        assert_error(&body, "not_found");
    }
}

#[tokio::test]
async fn api_children_gives_400_for_a_slug_of_two_projects() {
    let mut config = Config::default();
    for name in ["nazarick", "sample_app"] {
        config.projects.insert(
            name.to_string(),
            ProjectConfig {
                trunk: "main".to_string(),
                workspaces: vec![format!("ws-{name}")],
                ..ProjectConfig::default()
            },
        );
    }
    let test = open_with(|_| config);
    let memory = test.page_in("Shared memory", "shared", "The memory.", Some("nazarick"));
    let task = test.item(CreateItemRequest {
        kind: Kind::Task,
        title: "Shared task".to_string(),
        project: Some("sample_app".to_string()),
        status: None,
        slug: Some("shared".to_string()),
        tags: None,
        fields: None,
        markdown: None,
        relations: None,
        gate: None,
    });

    let (status, _, body) = test.get("/api/items/shared/children").await;

    assert_eq!(status, 400, "{body}");
    let json = assert_error(&body, "invalid_argument");
    assert_eq!(json["error"]["details"]["field"], json!("item"), "{body}");
    assert_eq!(
        json["error"]["details"]["candidates"],
        json!([
            { "id": memory.id, "project": "nazarick" },
            { "id": task.id, "project": "sample_app" },
        ]),
        "{body}"
    );
}

#[tokio::test]
async fn api_item_version_gives_the_old_page() {
    let test = open();
    let item = test.page("History", "history", "Old text");

    let current = test
        .use_cases
        .get_item(
            &Caller::HUMAN,
            nazarick_app::dto::GetItemRequest {
                item: item.id.to_string(),
                format: Default::default(),
                history: false,
                project: None,
            },
        )
        .unwrap();
    let block = match current {
        nazarick_app::dto::GetItemResponse::Full(full) => full.blocks[0].id.clone(),
        other => panic!("{other:?}"),
    };
    test.use_cases
        .update_item(
            &Caller::HUMAN,
            UpdateItemRequest {
                id: item.id,
                expected_version: 1,
                ops: vec![Operation::ReplaceBlock {
                    block_id: block,
                    markdown: "New text".to_string(),
                }],
            },
        )
        .expect("The block changes");

    let (status, body) = test
        .get_json(&format!("/api/items/{}/versions/1", item.id))
        .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["version"], 1, "{body}");
    assert_eq!(body["blocks"][0]["markdown"], "Old text", "{body}");
    assert!(body["history"].is_null(), "{body}");

    let (status, body) = test
        .get_json(&format!("/api/items/{}/versions/2", item.id))
        .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["version"], 2, "{body}");
    assert_eq!(body["blocks"][0]["markdown"], "New text", "{body}");

    // The slug gives the same page.
    let (status, body) = test.get_json("/api/items/history/versions/1").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["blocks"][0]["markdown"], "Old text", "{body}");

    // An unknown version gives `404` with the error shape.
    let (status, _, body) = test
        .get(&format!("/api/items/{}/versions/99", item.id))
        .await;
    assert_eq!(status, 404, "{body}");
    assert_error(&body, "not_found");

    // A version that is not an integer gives `400` on `version`.
    let (status, _, body) = test
        .get(&format!("/api/items/{}/versions/x", item.id))
        .await;
    assert_eq!(status, 400, "{body}");
    assert_field(&body, "version");
}

#[tokio::test]
async fn api_search_uses_the_use_case_search() {
    let test = open();
    test.page(
        "Filters",
        "filters",
        "The store of the filters of the list: workforceFilterStore.",
    );
    test.simple_item(Kind::Task, "A task with no page", None, None);
    test.page("Zebra", "zebra", "A page about a zebra.");

    let (status, body) = test.get_json("/api/search?query=workforce").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["items"].as_array().unwrap().len(), 1, "{body}");
    let hit = &body["items"][0]["blocks"][0];
    assert!(
        hit["snippet"]
            .as_str()
            .unwrap()
            .contains("workforceFilterStore"),
        "{body}"
    );
    assert!(hit["score"].is_number(), "{body}");
    assert!(hit["phantom"].is_boolean(), "{body}");
    assert_eq!(body["blocks"], 1, "{body}");
    assert_eq!(body["truncated"], false, "{body}");

    // The filters of the use case: the kind. An item with no page has no block to find.
    let (status, body) = test.get_json("/api/search?query=zebra&kinds=memory").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["items"][0]["title"], "Zebra", "{body}");
    let (status, body) = test.get_json("/api/search?query=zebra&kinds=task").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["items"].as_array().unwrap().len(), 0, "{body}");

    // A kind that does not exist gives `400` with the field.
    let (status, _, body) = test.get("/api/search?query=x&kinds=nope").await;
    assert_eq!(status, 400, "{body}");
    assert_field(&body, "kinds");

    // An empty query gives the error of the use case.
    let (status, _, body) = test.get("/api/search").await;
    assert_eq!(status, 400, "{body}");
    assert_error(&body, "invalid_argument");
}

#[tokio::test]
async fn api_history_gives_the_newest_entry_first() {
    let test = open();
    let first = test.page("First", "first", "One.");
    let second = test.page("Second", "second", "Two.");
    // An agent makes an item: its entries have the name of the agent.
    let bob = test.agent("bob");
    let third = test
        .use_cases
        .create_item(
            &bob,
            CreateItemRequest {
                kind: Kind::Task,
                title: "Third".to_string(),
                project: None,
                status: None,
                slug: None,
                tags: None,
                fields: None,
                markdown: Some("Three.".to_string()),
                relations: None,
                gate: None,
            },
        )
        .expect("The item is created");

    let (status, body) = test.get_json("/api/history").await;
    assert_eq!(status, 200, "{body}");
    let entries = body["entries"].as_array().expect("the entries");
    assert_eq!(entries.len(), 6, "the item and its block, for each item");
    let ids: Vec<i64> = entries
        .iter()
        .map(|entry| entry["entry"].as_i64().unwrap())
        .collect();
    let mut newest_first = ids.clone();
    newest_first.sort();
    newest_first.reverse();
    assert_eq!(ids, newest_first, "{body}");
    assert_eq!(entries[0]["item_id"], json!(third.id), "{body}");
    // The order is the order of the creations: `third`, `second`, then `first`.
    let items_of: Vec<i64> = entries
        .iter()
        .map(|entry| entry["item_id"].as_i64().unwrap())
        .collect();
    assert!(items_of.contains(&second.id.0), "{body}");
    assert!(
        items_of.iter().position(|id| *id == second.id.0).unwrap()
            < items_of.iter().position(|id| *id == first.id.0).unwrap(),
        "{body}"
    );
    assert_eq!(
        entries.last().unwrap()["item_id"],
        json!(first.id),
        "{body}"
    );
    assert_eq!(entries[0]["identity"]["name"], "bob", "{body}");

    // With an item: the entries of the item only.
    let (status, body) = test
        .get_json(&format!("/api/history?item={}", first.id))
        .await;
    assert_eq!(status, 200, "{body}");
    let entries = body["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2, "{body}");
    assert!(
        entries
            .iter()
            .all(|entry| entry["item_id"] == json!(first.id)),
        "{body}"
    );

    // An unknown item gives `404`; an item that is not an integer gives `400` on `item`.
    let (status, _, body) = test.get("/api/history?item=99999").await;
    assert_eq!(status, 404, "{body}");
    assert_error(&body, "not_found");
    let (status, _, body) = test.get("/api/history?item=first").await;
    assert_eq!(status, 400, "{body}");
    assert_field(&body, "item");

    // With an identity: the entries of the transactions of that name only.
    let (status, body) = test.get_json("/api/history?identity=bob").await;
    assert_eq!(status, 200, "{body}");
    let entries = body["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2, "{body}");
    assert!(
        entries
            .iter()
            .all(|entry| entry["identity"]["name"] == "bob"),
        "{body}"
    );
    let (status, body) = test.get_json("/api/history?identity=tester").await;
    assert_eq!(status, 200, "{body}");
    let entries = body["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 4, "{body}");
    assert!(
        entries
            .iter()
            .all(|entry| entry["identity"]["name"] == "tester"),
        "{body}"
    );
    let (status, body) = test.get_json("/api/history?identity=nobody").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["entries"].as_array().unwrap().len(), 0, "{body}");

    // With a limit: the newest entries only.
    let all = test.get_json("/api/history").await.1;
    let (status, body) = test.get_json("/api/history?limit=3").await;
    assert_eq!(status, 200, "{body}");
    let entries = body["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 3, "{body}");
    assert_eq!(entries[0], all["entries"][0], "{body}");
    assert_eq!(entries[2], all["entries"][2], "{body}");
    let (status, _, body) = test.get("/api/history?limit=0").await;
    assert_eq!(status, 400, "{body}");
    assert_field(&body, "limit");

    // `since` is a time (RFC 3339 or a date); a bad value gives `400` on `since`.
    let (status, _, body) = test.get("/api/history?since=yesterday").await;
    assert_eq!(status, 400, "{body}");
    assert_field(&body, "since");
    let (status, body) = test.get_json("/api/history?since=2999-01-01").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["entries"].as_array().unwrap().len(), 0, "{body}");
}

#[tokio::test]
async fn frontend_is_served_from_the_directory() {
    let test = open_with_frontend(|_| Config::default());
    for path in ["/", "/items/7", "/search", "/history"] {
        let (status, content_type, body) = test.get(path).await;
        assert_eq!(status, 200, "{path}: {body}");
        assert!(
            content_type.starts_with("text/html"),
            "{path}: {content_type}"
        );
        assert_eq!(body, INDEX_HTML, "{path}");
    }

    let (status, content_type, body) = test.get("/assets/app.js").await;
    assert_eq!(status, 200, "{body}");
    assert!(
        content_type.contains("javascript"),
        "the content type of JavaScript: {content_type}"
    );
    assert_eq!(body, APP_JS);

    // The JSON routes are under `/api`, with the same router.
    let (status, body) = test.get_json("/api/describe").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["version"], env!("CARGO_PKG_VERSION"), "{body}");
}

#[tokio::test]
async fn unknown_api_path_gives_the_json_error() {
    let test = open_with_frontend(|_| Config::default());
    for path in [
        "/api/nope",
        "/api",
        "/api/",
        "/api/items/7/extra",
        "/api/items/7/versions",
    ] {
        let (status, content_type, body) = test.get(path).await;
        assert_eq!(status, 404, "{path}: {body}");
        assert!(
            content_type.starts_with("application/json"),
            "{path}: {content_type}"
        );
        assert_error(&body, "not_found");
        assert!(
            !body.contains("app.js"),
            "{path}: the answer is not index.html"
        );
    }

    // A method other than `GET` on a route gives the same response.
    for path in ["/api/items", "/api/describe", "/api/search"] {
        let (status, headers, body) = test.send(Method::POST, path).await;
        let content_type = content_type(&headers);
        assert_eq!(status, 404, "{path}: {body}");
        assert!(
            content_type.starts_with("application/json"),
            "{path}: {content_type}"
        );
        assert_error(&body, "not_found");
    }

    // A path that is not under `/api` gives the SPA.
    let (status, _, body) = test.get("/nowhere").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body, INDEX_HTML);
}

#[tokio::test]
async fn a_missing_directory_gives_the_short_page() {
    let test = open();
    for path in ["/", "/items/7", "/assets/app.js"] {
        let (status, content_type, body) = test.get(path).await;
        assert_eq!(status, 503, "{path}: {body}");
        assert!(
            content_type.starts_with("text/html"),
            "{path}: {content_type}"
        );
        assert!(body.contains("The frontend is not built"), "{path}: {body}");
        assert!(body.contains("pnpm --dir web install"), "{path}: {body}");
        assert!(body.contains("pnpm --dir web build"), "{path}: {body}");
    }

    // The JSON routes need no frontend.
    let (status, body) = test.get_json("/api/items").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["items"].as_array().unwrap().len(), 0, "{body}");
    let (status, _, body) = test.get("/api/nope").await;
    assert_eq!(status, 404, "{body}");
    assert_error(&body, "not_found");

    // A directory without `index.html` is a frontend that is not built.
    let empty = tempfile::tempdir().unwrap();
    std::fs::write(empty.path().join("app.js"), "console.log(1);").unwrap();
    let test = open_on(|_| Config::default(), Some(empty));
    let (status, _, body) = test.get("/").await;
    assert_eq!(status, 503, "{body}");
    assert!(body.contains("pnpm --dir web build"), "{body}");
}

#[tokio::test]
async fn the_web_port_sends_no_cors_header() {
    let test = open_with_frontend(|_| Config::default());
    for path in [
        "/",
        "/assets/app.js",
        "/api/describe",
        "/api/items",
        "/api/nope",
    ] {
        let response = test
            .web
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri(path)
                    .header(header::ORIGIN, "http://other.example:8000")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(
            response
                .headers()
                .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
                .is_none(),
            "{path} sends the header Access-Control-Allow-Origin"
        );
    }
}

#[tokio::test]
async fn ports_are_separate() {
    let test = open_with_frontend(|_| Config::default());
    // The router of the API has no route of the web port.
    let response = test
        .api
        .clone()
        .oneshot(Request::get("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status().as_u16(), 404);
    let (status, headers, body) = test.send_to(&test.api, Method::GET, "/api/items").await;
    let api_content_type = content_type(&headers);
    assert_eq!(status, 404, "GET /api/items on the API router");
    assert!(
        api_content_type.starts_with("application/json"),
        "{api_content_type}"
    );
    assert_error(&body, "not_found");
    let response = test
        .api
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/v1/whoami")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status().as_u16(), 401);

    // The router of the web port has no route of the API: the file service refuses the
    // method `POST` with `405`, and no use case runs.
    let (status, _, body) = test.send(Method::POST, "/v1/whoami").await;
    assert_eq!(status, 405, "POST /v1/whoami on the web router: {body}");
    assert!(!body.contains(r#""code""#), "{body}");
    let (status, _, body) = test.send(Method::POST, "/v1/list_items").await;
    assert_eq!(status, 405, "POST /v1/list_items on the web router: {body}");

    // The JSON routes of the web port need no token.
    let (status, body) = test.get_json("/api/items").await;
    assert_eq!(status, 200);
    assert_eq!(body["items"].as_array().unwrap().len(), 0, "{body}");
}
