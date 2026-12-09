//! The tests of the MCP endpoint of the daemon with the in-process client of rmcp. The
//! router runs on `127.0.0.1` with the port 0: no test needs a fixed port, the network or
//! a model.

use std::sync::Arc;
use std::time::Duration;

use nazarick_app::api::{Api, DirectApi};
use nazarick_app::clock::SystemClock;
use nazarick_app::use_cases::UseCases;
use nazarick_app::use_cases::describe::{READ_TOOLS, TOOLS};
use nazarick_core::config::Config;
use nazarick_server::auth::AdminToken;
use nazarick_server::router;
use rmcp::ServiceExt;
use rmcp::model::CallToolRequestParams;
use rmcp::service::{RoleClient, RunningService};
use rmcp::transport::StreamableHttpClientTransport;
use serde_json::{Value, json};

/// The admin token of the tests.
const ADMIN: &str = "the-admin-token-of-the-tests";

/// The time limit of one request of the client.
const LIMIT: Duration = Duration::from_secs(10);

/// A daemon on a database in a temporary directory, and its MCP client. The directory lives
/// as long as the daemon.
struct Test {
    client: RunningService<RoleClient, ()>,
    /// The task of the daemon. It stops when the test drops the daemon.
    _server: tokio::task::JoinHandle<()>,
    _dir: tempfile::TempDir,
}

/// Starts the daemon on a new database, with the default config, and connects the MCP client.
async fn open() -> Test {
    open_with(Config::default()).await
}

