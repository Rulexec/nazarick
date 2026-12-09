//! The integration tests of the builder of `ItemFull`.

mod common;

use common::{App, T0, T1, config, insert_item, open};
use nazarick_app::caller::Caller;
use nazarick_app::dto::{CreateItemRequest, Direction, ItemFull};
use nazarick_app::use_cases::item_full::{item_full, item_row};
use nazarick_core::error::ErrorCode;
use nazarick_core::model::{ItemId, Kind, RelationType, Status};
use nazarick_store::repo::identities::HUMAN_ID;
use nazarick_store::repo::items;
use nazarick_store::repo::relations;
use serde_json::json;

/// A request of `create_item` for a task with the title `title`.
fn task(title: &str) -> CreateItemRequest {
    CreateItemRequest {
        kind: Kind::Task,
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

/// The item `id` for `reader`.
fn full(app: &App, id: ItemId, reader: &Caller, with_history: bool) -> ItemFull {
    app.use_cases
        .store
        .read(|conn| item_full(conn, id, reader, with_history))
        .unwrap()
}

#[test]
fn the_relations_are_on_the_two_sides() {
    let app = open(config());
    let b = app
        .use_cases
        .create_item(&Caller::Human, task("B"))
        .unwrap();
    let a = app
        .use_cases
        .create_item(
            &Caller::Human,
            CreateItemRequest {
                relations: Some(vec![nazarick_app::dto::RelationInput {
                    type_: RelationType("see-also".to_string()),
                    to: b.slug.clone(),
                }]),
                ..task("A")
            },
        )
        .unwrap();

    // The relation starts from A.
    let views = full(&app, a.id, &Caller::Human, false).relations;
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].type_.as_str(), "see-also");
    assert_eq!(views[0].direction, Direction::Out);
    assert!(!views[0].dangling);
    assert_eq!(views[0].other.id, b.id);
    assert_eq!(views[0].other.slug, "b");
    assert_eq!(views[0].other.title, "B");
    assert_eq!(views[0].other.kind, Kind::Task);
    assert!(!views[0].other.deleted);

    // The same relation, seen from B.
    let views = full(&app, b.id, &Caller::Human, false).relations;
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].type_.as_str(), "see-also");
    assert_eq!(views[0].direction, Direction::In);
    assert!(!views[0].dangling);
    assert_eq!(views[0].other.id, a.id);
    assert_eq!(views[0].other.slug, "a");
    assert_eq!(views[0].other.title, "A");
}

#[test]
fn a_dangling_relation_shows_the_id_of_its_target() {
    let app = open(config());
    let a = insert_item(&app, "a");
    let missing = ItemId(9999);
    app.use_cases
        .store
        .write(HUMAN_ID, |tx, _| {
            relations::add_dangling(tx, a.id, &RelationType("see-also".to_string()), missing)
        })
        .unwrap();

    let views = full(&app, a.id, &Caller::Human, false).relations;
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].direction, Direction::Out);
    assert!(views[0].dangling);
    // The other item has its id only.
    assert_eq!(views[0].other.id, missing);
    assert!(views[0].other.deleted);
    assert_eq!(views[0].other.slug, "");
    assert_eq!(views[0].other.title, "");
    assert_eq!(views[0].other.project, None);

    // The JSON keeps the id of the target.
    let value = serde_json::to_value(&views[0]).unwrap();
    assert_eq!(value["type"], json!("see-also"));
    assert_eq!(value["direction"], json!("out"));
    assert_eq!(value["dangling"], json!(true));
    assert_eq!(value["other"]["id"], json!(9999));
    assert_eq!(value["other"]["deleted"], json!(true));
}

