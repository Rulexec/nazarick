//! The integration tests of `delete_item` and `undelete_item` (the row "`delete_item`,
//! `undelete_item`" of the plan of phase 3).

mod common;

#[path = "common/item_writes.rs"]
mod writes;

use common::{T1, config, open};
use nazarick_app::caller::Caller;
use nazarick_core::error::ErrorCode;
use nazarick_core::model::{ItemId, Kind};
use nazarick_store::ops;
use serde_json::{Value, json};
use writes::{
    THREE_BLOCKS, add_relation, create_item, create_page, delete, history_of, item, open_with_page,
    operations, page, relations_of, set_title, undelete, update_item,
};

/// A time after [`T1`].
const T2: &str = "2026-11-26T12:00:00.000Z";

#[test]
fn delete_item_sets_deleted_at_and_the_version_goes_up() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    let id = created.id;
    let base = history_of(&app, id).len();
    app.clock.set(T1);

    let full = app
        .use_cases
        .delete_item(&Caller::HUMAN, delete(id, 1))
        .unwrap();

    assert_eq!(full.deleted_at.as_deref(), Some(T1));
    assert_eq!(full.version, 2);
    let stored = item(&app, id);
    assert_eq!(stored.deleted_at.as_deref(), Some(T1));
    assert_eq!(stored.version, 2);
    assert_eq!(stored.updated_at, T1);

    // The entry has the item before the deletion and the item after it.
    let entries = &history_of(&app, id)[base..];
    assert_eq!(operations(entries), [ops::ITEM_DELETE]);
    let before = &entries[0].before.as_ref().unwrap()["state"];
    let after = &entries[0].after.as_ref().unwrap()["state"];
    assert_eq!(before["deleted_at"], Value::Null);
    assert_eq!(after["deleted_at"], json!(T1));
    assert_eq!(after["version"], json!(2));
    assert_eq!(entries[0].block_id, None);
}

#[test]
fn the_page_and_the_relations_of_a_deleted_item_stay() {
    let app = open(config());
    let notes = create_page(&app, THREE_BLOCKS);
    let other = create_item(&app, Kind::Memory, "other", None, "");
    update_item(&app, notes.id, vec![add_relation("see-also", "other")]).unwrap();

    app.use_cases
        .delete_item(&Caller::HUMAN, delete(other.id, 1))
        .unwrap();

    assert_eq!(page(&app, notes.id).len(), 3);
    // The relation stays, on the side of the deleted item and on the other side.
    assert_eq!(relations_of(&app, other.id).len(), 1);
    assert_eq!(relations_of(&app, notes.id).len(), 1);
}

#[test]
fn update_item_on_a_deleted_item_is_rejected() {
    let (app, created) = open_with_page("Body.");
    app.use_cases
        .delete_item(&Caller::HUMAN, delete(created.id, 1))
        .unwrap();

    let error = update_item(&app, created.id, vec![set_title("Changed")]).unwrap_err();

    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(error.details["field"], json!("id"));
    let stored = item(&app, created.id);
    assert_eq!(stored.title, "notes");
    assert_eq!(stored.version, 2);
}

#[test]
fn delete_item_on_a_deleted_item_is_rejected() {
    let (app, created) = open_with_page("Body.");
    app.use_cases
        .delete_item(&Caller::HUMAN, delete(created.id, 1))
        .unwrap();
    let base = history_of(&app, created.id).len();

    let error = app
        .use_cases
        .delete_item(&Caller::HUMAN, delete(created.id, 2))
        .unwrap_err();

    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(error.details["field"], json!("id"));
    assert_eq!(item(&app, created.id).version, 2);
    assert_eq!(history_of(&app, created.id).len(), base);
}

#[test]
fn undelete_item_clears_deleted_at_and_the_version_goes_up() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    let id = created.id;
    app.clock.set(T1);
    app.use_cases
        .delete_item(&Caller::HUMAN, delete(id, 1))
        .unwrap();
    let base = history_of(&app, id).len();
    app.clock.set(T2);

    let full = app
        .use_cases
        .undelete_item(&Caller::HUMAN, undelete(id))
        .unwrap();

    assert_eq!(full.deleted_at, None);
    assert_eq!(full.version, 3);
    let stored = item(&app, id);
    assert_eq!(stored.deleted_at, None);
    assert_eq!(stored.version, 3);
    assert_eq!(stored.updated_at, T2);
    assert_eq!(page(&app, id).len(), 3);

    // The entry has the deleted item and the restored item.
    let entries = &history_of(&app, id)[base..];
    assert_eq!(operations(entries), [ops::ITEM_UNDELETE]);
    let before = &entries[0].before.as_ref().unwrap()["state"];
    let after = &entries[0].after.as_ref().unwrap()["state"];
    assert_eq!(before["deleted_at"], json!(T1));
    assert_eq!(after["deleted_at"], Value::Null);
    assert_eq!(after["version"], json!(3));

    // The item takes writes again.
    let full = update_item(&app, id, vec![set_title("Again")]).unwrap();
    assert_eq!(full.version, 4);
}

#[test]
fn undelete_item_on_an_item_that_is_not_deleted_is_rejected() {
    let (app, created) = open_with_page("Body.");
    let base = history_of(&app, created.id).len();

    let error = app
        .use_cases
        .undelete_item(&Caller::HUMAN, undelete(created.id))
        .unwrap_err();

    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(error.details["field"], json!("id"));
    assert_eq!(item(&app, created.id).version, 1);
    assert_eq!(history_of(&app, created.id).len(), base);
}

#[test]
fn an_unknown_id_gives_not_found() {
    let app = open(config());
    let unknown = ItemId(9999);

    let error = app
        .use_cases
        .delete_item(&Caller::HUMAN, delete(unknown, 1))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);

    let error = app
        .use_cases
        .undelete_item(&Caller::HUMAN, undelete(unknown))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
}
