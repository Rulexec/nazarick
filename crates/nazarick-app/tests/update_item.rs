//! The integration tests of `update_item` (the row `update_item` of the plan of phase 3).

mod common;

#[path = "common/item_writes.rs"]
mod writes;

use common::{App, T0, T1, config, open, two_projects};
use nazarick_app::caller::Caller;
use nazarick_app::dto::{CreateItemRequest, InsertPoint, ItemFull, Operation};
use nazarick_core::error::ErrorCode;
use nazarick_core::model::{Block, Gap, ItemId, Kind, Origin, Status};
use nazarick_store::error_map::SqlResultExt;
use nazarick_store::ops;
use nazarick_store::repo::items;
use serde_json::{Value, json};
use writes::{
    THREE_BLOCKS, add_relation, agent, assert_one_transaction, create_item, create_page,
    delete_block, history_of, insert, item, open_with_page, operation, operation_error, operations,
    page, relations_of, remove_relation, replace, set_fields, set_gate, set_project, set_slug,
    set_status, set_tags, set_title, texts, update, update_item,
};

/// Creates an item of the kind `kind` with the slug `slug`, the title `slug` and the page
/// `markdown`, in the project `project`. The human writes it.
fn create_in(app: &App, kind: Kind, slug: &str, project: &str, markdown: &str) -> ItemFull {
    app.use_cases
        .create_item(
            &Caller::HUMAN,
            CreateItemRequest {
                kind,
                title: slug.to_string(),
                project: Some(project.to_string()),
                status: None,
                slug: Some(slug.to_string()),
                tags: None,
                fields: None,
                markdown: Some(markdown.to_string()),
                relations: None,
                gate: None,
            },
        )
        .unwrap()
}

#[test]
fn replace_block_with_the_text_of_three_blocks_keeps_the_id_of_the_first_and_adds_two() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    let id = created.id;
    let before = page(&app, id);
    let base = history_of(&app, id).len();
    app.clock.set(T1);

    let full = update_item(&app, id, vec![replace(&before[1].id, "A.\n\nB.\n\nC.")]).unwrap();

    assert_eq!(full.version, 2);
    let after = page(&app, id);
    assert_eq!(
        texts(&after),
        ["# Title", "A.", "B.", "C.", "Second paragraph."]
    );
    // The first new block keeps the id and the gap of the old block.
    assert_eq!(after[1].id, before[1].id);
    assert_eq!(after[1].gap_before, before[1].gap_before);
    assert_eq!(after[0].id, before[0].id);
    assert_eq!(after[4].id, before[2].id);
    assert_eq!(after[1].updated_at, T1);
    assert_eq!(after[0].updated_at, T0);
    assert_eq!(item(&app, id).updated_at, T1);

    // One entry `block_replace`, then one entry `block_insert` for each other new block.
    let entries = &history_of(&app, id)[base..];
    assert_eq!(
        operations(entries),
        [ops::BLOCK_REPLACE, ops::BLOCK_INSERT, ops::BLOCK_INSERT]
    );
    assert_one_transaction(entries);
    assert_eq!(entries[0].block_id, Some(before[1].id.clone()));
    assert_eq!(
        entries[0].before.as_ref().unwrap()["state"]["markdown"],
        json!("First paragraph.")
    );
    assert_eq!(
        entries[0].after.as_ref().unwrap()["state"]["markdown"],
        json!("A.")
    );
}

