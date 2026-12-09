//! The use case `children`, for the tree of the web page: the two sources of a child, the
//! items that are not children, the phantom blocks, and the errors of the request.

mod common;

use std::collections::BTreeMap;

use common::{App, config, identity_request, open, two_projects, with_gate, with_project};
use nazarick_app::caller::Caller;
use nazarick_app::dto::{
    ChildrenRequest, ChildrenResponse, CreateItemRequest, DeleteItemRequest, ItemFull, Operation,
    RelationInput, UpdateItemRequest,
};
use nazarick_app::use_cases::auth::authenticate;
use nazarick_core::config::{Config, ProjectConfig};
use nazarick_core::error::ErrorCode;
use nazarick_core::model::{ItemId, Kind, RelationType};
use nazarick_store::repo::identities::HUMAN_ID;
use nazarick_store::repo::relations;

/// The label of the gate of the tests.
const GATE: &str = "g1";

/// The item of the kind `memory` with the slug `slug` and the page `markdown`.
fn page(slug: &str, markdown: &str) -> CreateItemRequest {
    CreateItemRequest {
        kind: Kind::Memory,
        title: slug.to_string(),
        project: None,
        status: None,
        slug: Some(slug.to_string()),
        tags: None,
        fields: None,
        markdown: Some(markdown.to_string()),
        relations: None,
        gate: None,
    }
}

/// The item of the kind `kind` with the slug `slug` and the title `title`.
fn simple(kind: Kind, slug: &str, title: &str) -> CreateItemRequest {
    CreateItemRequest {
        kind,
        title: title.to_string(),
        project: None,
        status: None,
        slug: Some(slug.to_string()),
        tags: None,
        fields: None,
        markdown: None,
        relations: None,
        gate: None,
    }
}

/// The request with one relation of the type `see-also` to the item `to`.
fn to(mut request: CreateItemRequest, to: ItemId) -> CreateItemRequest {
    request.relations = Some(vec![RelationInput {
        type_: RelationType("see-also".to_string()),
        to: to.0.to_string(),
    }]);
    request
}

/// The request with the project `project`.
fn in_project(mut request: CreateItemRequest, project: &str) -> CreateItemRequest {
    request.project = Some(project.to_string());
    request
}

/// Creates the item for the human identity.
fn create(app: &App, request: CreateItemRequest) -> ItemFull {
    app.use_cases
        .create_item(&Caller::HUMAN, request)
        .expect("The item is created")
}

/// Reads the children of the item `item` for `caller`.
fn children(app: &App, caller: &Caller, item: &str) -> ChildrenResponse {
    app.use_cases
        .children(
            caller,
            ChildrenRequest {
                item: item.to_string(),
            },
        )
        .expect("The children are read")
}

/// The ids of the children, in the order of the answer.
fn ids(answer: &ChildrenResponse) -> Vec<ItemId> {
    answer.children.iter().map(|child| child.item.id).collect()
}

/// The titles of the children, in the order of the answer.
fn titles(answer: &ChildrenResponse) -> Vec<&str> {
    answer
        .children
        .iter()
        .map(|child| child.item.title.as_str())
        .collect()
}