/// Starts the daemon on a new database, with the config `config`, and connects the MCP
/// client.
async fn open_with(config: Config) -> Test {
    let dir = tempfile::tempdir().unwrap();
    let use_cases = UseCases::open(
        &dir.path().join("nazarick.db"),
        "tester",
        None,
        config,
        Arc::new(SystemClock),
    )
    .unwrap();
    let api: Arc<dyn Api> = Arc::new(DirectApi::new(Arc::new(use_cases)));
    let router = router(api, AdminToken::new(ADMIN.to_string()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/mcp", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

    let transport = StreamableHttpClientTransport::from_uri(url);
    let client = tokio::time::timeout(LIMIT, ().serve(transport))
        .await
        .expect("the handshake of the client does not hang")
        .expect("the handshake of the client succeeds");

    Test {
        client,
        _server: server,
        _dir: dir,
    }
}

impl Test {
    /// Calls the tool `name` with the JSON `arguments`.
    async fn call(&self, name: &str, arguments: Value) -> rmcp::model::CallToolResult {
        let request = CallToolRequestParams::new(name.to_string()).with_arguments(
            arguments
                .as_object()
                .expect("the arguments are an object")
                .clone(),
        );
        tokio::time::timeout(LIMIT, self.client.call_tool(request))
            .await
            .expect("the call of the tool does not hang")
            .expect("the server answers the call")
    }

    /// The `structured_content` of the result of a tool.
    fn structured(result: &rmcp::model::CallToolResult) -> Value {
        result
            .structured_content
            .clone()
            .expect("the result has structured_content")
    }

    /// Makes an identity of an agent and gives its token.
    async fn token(&self) -> String {
        let result = self
            .call(
                "identity",
                json!({ "name": "agent", "workspace": "ws", "branch": "main" }),
            )
            .await;
        assert_ne!(result.is_error, Some(true), "{result:?}");
        Self::structured(&result)["token"]
            .as_str()
            .expect("the token of the identity")
            .to_string()
    }

    /// Makes an item of the kind `memory` and gives its JSON.
    async fn item(&self, token: &str) -> Value {
        let result = self
            .call(
                "create_item",
                json!({
                    "token": token,
                    "kind": "memory",
                    "title": "A memory",
                    "markdown": "The first block.\n\nThe second block.",
                }),
            )
            .await;
        assert_ne!(result.is_error, Some(true), "{result:?}");
        Self::structured(&result)
    }
}

#[tokio::test]
async fn initialize_gives_the_name_and_the_version() {
    let test = open().await;
    let info = test.client.peer_info().expect("the result of initialize");
    let server_info = info.server_info.clone().expect("serverInfo");
    assert_eq!(server_info.name, "nazarick");
    assert_eq!(server_info.version, env!("CARGO_PKG_VERSION"));
}

#[tokio::test]
async fn tools_list_gives_the_17_tools_with_the_token() {
    let test = open().await;
    let tools = tokio::time::timeout(LIMIT, test.client.list_all_tools())
        .await
        .expect("tools/list does not hang")
        .expect("tools/list succeeds");
    let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_ref()).collect();
    assert_eq!(names, TOOLS);
    for tool in &tools {
        assert!(
            tool.description
                .as_ref()
                .is_some_and(|text| !text.is_empty()),
            "the tool {} has a description",
            tool.name
        );
        let schema = &tool.input_schema;
        let required: Option<Vec<&str>> =
            schema
                .get("required")
                .and_then(Value::as_array)
                .map(|values| {
                    values
                        .iter()
                        .filter_map(|value| value.as_str())
                        .collect::<Vec<&str>>()
                });
        let properties = schema.get("properties");
        if tool.name == "identity" {
            let properties = properties.unwrap_or_else(|| panic!("{:?}", tool.input_schema));
            assert!(!required.as_deref().unwrap_or_default().contains(&"token"));
            assert!(properties.get("token").is_none());
        } else {
            let properties = properties.unwrap_or_else(|| panic!("{:?}", tool.input_schema));
            // The token is necessary on each tool of a write, and optional on the tools of a
            // read: a call with no token is a read without an identity.
            if READ_TOOLS.contains(&tool.name.as_ref()) {
                assert!(
                    !required.as_deref().unwrap_or_default().contains(&"token"),
                    "{}: {required:?}",
                    tool.name
                );
            } else {
                assert!(
                    required.as_deref().unwrap_or_default().contains(&"token"),
                    "{}: {required:?}",
                    tool.name
                );
            }
            assert_eq!(properties["token"]["type"], "string");
        }
    }
    for admin in [
        "import", "export", "restore", "undo", "snapshot", "purge", "history",
    ] {
        assert!(!names.contains(&admin), "{admin} is not a tool");
    }
}

#[tokio::test]
async fn identity_gives_the_token_and_the_identity() {
    let test = open().await;
    let result = test
        .call(
            "identity",
            json!({ "name": "agent", "workspace": "ws", "branch": "main" }),
        )
        .await;
    assert_ne!(result.is_error, Some(true), "{result:?}");
    let value = Test::structured(&result);
    assert!(value["token"].as_str().is_some_and(|t| !t.is_empty()));
    assert_eq!(value["identity"]["name"], "agent");
    let text = result.content[0]
        .as_text()
        .expect("content is text")
        .text
        .clone();
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), value);
}

#[tokio::test]
async fn whoami_gives_the_identity_of_the_token() {
    let test = open().await;
    let token = test.token().await;
    let result = test.call("whoami", json!({ "token": token })).await;
    assert_ne!(result.is_error, Some(true), "{result:?}");
    let value = Test::structured(&result);
    assert_eq!(value["name"], "agent");
}

#[tokio::test]
async fn write_and_read_gives_the_blocks_with_their_flags() {
    let test = open().await;
    let token = test.token().await;
    let item = test.item(&token).await;
    let id = item["id"].as_i64().expect("the id of the item");

    let read = test
        .call(
            "get_item",
            json!({ "token": token, "item": id.to_string() }),
        )
        .await;
    assert_ne!(read.is_error, Some(true), "{read:?}");
    let read = Test::structured(&read);
    assert_eq!(read["version"], item["version"]);
    let blocks = read["blocks"].as_array().expect("the blocks of the item");
    assert_eq!(blocks.len(), 2);
    assert!(blocks[0].get("id").is_some());

    let update = test
        .call(
            "update_item",
            json!({
                "token": token,
                "id": id,
                "expected_version": item["version"],
                "ops": [{ "op": "insert_blocks", "after": "end", "markdown": "The third block." }]
            }),
        )
        .await;
    assert_ne!(update.is_error, Some(true), "{update:?}");
    let update = Test::structured(&update);
    assert_eq!(
        update["version"].as_i64(),
        Some(item["version"].as_i64().unwrap() + 1)
    );
    let blocks = update["blocks"].as_array().expect("the blocks of the item");
    assert_eq!(blocks.len(), 3);
    assert_eq!(blocks[2]["markdown"], "The third block.");
    // The flags of a block: the gate, the origin and the gaps.
    for block in blocks {
        assert!(block.get("gate").is_some(), "{block}");
        assert!(block.get("origin").is_some(), "{block}");
    }
}