#[test]
fn replace_block_by_a_writer_with_a_gate_sets_that_gate_and_the_human_keeps_it() {
    let (app, created) = open_with_page("One.\n\nTwo.");
    let id = created.id;
    let writer = agent(&app, "ada", "feature", Some("g1"));
    let before = page(&app, id);

    // The writer has a gate: each new block gets it, with the origin of the writer.
    let full = app
        .use_cases
        .update_item(
            &writer,
            update(id, 1, vec![replace(&before[0].id, "New.\n\nNewer.")]),
        )
        .unwrap();
    assert_eq!(full.version, 2);
    let after = page(&app, id);
    assert_eq!(texts(&after), ["New.", "Newer.", "Two."]);
    assert_eq!(after[0].id, before[0].id);
    // The two new blocks get the gate and the origin of the writer. The other block of the
    // page does not change.
    for block in &after[..2] {
        assert_eq!(block.gate.as_deref(), Some("g1"), "the block {}", block.id);
        assert_eq!(block.origin, writer.origin());
    }
    assert_eq!(after[2].gate, None);

    // The human has no gate: the block keeps its gate, and its origin is the human.
    let full = app
        .use_cases
        .update_item(
            &Caller::HUMAN,
            update(id, 2, vec![replace(&after[0].id, "Again.")]),
        )
        .unwrap();
    assert_eq!(full.version, 3);
    let after = page(&app, id);
    assert_eq!(after[0].gate.as_deref(), Some("g1"));
    assert_eq!(after[0].origin, Origin::Human);
    assert_eq!(after[0].markdown, "Again.");
}

#[test]
fn insert_blocks_at_start_after_a_block_and_at_end() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    let id = created.id;
    let before = page(&app, id);
    let heading = before[0].id.clone();

    // At the start of the page.
    update_item(&app, id, vec![insert(InsertPoint::Start, "Start.")]).unwrap();
    let after = page(&app, id);
    assert_eq!(
        texts(&after),
        ["Start.", "# Title", "First paragraph.", "Second paragraph."]
    );
    // The first new block takes the gap of the block that follows the insertion point.
    assert_eq!(after[0].gap_before, before[0].gap_before);
    assert_eq!(after[1].id, heading);
    assert_eq!(after[0].gate, None);
    assert_eq!(after[0].origin, Origin::Human);

    // After the heading.
    update_item(
        &app,
        id,
        vec![insert(InsertPoint::After(heading.clone()), "X.\n\nY.")],
    )
    .unwrap();
    let after = page(&app, id);
    assert_eq!(
        texts(&after),
        [
            "Start.",
            "# Title",
            "X.",
            "Y.",
            "First paragraph.",
            "Second paragraph."
        ]
    );
    // `X.` takes the gap of `First paragraph.`, the block that follows the insertion point.
    assert_eq!(after[2].gap_before, after[4].gap_before);

    // At the end of the page: no block follows, so the gap is `Blank`.
    update_item(&app, id, vec![insert(InsertPoint::End, "End.")]).unwrap();
    let after = page(&app, id);
    assert_eq!(
        texts(&after),
        [
            "Start.",
            "# Title",
            "X.",
            "Y.",
            "First paragraph.",
            "Second paragraph.",
            "End.",
        ]
    );
    assert_eq!(after[6].gap_before, Gap::Blank);
    assert_eq!(item(&app, id).version, 4);

    // One entry `block_insert` for each new block, with the `seq` of its write.
    let entries = &history_of(&app, id)[4..];
    assert_eq!(operations(entries), [ops::BLOCK_INSERT; 4]);
    assert!(entries.iter().all(|entry| entry.before.is_none()));
    assert_ne!(entries[0].seq, entries[1].seq);
    assert_eq!(entries[1].seq, entries[2].seq);
    assert_ne!(entries[2].seq, entries[3].seq);
}

#[test]
fn set_block_gate_sets_an_open_gate_and_an_empty_text_clears_it() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    let id = created.id;
    // The use case `identity` makes the gate `g1` with the state `open`.
    agent(&app, "ada", "feature", Some("g1"));
    let block = page(&app, id)[0].id.clone();
    let base = history_of(&app, id).len();
    app.clock.set(T1);

    update_item(&app, id, vec![set_gate(&block, " g1 ")]).unwrap();

    let after = page(&app, id);
    assert_eq!(after[0].gate.as_deref(), Some("g1"));
    assert_eq!(after[1].gate, None);
    assert_eq!(after[0].updated_at, T1);
    let entries = &history_of(&app, id)[base..];
    assert_eq!(operations(entries), [ops::BLOCK_SET_GATE]);
    // The entry has the block before the change and the block after it.
    assert_eq!(
        entries[0].before.as_ref().unwrap()["state"]["gate"],
        Value::Null
    );
    assert_eq!(
        entries[0].after.as_ref().unwrap()["state"]["gate"],
        json!("g1")
    );

    // An empty text clears the gate.
    update_item(&app, id, vec![set_gate(&block, "   ")]).unwrap();
    assert_eq!(page(&app, id)[0].gate, None);
    assert_eq!(item(&app, id).version, 3);
}

