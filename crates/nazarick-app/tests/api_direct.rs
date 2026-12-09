//! The tests of [`DirectApi`], through an `Arc<dyn Api>` on a database file in a temporary
//! directory.

mod common;

use std::sync::Arc;

use common::{config, identity_request, open, with_gate, with_project};
use nazarick_app::api::{Api, Auth, DirectApi};
use nazarick_app::dto::{
    CreateItemRequest, DeleteItemRequest, DiscardGateRequest, GatesRequest, GetItemRequest,
    GraphRequest, HistoryRequest, IdentityReleaseRequest, ListItemsRequest, Operation,
    ReleaseGateRequest, RenameGateRequest, StatusFilter, UndeleteItemRequest, UpdateItemRequest,
};
use nazarick_core::error::{Error, ErrorCode};
use nazarick_core::model::{ItemId, Kind};
use tempfile::TempDir;

/// The API on a new database file in a new temporary directory. The directory lives as long as
/// the first value of the result.
fn api() -> (TempDir, Arc<dyn Api>) {
    let app = open(config());
    let api: Arc<dyn Api> = Arc::new(DirectApi::new(Arc::new(app.use_cases)));
    (app.dir, api)
}

/// A request of `create_item` for an item of the kind `memory` with the title `title`.
fn new_item(title: &str) -> CreateItemRequest {
    CreateItemRequest {
        kind: Kind::Memory,
        title: title.to_string(),
        project: None,
        status: None,
        slug: None,
        tags: None,
        fields: None,
        markdown: None,
        relations: None,
        gate: None,
    }
}

/// What the calls of the agent methods need: the token of an agent, an open gate, and two
/// items.
struct Fixture {
    /// The token of an agent on the trunk `stable`, without a gate.
    token: String,
    /// The label of a gate that is `open`.
    gate: String,
    /// The id and the version of the item for `update_item`, `list_items`, `get_item` and
    /// `graph`.
    updated: (ItemId, i64),
    /// The id and the version of the item for `delete_item` and `undelete_item`.
    fresh: (ItemId, i64),
}

/// Makes the fixture on the database of `api`, with the human identity.
fn fixture(api: &dyn Api) -> Fixture {
    let agent = api
        .identity(identity_request("agent", "ws-naz", "stable"))
        .unwrap();
    // An identity on a branch that is not a trunk must pick a gate; the gate is then `open`.
    let gate = "gate-one".to_string();
    let scout = with_gate(
        with_project(identity_request("scout", "ws-naz", "feature"), "nazarick"),
        &gate,
    );
    api.identity(scout).unwrap();
    let updated = api
        .create_item(&Auth::Human, new_item("First note"))
        .unwrap();
    let fresh = api
        .create_item(&Auth::Human, new_item("Second note"))
        .unwrap();
    Fixture {
        token: agent.token,
        gate,
        updated: (updated.id, updated.version),
        fresh: (fresh.id, fresh.version),
    }
}

/// The calls of the agent methods that need no result of another call.
const AGENT_METHODS: usize = 13;

/// Calls each agent method one time with the credential `auth`. The calls run in the order of
/// the output, which has the name and the result of each call.
fn call_agent_methods(
    api: &dyn Api,
    auth: &Auth,
    what: &Fixture,
) -> Vec<(&'static str, Result<(), Error>)> {
    let (id, version) = what.updated;
    let (fresh, fresh_version) = what.fresh;
    let renamed = format!("{}-renamed", what.gate);
    vec![
        ("whoami", api.whoami(auth).map(|_| ())),
        ("describe", api.describe(auth).map(|_| ())),
        (
            "create_item",
            api.create_item(auth, new_item("Created note")).map(|_| ()),
        ),
        (
            "update_item",
            api.update_item(
                auth,
                UpdateItemRequest {
                    id,
                    expected_version: version,
                    ops: vec![Operation::SetTitle {
                        title: "New title".to_string(),
                    }],
                },
            )
            .map(|_| ()),
        ),
        (
            "delete_item",
            api.delete_item(
                auth,
                DeleteItemRequest {
                    id: fresh,
                    expected_version: fresh_version,
                },
            )
            .map(|_| ()),
        ),
        (
            "undelete_item",
            api.undelete_item(auth, UndeleteItemRequest { id: fresh })
                .map(|_| ()),
        ),
        (
            "list_items",
            api.list_items(
                auth,
                ListItemsRequest {
                    kind: Kind::Memory,
                    project: None,
                    status: StatusFilter::default(),
                    tags: None,
                    related_to: None,
                    limit: None,
                    min_tokens: None,
                    sort: Default::default(),
                },
            )
            .map(|_| ()),
        ),
        (
            "get_item",
            api.get_item(
                auth,
                GetItemRequest {
                    item: id.to_string(),
                    format: Default::default(),
                    history: false,
                    project: None,
                },
            )
            .map(|_| ()),
        ),
        (
            "graph",
            api.graph(
                auth,
                GraphRequest {
                    item: id.to_string(),
                    depth: None,
                    project: None,
                },
            )
            .map(|_| ()),
        ),
        (
            "gates",
            api.gates(auth, GatesRequest::default()).map(|_| ()),
        ),
        (
            "rename_gate",
            api.rename_gate(
                auth,
                RenameGateRequest {
                    from: what.gate.clone(),
                    to: renamed.clone(),
                },
            )
            .map(|_| ()),
        ),
        (
            "discard_gate",
            api.discard_gate(
                auth,
                DiscardGateRequest {
                    gates: vec![renamed.clone()],
                    dry_run: true,
                },
            )
            .map(|_| ()),
        ),
        (
            "release_gate",
            api.release_gate(
                auth,
                ReleaseGateRequest {
                    gates: vec![renamed],
                },
            )
            .map(|_| ()),
        ),
    ]
}