#[tokio::test]
async fn a_block_id_with_the_prefix_nz_names_the_block() {
    let test = open().await;
    let token = test.token().await;
    let item = test.item(&token).await;
    let id = item["id"].as_i64().expect("the id of the item");

    // The format `blocks` gives the id of the first block.
    let read = test
        .call(
            "get_item",
            json!({ "token": token, "item": id.to_string() }),
        )
        .await;
    assert_ne!(read.is_error, Some(true), "{read:?}");
    let read = Test::structured(&read);
    let blocks = read["blocks"].as_array().expect("the blocks of the item");
    let block = blocks[0]["id"].as_str().expect("the id of the block");

    // The prefix `nz:` of the marker line of the format `markdown` is accepted.
    let update = test
        .call(
            "update_item",
            json!({
                "token": token,
                "id": id,
                "expected_version": item["version"],
                "ops": [{
                    "op": "replace_block",
                    "block_id": format!("nz:{block}"),
                    "markdown": "Changed."
                }]
            }),
        )
        .await;
    assert_ne!(update.is_error, Some(true), "{update:?}");
    let update = Test::structured(&update);
    assert_eq!(
        update["version"].as_i64(),
        Some(item["version"].as_i64().unwrap() + 1)
    );
    let blocks = update["blocks"].as_array().expect("the blocks of the item");
    assert_eq!(blocks[0]["id"], json!(block), "{update}");
    assert_eq!(blocks[0]["markdown"], "Changed.", "{update}");
}

#[tokio::test]
async fn unauthorized_gives_is_error_and_changes_nothing() {
    let test = open().await;
    // A write needs a token: absent, unknown or empty.
    for token in [None, Some("not-a-token"), Some("")] {
        let mut arguments = json!({
            "kind": "memory",
            "title": "A memory",
            "markdown": "The block.",
        });
        if let Some(token) = token {
            arguments["token"] = json!(token);
        }
        let result = test.call("create_item", arguments).await;
        assert_eq!(result.is_error, Some(true), "{result:?}");
        let value = Test::structured(&result);
        assert_eq!(value["error"]["code"], "unauthorized", "{value}");
    }
    // A bad token on a tool of a read is an error too: the token says which identity reads.
    for tool in ["whoami", "gates", "describe"] {
        let result = test.call(tool, json!({ "token": "not-a-token" })).await;
        assert_eq!(result.is_error, Some(true), "{result:?}");
        let value = Test::structured(&result);
        assert_eq!(value["error"]["code"], "unauthorized", "{value}");
        assert_eq!(value["error"]["details"]["reason"], "unknown", "{value}");
    }
    // `whoami` and `gates` need a token: they are not tools of a read.
    for tool in ["whoami", "gates"] {
        let result = test.call(tool, json!({})).await;
        assert_eq!(result.is_error, Some(true), "{result:?}");
        let value = Test::structured(&result);
        assert_eq!(value["error"]["details"]["reason"], "missing", "{value}");
    }
    // The database has no change: the human identity sees no item.
    let result = test
        .call("list_items", json!({ "token": ADMIN, "kind": "memory" }))
        .await;
    assert_ne!(result.is_error, Some(true), "{result:?}");
    assert_eq!(Test::structured(&result)["items"], json!([]));
}