#[test]
fn replace_block_insert_blocks_and_delete_block_accept_the_prefix_nz() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    let id = created.id;
    let before = page(&app, id);
    let base = history_of(&app, id).len();
    let with_prefix = |block: &Block| format!("nz:{}", block.id);

    let full = update_item(
        &app,
        id,
        vec![
            operation(json!({
                "op": "replace_block",
                "block_id": with_prefix(&before[1]),
                "markdown": "Changed."
            })),
            operation(json!({
                "op": "insert_blocks",
                "after": with_prefix(&before[0]),
                "markdown": "X."
            })),
            operation(json!({ "op": "delete_block", "block_id": with_prefix(&before[2]) })),
        ],
    )
    .unwrap();

    assert_eq!(full.version, 2);
    let after = page(&app, id);
    assert_eq!(texts(&after), ["# Title", "X.", "Changed."]);
    // The first new block of `replace_block` keeps the id of the old block.
    assert_eq!(after[2].id, before[1].id);
    let entries = &history_of(&app, id)[base..];
    assert_eq!(
        operations(entries),
        [ops::BLOCK_REPLACE, ops::BLOCK_INSERT, ops::BLOCK_DELETE]
    );
    assert_one_transaction(entries);
    // The history has the id of the block with no prefix.
    assert_eq!(entries[0].block_id, Some(before[1].id.clone()));
}

#[test]
fn set_block_gate_accepts_the_prefix_nz() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    let id = created.id;
    // The use case `identity` makes the gate `g1` with the state `open`.
    agent(&app, "ada", "feature", Some("g1"));
    let block = format!("nz:{}", page(&app, id)[0].id);

    update_item(
        &app,
        id,
        vec![operation(
            json!({ "op": "set_block_gate", "block_id": block, "gate": "g1" }),
        )],
    )
    .unwrap();

    let after = page(&app, id);
    assert_eq!(after[0].gate.as_deref(), Some("g1"));
    assert_eq!(after[1].gate, None);
}

#[test]
fn an_id_with_the_prefix_nz_that_no_block_has_changes_nothing() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    let id = created.id;
    let version = item(&app, id).version;
    let markdown = json!("Changed.");

    // The third text is the id in the message of the error.
    for (value, field, name, shown) in [
        (
            json!({ "op": "replace_block", "block_id": "nz:zzzzzzzz", "markdown": markdown }),
            "block_id",
            "replace_block",
            "zzzzzzzz",
        ),
        (
            json!({ "op": "insert_blocks", "after": "nz:zzzzzzzz", "markdown": markdown }),
            "after",
            "insert_blocks",
            "zzzzzzzz",
        ),
        (
            json!({ "op": "delete_block", "block_id": "nz:zzzzzzzz" }),
            "block_id",
            "delete_block",
            "zzzzzzzz",
        ),
        (
            json!({ "op": "set_block_gate", "block_id": "nz:zzzzzzzz", "gate": "g1" }),
            "block_id",
            "set_block_gate",
            "zzzzzzzz",
        ),
        // Only the prefix at the start of the value is removed.
        (
            json!({ "op": "replace_block", "block_id": "xnz:zzzzzzzz", "markdown": markdown }),
            "block_id",
            "replace_block",
            "xnz:zzzzzzzz",
        ),
    ] {
        let error = update_item(&app, id, vec![operation(value.clone())]).unwrap_err();
        let details = operation_error(error.clone(), ErrorCode::InvalidArgument, 0, name);
        assert_eq!(details["field"], json!(field), "{value}");
        // The message shows the id without the prefix.
        assert_eq!(
            error.message,
            format!("The block {shown} is not a block of the item {id}."),
            "{value}"
        );
    }

    // No operation changed the item.
    assert_eq!(item(&app, id).version, version);
    assert_eq!(
        texts(&page(&app, id)),
        ["# Title", "First paragraph.", "Second paragraph."]
    );
}

