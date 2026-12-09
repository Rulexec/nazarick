//! The reads without an identity and without a token ([`Auth::Anonymous`]) on
//! [`DirectApi`]: the view of the human, the projects that refuse these reads, and the
//! refusal of each method that is not a read.

mod common;

use std::collections::BTreeMap;
use std::sync::Arc;

use common::{identity_request, open, with_gate, with_project};
use nazarick_app::api::{Api, Auth, DirectApi};
use nazarick_app::dto::{
    AskInput, CreateItemRequest, DeleteItemRequest, DiscardGateRequest, GatesRequest,
    GetItemRequest, GetItemResponse, GraphRequest, ListItemsRequest, ReleaseGateRequest,
    RenameGateRequest, StatusFilter, UndeleteItemRequest, UpdateItemRequest,
};
use nazarick_core::config::{Config, ProjectConfig};
use nazarick_core::error::{ErrorCode, Result};
use nazarick_core::model::{ItemId, Kind};
use tempfile::TempDir;

/// The kind of each item of the tests.
const MEMORY: Kind = Kind::Memory;

/// The config of the tests: the project `open` accepts the reads without an identity (the
/// key is absent), and the project `secret` refuses them.
fn config() -> Config {
    let mut projects = BTreeMap::new();
    for (name, anonymous_reads) in [("open", true), ("secret", false)] {
        projects.insert(
            name.to_string(),
            ProjectConfig {
                trunk: "main".to_string(),
                workspaces: vec![format!("ws-{name}")],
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

/// A request of `create_item` for an item of the kind `memory` in the project `project`.
fn new_item(
    title: &str,
    project: Option<&str>,
    markdown: &str,
    to: Option<&str>,
) -> CreateItemRequest {
    CreateItemRequest {
        kind: MEMORY,
        title: title.to_string(),
        project: project.map(str::to_string),
        status: None,
        slug: None,
        tags: None,
        fields: None,
        markdown: Some(markdown.to_string()),
        relations: to.map(|to| {
            vec![nazarick_app::dto::RelationInput {
                type_: nazarick_core::model::RelationType("see-also".to_string()),
                to: to.to_string(),
            }]
        }),
        gate: None,
    }
}

/// The base of the tests.
struct Base {
    /// The directory of the database file. It lives as long as the base.
    _dir: TempDir,
    /// The path of the database file.
    database: std::path::PathBuf,
    /// The id of the item `open-one` (project `open`, relation to `secret-one`).
    open_one: ItemId,
    /// The id of the item `open-two` (project `open`, two steps from `open-one`).
    open_two: ItemId,
    /// The id of the item `secret-one` (project `secret`, between the two items of `open`).
    secret_one: ItemId,
    /// The id of the item `gated-open` (project `open`, one block with the open gate `g1`).
    gated_open: ItemId,
    /// The id of the item `gated-secret` (project `secret`, one block with the gate `g1`).
    gated_secret: ItemId,
    /// The id of the item `loose` (no project).
    loose: ItemId,
    /// The id of the item `gated-loose` (no project, one block with the gate `g1`).
    gated_loose: ItemId,
}

/// The base, the API on it, and the token of the agent that wrote the gated items.
fn base() -> (Base, Arc<dyn Api>, String) {
    let app = open(config());
    let database = app.dir.path().join("nazarick.db");
    let api: Arc<dyn Api> = Arc::new(DirectApi::new(Arc::new(app.use_cases)));
    let item = |title: &str, project: Option<&str>, markdown: &str, to: Option<&str>| {
        let item = api
            .create_item(&Auth::Human, new_item(title, project, markdown, to))
            .unwrap_or_else(|error| panic!("{title}: {error:?}"));
        (item.id, item.project.clone(), item.version)
    };
    // open-one -> secret-one -> open-two.
    let (open_two, project, _) = item("Open two", Some("open"), "The second open memory.", None);
    assert_eq!(project.as_deref(), Some("open"));
    let (secret_one, project, _) = item(
        "Secret one",
        Some("secret"),
        "The secret memory.",
        Some(&open_two.0.to_string()),
    );
    assert_eq!(project.as_deref(), Some("secret"));
    let (open_one, project, _) = item(
        "Open one",
        Some("open"),
        "The first open memory.",
        Some(&secret_one.0.to_string()),
    );
    assert_eq!(project.as_deref(), Some("open"));
    let (loose, project, _) = item("Loose", None, "The memory with no project.", None);
    assert_eq!(project, None);

    // An agent on a branch with the open gate `g1` writes one block in each project.
    let identity = api
        .identity(with_gate(
            with_project(identity_request("writer", "ws-open", "feature"), "open"),
            "g1",
        ))
        .unwrap();
    let gated = |title: &str, project: Option<&str>| {
        api.create_item(
            &Auth::Token(identity.token.clone()),
            new_item(title, project, "A gated memory.", None),
        )
        .unwrap_or_else(|error| panic!("{title}: {error:?}"))
    };
    let gated_open = gated("Gated open", Some("open"));
    let gated_secret = gated("Gated secret", Some("secret"));
    assert_eq!(gated_open.blocks[0].gate.as_deref(), Some("g1"));
    let gated_loose = gated("Gated loose", None);
    assert_eq!(gated_loose.project, None);

    (
        Base {
            _dir: app.dir,
            database,
            open_one,
            open_two,
            secret_one,
            gated_open: gated_open.id,
            gated_secret: gated_secret.id,
            loose,
            gated_loose: gated_loose.id,
        },
        api,
        identity.token,
    )
}

impl Base {
    /// The ids of the items of the base.
    fn ids(&self) -> Vec<ItemId> {
        vec![
            self.open_one,
            self.open_two,
            self.secret_one,
            self.gated_open,
            self.gated_secret,
            self.loose,
            self.gated_loose,
        ]
    }

    /// The bytes of the database file.
    fn bytes(&self) -> Vec<u8> {
        std::fs::read(&self.database).unwrap()
    }
}

/// The list of the ids of the items of the kind `memory` for `auth`.
fn ids_of_list(api: &dyn Api, auth: &Auth, project: Option<&str>) -> Vec<ItemId> {
    let list = api
        .list_items(
            auth,
            ListItemsRequest {
                kind: MEMORY,
                project: project.map(str::to_string),
                status: StatusFilter::All,
                tags: None,
                related_to: None,
                limit: None,
                min_tokens: None,
                sort: Default::default(),
            },
        )
        .unwrap();
    list.items.iter().map(|row| row.id).collect()
}

/// The ids of the items of the answer of a search or of `ask` for `auth`.
fn ids_of_search(
    api: &dyn Api,
    ask: bool,
    auth: &Auth,
    projects: Option<Vec<&str>>,
) -> Vec<ItemId> {
    let projects = projects.map(|names| names.iter().map(|name| name.to_string()).collect());
    if ask {
        api.ask(
            auth,
            AskInput {
                question: "memory".to_string(),
                kinds: vec![MEMORY],
                projects,
                limit: None,
            },
        )
        .unwrap()
        .items
    } else {
        api.search(
            auth,
            nazarick_app::dto::SearchInput {
                query: "memory".to_string(),
                kinds: vec![MEMORY],
                projects,
                ..serde_json::from_str(r#"{"query":"","kinds":["memory"]}"#).unwrap()
            },
        )
        .unwrap()
        .items
    }
    .iter()
    .map(|item| item.id)
    .collect()
}

/// A request of `get_item` in the format `blocks`.
fn get(id: ItemId) -> GetItemRequest {
    GetItemRequest {
        item: id.0.to_string(),
        format: Default::default(),
        history: false,
        project: None,
    }
}

fn full(answer: GetItemResponse) -> nazarick_app::dto::ItemFull {
    match answer {
        GetItemResponse::Full(item) => item,
        GetItemResponse::Markdown { .. } => panic!("the format is `blocks`"),
    }
}

/// The error of a call that must refuse the credential without a token.
fn refused<T: std::fmt::Debug>(result: Result<T>) {
    let error = result.expect_err("the method refuses a read without an identity");
    assert_eq!(error.code, ErrorCode::Unauthorized, "{error:?}");
    assert_eq!(error.details["reason"], "missing", "{error:?}");
}

#[test]
fn get_item_hides_the_items_of_the_hidden_project_and_keeps_the_view_of_the_human() {
    let (base, api, token) = base();
    let anonymous = Auth::Anonymous;
    for id in [base.open_one, base.loose, base.gated_open, base.gated_loose] {
        let item = full(api.get_item(&anonymous, get(id)).unwrap());
        assert_eq!(item.id, id);
        for block in &item.blocks {
            // The view of the human: each block with an open gate is phantom for the reader.
            assert_eq!(block.phantom, block.gate.is_some(), "{block:?}");
            assert_eq!(block.phantom_for_you, block.phantom, "{block:?}");
        }
    }
    // An item of the hidden project: the error of an item that the database does not have.
    for id in [base.secret_one, base.gated_secret] {
        let error = api.get_item(&anonymous, get(id)).unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound, "{error:?}");
        assert_eq!(error.details["what"], "item", "{error:?}");
    }
    // The human and the agent with a token read the items of the hidden project.
    let secret = full(api.get_item(&Auth::Human, get(base.secret_one)).unwrap());
    assert_eq!(secret.id, base.secret_one);
    let gated = full(
        api.get_item(&Auth::Token(token), get(base.gated_secret))
            .unwrap(),
    );
    // The writer has the branch of the block and the gate of the block.
    assert!(!gated.blocks[0].phantom_for_you);
}

#[test]
fn list_items_search_and_ask_leave_the_items_of_the_hidden_project_out() {
    let (base, api, _) = base();
    let anonymous = Auth::Anonymous;

    // `list_items`: the items of `open` and the item with no project.
    let mut listed = ids_of_list(api.as_ref(), &anonymous, None);
    listed.sort_by_key(|id| id.0);
    let mut expected = [
        base.open_one,
        base.open_two,
        base.gated_open,
        base.loose,
        base.gated_loose,
    ]
    .to_vec();
    expected.sort_by_key(|id| id.0);
    assert_eq!(listed, expected);
    // The filter `project` of the request gives nothing for the hidden project.
    assert!(ids_of_list(api.as_ref(), &anonymous, Some("secret")).is_empty());
    assert_eq!(ids_of_list(api.as_ref(), &anonymous, Some("open")).len(), 3);
    // The human lists the items of the hidden project.
    assert_eq!(
        ids_of_list(api.as_ref(), &Auth::Human, Some("secret")).len(),
        2
    );

    // `search` and `ask`: no block of the hidden project.
    for ask in [false, true] {
        let mut found = ids_of_search(api.as_ref(), ask, &anonymous, None);
        found.sort_by_key(|id| id.0);
        assert_eq!(found, expected, "ask = {ask}");
        assert!(
            ids_of_search(api.as_ref(), ask, &anonymous, Some(vec!["secret"])).is_empty(),
            "ask = {ask}"
        );
        let mut human = ids_of_search(api.as_ref(), ask, &Auth::Human, None);
        human.sort_by_key(|id| id.0);
        let mut all = base.ids();
        all.sort_by_key(|id| id.0);
        assert_eq!(human, all, "ask = {ask}");
    }
}

#[test]
fn graph_does_not_go_through_a_hidden_item() {
    let (base, api, _) = base();
    let anonymous = Auth::Anonymous;
    let graph = |auth: &Auth, id: ItemId, depth: Option<u8>| {
        api.graph(
            auth,
            GraphRequest {
                item: id.0.to_string(),
                depth,
                project: None,
            },
        )
        .unwrap()
    };

    // `open-one -> secret-one -> open-two`: the hidden item stops the traversal. The item two
    // steps away is not in the answer, and no edge touches the hidden item.
    let answer = graph(&anonymous, base.open_one, None);
    assert_eq!(
        answer.items.iter().map(|row| row.id).collect::<Vec<_>>(),
        vec![base.open_one]
    );
    assert!(answer.edges.is_empty(), "{:?}", answer.edges);
    let answer = graph(&anonymous, base.open_one, Some(3));
    assert_eq!(answer.items.len(), 1);
    assert!(answer.edges.is_empty(), "{:?}", answer.edges);

    // The hidden item as the start: the error of an item that the database does not have.
    let error = api
        .graph(
            &anonymous,
            GraphRequest {
                item: base.secret_one.0.to_string(),
                depth: None,
                project: None,
            },
        )
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound, "{error:?}");

    // The human gets the two edges and the three items.
    let answer = graph(&Auth::Human, base.open_one, Some(2));
    assert_eq!(answer.items.len(), 3);
    assert_eq!(answer.edges.len(), 2);
}

#[test]
fn describe_gives_the_flag_of_each_project() {
    let (_, api, _) = base();
    let output = api.describe(&Auth::Anonymous).unwrap();
    let flag = |name: &str| {
        output
            .projects
            .iter()
            .find(|project| project.name == name)
            .map(|project| project.anonymous_reads)
            .expect("the project is in the answer")
    };
    assert!(flag("open"));
    assert!(!flag("secret"));
    assert_eq!(api.describe(&Auth::Human).unwrap(), output);
}

#[test]
fn a_candidate_of_a_hidden_project_is_not_in_the_list() {
    let (_base, api, _) = base();
    let anonymous = Auth::Anonymous;
    let mut request = new_item("Shared memory", Some("open"), "The open memory.", None);
    request.slug = Some("shared".to_string());
    let in_open = api.create_item(&Auth::Human, request.clone()).unwrap();
    request.project = Some("secret".to_string());
    let in_secret = api.create_item(&Auth::Human, request).unwrap();
    assert_ne!(in_open.id, in_secret.id);
    let by_slug = GetItemRequest {
        item: "shared".to_string(),
        format: Default::default(),
        history: false,
        project: None,
    };

    // The human sees the two candidates.
    let error = api.get_item(&Auth::Human, by_slug.clone()).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument, "{error:?}");
    assert_eq!(
        error.details["candidates"].as_array().unwrap().len(),
        2,
        "{error:?}"
    );

    // A read without an identity sees the item of `open` only: one candidate stays, and
    // the answer is that item.
    let item = full(api.get_item(&anonymous, by_slug.clone()).unwrap());
    assert_eq!(item.id, in_open.id);
    // The hidden candidate is not an answer when the project names it.
    let request = GetItemRequest {
        project: Some("secret".to_string()),
        ..by_slug.clone()
    };
    let error = api.get_item(&anonymous, request).unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound, "{error:?}");
    // A slug that only the hidden project has names no item.
    let mut request = new_item("Hidden memory", Some("secret"), "The secret memory.", None);
    request.slug = Some("hidden".to_string());
    api.create_item(&Auth::Human, request).unwrap();
    let request = GetItemRequest {
        item: "hidden".to_string(),
        ..by_slug.clone()
    };
    let error = api.get_item(&anonymous, request).unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound, "{error:?}");
    // `graph` has the same rule.
    let request = GraphRequest {
        item: "shared".to_string(),
        depth: None,
        project: None,
    };
    let answer = api.graph(&anonymous, request).unwrap();
    assert_eq!(answer.items.len(), 1);
    assert_eq!(answer.items[0].id, in_open.id);
}