#[tokio::test]
async fn the_7_tools_of_a_read_need_no_token() {
    let test = open().await;
    // The human makes an item and a skill: a caller with no token makes nothing.
    let item = test.item(ADMIN).await;
    let id = item["id"].as_i64().expect("the id of the item");
    let skill = test
        .call(
            "create_item",
            json!({
                "token": ADMIN,
                "kind": "skill",
                "title": "A skill",
                "slug": "a-skill",
                "markdown": "# A skill",
            }),
        )
        .await;
    assert_ne!(skill.is_error, Some(true), "{skill:?}");
    for (tool, mut arguments) in [
        ("describe", json!({})),
        ("list_items", json!({ "kind": "memory" })),
        ("get_item", json!({ "item": id.to_string() })),
        ("graph", json!({ "item": id.to_string() })),
        ("search", json!({ "query": "block", "kinds": ["memory"] })),
        ("ask", json!({ "question": "block" })),
        ("load_skill", json!({ "skill": "a-skill" })),
    ] {
        let result = test.call(tool, arguments.clone()).await;
        assert_ne!(result.is_error, Some(true), "{tool}: {result:?}");
        // The absent argument and the argument `null` are the same call.
        arguments["token"] = Value::Null;
        let result = test.call(tool, arguments).await;
        assert_ne!(result.is_error, Some(true), "{tool} with null: {result:?}");
    }
    let result = test
        .call("get_item", json!({ "item": id.to_string() }))
        .await;
    let read = Test::structured(&result);
    assert_eq!(read["version"], item["version"]);
    let result = test.call("describe", json!({})).await;
    let described = Test::structured(&result);
    assert_eq!(described["tools"].as_array().map(Vec::len), Some(17));
}

#[tokio::test]
async fn load_skill_gives_the_page_with_no_marker() {
    let test = open().await;
    // An agent with a gate makes the gate `draft`.
    let gated = test
        .call(
            "identity",
            json!({ "name": "agent", "workspace": "ws", "branch": "feature", "gate": "draft" }),
        )
        .await;
    let gated = Test::structured(&gated)["token"]
        .as_str()
        .expect("the token of the identity")
        .to_string();
    // The human makes a skill with a table.
    let page = "# A skill\n\nThe instructions.\n\n| a | b |\n|---|---|\n| 1 | 2 |";
    let created = test
        .call(
            "create_item",
            json!({
                "token": ADMIN,
                "kind": "skill",
                "title": "A skill",
                "slug": "a-skill",
                "markdown": page,
            }),
        )
        .await;
    assert_ne!(created.is_error, Some(true), "{created:?}");
    let created = Test::structured(&created);
    // The agent adds one row to the table: its block has the gate.
    let added = test
        .call(
            "update_item",
            json!({
                "token": gated,
                "id": created["id"],
                "expected_version": created["version"],
                "ops": [{ "op": "insert_blocks", "after": "end", "markdown": "| 3 | 4 |" }]
            }),
        )
        .await;
    assert_ne!(added.is_error, Some(true), "{added:?}");
    let added = Test::structured(&added);
    assert_eq!(
        added["blocks"].as_array().map(Vec::len),
        Some(5),
        "the agent added one block: {added}"
    );

    // A call with no token has the view of the human: the page of the 4 blocks of the human,
    // with no marker line.
    let read = test.call("load_skill", json!({ "skill": "a-skill" })).await;
    assert_ne!(read.is_error, Some(true), "{read:?}");
    let read = Test::structured(&read);
    assert_eq!(read["item"]["slug"], "a-skill", "{read}");
    assert_eq!(read["markdown"], format!("{page}\n"), "{read}");
    assert!(!read["markdown"].as_str().unwrap().contains("<!-- nz"));

    // The agent has the gate of its block: it reads the 5 blocks.
    let read = test
        .call("load_skill", json!({ "token": gated, "skill": "a-skill" }))
        .await;
    let read = Test::structured(&read);
    assert!(
        read["markdown"].as_str().unwrap().contains("| 3 | 4 |"),
        "{read}"
    );

    // An unknown slug gives `not_found` for `skill`.
    let read = test
        .call("load_skill", json!({ "skill": "no-such-skill" }))
        .await;
    assert_eq!(read.is_error, Some(true), "{read:?}");
    let read = Test::structured(&read);
    assert_eq!(read["error"]["code"], "not_found", "{read}");
    assert_eq!(
        read["error"]["details"],
        json!({ "what": "skill", "id": "no-such-skill" })
    );

    // An incorrect slug gives `invalid_argument` for `skill`.
    let read = test
        .call("load_skill", json!({ "skill": "Bad_Slug" }))
        .await;
    assert_eq!(read.is_error, Some(true), "{read:?}");
    let read = Test::structured(&read);
    assert_eq!(read["error"]["code"], "invalid_argument", "{read}");
    assert_eq!(read["error"]["details"]["field"], "skill");
}