#[test]
fn set_title_trims_the_title() {
    let (app, created) = open_with_page("Body.");
    let id = created.id;
    let base = history_of(&app, id).len();
    app.clock.set(T1);

    let full = update_item(&app, id, vec![set_title("  New title  ")]).unwrap();

    assert_eq!(full.title, "New title");
    let stored = item(&app, id);
    assert_eq!(stored.title, "New title");
    assert_eq!(stored.version, 2);
    assert_eq!(stored.updated_at, T1);
    // The entry has the item before the change and the item after it.
    let entries = &history_of(&app, id)[base..];
    assert_eq!(operations(entries), [ops::SET_TITLE]);
    let before = &entries[0].before.as_ref().unwrap()["state"];
    let after = &entries[0].after.as_ref().unwrap()["state"];
    assert_eq!(before["title"], json!("notes"));
    assert_eq!(after["title"], json!("New title"));
    assert_eq!(after["version"], json!(2));
    assert_eq!(after["updated_at"], json!(T1));
}

#[test]
fn set_slug_trims_and_changes_the_slug() {
    let (app, created) = open_with_page("Body.");
    let id = created.id;
    let base = history_of(&app, id).len();

    let full = update_item(&app, id, vec![set_slug("  new-slug ")]).unwrap();

    assert_eq!(full.slug, "new-slug");
    assert_eq!(item(&app, id).slug, "new-slug");
    let entries = &history_of(&app, id)[base..];
    assert_eq!(operations(entries), [ops::SET_SLUG]);
    assert_eq!(
        entries[0].before.as_ref().unwrap()["state"]["slug"],
        json!("notes")
    );
    assert_eq!(
        entries[0].after.as_ref().unwrap()["state"]["slug"],
        json!("new-slug")
    );
}

#[test]
fn set_project_with_a_configured_project_sets_the_project() {
    let (app, created) = open_with_page("Body.");
    let id = created.id;
    assert_eq!(created.project, None);
    let base = history_of(&app, id).len();

    let full = update_item(&app, id, vec![set_project(" nazarick ")]).unwrap();

    assert_eq!(full.project.as_deref(), Some("nazarick"));
    assert_eq!(full.version, created.version + 1);
    assert_eq!(item(&app, id).project.as_deref(), Some("nazarick"));
    let entries = &history_of(&app, id)[base..];
    assert_one_transaction(entries);
    assert_eq!(operations(entries), [ops::SET_PROJECT]);
    let before = entries[0].before.as_ref().unwrap()["state"]["project"].clone();
    assert_eq!(before, json!(null));
    assert_eq!(
        entries[0].after.as_ref().unwrap()["state"]["project"],
        json!("nazarick")
    );
}

#[test]
fn set_project_with_an_empty_text_removes_the_project() {
    let (app, created) = open_with_page("Body.");
    let id = created.id;
    let with_project = update_item(&app, id, vec![set_project("nazarick")]).unwrap();
    assert_eq!(with_project.project.as_deref(), Some("nazarick"));

    let full = update_item(&app, id, vec![set_project("  ")]).unwrap();

    assert_eq!(full.project, None);
    assert_eq!(full.version, created.version + 2);
    assert_eq!(item(&app, id).project, None);
}

#[test]
fn set_project_with_a_project_that_is_not_configured_changes_nothing() {
    let (app, created) = open_with_page("Body.");
    let id = created.id;
    let base = history_of(&app, id).len();

    let error = update_item(&app, id, vec![set_project("nope")]).unwrap_err();

    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(error.message, "`nope` is not a configured project.");
    assert_eq!(error.details["field"], json!("project"));
    assert_eq!(error.details["index"], json!(0));
    assert_eq!(error.details["op"], json!("set_project"));
    let current = item(&app, id);
    assert_eq!(current.project, None);
    assert_eq!(current.version, created.version);
    assert_eq!(history_of(&app, id).len(), base);
}

