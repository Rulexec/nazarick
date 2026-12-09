//! The use case `item_rows`, for the page `/comments` of the web page: the order of the
//! answer, the items that are absent, the deleted item, and the errors of the request.

mod common;

use std::collections::BTreeMap;

use common::{App, config, open};
use nazarick_app::caller::Caller;
use nazarick_app::dto::{
    CreateItemRequest, DeleteItemRequest, ItemFull, ItemRowsRequest, ListItemsResponse,
};
use nazarick_core::config::{Config, ProjectConfig};
use nazarick_core::error::ErrorCode;
use nazarick_core::model::{ItemId, Kind};

/// The item of the kind `kind` with the title `title`, the slug `slug` and the project
/// `project`.
fn item(kind: Kind, slug: &str, title: &str, project: Option<&str>) -> CreateItemRequest {
    CreateItemRequest {
        kind,
        title: title.to_string(),
        project: project.map(str::to_string),
        status: None,
        slug: Some(slug.to_string()),
        tags: None,
        fields: None,
        markdown: None,
        relations: None,
        gate: None,
    }
}

/// Creates the item for the human identity.
fn create(app: &App, request: CreateItemRequest) -> ItemFull {
    app.use_cases
        .create_item(&Caller::HUMAN, request)
        .expect("The item is created")
}

/// Deletes the item for the human identity.
fn delete(app: &App, item: &ItemFull) {
    app.use_cases
        .delete_item(
            &Caller::HUMAN,
            DeleteItemRequest {
                id: item.id,
                expected_version: item.version,
            },
        )
        .expect("The item is deleted");
}

/// Reads the rows of `ids` for `caller`.
fn rows(app: &App, caller: &Caller, ids: &[ItemId]) -> ListItemsResponse {
    app.use_cases
        .item_rows(caller, ItemRowsRequest { ids: ids.to_vec() })
        .expect("The rows are read")
}

/// The ids of the rows, in the order of the answer.
fn ids(answer: &ListItemsResponse) -> Vec<ItemId> {
    answer.items.iter().map(|row| row.id).collect()
}

#[test]
fn the_rows_are_in_the_order_of_the_request() {
    let app = open(config());
    let note = create(&app, item(Kind::Memory, "note", "A note", None));
    let task = create(&app, item(Kind::Task, "task", "A task", None));
    let plan = create(&app, item(Kind::Plan, "plan", "A plan", None));

    let answer = rows(&app, &Caller::HUMAN, &[plan.id, note.id, task.id]);

    assert_eq!(ids(&answer), [plan.id, note.id, task.id]);
    assert_eq!(answer.items[0].slug, "plan");
    assert_eq!(answer.items[0].title, "A plan");
    assert_eq!(answer.items[0].kind, Kind::Plan);
    assert!(!answer.items[0].deleted);
}

#[test]
fn a_second_occurrence_of_an_id_is_not_in_the_answer() {
    let app = open(config());
    let note = create(&app, item(Kind::Memory, "note", "A note", None));
    let task = create(&app, item(Kind::Task, "task", "A task", None));

    let answer = rows(
        &app,
        &Caller::HUMAN,
        &[note.id, task.id, note.id, task.id, note.id],
    );

    assert_eq!(ids(&answer), [note.id, task.id]);
}

#[test]
fn an_id_that_the_database_does_not_have_is_absent() {
    let app = open(config());
    let note = create(&app, item(Kind::Memory, "note", "A note", None));
    let unknown = ItemId(note.id.0 + 1000);

    let answer = rows(
        &app,
        &Caller::HUMAN,
        &[unknown, note.id, ItemId(note.id.0 + 1001)],
    );

    assert_eq!(ids(&answer), [note.id]);
}

#[test]
fn an_empty_list_gives_an_empty_answer() {
    let app = open(config());
    create(&app, item(Kind::Memory, "note", "A note", None));

    let answer = rows(&app, &Caller::HUMAN, &[]);

    assert!(answer.items.is_empty());
}

#[test]
fn a_deleted_item_is_in_the_answer() {
    let app = open(config());
    let note = create(&app, item(Kind::Memory, "note", "A note", None));
    let dead = create(&app, item(Kind::Doc, "dead", "A dead doc", None));
    delete(&app, &dead);

    let answer = rows(&app, &Caller::HUMAN, &[dead.id, note.id]);

    assert_eq!(ids(&answer), [dead.id, note.id]);
    assert!(answer.items[0].deleted);
    assert!(!answer.items[1].deleted);
}

#[test]
fn an_item_of_a_project_that_the_caller_does_not_see_is_absent() {
    // The config of the projects: `open` accepts the reads without an identity, and `secret`
    // refuses them.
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
    let config = Config {
        projects,
        ..Config::default()
    };
    let app = open(config.clone());
    let shown = create(&app, item(Kind::Memory, "shown", "A memory", Some("open")));
    let hidden = create(
        &app,
        item(Kind::Memory, "hidden", "A memory", Some("secret")),
    );
    let anonymous = Caller::anonymous(&config);

    // The human sees each project.
    let both = [shown.id, hidden.id];
    assert_eq!(
        ids(&rows(&app, &Caller::HUMAN, &both)),
        [shown.id, hidden.id]
    );
    // A read without an identity does not see the project `secret`.
    assert_eq!(ids(&rows(&app, &anonymous, &both)), [shown.id]);
}

#[test]
fn more_than_1000_ids_gives_invalid_argument() {
    let app = open(config());
    let note = create(&app, item(Kind::Memory, "note", "A note", None));
    let id_at = |offset: i64| ItemId(note.id.0 + offset);

    // 1001 ids: the error, with the field.
    let error = app
        .use_cases
        .item_rows(
            &Caller::HUMAN,
            ItemRowsRequest {
                ids: (0..=1000).map(id_at).collect(),
            },
        )
        .expect_err("The list is too long");
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(error.details["field"], "ids");

    // 1000 ids: the answer, with the one item that the database has.
    let answer = rows(
        &app,
        &Caller::HUMAN,
        &(0..1000).map(id_at).collect::<Vec<_>>(),
    );
    assert_eq!(ids(&answer), [note.id]);
}