/// The config of the tests of the projects: `open` accepts the reads without an identity,
/// and `secret` refuses them.
fn projects() -> Config {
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

#[test]
fn a_child_comes_from_a_relation_and_from_a_code_span() {
    let app = open(config());
    let leaf = create(&app, page("leaf", "The leaf."));
    let zed = create(&app, simple(Kind::Memory, "zed", "Zed"));
    let mut root = page("root", "See `leaf` in the text.");
    root.relations = Some(
        [leaf.id, zed.id]
            .map(|to| RelationInput {
                type_: RelationType("see-also".to_string()),
                to: to.0.to_string(),
            })
            .to_vec(),
    );
    let root = create(&app, root);

    let answer = children(&app, &Caller::HUMAN, "root");

    assert_eq!(answer.item.id, root.id);
    // The order is the compare of the texts of the titles: a capital letter is before a
    // small letter, thus `Zed` is before `leaf`.
    assert_eq!(ids(&answer), [zed.id, leaf.id]);
    let by_relation = &answer.children[0];
    assert_eq!(
        by_relation.relations,
        [RelationType("see-also".to_string())]
    );
    assert!(!by_relation.named);
    // The leaf is the target of a relation, and a code span names it: one child.
    let both = &answer.children[1];
    assert_eq!(both.relations, [RelationType("see-also".to_string())]);
    assert!(both.named);
}

#[test]
fn an_incoming_relation_makes_no_child() {
    let app = open(config());
    let root = create(&app, page("root", "The root."));
    let _leaf = create(&app, to(page("leaf", "The leaf."), root.id));

    let answer = children(&app, &Caller::HUMAN, "root");

    assert!(answer.children.is_empty());
    // The relation is on the side of the leaf.
    assert_eq!(ids(&children(&app, &Caller::HUMAN, "leaf")), [root.id]);
}

#[test]
fn a_code_span_makes_no_child_when_no_item_has_that_slug() {
    let app = open(config());
    let _leaf = create(&app, page("leaf", "The leaf."));
    create(
        &app,
        page(
            "root",
            "No item is `nowhere`. A span `with space` is not a mention, and the slug\n\n\
             ```text\nleaf\n```\n\nis in a code block. A [link](https://e.example/a) is not a slug.",
        ),
    );

    let answer = children(&app, &Caller::HUMAN, "root");

    assert!(answer.children.is_empty());
}

#[test]
fn a_code_span_gives_the_item_of_the_project_of_the_page() {
    let app = open(two_projects());
    let in_nazarick = create(&app, in_project(page("shared", "The memory."), "nazarick"));
    let in_sample_app = create(
        &app,
        in_project(page("shared", "The memory."), "sample_app"),
    );
    create(&app, in_project(page("root", "See `shared`."), "nazarick"));

    let answer = children(&app, &Caller::HUMAN, "root");

    // The slug gives one item in the scope of the page: its project.
    assert_eq!(ids(&answer), [in_nazarick.id]);
    assert_ne!(in_nazarick.id, in_sample_app.id);
    assert_eq!(answer.children[0].relations.len(), 0);
    assert!(answer.children[0].named);

    // A page with no project names the item that has no project.
    let without_project = create(&app, page("shared", "The memory."));
    create(&app, page("top", "See `shared`."));
    let answer = children(&app, &Caller::HUMAN, "top");
    assert_eq!(ids(&answer), [without_project.id]);
}

#[test]
fn a_page_that_names_its_own_slug_makes_no_child() {
    let app = open(config());
    create(&app, page("root", "This page is `root`."));

    let answer = children(&app, &Caller::HUMAN, "root");

    assert!(answer.children.is_empty());
}

#[test]
fn a_dangling_relation_and_a_deleted_item_make_no_child() {
    let app = open(config());
    let root = create(&app, page("root", "See `gone`."));
    let gone = create(&app, to(page("gone", "The item that goes."), root.id));
    let missing = ItemId(999_999);
    app.use_cases
        .store
        .write(HUMAN_ID, |tx, _| {
            relations::add_dangling(tx, root.id, &RelationType("see-also".to_string()), missing)
        })
        .unwrap();

    app.use_cases
        .delete_item(
            &Caller::HUMAN,
            DeleteItemRequest {
                id: gone.id,
                expected_version: gone.version,
            },
        )
        .expect("The item is deleted");

    let answer = children(&app, &Caller::HUMAN, "root");

    assert!(answer.children.is_empty());
}

#[test]
fn a_block_that_is_phantom_for_the_reader_makes_no_child() {
    let app = open(config());
    let leaf = create(&app, page("leaf", "The leaf."));

    // An agent on a branch with the open gate `g1` writes a page that names the leaf.
    let identity = app
        .use_cases
        .identity(with_gate(
            with_project(identity_request("writer", "ws-naz", "feature"), "nazarick"),
            GATE,
        ))
        .unwrap();
    let writer = authenticate(&app.use_cases, &identity.token).unwrap();
    let gated = app
        .use_cases
        .create_item(&writer, page("gated", "See `leaf`."))
        .unwrap();
    assert_eq!(gated.blocks[0].gate.as_deref(), Some(GATE));

    // The block is phantom for the human.
    assert!(children(&app, &Caller::HUMAN, "gated").children.is_empty());
    // The block is not phantom for the agent of the gate.
    assert_eq!(ids(&children(&app, &writer, "gated")), [leaf.id]);
}

#[test]
fn an_item_of_a_project_that_the_caller_does_not_see_makes_no_child() {
    let config = projects();
    let app = open(config.clone());
    let hidden = create(
        &app,
        in_project(page("hidden", "The hidden memory."), "secret"),
    );
    create(
        &app,
        in_project(to(page("root", "See `hidden`."), hidden.id), "open"),
    );
    let anonymous = Caller::anonymous(&config);

    // The human sees each project.
    assert_eq!(ids(&children(&app, &Caller::HUMAN, "root")), [hidden.id]);
    // A read without an identity does not see the project `secret`.
    assert!(children(&app, &anonymous, "root").children.is_empty());
    // The item of the request is in a project that the caller does not see.
    let error = app
        .use_cases
        .children(
            &anonymous,
            ChildrenRequest {
                item: "hidden".to_string(),
            },
        )
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
}

#[test]
fn the_children_are_sorted_by_change_date_then_title_then_id() {
    let app = open(config());
    let zed = create(&app, simple(Kind::Memory, "bee", "Zed"));
    let same_one = create(&app, simple(Kind::Memory, "same-one", "Same"));
    let same_two = create(&app, simple(Kind::Memory, "same-two", "Same"));
    create(&app, page("root", "`same-two` `bee` `same-one`"));

    // The three children changed at the same time: the order is by title, then by id.
    let answer = children(&app, &Caller::HUMAN, "root");
    assert_eq!(titles(&answer), ["Same", "Same", "Zed"]);
    assert_eq!(ids(&answer), [same_one.id, same_two.id, zed.id]);

    // The child that changed last is first, whatever its title.
    app.clock.set(common::T1);
    let other = create(&app, simple(Kind::Memory, "other", "Other"));
    app.use_cases
        .update_item(
            &Caller::HUMAN,
            UpdateItemRequest {
                id: same_two.id,
                expected_version: 1,
                ops: vec![Operation::AddRelation {
                    type_: RelationType("see-also".to_string()),
                    to: other.id.to_string(),
                }],
            },
        )
        .expect("The relation changes `same-two`");

    let answer = children(&app, &Caller::HUMAN, "root");
    assert_eq!(titles(&answer), ["Same", "Same", "Zed"]);
    assert_eq!(ids(&answer), [same_two.id, same_one.id, zed.id]);
}

#[test]
fn two_children_with_the_same_time_are_in_the_order_of_the_titles() {
    let app = open(config());
    let leaf = create(&app, simple(Kind::Memory, "leaf", "leaf"));
    let zed = create(&app, simple(Kind::Memory, "bee", "Zed"));
    create(&app, page("root", "`leaf` `bee`"));

    let answer = children(&app, &Caller::HUMAN, "root");

    // The order is the compare of the texts of the titles: a capital letter is before a
    // small letter, thus `Zed` is before `leaf`.
    assert_eq!(titles(&answer), ["Zed", "leaf"]);
    assert_eq!(ids(&answer), [zed.id, leaf.id]);
}

#[test]
fn the_request_accepts_the_digits_of_an_id_and_a_slug() {
    let app = open(config());
    let leaf = create(&app, page("leaf", "The leaf."));
    let root = create(&app, to(page("root", "The root."), leaf.id));

    let by_slug = children(&app, &Caller::HUMAN, "root");
    let by_digits = children(&app, &Caller::HUMAN, &root.id.0.to_string());

    assert_eq!(by_slug, by_digits);
}

#[test]
fn a_slug_of_two_projects_in_the_request_gives_invalid_argument_with_the_candidates() {
    let app = open(two_projects());
    let memory = create(&app, in_project(page("shared", "The memory."), "nazarick"));
    let task = create(
        &app,
        in_project(simple(Kind::Task, "shared", "The task"), "sample_app"),
    );

    let error = app
        .use_cases
        .children(
            &Caller::HUMAN,
            ChildrenRequest {
                item: "shared".to_string(),
            },
        )
        .unwrap_err();

    assert_eq!(error.code, ErrorCode::InvalidArgument);
    let candidates = error.details["candidates"]
        .as_array()
        .expect("`candidates` is a list");
    assert_eq!(candidates.len(), 2);
    assert_eq!(candidates[0]["id"], serde_json::json!(memory.id));
    assert_eq!(candidates[1]["id"], serde_json::json!(task.id));
}

#[test]
fn an_unknown_item_gives_not_found() {
    let app = open(config());

    for item in ["nowhere", "999999", ""] {
        let error = app
            .use_cases
            .children(
                &Caller::HUMAN,
                ChildrenRequest {
                    item: item.to_string(),
                },
            )
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound, "{item}");
    }
}
