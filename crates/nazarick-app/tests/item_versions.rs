//! The integration tests of the versions of the writes of an item (FR-26, the row
//! "Versions (FR-26)" of the plan of phase 3).

mod common;

#[path = "common/item_writes.rs"]
mod writes;

use common::{T1, block_ids};
use nazarick_app::dto::{InsertPoint, ItemAtVersionRequest};
use nazarick_core::error::ErrorCode;
use serde_json::json;
use writes::{
    THREE_BLOCKS, agent, delete, history_of, insert, item, open_with_page, page, set_title, texts,
    update, update_item,
};

#[test]
fn a_write_gives_the_next_version_and_a_write_with_the_old_version_gives_conflict() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    let id = created.id;
    // B: an agent that read the version 1. A branch that is not the trunk needs a gate.
    let b = agent(&app, "bob", "feature", Some("gb"));

    // A writes, and gets the version 2.
    let full = update_item(&app, id, vec![set_title("A")]).unwrap();
    assert_eq!(full.version, 2);

    // B writes with the version 1.
    let error = app
        .use_cases
        .update_item(&b, update(id, 1, vec![set_title("B")]))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(error.details, json!({ "current_version": 2 }));
    assert_eq!(item(&app, id).title, "A");

    // B reads again: the version 2 is the version that B expects now.
    let full = app
        .use_cases
        .update_item(&b, update(id, 2, vec![set_title("B")]))
        .unwrap();
    assert_eq!(full.version, 3);
    assert_eq!(item(&app, id).title, "B");
}

#[test]
fn an_append_with_the_old_version_is_rejected() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    let id = created.id;
    let b = agent(&app, "bob", "feature", Some("gb"));

    // A appends a block.
    update_item(&app, id, vec![insert(InsertPoint::End, "A.")]).unwrap();

    // B appends a block with the version 1: the append is strict too (FR-26).
    let error = app
        .use_cases
        .update_item(&b, update(id, 1, vec![insert(InsertPoint::End, "B.")]))
        .unwrap_err();

    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(error.details, json!({ "current_version": 2 }));
    assert_eq!(
        texts(&page(&app, id)),
        ["# Title", "First paragraph.", "Second paragraph.", "A."]
    );
}

#[test]
fn delete_item_with_the_old_version_is_rejected() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    let id = created.id;
    let b = agent(&app, "bob", "feature", Some("gb"));
    update_item(&app, id, vec![set_title("A")]).unwrap();

    let error = app.use_cases.delete_item(&b, delete(id, 1)).unwrap_err();

    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(error.details, json!({ "current_version": 2 }));
    let stored = item(&app, id);
    assert_eq!(stored.deleted_at, None);
    assert_eq!(stored.version, 2);
}

#[test]
fn the_rejected_calls_change_nothing() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    let id = created.id;
    let b = agent(&app, "bob", "feature", Some("gb"));
    update_item(&app, id, vec![set_title("A")]).unwrap();
    let before = item(&app, id);
    let page_before = block_ids(&page(&app, id));
    let history_before = history_of(&app, id).len();
    app.clock.set(T1);

    for ops in [vec![set_title("B")], vec![insert(InsertPoint::End, "B.")]] {
        let error = app
            .use_cases
            .update_item(&b, update(id, 1, ops))
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::Conflict);
        assert_eq!(error.details, json!({ "current_version": 2 }));
    }
    let error = app.use_cases.delete_item(&b, delete(id, 1)).unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);

    // The version, the title, the time of the last change, the page, the deletion and the
    // history are the same as before.
    let after = item(&app, id);
    assert_eq!(after.version, 2);
    assert_eq!(after.title, before.title);
    assert_eq!(after.updated_at, before.updated_at);
    assert_ne!(after.updated_at, T1);
    assert_eq!(after.deleted_at, None);
    assert_eq!(block_ids(&page(&app, id)), page_before);
    assert_eq!(history_of(&app, id).len(), history_before);
}

#[test]
fn an_old_version_has_the_count_of_its_old_page() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    let id = created.id;
    let request = |version: i64| ItemAtVersionRequest {
        item: id.to_string(),
        version,
        project: None,
    };
    let first = app.use_cases.item_at_version(request(1)).unwrap();
    assert_eq!(first.token_count, created.token_count);
    assert!(first.token_count > 0);

    let new_block = update_item(
        &app,
        id,
        vec![insert(
            InsertPoint::End,
            "A new paragraph. It is long, and it has many words, thus many tokens.",
        )],
    )
    .unwrap();
    let second = app.use_cases.item_at_version(request(2)).unwrap();
    assert_eq!(second.token_count, new_block.token_count);
    // The old version keeps the count of its old page.
    let old = app.use_cases.item_at_version(request(1)).unwrap();
    assert_eq!(old.token_count, first.token_count);
    assert!(second.token_count > old.token_count);
}