#[tokio::test]
async fn get_item_with_project_gives_the_item_of_that_project_and_a_slug_of_two_projects_is_invalid()
 {
    let mut config = Config::default();
    for project in ["nazarick", "sample_app"] {
        config.projects.insert(
            project.to_string(),
            nazarick_core::config::ProjectConfig {
                trunk: "main".to_string(),
                ..Default::default()
            },
        );
    }
    let test = open_with(config).await;
    let token = test.token().await;
    let make = |project: &str| {
        json!({
            "token": token,
            "kind": "doc",
            "title": "List",
            "slug": "todo-list",
            "project": project,
            "markdown": "# List",
        })
    };
    let created = test.call("create_item", make("nazarick")).await;
    assert_ne!(created.is_error, Some(true), "{created:?}");
    let first = Test::structured(&created);
    let created = test.call("create_item", make("sample_app")).await;
    assert_ne!(created.is_error, Some(true), "{created:?}");
    let second = Test::structured(&created);

    // The schema of the tool has the argument `project`.
    let tools = test.client.list_all_tools().await.unwrap();
    for name in ["get_item", "graph"] {
        let tool = tools.iter().find(|tool| tool.name == name).unwrap();
        let property = &tool.input_schema["properties"]["project"];
        assert_eq!(property["type"], json!(["string", "null"]), "{name}");
        assert!(
            property["description"]
                .as_str()
                .is_some_and(|text| !text.is_empty())
        );
    }

    // The slug alone is in two projects: the error gives the candidates.
    let result = test.call("get_item", json!({ "item": "todo-list" })).await;
    assert_eq!(result.is_error, Some(true), "{result:?}");
    let value = Test::structured(&result);
    assert_eq!(value["error"]["code"], "invalid_argument", "{value}");
    assert_eq!(
        value["error"]["details"]["candidates"],
        json!([
            { "id": first["id"], "project": "nazarick" },
            { "id": second["id"], "project": "sample_app" },
        ]),
        "{value}"
    );

    // `project` selects the item of that project, on `get_item` and on `graph`.
    let result = test
        .call(
            "get_item",
            json!({ "item": "todo-list", "project": "sample_app" }),
        )
        .await;
    assert_ne!(result.is_error, Some(true), "{result:?}");
    assert_eq!(Test::structured(&result)["id"], second["id"]);
    let result = test
        .call(
            "graph",
            json!({ "item": "todo-list", "project": "nazarick" }),
        )
        .await;
    assert_ne!(result.is_error, Some(true), "{result:?}");
    let graph = Test::structured(&result);
    assert_eq!(graph["items"][0]["id"], first["id"]);
    // A project that does not have the slug gives `not_found`.
    let result = test
        .call(
            "get_item",
            json!({ "item": "todo-list", "project": "journal" }),
        )
        .await;
    assert_eq!(result.is_error, Some(true), "{result:?}");
    assert_eq!(Test::structured(&result)["error"]["code"], "not_found");
}

#[tokio::test]
async fn a_stale_version_gives_conflict_with_the_current_version() {
    let test = open().await;
    let token = test.token().await;
    let item = test.item(&token).await;
    let version = item["version"].as_i64().expect("the version of the item");
    let result = test
        .call(
            "update_item",
            json!({
                "token": token,
                "id": item["id"],
                "expected_version": version + 1,
                "ops": []
            }),
        )
        .await;
    assert_eq!(result.is_error, Some(true), "{result:?}");
    let value = Test::structured(&result);
    assert_eq!(value["error"]["code"], "conflict", "{value}");
    assert_eq!(value["error"]["details"]["current_version"], version);
}

