//! The integration tests of the validation of `update_item` (FR-28, the row "Validation
//! (FR-28)" of the plan of phase 3).

mod common;

#[path = "common/item_writes.rs"]
mod writes;

use common::{T0, T1, block_ids, config, labels, open};
use nazarick_app::caller::Caller;
use nazarick_app::dto::InsertPoint;
use nazarick_core::error::ErrorCode;
use nazarick_core::model::{BlockId, ItemId, Kind};
use serde_json::{Value, json};
use writes::{
    THREE_BLOCKS, add_relation, agent, create_item, create_page, history_of, insert,
    invalid_operation, item, open_with_page, operation_error, page, relations_of, remove_relation,
    replace, set_fields, set_gate, set_slug, set_status, set_tags, set_title, tags_of, update,
    update_item,
};

/// The id of a block that the database does not have.
fn unknown_block() -> BlockId {
    BlockId("unknown".to_string())
}

#[test]
fn an_unknown_block_id_gives_invalid_argument() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    let details = invalid_operation(&app, created.id, replace(&unknown_block(), "New."));
    assert_eq!(details["field"], json!("block_id"));
}

#[test]
fn a_block_id_that_belongs_to_another_item_gives_invalid_argument() {
    let app = open(config());
    let one = create_page(&app, THREE_BLOCKS);
    let two = create_item(&app, Kind::Memory, "two", None, "Other.");
    let block = page(&app, two.id)[0].id.clone();

    let details = invalid_operation(&app, one.id, replace(&block, "New."));

    assert_eq!(details["field"], json!("block_id"));
    assert_eq!(page(&app, two.id)[0].markdown, "Other.");
    assert_eq!(page(&app, one.id)[0].markdown, "# Title");
}

#[test]
fn replace_block_with_an_empty_text_gives_invalid_argument() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    let block = page(&app, created.id)[0].id.clone();

    let details = invalid_operation(&app, created.id, replace(&block, "  \n\n "));

    assert_eq!(details["field"], json!("markdown"));
    assert_eq!(page(&app, created.id)[0].markdown, "# Title");
}

#[test]
fn insert_blocks_with_an_empty_text_gives_invalid_argument() {
    let (app, created) = open_with_page(THREE_BLOCKS);

    let details = invalid_operation(&app, created.id, insert(InsertPoint::End, ""));

    assert_eq!(details["field"], json!("markdown"));
    assert_eq!(page(&app, created.id).len(), 3);
}

#[test]
fn insert_blocks_after_an_unknown_block_gives_invalid_argument() {
    let (app, created) = open_with_page(THREE_BLOCKS);

    let details = invalid_operation(
        &app,
        created.id,
        insert(InsertPoint::After(unknown_block()), "New."),
    );

    assert_eq!(details["field"], json!("after"));
    assert_eq!(page(&app, created.id).len(), 3);
}

#[test]
fn set_block_gate_with_a_closed_gate_gives_invalid_argument() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    agent(&app, "ada", "feature", Some("g2"));
    app.use_cases
        .release_gate(&Caller::HUMAN, &labels(&["g2"]))
        .unwrap();
    let block = page(&app, created.id)[0].id.clone();

    let details = invalid_operation(&app, created.id, set_gate(&block, "g2"));

    assert_eq!(details["field"], json!("gate"));
    assert_eq!(details["gate"], json!("g2"));
    assert_eq!(details["gate_state"], json!("released"));
    assert_eq!(page(&app, created.id)[0].gate, None);
}

#[test]
fn set_block_gate_with_a_gate_that_does_not_exist_gives_invalid_argument() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    let block = page(&app, created.id)[0].id.clone();

    let details = invalid_operation(&app, created.id, set_gate(&block, "no-such-gate"));

    assert_eq!(details["field"], json!("gate"));
    assert_eq!(details["gate_state"], Value::Null);
    assert_eq!(page(&app, created.id)[0].gate, None);
}

#[test]
fn an_empty_title_gives_invalid_argument() {
    let (app, created) = open_with_page("Body.");

    let details = invalid_operation(&app, created.id, set_title("   "));

    assert_eq!(details["field"], json!("title"));
    assert_eq!(item(&app, created.id).title, "notes");
}

#[test]
fn a_taken_slug_gives_invalid_argument_with_a_suggestion() {
    let app = open(config());
    create_item(&app, Kind::Memory, "notes", None, "");
    let other = create_item(&app, Kind::Memory, "other", None, "");

    let details = invalid_operation(&app, other.id, set_slug("notes"));

    assert_eq!(details["field"], json!("slug"));
    assert_eq!(details["suggestion"], json!("notes-2"));
    assert_eq!(details["project"], Value::Null);
    assert_eq!(item(&app, other.id).slug, "other");
}

#[test]
fn the_slug_of_the_item_itself_is_not_taken() {
    let (app, created) = open_with_page("Body.");

    let full = update_item(&app, created.id, vec![set_slug("notes")]).unwrap();

    assert_eq!(full.slug, "notes");
    assert_eq!(full.version, 2);
}