#[test]
fn identity_gives_a_token() {
    let (_dir, api) = api();
    let response = api
        .identity(identity_request("ada", "ws-naz", "stable"))
        .unwrap();
    assert!(!response.token.is_empty());
    assert_eq!(response.identity.name, "ada");
    assert_eq!(response.identity.workspace, "ws-naz");
    assert_eq!(response.identity.branch.as_deref(), Some("stable"));
    assert_eq!(response.identity.gate, None);
}

#[test]
fn each_agent_method_accepts_the_token_of_an_agent() {
    let (_dir, api) = api();
    let what = fixture(api.as_ref());
    let auth = Auth::Token(what.token.clone());
    let calls = call_agent_methods(api.as_ref(), &auth, &what);
    assert_eq!(calls.len(), AGENT_METHODS);
    for (name, result) in calls {
        result.unwrap_or_else(|error| panic!("{name} failed: {error:?}"));
    }
}

#[test]
fn each_agent_method_accepts_the_human_identity() {
    let (_dir, api) = api();
    let what = fixture(api.as_ref());
    let calls = call_agent_methods(api.as_ref(), &Auth::Human, &what);
    assert_eq!(calls.len(), AGENT_METHODS);
    for (name, result) in calls {
        result.unwrap_or_else(|error| panic!("{name} failed: {error:?}"));
    }
}

#[test]
fn a_bad_token_is_unauthorized_on_each_agent_method() {
    let (_dir, api) = api();
    let what = Fixture {
        token: String::new(),
        gate: "no-such-gate".to_string(),
        updated: (ItemId(1), 1),
        fresh: (ItemId(2), 1),
    };
    let auth = Auth::Token("not-a-token".to_string());
    let calls = call_agent_methods(api.as_ref(), &auth, &what);
    assert_eq!(calls.len(), AGENT_METHODS);
    for (name, result) in calls {
        let error = result.expect_err(name);
        assert_eq!(error.code, ErrorCode::Unauthorized, "{name}: {error}");
    }
}

#[test]
fn the_admin_operations_need_no_credential() {
    let (_dir, api) = api();
    let agent = api
        .identity(identity_request("agent", "ws-naz", "stable"))
        .unwrap();
    let item = api.create_item(&Auth::Human, new_item("Note")).unwrap();
    assert_eq!(item.title, "Note");

    let response = api
        .history(HistoryRequest {
            item: None,
            identity: None,
            since: None,
            limit: None,
        })
        .unwrap();
    assert!(
        response
            .entries
            .iter()
            .any(|entry| entry.operation == "item_create")
    );

    let response = api
        .identity_release(IdentityReleaseRequest {
            target: "agent".to_string(),
        })
        .unwrap();
    assert_eq!(response.released, 1);
    assert_eq!(response.identities.len(), 1);
    assert_eq!(response.identities[0].name, "agent");
    // The token of a released identity is not valid anymore (FR-13).
    let error = api.whoami(&Auth::Token(agent.token)).unwrap_err();
    assert_eq!(error.code, ErrorCode::Unauthorized);
}

#[test]
fn the_human_identity_is_the_workspace_host() {
    let (_dir, api) = api();
    let view = api.whoami(&Auth::Human).unwrap();
    assert_eq!(view.name, "ada");
    assert_eq!(view.workspace, "host");
    assert_eq!(view.branch, None);
    assert_eq!(view.gate, None);
}