#[test]
fn each_method_that_is_not_a_read_refuses_the_credential_without_a_token() {
    let (base, api, _) = base();
    let anonymous = Auth::Anonymous;
    let before = base.bytes();
    let version = full(api.get_item(&Auth::Human, get(base.open_one)).unwrap()).version;

    let calls: Vec<(&str, Result<()>)> = vec![
        ("whoami", api.whoami(&anonymous).map(|_| ())),
        (
            "create_item",
            api.create_item(
                &anonymous,
                new_item("No identity", Some("open"), "Text.", None),
            )
            .map(|_| ()),
        ),
        (
            "update_item",
            api.update_item(
                &anonymous,
                UpdateItemRequest {
                    id: base.open_one,
                    expected_version: version,
                    ops: vec![],
                },
            )
            .map(|_| ()),
        ),
        (
            "delete_item",
            api.delete_item(
                &anonymous,
                DeleteItemRequest {
                    id: base.open_one,
                    expected_version: version,
                },
            )
            .map(|_| ()),
        ),
        (
            "undelete_item",
            api.undelete_item(&anonymous, UndeleteItemRequest { id: base.open_one })
                .map(|_| ()),
        ),
        (
            "gates",
            api.gates(&anonymous, GatesRequest::default()).map(|_| ()),
        ),
        (
            "release_gate",
            api.release_gate(
                &anonymous,
                ReleaseGateRequest {
                    gates: vec!["g1".to_string()],
                },
            )
            .map(|_| ()),
        ),
        (
            "discard_gate",
            api.discard_gate(
                &anonymous,
                DiscardGateRequest {
                    gates: vec!["g1".to_string()],
                    dry_run: false,
                },
            )
            .map(|_| ()),
        ),
        (
            "rename_gate",
            api.rename_gate(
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
        assert!(
            result
                .as_ref()
                .is_err_and(|error| error.code == ErrorCode::Unauthorized),
            "{method} must refuse the credential without a token"
        );
        refused(result);
    }
    // The database has no change.
    assert_eq!(base.bytes(), before);
}