#[test]
fn an_unknown_status_gives_invalid_argument() {
    let app = open(config());
    let task = create_item(&app, Kind::Task, "task-one", None, "");
    let first = task.status.clone();

    let details = invalid_operation(&app, task.id, set_status("Bogus"));

    assert_eq!(details["field"], json!("status"));
    assert_eq!(item(&app, task.id).status, first);
}

#[test]
fn a_rejected_status_transition_gives_invalid_argument_with_the_allowed_statuses() {
    let app = open(config());
    let task = create_item(&app, Kind::Task, "task-one", Some("Completed"), "");

    let details = invalid_operation(&app, task.id, set_status("Draft"));

    assert_eq!(details["allowed"], json!(["PR", "Implementation"]));
    assert_eq!(item(&app, task.id).status.as_str(), "Completed");
}

#[test]
fn an_unknown_field_gives_invalid_argument() {
    let (app, created) = open_with_page("Body.");

    let details = invalid_operation(&app, created.id, set_fields(&[("nope", json!("x"))]));

    let field = details["field"]
        .as_str()
        .expect("the error names the field");
    assert!(field.contains("nope"), "{details}");
    assert!(item(&app, created.id).fields.is_empty());
}

#[test]
fn a_wrong_field_type_gives_invalid_argument() {
    let (app, created) = open_with_page("Body.");

    let details = invalid_operation(
        &app,
        created.id,
        set_fields(&[("code_paths", json!("crates/x"))]),
    );

    let field = details["field"]
        .as_str()
        .expect("the error names the field");
    assert!(field.contains("code_paths"), "{details}");
    assert!(item(&app, created.id).fields.is_empty());
}

#[test]
fn a_relation_type_whose_from_and_to_kinds_do_not_agree_gives_invalid_argument() {
    let app = open(config());
    let notes = create_page(&app, "Notes.");
    // Only a task has a plan.
    let other = create_item(&app, Kind::Memory, "other", None, "");

    let details = invalid_operation(
        &app,
        notes.id,
        add_relation("has-plan", &other.id.0.to_string()),
    );

    assert_eq!(details["op"], json!("add_relation"));
    assert!(relations_of(&app, notes.id).is_empty());
}

#[test]
fn a_relation_of_the_item_to_itself_gives_invalid_argument() {
    let app = open(config());
    let notes = create_page(&app, "Notes.");

    invalid_operation(
        &app,
        notes.id,
        add_relation("see-also", &notes.id.0.to_string()),
    );

    assert!(relations_of(&app, notes.id).is_empty());
}

#[test]
fn remove_relation_of_a_relation_that_does_not_exist_gives_invalid_argument() {
    let app = open(config());
    let notes = create_page(&app, "Notes.");
    create_item(&app, Kind::Memory, "other", None, "");

    let details = invalid_operation(&app, notes.id, remove_relation("see-also", "other"));

    assert_eq!(details["field"], json!("to"));
}

#[test]
fn one_invalid_operation_in_a_list_of_three_changes_nothing() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    let id = created.id;
    let before = page(&app, id);
    let base = history_of(&app, id).len();
    app.clock.set(T1);

    // The second operation is not valid.
    let error = update_item(
        &app,
        id,
        vec![
            set_title("Changed"),
            replace(&unknown_block(), "New."),
            set_tags(&["x"]),
        ],
    )
    .unwrap_err();
    operation_error(error, ErrorCode::InvalidArgument, 1, "replace_block");

    // The blocks, the title, the version, the tags and the history are the same as before.
    let stored = item(&app, id);
    assert_eq!(stored.title, "notes");
    assert_eq!(stored.version, 1);
    assert_eq!(stored.updated_at, T0);
    assert!(tags_of(&app, id).is_empty());
    let after = page(&app, id);
    assert_eq!(block_ids(&after), block_ids(&before));
    assert_eq!(after[1].markdown, "First paragraph.");
    assert_eq!(history_of(&app, id).len(), base);
}

#[test]
fn update_item_on_a_deleted_item_gives_invalid_argument() {
    let (app, created) = open_with_page("Body.");
    app.use_cases
        .delete_item(&Caller::HUMAN, writes::delete(created.id, 1))
        .unwrap();

    let error = update_item(&app, created.id, vec![set_title("Changed")]).unwrap_err();

    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(error.details["field"], json!("id"));
    let stored = item(&app, created.id);
    assert_eq!(stored.title, "notes");
    assert_eq!(stored.version, 2);
}

#[test]
fn update_item_on_an_unknown_item_gives_not_found() {
    let app = open(config());

    let error = app
        .use_cases
        .update_item(
            &Caller::HUMAN,
            update(ItemId(9999), 1, vec![set_title("Changed")]),
        )
        .unwrap_err();

    assert_eq!(error.code, ErrorCode::NotFound);
    assert_eq!(error.details["what"], json!("item"));
}