#[test]
fn set_status_with_a_legal_change_sets_the_status() {
    let app = open(config());
    let task = create_item(&app, Kind::Task, "task-one", None, "");
    // The item has the first status of the kind.
    let first = task.status.clone();
    let base = history_of(&app, task.id).len();

    let full = update_item(&app, task.id, vec![set_status("Completed")]).unwrap();

    assert_eq!(full.status, Status("Completed".to_string()));
    assert_eq!(item(&app, task.id).status, Status("Completed".to_string()));
    let entries = &history_of(&app, task.id)[base..];
    assert_eq!(operations(entries), [ops::SET_STATUS]);
    // The entry has the entity `item` before the change and after it.
    assert_eq!(entries[0].before.as_ref().unwrap()["entity"], json!("item"));
    assert_eq!(
        entries[0].before.as_ref().unwrap()["state"]["status"],
        json!(first)
    );
    assert_eq!(
        entries[0].after.as_ref().unwrap()["state"]["status"],
        json!("Completed")
    );
}

#[test]
fn set_fields_merges_the_values_and_a_null_removes_the_field() {
    let (app, created) = open_with_page("Body.");
    let id = created.id;

    update_item(
        &app,
        id,
        vec![set_fields(&[
            ("when_to_read", json!("Before the stand-up.")),
            ("code_paths", json!(["crates/x"])),
        ])],
    )
    .unwrap();
    let stored = item(&app, id);
    assert_eq!(stored.fields["when_to_read"], json!("Before the stand-up."));
    assert_eq!(stored.fields["code_paths"], json!(["crates/x"]));

    // The merge keeps the fields that the call does not name. A value `null` removes the
    // field.
    update_item(
        &app,
        id,
        vec![set_fields(&[
            ("when_to_read", Value::Null),
            ("code_paths", json!(["crates/y"])),
        ])],
    )
    .unwrap();
    let stored = item(&app, id);
    assert_eq!(stored.fields.get("when_to_read"), None);
    assert_eq!(stored.fields["code_paths"], json!(["crates/y"]));
    assert_eq!(stored.version, 3);
    let entries = &history_of(&app, id)[2..];
    assert_eq!(operations(entries), [ops::SET_FIELDS, ops::SET_FIELDS]);
    assert_eq!(
        entries[0].after.as_ref().unwrap()["state"]["fields"]["when_to_read"],
        json!("Before the stand-up.")
    );
    assert_eq!(
        entries[1].after.as_ref().unwrap()["state"]["fields"],
        json!({ "code_paths": ["crates/y"] })
    );
}

#[test]
fn set_tags_replaces_the_tags() {
    let (app, created) = open_with_page("Body.");
    let id = created.id;
    let base = history_of(&app, id).len();

    let full = update_item(&app, id, vec![set_tags(&["rust", "api"])]).unwrap();

    // The database gives the tags in the order of the names.
    assert_eq!(full.tags, ["api", "rust"]);
    assert_eq!(full.version, 2);
    let entries = &history_of(&app, id)[base..];
    assert_eq!(operations(entries), [ops::SET_TAGS]);
    assert_eq!(
        entries[0].before.as_ref().unwrap()["state"]["tags"],
        json!([])
    );
    assert_eq!(
        entries[0].after.as_ref().unwrap()["state"]["tags"],
        json!(["rust", "api"])
    );
}

#[test]
fn add_relation_links_to_an_existing_item_or_makes_a_stub() {
    let app = open(config());
    let notes = create_page(&app, "Notes.");
    let other = create_item(&app, Kind::Memory, "other", None, "");
    let task = create_item(&app, Kind::Task, "task-one", None, "");

    // The slug of an item of a permitted kind gives the item.
    update_item(&app, notes.id, vec![add_relation("see-also", "other")]).unwrap();
    let linked = relations_of(&app, notes.id);
    assert_eq!(linked.len(), 1);
    assert_eq!(linked[0].from, notes.id);
    assert_eq!(linked[0].type_.as_str(), "see-also");
    assert_eq!(linked[0].to, other.id);
    let entries = &history_of(&app, notes.id)[2..];
    assert_eq!(operations(entries), [ops::RELATION_ADD]);
    assert_eq!(entries[0].before, None);
    assert_eq!(
        entries[0].after,
        Some(json!({
            "entity": "relation",
            "state": { "from": notes.id, "type": "see-also", "to": other.id },
        }))
    );

    // A relation that the item already has gives no error and no entry.
    update_item(&app, notes.id, vec![add_relation("see-also", "other")]).unwrap();
    assert_eq!(relations_of(&app, notes.id).len(), 1);
    assert_eq!(history_of(&app, notes.id).len(), 3);

    // No item agrees with the key `NAZ-1`: Nazarick makes a stub of a ticket.
    update_item(&app, task.id, vec![add_relation("tracks-ticket", "NAZ-1")]).unwrap();
    let stub = app
        .use_cases
        .store
        .read(|conn| items::get_by_slug(conn, "naz-1", None))
        .unwrap()
        .unwrap();
    assert_eq!(stub.source.as_deref(), Some("stub"));
    assert_eq!(stub.title, "NAZ-1");
    assert_eq!(stub.fields["key"], json!("NAZ-1"));
    let linked = relations_of(&app, task.id);
    assert_eq!(linked.len(), 1);
    assert_eq!(linked[0].type_.as_str(), "tracks-ticket");
    assert_eq!(linked[0].to, stub.id);
}