#[tokio::test]
async fn an_unknown_tool_gives_an_error() {
    let test = open().await;
    for name in [
        "import",
        "export",
        "restore",
        "undo",
        "snapshot",
        "purge",
        "no_such_tool",
    ] {
        let request = CallToolRequestParams::new(name.to_string()).with_arguments(
            json!({ "token": ADMIN, "source": "x" })
                .as_object()
                .unwrap()
                .clone(),
        );
        let answer = tokio::time::timeout(LIMIT, test.client.call_tool(request))
            .await
            .expect("the call of the tool does not hang");
        match answer {
            Err(_) => {}
            Ok(result) => assert_eq!(result.is_error, Some(true), "{name}: {result:?}"),
        }
    }
}

#[tokio::test]
async fn list_items_sorts_by_the_tokens_and_keeps_the_items_above_a_minimum() {
    let test = open().await;
    let token = test.token().await;
    let page = |slug: &str, lines: usize| {
        json!({
            "token": token,
            "kind": "memory",
            "title": slug,
            "slug": slug,
            "markdown": format!("# Title\n\n{}", "One line of plain English text.\n\n".repeat(lines)),
        })
    };
    for (slug, lines) in [("short", 1), ("medium", 20), ("long", 200), ("bare", 0)] {
        let mut arguments = page(slug, lines);
        if lines == 0 {
            // The item has no page.
            arguments.as_object_mut().unwrap().remove("markdown");
        }
        let result = test.call("create_item", arguments).await;
        assert_ne!(result.is_error, Some(true), "{slug}: {result:?}");
    }

    // `get_item` gives the count of the tokens of the page.
    let read = test.call("get_item", json!({ "item": "long" })).await;
    let read = Test::structured(&read);
    let long = read["token_count"].as_i64().expect("token_count");
    let read = test.call("get_item", json!({ "item": "short" })).await;
    let short = Test::structured(&read)["token_count"]
        .as_i64()
        .expect("token_count");
    assert!(short > 0 && long > short);

    // Each row has `token_count`, and `sort` gives the two orders by the count.
    let slugs = |result: &rmcp::model::CallToolResult| -> Vec<String> {
        Test::structured(result)["items"]
            .as_array()
            .expect("the items")
            .iter()
            .map(|row| row["slug"].as_str().expect("a slug").to_string())
            .collect()
    };
    for (sort, expected) in [
        ("tokens_desc", ["long", "medium", "short", "bare"]),
        ("tokens_asc", ["bare", "short", "medium", "long"]),
    ] {
        let result = test
            .call("list_items", json!({ "kind": "memory", "sort": sort }))
            .await;
        assert_ne!(result.is_error, Some(true), "{result:?}");
        assert_eq!(slugs(&result), expected, "{sort}");
    }
    let result = test
        .call(
            "list_items",
            json!({ "kind": "memory", "sort": "tokens_desc" }),
        )
        .await;
    let counts: Vec<i64> = Test::structured(&result)["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["token_count"].as_i64().unwrap())
        .collect();
    assert_eq!(counts[0], long, "the first row is the longest page");

    // `min_tokens` keeps the items at or above the value.
    let result = test
        .call(
            "list_items",
            json!({ "kind": "memory", "sort": "tokens_asc", "min_tokens": short }),
        )
        .await;
    assert_ne!(result.is_error, Some(true), "{result:?}");
    assert_eq!(slugs(&result), ["short", "medium", "long"]);

    // An unknown sort gives `invalid_argument`: the argument is not one of the names.
    let result = test
        .call("list_items", json!({ "kind": "memory", "sort": "title" }))
        .await;
    assert_eq!(result.is_error, Some(true), "{result:?}");
    let value = Test::structured(&result);
    assert_eq!(value["error"]["code"], "invalid_argument", "{value}");
    assert!(
        value["error"]["message"]
            .as_str()
            .is_some_and(|text| text.contains("tokens_desc")),
        "{value}"
    );
}