#[test]
fn the_history_is_there_only_when_the_caller_asks_for_it() {
    let app = open(config());
    let item = app
        .use_cases
        .create_item(
            &Caller::Human,
            CreateItemRequest {
                markdown: Some("One.\n\nTwo.".to_string()),
                ..task("With history")
            },
        )
        .unwrap();
    assert_eq!(item.history, None);
    assert!(full(&app, item.id, &Caller::Human, false).history.is_none());

    let history = full(&app, item.id, &Caller::Human, true).history.unwrap();
    assert_eq!(history.len(), 3);
    // The newest entry first.
    assert!(history.windows(2).all(|pair| pair[0].entry > pair[1].entry));
    let operations: Vec<&str> = history
        .iter()
        .map(|entry| entry.operation.as_str())
        .collect();
    assert_eq!(operations, ["block_insert", "block_insert", "item_create"]);
    assert!(
        history
            .iter()
            .all(|entry| entry.item_id == Some(item.id) && entry.at == T0)
    );
    assert_eq!(history[0].entity.as_deref(), Some("block"));
    assert_eq!(history[2].entity.as_deref(), Some("item"));
    assert_eq!(history[2].before, None);
    assert_eq!(
        history[2].after.as_ref().unwrap()["state"]["id"],
        json!(item.id)
    );
    // The newest entry first: the block that the page has last comes first.
    assert_eq!(history[0].block_id, Some(item.blocks[1].id.clone()));
    assert_eq!(history[1].block_id, Some(item.blocks[0].id.clone()));
}

#[test]
fn the_page_has_the_tags_and_the_flags_of_the_reader() {
    let app = open(config());
    let item = app
        .use_cases
        .create_item(
            &Caller::Human,
            CreateItemRequest {
                tags: Some(vec!["b".to_string(), "a".to_string()]),
                markdown: Some("Text.".to_string()),
                ..task("Tags")
            },
        )
        .unwrap();
    let full = full(&app, item.id, &Caller::Human, false);
    assert_eq!(full.tags, ["a", "b"]);
    assert_eq!(full.blocks.len(), 1);
    assert_eq!(full.blocks[0].markdown, "Text.");
    assert!(!full.blocks[0].phantom);
    assert_eq!(full.id, item.id);
    assert_eq!(full.slug, item.slug);
    assert_eq!(full.version, 1);
    assert_eq!(full.updated_at, T0);
}

#[test]
fn an_unknown_item_is_not_found() {
    let app = open(config());
    let error = app
        .use_cases
        .store
        .read(|conn| item_full(conn, ItemId(9999), &Caller::Human, false))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
}

#[test]
fn a_row_has_the_priority_of_a_task_and_the_flag_of_deletion() {
    let app = open(config());
    let task = app
        .use_cases
        .create_item(
            &Caller::Human,
            CreateItemRequest {
                fields: Some(
                    [("priority".to_string(), json!("High"))]
                        .into_iter()
                        .collect(),
                ),
                ..task("With a priority")
            },
        )
        .unwrap();
    let row = app
        .use_cases
        .store
        .read(|conn| items::get(conn, task.id).map(|item| item.as_ref().map(item_row)))
        .unwrap()
        .unwrap();
    assert_eq!(row.id, task.id);
    assert_eq!(row.kind, Kind::Task);
    assert_eq!(row.priority.as_deref(), Some("High"));
    assert!(!row.deleted);
    assert_eq!(row.status, Status("Initial".to_string()));
    assert_eq!(row.updated_at, T0);

    // A task with a priority that is not a string has no priority in its row. The schema
    // refuses the other types, thus the row comes from an item of the repository.
    let memory = insert_item(&app, "notes");
    let row = app
        .use_cases
        .store
        .read(|conn| items::get(conn, memory.id).map(|item| item.as_ref().map(item_row)))
        .unwrap()
        .unwrap();
    assert_eq!(row.priority, None);
    assert_eq!(row.kind, Kind::Memory);
    assert!(!row.deleted);

    // A deleted item has the flag.
    app.use_cases
        .store
        .write(HUMAN_ID, |tx, _| {
            items::set_deleted_at(tx, memory.id, Some(T1.to_string()))
        })
        .unwrap();
    let row = app
        .use_cases
        .store
        .read(|conn| items::get(conn, memory.id).map(|item| item.as_ref().map(item_row)))
        .unwrap()
        .unwrap();
    assert!(row.deleted);
    let full = full(&app, memory.id, &Caller::Human, false);
    assert_eq!(full.deleted_at.as_deref(), Some(T1));
    assert!(full.relations.is_empty());
}