#[test]
fn remove_relation_removes_the_relation_of_the_item() {
    let app = open(config());
    let notes = create_page(&app, "Notes.");
    let other = create_item(&app, Kind::Memory, "other", None, "");
    update_item(&app, notes.id, vec![add_relation("see-also", "other")]).unwrap();

    update_item(&app, notes.id, vec![remove_relation("see-also", "other")]).unwrap();

    assert!(relations_of(&app, notes.id).is_empty());
    assert!(relations_of(&app, other.id).is_empty());
    assert_eq!(item(&app, notes.id).version, 3);
    // The entries are `item_create`, `block_insert`, `relation_add` and `relation_remove`.
    let entries = &history_of(&app, notes.id)[3..];
    assert_eq!(operations(entries), [ops::RELATION_REMOVE]);
    assert_eq!(
        entries[0].before,
        Some(json!({
            "entity": "relation",
            "state": { "from": notes.id, "type": "see-also", "to": other.id },
        }))
    );
    assert_eq!(entries[0].after, None);
}

#[test]
fn a_call_with_three_operations_gives_one_increase_of_the_version_and_one_seq() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    let id = created.id;
    let before = page(&app, id);
    let base = history_of(&app, id).len();
    app.clock.set(T1);

    let full = update_item(
        &app,
        id,
        vec![
            set_title("Changed"),
            set_tags(&["x"]),
            delete_block(&before[2].id),
        ],
    )
    .unwrap();

    assert_eq!(full.version, 2);
    assert_eq!(full.title, "Changed");
    assert_eq!(full.tags, ["x"]);
    assert_eq!(item(&app, id).updated_at, T1);
    let after = page(&app, id);
    assert_eq!(texts(&after), ["# Title", "First paragraph."]);
    assert_eq!(after[1].id, before[1].id);

    // One entry for each change, and all the entries have the `seq` of the call.
    let entries = &history_of(&app, id)[base..];
    assert_eq!(
        operations(entries),
        [ops::SET_TITLE, ops::SET_TAGS, ops::BLOCK_DELETE]
    );
    assert_one_transaction(entries);
    assert!(entries[0].seq > history_of(&app, id)[base - 1].seq);
}

/// The number of rows of the table `transactions` of the database.
fn transaction_count(app: &App) -> i64 {
    app.use_cases
        .store
        .read(|conn| {
            let count = conn
                .query_row("SELECT COUNT(*) FROM transactions", [], |row| row.get(0))
                .internal()?;
            Ok(count)
        })
        .unwrap()
}

