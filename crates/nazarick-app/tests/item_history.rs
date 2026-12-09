//! The integration tests of the history of the writes of an item (the row "History" of
//! the plan of phase 3).

mod common;

#[path = "common/item_writes.rs"]
mod writes;

use common::{App, config, open};
use nazarick_app::caller::Caller;
use nazarick_app::dto::{InsertPoint, ItemFull};
use nazarick_store::ops;
use serde_json::json;
use writes::{
    assert_one_transaction, create_page, delete, delete_block, history_of, insert, operations,
    page, set_title, texts, undelete, update_item,
};

/// Opens an app with an item `notes` that has three blocks.
fn open_notes() -> (App, ItemFull) {
    let app = open(config());
    let item = create_page(&app, "One.\n\nTwo.\n\nThree.");
    (app, item)
}

#[test]
fn each_write_gives_its_entries_with_the_same_seq() {
    let (app, created) = open_notes();
    let id = created.id;
    let two = page(&app, id)[1].id.clone();

    // `create_item`: the item and each of its three blocks.
    let rows = history_of(&app, id);
    assert_eq!(rows.len(), 4);
    assert_eq!(
        operations(&rows),
        [
            ops::ITEM_CREATE,
            ops::BLOCK_INSERT,
            ops::BLOCK_INSERT,
            ops::BLOCK_INSERT,
        ]
    );
    assert_one_transaction(&rows);
    let create_seq = rows[0].seq;

    // `update_item` with three operations: one block, the title and a deleted block.
    update_item(
        &app,
        id,
        vec![
            insert(InsertPoint::End, "Four.\n\nFive."),
            set_title("Changed"),
            delete_block(&two),
        ],
    )
    .unwrap();
    let rows = history_of(&app, id);
    assert_eq!(rows.len(), 8);
    let update = &rows[4..];
    assert_eq!(
        operations(update),
        [
            ops::BLOCK_INSERT,
            ops::BLOCK_INSERT,
            ops::SET_TITLE,
            ops::BLOCK_DELETE,
        ]
    );
    assert_one_transaction(update);
    assert!(update[0].seq > create_seq);
    let update_seq = update[0].seq;

    // `delete_item`.
    app.use_cases
        .delete_item(&Caller::HUMAN, delete(id, 2))
        .unwrap();
    let rows = history_of(&app, id);
    assert_eq!(rows.len(), 9);
    assert_eq!(rows[8].operation, ops::ITEM_DELETE);
    assert!(rows[8].seq > update_seq);

    // `undelete_item`.
    app.use_cases
        .undelete_item(&Caller::HUMAN, undelete(id))
        .unwrap();
    let rows = history_of(&app, id);
    assert_eq!(rows.len(), 10);
    assert_eq!(rows[9].operation, ops::ITEM_UNDELETE);
    assert!(rows[9].seq > rows[8].seq);
}

#[test]
fn an_entry_is_null_or_the_entity_with_its_state() {
    let (app, created) = open_notes();
    let id = created.id;
    let two = page(&app, id)[1].id.clone();
    update_item(
        &app,
        id,
        vec![
            insert(InsertPoint::End, "Four."),
            set_title("Changed"),
            delete_block(&two),
        ],
    )
    .unwrap();
    let rows = history_of(&app, id);
    let update = &rows[4..];

    // `block_insert`: no state before, and the block after.
    let inserted = &update[0];
    assert_eq!(inserted.before, None);
    let after = inserted.after.as_ref().unwrap();
    assert_eq!(after.as_object().map(|object| object.len()), Some(2));
    assert_eq!(after["entity"], json!("block"));
    // The block that the page has in place of the deleted block.
    assert_eq!(texts(&page(&app, id)), ["One.", "Three.", "Four."]);
    let four = inserted
        .block_id
        .clone()
        .expect("the entry names the block");
    assert_eq!(after["state"]["id"], json!(four));
    assert_eq!(after["state"]["item_id"], json!(id));
    assert_eq!(after["state"]["markdown"], json!("Four."));
    assert_eq!(inserted.item_id, Some(id));

    // `set_title`: the item before, with the old title, and the item after, with the new
    // title.
    let title = &update[1];
    assert_eq!(title.before.as_ref().unwrap()["entity"], json!("item"));
    assert_eq!(
        title.before.as_ref().unwrap()["state"]["title"],
        json!("notes")
    );
    assert_eq!(
        title.after.as_ref().unwrap()["state"]["title"],
        json!("Changed")
    );
    assert_eq!(title.block_id, None);

    // `block_delete`: the block before, and no state after.
    let deleted = &update[2];
    let before = deleted.before.as_ref().unwrap();
    assert_eq!(before.as_object().map(|object| object.len()), Some(2));
    assert_eq!(before["entity"], json!("block"));
    assert_eq!(before["state"]["id"], json!(two));
    assert_eq!(before["state"]["markdown"], json!("Two."));
    assert_eq!(deleted.after, None);
}

#[test]
fn no_write_removes_a_row_of_the_history() {
    let (app, created) = open_notes();
    let id = created.id;
    let two = page(&app, id)[1].id.clone();

    let first = history_of(&app, id);
    let mut counts = vec![first.len()];
    update_item(
        &app,
        id,
        vec![
            insert(InsertPoint::End, "Four."),
            set_title("Changed"),
            delete_block(&two),
        ],
    )
    .unwrap();
    counts.push(history_of(&app, id).len());
    app.use_cases
        .delete_item(&Caller::HUMAN, delete(id, 2))
        .unwrap();
    counts.push(history_of(&app, id).len());
    app.use_cases
        .undelete_item(&Caller::HUMAN, undelete(id))
        .unwrap();
    let last = history_of(&app, id);
    counts.push(last.len());

    // The count of the rows only grows.
    assert_eq!(counts, [4, 7, 8, 9]);
    // The rows of the first write are the same rows: the same id, `seq`, time and operation.
    for (old, new) in first.iter().zip(&last) {
        assert_eq!(old.id, new.id);
        assert_eq!(old.seq, new.seq);
        assert_eq!(old.at, new.at);
        assert_eq!(old.operation, new.operation);
    }
}