#[test]
fn a_call_with_no_operation_changes_nothing() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    let id = created.id;
    let before = item(&app, id);
    let entries = history_of(&app, id).len();
    let transactions = transaction_count(&app);
    app.clock.set(T1);

    let full = update_item(&app, id, vec![]).unwrap();

    // The item, its version and its time do not change.
    assert_eq!(full.version, before.version);
    assert_eq!(full.updated_at, T0);
    assert_eq!(item(&app, id), before);
    // No history entry and no row in `transactions`.
    assert_eq!(history_of(&app, id).len(), entries);
    assert_eq!(transaction_count(&app), transactions);

    // The checks are the checks of a write.
    let stale = app
        .use_cases
        .update_item(&Caller::HUMAN, update(id, before.version + 1, vec![]))
        .unwrap_err();
    assert_eq!(stale.code, ErrorCode::Conflict);
    let unknown = app
        .use_cases
        .update_item(&Caller::HUMAN, update(ItemId(424242), 1, vec![]))
        .unwrap_err();
    assert_eq!(unknown.code, ErrorCode::NotFound);
    let deleted = app
        .use_cases
        .delete_item(&Caller::HUMAN, writes::delete(id, before.version))
        .unwrap();
    let gone = app
        .use_cases
        .update_item(&Caller::HUMAN, update(id, deleted.version, vec![]))
        .unwrap_err();
    assert_eq!(gone.code, ErrorCode::InvalidArgument);
}

/// The slug and the project of the items of the tests of the scopes.
const NAZARICK: &str = "nazarick";
const SAMPLE_APP: &str = "sample_app";

#[test]
fn set_slug_refuses_the_slug_of_an_item_of_the_project() {
    let app = open(two_projects());
    let notes = create_in(&app, Kind::Memory, "notes", NAZARICK, "One.");
    let other = create_in(&app, Kind::Memory, "other", NAZARICK, "One.");
    create_in(&app, Kind::Memory, "target", SAMPLE_APP, "One.");

    // The scope of the item is its project: the slug of another item of that project is
    // refused, in each kind.
    let error = update_item(&app, other.id, vec![set_slug("notes")]).unwrap_err();
    let details = operation_error(error, ErrorCode::InvalidArgument, 0, "set_slug");
    assert_eq!(
        details,
        json!({
            "field": "slug",
            "suggestion": "notes-2",
            "project": "nazarick",
            "index": 0,
            "op": "set_slug",
        })
    );
    assert_eq!(
        error_message(&app, other.id, set_slug("notes")),
        "The slug `notes` is the slug of an item of the project `nazarick`. The slug \
         `notes-2` is free."
    );
    assert_eq!(item(&app, other.id).slug, "other");
    assert_eq!(item(&app, other.id).version, other.version);

    // The slug of an item of another project is free here.
    let full = update_item(&app, other.id, vec![set_slug("target")]).unwrap();
    assert_eq!(full.slug, "target");
    assert_eq!(full.project.as_deref(), Some(NAZARICK));
    assert_eq!(item(&app, notes.id).slug, "notes");
}

/// The message of the error of `update_item` with the one operation `op` on the item `id`.
fn error_message(app: &App, id: ItemId, op: Operation) -> String {
    update_item(app, id, vec![op]).unwrap_err().message
}

#[test]
fn set_project_refuses_a_scope_where_the_slug_is_taken() {
    let app = open(two_projects());
    let here = create_in(&app, Kind::Memory, "notes", NAZARICK, "One.");
    let there = create_in(&app, Kind::Task, "notes", SAMPLE_APP, "One.");

    let error = update_item(&app, here.id, vec![set_project(SAMPLE_APP)]).unwrap_err();
    let details = operation_error(error.clone(), ErrorCode::InvalidArgument, 0, "set_project");
    assert_eq!(
        details,
        json!({ "field": "project", "item": there.id, "index": 0, "op": "set_project" })
    );
    assert_eq!(
        error.message,
        "The slug `notes` is the slug of an item of the project `sample_app`. Change the slug \
         before you move the item to that project."
    );

    // The item does not move: the version, the history and the base are the same.
    let current = item(&app, here.id);
    assert_eq!(current.version, here.version);
    assert_eq!(current.project.as_deref(), Some(NAZARICK));
    assert_eq!(history_of(&app, here.id).len(), 2);
    assert_eq!(item(&app, there.id).version, there.version);

    // The scope with no project is a scope too.
    let loose = create_in(&app, Kind::Memory, "loose", NAZARICK, "One.");
    let without_project = create_item(&app, Kind::Doc, "loose", None, "");
    let error = update_item(&app, loose.id, vec![set_project("  ")]).unwrap_err();
    let details = operation_error(error, ErrorCode::InvalidArgument, 0, "set_project");
    assert_eq!(details["item"], json!(without_project.id));
    assert_eq!(item(&app, loose.id).project.as_deref(), Some(NAZARICK));
}

#[test]
fn set_slug_and_set_project_in_one_call_agree_in_the_two_orders() {
    let app = open(two_projects());
    let a = create_in(&app, Kind::Memory, "a", NAZARICK, "One.");
    let b = create_in(&app, Kind::Memory, "b", NAZARICK, "One.");

    // The slug `b` is taken in the project of A at the time of `set_slug`: the call is
    // refused, and A does not change.
    let error = update_item(&app, a.id, vec![set_slug("b"), set_project(SAMPLE_APP)]).unwrap_err();
    operation_error(error, ErrorCode::InvalidArgument, 0, "set_slug");
    let current = item(&app, a.id);
    assert_eq!(current.slug, "a");
    assert_eq!(current.project.as_deref(), Some(NAZARICK));
    assert_eq!(current.version, a.version);

    // The move comes first: the two slugs are free in `sample_app`.
    let full = update_item(&app, a.id, vec![set_project(SAMPLE_APP), set_slug("b")]).unwrap();
    assert_eq!(full.slug, "b");
    assert_eq!(full.project.as_deref(), Some(SAMPLE_APP));
    assert_eq!(full.version, a.version + 1);
    let entries = &history_of(&app, a.id)[2..];
    assert_eq!(operations(entries), [ops::SET_PROJECT, ops::SET_SLUG]);
    assert_one_transaction(entries);

    // B does not change.
    assert_eq!(item(&app, b.id).slug, "b");
    assert_eq!(item(&app, b.id).project.as_deref(), Some(NAZARICK));
}

#[test]
fn a_relation_by_slug_stays_in_the_project_of_the_item() {
    let app = open(two_projects());
    let a = create_in(&app, Kind::Memory, "a", NAZARICK, "One.");
    let b = create_in(&app, Kind::Memory, "b", NAZARICK, "One.");
    let c = create_in(&app, Kind::Memory, "b", SAMPLE_APP, "One.");

    // The slug `b` gives the item of the scope of the item that starts the relation.
    update_item(&app, a.id, vec![add_relation("see-also", "b")]).unwrap();
    let linked = relations_of(&app, a.id);
    assert_eq!(linked.len(), 1);
    assert_eq!(linked[0].to, b.id);
    assert_ne!(b.id, c.id);
    assert!(relations_of(&app, c.id).is_empty());
}

#[test]
fn a_relation_by_id_goes_to_an_item_of_another_project() {
    let app = open(two_projects());
    let a = create_in(&app, Kind::Memory, "a", NAZARICK, "One.");
    let c = create_in(&app, Kind::Memory, "b", SAMPLE_APP, "One.");

    update_item(
        &app,
        a.id,
        vec![add_relation("see-also", &c.id.to_string())],
    )
    .unwrap();
    let linked = relations_of(&app, a.id);
    assert_eq!(linked.len(), 1);
    assert_eq!(linked[0].to, c.id);
    assert_eq!(relations_of(&app, c.id).len(), 1);
}

#[test]
fn each_write_of_a_block_sets_the_count() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    let id = created.id;
    let first = item(&app, id).token_count;
    assert!(first > 0);

    let full = update_item(
        &app,
        id,
        vec![insert(
            InsertPoint::End,
            "A third paragraph, with some more words in it.",
        )],
    )
    .unwrap();
    let after_insert = item(&app, id).token_count;
    assert!(after_insert > first);
    assert_eq!(full.token_count, after_insert);

    let new_block = page(&app, id).last().unwrap().id.clone();
    let full = update_item(
        &app,
        id,
        vec![replace(
            &new_block,
            "A much longer paragraph: it has many more words than the block before it, \
             thus many more tokens.",
        )],
    )
    .unwrap();
    let after_replace = item(&app, id).token_count;
    assert!(after_replace > after_insert);
    assert_eq!(full.token_count, after_replace);

    // The page is the page of the start: the count is the count of the start.
    let full = update_item(&app, id, vec![delete_block(&new_block)]).unwrap();
    assert_eq!(full.token_count, first);
    assert_eq!(item(&app, id).token_count, first);
}
