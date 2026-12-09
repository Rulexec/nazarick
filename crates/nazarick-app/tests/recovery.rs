//! The recovery from the history: the state of an item at a time, `restore` (FR-62) and
//! `undo` (FR-63). This is the step 8a of phase 8: the rows `compute_state_at`, `restore`,
//! `restore` twice and the acceptance criterion 9 of the plan; and the step 8b: the rows of
//! `undo`.

mod common;

use common::{App, T0, T1};
use nazarick_app::caller::Caller;
use nazarick_app::dto::{
    CreateItemRequest, DeleteItemRequest, InsertPoint, Operation, RelationInput, UpdateItemRequest,
};
use nazarick_app::recovery::{
    ItemState, UndoAction, UndoPlan, apply_restore, apply_undo, compute_state_at, diff_states,
    plan_restore, plan_undo, read_state,
};
use nazarick_app::use_cases::auth::authenticate;
use nazarick_core::error::ErrorCode;
use nazarick_core::model::{BlockId, GateState, ItemId, Kind, Origin, RelationType};
use nazarick_store::repo::gates;
use nazarick_store::repo::history::HistoryRow;
use nazarick_store::repo::{blocks, items, purge};
use serde_json::Map;

/// A time before [`T0`], for the writes that no plan of `undo` with `--since T0` takes.
const BEFORE_T0: &str = "2026-11-26T09:00:00.000Z";

/// The times of the steps of a test: each write is at its own time.
const T1_BIS: &str = "2026-11-26T11:30:00.000Z";
const T2: &str = "2026-11-26T12:00:00.000Z";
const T3: &str = "2026-11-26T13:00:00.000Z";

/// An agent with a gate: its identity is in the database, and the gate exists.
fn agent(app: &App, name: &str, branch: &str, gate: &str) -> Caller {
    let ask = common::with_gate(common::identity_request(name, "ws-naz", branch), gate);
    let response = app.use_cases.identity(ask).unwrap();
    authenticate(&app.use_cases, &response.token).unwrap()
}

/// Creates an item of the kind `memory` with the Markdown `markdown` and the relations
/// `relations`, as `caller`.
fn create(
    app: &App,
    caller: &Caller,
    slug: &str,
    markdown: &str,
    relations: Vec<RelationInput>,
) -> ItemId {
    app.use_cases
        .create_item(
            caller,
            CreateItemRequest {
                kind: Kind::Memory,
                title: slug.to_uppercase(),
                project: None,
                status: None,
                slug: Some(slug.to_string()),
                tags: None,
                fields: None,
                markdown: Some(markdown.to_string()),
                relations: Some(relations),
                gate: None,
            },
        )
        .unwrap()
        .id
}

/// Applies `ops` to the item `id` as `caller`.
fn update(app: &App, caller: &Caller, id: ItemId, ops: Vec<Operation>) {
    let version = app
        .use_cases
        .store
        .read(|conn| items::get(conn, id))
        .unwrap()
        .unwrap()
        .version;
    app.use_cases
        .update_item(
            caller,
            UpdateItemRequest {
                id,
                expected_version: version,
                ops,
            },
        )
        .unwrap();
}

/// Reads the current state of the item `id`.
fn state(app: &App, id: ItemId) -> ItemState {
    app.use_cases
        .store
        .read(|conn| read_state(conn, id))
        .unwrap()
        .expect("the item exists")
}

/// The state of the item `id` at the time `time`.
fn state_at(app: &App, id: ItemId, time: &str) -> Option<ItemState> {
    app.use_cases
        .store
        .read(|conn| compute_state_at(conn, id, time))
        .unwrap()
}

/// The plan of `restore` to the time `time`, for the item `item` or for all the items.
fn plan_of(app: &App, time: &str, item: Option<ItemId>) -> nazarick_app::recovery::RestorePlan {
    app.use_cases
        .store
        .read(|conn| plan_restore(conn, time, item))
        .unwrap()
}

/// The names of the operations of the history of the item `id`, the oldest first.
fn operations(app: &App, id: ItemId) -> Vec<String> {
    let mut rows: Vec<_> = common::history(app)
        .into_iter()
        .filter(|row| row.item_id == Some(id))
        .collect();
    rows.reverse();
    rows.into_iter().map(|row| row.operation).collect()
}

/// Puts the clock at the time `time`.
fn at(app: &App, time: &str) {
    app.clock.set(time);
}

/// `true` when the two states have the same item (but for the version, `updated_at` and the
/// count of tokens, which a state from the history does not have), the same page and the
/// same relations.
fn assert_same(actual: &Option<ItemState>, expected: Option<&ItemState>) {
    let (actual, expected) = match (actual, expected) {
        (None, None) => return,
        (Some(actual), Some(expected)) => (actual, expected),
        _ => panic!("one state exists and the other does not: {actual:?} and {expected:?}"),
    };
    let mut item = actual.item.clone();
    item.version = expected.item.version;
    item.updated_at = expected.item.updated_at.clone();
    item.token_count = expected.item.token_count;
    assert_eq!(&item, &expected.item);
    assert_eq!(&actual.blocks, &expected.blocks);
    assert_eq!(&actual.relations, &expected.relations);
}

/// The ids of the blocks of the item `id`, in the order of the page.
fn ids(app: &App, id: ItemId) -> Vec<BlockId> {
    common::block_ids(&common::blocks_of(app, id))
}

/// The Markdown of 30 lines.
fn thirty_lines() -> String {
    (1..=30)
        .map(|n| format!("Line {n}."))
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[test]
fn the_state_at_the_time_before_two_updates_is_the_state_after_the_create() {
    let app = common::open(common::config());

    // The create at T0.
    let id = create(&app, &Caller::Human, "notes", "# Notes\n\nFirst.", vec![]);
    let after_create = state(&app, id);
    assert_eq!(after_create.blocks.len(), 2);

    // Two updates, then the delete of a block.
    at(&app, T1);
    update(
        &app,
        &Caller::Human,
        id,
        vec![Operation::SetTitle {
            title: "New title".to_string(),
        }],
    );
    let after_first = state(&app, id);
    at(&app, T2);
    update(
        &app,
        &Caller::Human,
        id,
        vec![Operation::InsertBlocks {
            after: InsertPoint::End,
            markdown: "Second.".to_string(),
        }],
    );
    let after_second = state(&app, id);
    // The last block (`Second`) leaves at T3.
    at(&app, T3);
    let second = after_second.blocks[2].id.clone();
    update(
        &app,
        &Caller::Human,
        id,
        vec![Operation::DeleteBlock {
            block_id: second.clone(),
        }],
    );
    assert_eq!(state(&app, id).blocks.len(), 2);

    // The state before the two updates is the state after the create. The version and
    // `updated_at` of the item are not in the `before` of an entry of `update_item` (that
    // snapshot has the version of the end of the call), thus the comparison leaves them
    // out: they are not system fields.
    let time = "2026-11-26T10:30:00.000Z";
    assert_same(&state_at(&app, id, time), Some(&after_create));
    // The states at the other times are the states after each change.
    assert_same(
        &state_at(&app, id, "2026-11-26T11:30:00.000Z"),
        Some(&after_first),
    );
    assert_same(
        &state_at(&app, id, "2026-11-26T12:30:00.000Z"),
        Some(&after_second),
    );
    // Before the create, the item did not exist.
    assert_eq!(state_at(&app, id, "2020-01-01T00:00:00.000Z"), None);
    // The diff of the current state and the state after the create has the differences:
    // the page is the page after the create (the delete took the inserted block away),
    // and the title is different.
    let diff = diff_states(&state(&app, id), &after_create);
    assert_eq!(diff.item_id, id);
    assert_eq!(diff.blocks_to_insert.len(), 0);
    assert_eq!(diff.blocks_to_delete.len(), 0);
    assert_eq!(diff.blocks_to_replace.len(), 0);
    assert_eq!(
        diff.item_changed.as_ref().map(|item| item.title.as_str()),
        Some("NOTES")
    );
}

#[test]
fn acceptance_criterion_9_thirty_deleted_blocks_are_back_with_their_old_ids() {
    let app = common::open(common::config());
    let a = agent(&app, "a", "f1", "g1");

    // The agent creates an item with 30 blocks at T0.
    let id = create(&app, &a, "thirty", &thirty_lines(), vec![]);
    let old = state(&app, id);
    assert_eq!(old.blocks.len(), 30);
    let old_ids = ids(&app, id);
    let history_before: Vec<_> = common::history(&app)
        .into_iter()
        .map(|row| (row.id, row.operation.clone()))
        .collect();

    // The agent deletes the 30 blocks at T1, in one `update_item`.
    at(&app, T1);
    let ops = old_ids
        .iter()
        .map(|block_id| Operation::DeleteBlock {
            block_id: block_id.clone(),
        })
        .collect();
    update(&app, &a, id, ops);
    assert!(common::blocks_of(&app, id).is_empty());

    // `restore --to <the time before>` gives the plan: 30 blocks to insert.
    let plan = plan_of(&app, T0, Some(id));
    let diff = plan.items[0].diff.as_ref().unwrap();
    assert_eq!(diff.blocks_to_insert.len(), 30);
    assert_eq!(diff.blocks_to_delete.len(), 0);
    assert_eq!(diff.blocks_to_replace.len(), 0);
    assert!(!plan.applied);

    // `--apply` gives the 30 blocks back, with their old ids and in the old order.
    let result = apply_restore(&app.use_cases, &plan).unwrap();
    assert_eq!(result.restored, 1);
    assert_eq!(result.unchanged, 0);
    assert_eq!(result.unavailable, 0);
    assert!(result.plan.applied);
    let back = state(&app, id);
    assert_eq!(ids(&app, id), old_ids);
    let old_texts: Vec<&str> = old.blocks.iter().map(|b| b.markdown.as_str()).collect();
    let new_texts: Vec<&str> = back.blocks.iter().map(|b| b.markdown.as_str()).collect();
    assert_eq!(new_texts, old_texts);
    assert_eq!(back.blocks[0].position, 0);
    assert_eq!(back.blocks[29].position, 29);

    // The history keeps the entries of the delete and has the entries of the restore.
    let history_after: Vec<_> = common::history(&app)
        .into_iter()
        .map(|row| (row.id, row.operation.clone()))
        .collect();
    for entry in &history_before {
        assert!(history_after.contains(entry), "the entry {entry:?} is gone");
    }
    let deletes = operations(&app, id)
        .iter()
        .filter(|op| op.as_str() == "block_delete")
        .count();
    let inserts = operations(&app, id)
        .iter()
        .filter(|op| op.as_str() == "block_insert")
        .count();
    assert_eq!(deletes, 30);
    assert_eq!(inserts, 60);
    let operations = operations(&app, id);
    assert_eq!(operations.last().map(String::as_str), Some("restore"));
    // The entries of the restore are by the human identity.
    let restore = common::history(&app)
        .into_iter()
        .find(|row| row.operation == "restore")
        .unwrap();
    assert_eq!(restore.identity.id, 1);
}

#[test]
fn a_block_id_that_is_in_use_gets_a_new_id() {
    let app = common::open(common::config());
    let id = create(&app, &Caller::Human, "ids", "One.\n\nTwo.", vec![]);
    let two = state(&app, id).blocks[1].id.clone();

    // The block leaves at T1.
    at(&app, T1);
    update(
        &app,
        &Caller::Human,
        id,
        vec![Operation::DeleteBlock {
            block_id: two.clone(),
        }],
    );

    // Another item gets a block with that id, by hand.
    let other = create(&app, &Caller::Human, "other", "Other.", vec![]);
    app.use_cases
        .store
        .write(1, |tx, _| {
            blocks::insert(
                tx,
                blocks::NewBlock {
                    id: two.clone(),
                    item_id: other,
                    position: 1,
                    kind: nazarick_core::model::BlockKind::Paragraph,
                    gap_before: nazarick_core::model::Gap::Newline,
                    markdown: "Taken.".to_string(),
                    gate_id: None,
                    origin: Origin::Human,
                    now: T1.to_string(),
                },
            )
        })
        .unwrap();
    assert!(!ids(&app, other).contains(&two) || ids(&app, other)[1] == two);

    // The restore recreates the block with a new id.
    let plan = plan_of(&app, T0, Some(id));
    let result = apply_restore(&app.use_cases, &plan).unwrap();
    assert_eq!(result.restored, 1);
    let restored = state(&app, id);
    assert_eq!(restored.blocks.len(), 2);
    assert_ne!(restored.blocks[1].id, two);
    assert_eq!(restored.blocks[1].markdown, "Two.");
    assert_eq!(
        result.plan.items[0].notes,
        vec![format!(
            "block {two} has the new id {}",
            restored.blocks[1].id
        )]
    );
    // The block of the other item is the same.
    assert_eq!(ids(&app, other)[1], two);
}

#[test]
fn a_deleted_item_is_undeleted_and_a_plan_changes_nothing() {
    let app = common::open(common::config());
    let id = create(&app, &Caller::Human, "deleted", "Text.", vec![]);
    at(&app, T1);
    let version = state(&app, id).item.version;
    app.use_cases
        .delete_item(
            &Caller::Human,
            DeleteItemRequest {
                id,
                expected_version: version,
            },
        )
        .unwrap();
    assert!(state(&app, id).item.deleted_at.is_some());

    // Without `--apply`, nothing changes.
    let bytes = common::database_bytes(&app);
    let history_len = common::history(&app).len();
    let plan = plan_of(&app, T0, Some(id));
    assert_eq!(common::database_bytes(&app), bytes);
    assert_eq!(common::history(&app).len(), history_len);
    let diff = plan.items[0].diff.as_ref().unwrap();
    assert!(diff.undelete);
    assert_eq!(diff.item_changed.as_ref().unwrap().deleted_at, None);

    // With `--apply`, the item is not deleted.
    let result = apply_restore(&app.use_cases, &plan).unwrap();
    assert_eq!(result.restored, 1);
    let after = state(&app, id);
    assert_eq!(after.item.deleted_at, None);
    assert_eq!(after.item.version, version + 2);
    assert_eq!(
        operations(&app, id),
        [
            "item_create",
            "block_insert",
            "item_delete",
            "item_undelete",
            "restore"
        ]
    );
}

#[test]
fn a_block_with_a_gate_that_is_released_now_is_common_after_the_restore() {
    let app = common::open(common::config());
    let a = agent(&app, "a", "f1", "g1");
    let id = create(&app, &a, "gated", "Gated text.", vec![]);
    assert_eq!(state(&app, id).blocks[0].gate.as_deref(), Some("g1"));

    // The gate is released at T1: the block loses its gate.
    at(&app, T1);
    app.use_cases
        .release_gate(&Caller::Human, &["g1".to_string()])
        .unwrap();
    assert_eq!(state(&app, id).blocks[0].gate, None);

    // At T0 the block had the gate. The release of a gate writes no entry of the block
    // (gates do not revert), thus the restore has no difference for the block, and the
    // block is common after the restore.
    let plan = plan_of(&app, T0, Some(id));
    let diff = plan.items[0].diff.as_ref().unwrap();
    assert!(diff.blocks_to_replace.is_empty());
    let result = apply_restore(&app.use_cases, &plan).unwrap();
    let after = state(&app, id);
    assert_eq!(after.blocks[0].gate, None);
    assert_eq!(result.restored + result.unchanged, 1);
}

#[test]
fn item_changes_one_item_only() {
    let app = common::open(common::config());
    let first = create(&app, &Caller::Human, "first", "First.", vec![]);
    let second = create(&app, &Caller::Human, "second", "Second.", vec![]);
    at(&app, T1);
    for id in [first, second] {
        update(
            &app,
            &Caller::Human,
            id,
            vec![Operation::SetTitle {
                title: "Changed".to_string(),
            }],
        );
    }

    // The plan for the item `first` has that item only.
    let plan = plan_of(&app, T0, Some(first));
    assert_eq!(plan.items.len(), 1);
    assert_eq!(plan.items[0].item_id, first);
    assert_eq!(
        plan.items[0]
            .diff
            .as_ref()
            .unwrap()
            .item_changed
            .as_ref()
            .unwrap()
            .title,
        "FIRST"
    );

    apply_restore(&app.use_cases, &plan).unwrap();
    assert_eq!(state(&app, first).item.title, "FIRST");
    assert_eq!(state(&app, second).item.title, "Changed");

    // Without `--item`, the plan has each item that changed after T0: the second, and the
    // first after the restore of its title.
    let plan = plan_of(&app, T0, None);
    let mut planned: Vec<ItemId> = plan.items.iter().map(|item| item.item_id).collect();
    planned.sort_by_key(|id| id.0);
    assert_eq!(planned, vec![first, second]);
    let result = apply_restore(&app.use_cases, &plan).unwrap();
    assert_eq!(result.restored, 1);
    assert_eq!(result.unchanged, 1);
    assert_eq!(state(&app, second).item.title, "SECOND");
}

/// Creates an item of the kind `memory` with the slug `slug` and the page `Text.`, in the
/// project `project`, as the human.
fn create_in(app: &App, slug: &str, project: &str) -> ItemId {
    app.use_cases
        .create_item(
            &Caller::Human,
            CreateItemRequest {
                kind: Kind::Memory,
                title: slug.to_uppercase(),
                project: Some(project.to_string()),
                status: None,
                slug: Some(slug.to_string()),
                tags: None,
                fields: None,
                markdown: Some("Text.".to_string()),
                relations: None,
                gate: None,
            },
        )
        .unwrap()
        .id
}

/// The item `id` of the database.
fn stored(app: &App, id: ItemId) -> nazarick_core::model::Item {
    app.use_cases
        .store
        .read(|conn| items::get(conn, id))
        .unwrap()
        .unwrap()
}

/// Moves the item `id` to the slug `gamma` and the project `sample_app` at the time `time`.
fn move_item(app: &App, id: ItemId, time: &str) {
    at(app, time);
    update(
        app,
        &Caller::Human,
        id,
        vec![
            Operation::SetSlug {
                slug: "gamma".to_string(),
            },
            Operation::SetProject {
                project: "sample_app".to_string(),
            },
        ],
    );
}

#[test]
fn restore_gives_the_old_slug_and_the_old_project_when_the_pair_is_free() {
    let app = common::open(common::two_projects());
    let first = create_in(&app, "alpha", "nazarick");
    move_item(&app, first, T1);
    assert_eq!(stored(&app, first).slug, "gamma");
    assert_eq!(stored(&app, first).project.as_deref(), Some("sample_app"));

    let plan = plan_of(&app, T0, Some(first));
    assert!(plan.items[0].notes.is_empty(), "{:?}", plan.items[0].notes);
    let target = plan.items[0]
        .diff
        .as_ref()
        .unwrap()
        .item_changed
        .as_ref()
        .unwrap();
    assert_eq!(target.slug, "alpha");
    assert_eq!(target.project.as_deref(), Some("nazarick"));

    let result = apply_restore(&app.use_cases, &plan).unwrap();
    assert_eq!(result.restored, 1);
    let after = stored(&app, first);
    assert_eq!(after.slug, "alpha");
    assert_eq!(after.project.as_deref(), Some("nazarick"));
}

#[test]
fn restore_keeps_the_slug_of_today_when_another_item_has_the_old_pair() {
    let app = common::open(common::two_projects());
    let first = create_in(&app, "alpha", "nazarick");
    move_item(&app, first, T1);
    // Another item gets the old pair: the slug `alpha` in the project `nazarick`.
    let second = create_in(&app, "alpha", "nazarick");

    let plan = plan_of(&app, T0, Some(first));
    assert_eq!(
        plan.items[0].notes,
        vec![format!("slug taken by #{second}")]
    );
    // The slug of today stays, and the old project applies.
    let target = plan.items[0]
        .diff
        .as_ref()
        .unwrap()
        .item_changed
        .as_ref()
        .unwrap();
    assert_eq!(target.slug, "gamma");
    assert_eq!(target.project.as_deref(), Some("nazarick"));

    let result = apply_restore(&app.use_cases, &plan).unwrap();
    assert_eq!(result.restored, 1);
    let after = stored(&app, first);
    assert_eq!(after.slug, "gamma");
    assert_eq!(after.project.as_deref(), Some("nazarick"));
    // One entry `set_project`, then the entry `restore`: no entry `set_slug`.
    let operations = operations(&app, first);
    assert_eq!(
        operations[operations.len() - 2..],
        ["set_project", "restore"]
    );
    assert_eq!(stored(&app, second).slug, "alpha");
}

#[test]
fn restore_keeps_the_project_of_today_when_the_slug_of_today_is_taken_in_the_old_project() {
    let app = common::open(common::two_projects());
    let first = create_in(&app, "alpha", "nazarick");
    move_item(&app, first, T1);
    let second = create_in(&app, "alpha", "nazarick");
    // The slug of today is taken in the old project too.
    let third = create_in(&app, "gamma", "nazarick");
    let before = state(&app, first);

    let plan = plan_of(&app, T0, Some(first));
    assert_eq!(
        plan.items[0].notes,
        vec![
            format!("slug taken by #{second}"),
            format!("project kept: the slug gamma is taken by #{third}"),
        ]
    );
    // The slug and the project stay: the item has no difference left.
    assert!(plan.items[0].diff.as_ref().unwrap().item_changed.is_none());

    let result = apply_restore(&app.use_cases, &plan).unwrap();
    assert_eq!(result.restored, 0);
    assert_eq!(state(&app, first).item, before.item);
}

#[test]
fn undo_gives_the_old_pair_when_it_is_free_and_keeps_the_slug_when_it_is_taken() {
    let app = common::open(common::two_projects());
    let a = agent(&app, "a", "f1", "g1");

    // 1. The old pair is free: the two values return.
    at(&app, BEFORE_T0);
    let first = create_in(&app, "alpha", "nazarick");
    at(&app, T1);
    update(
        &app,
        &a,
        first,
        vec![Operation::SetProject {
            project: "sample_app".to_string(),
        }],
    );
    assert_eq!(stored(&app, first).project.as_deref(), Some("sample_app"));

    let plan = undo_plan(&app, "a", T0);
    let result = apply_undo(&app.use_cases, &plan).unwrap();
    assert_eq!(result.reversed, 1, "{:?}", result.plan.steps);
    let after = stored(&app, first);
    assert_eq!(after.slug, "alpha");
    assert_eq!(after.project.as_deref(), Some("nazarick"));
    assert_eq!(result.plan.steps[0].reason, None);

    // 2. Another item has the old pair: the slug of today stays, and the note is on the
    //    step.
    at(&app, T1_BIS);
    update(
        &app,
        &a,
        first,
        vec![Operation::SetSlug {
            slug: "gamma".to_string(),
        }],
    );
    let second = create_in(&app, "alpha", "nazarick");
    let plan = undo_plan(&app, "a", T0);
    let result = apply_undo(&app.use_cases, &plan).unwrap();
    // The older step (the `set_project` of 1) is skipped: the newer entry won.
    assert_eq!(result.reversed, 1, "{:?}", result.plan.steps);
    assert_eq!(stored(&app, first).slug, "gamma");
    assert_eq!(
        result.plan.steps[0].reason,
        Some(format!("slug taken by #{second}"))
    );
}

#[test]
fn undo_keeps_the_project_of_today_when_the_slug_is_taken_in_the_old_project() {
    let app = common::open(common::two_projects());
    let a = agent(&app, "a", "f1", "g1");
    at(&app, BEFORE_T0);
    let first = create_in(&app, "alpha", "nazarick");
    at(&app, T1);
    update(
        &app,
        &a,
        first,
        vec![Operation::SetProject {
            project: "sample_app".to_string(),
        }],
    );
    let second = create_in(&app, "alpha", "nazarick");

    let plan = undo_plan(&app, "a", T0);
    let result = apply_undo(&app.use_cases, &plan).unwrap();
    let after = stored(&app, first);
    assert_eq!(after.slug, "alpha");
    assert_eq!(after.project.as_deref(), Some("sample_app"));
    assert_eq!(
        result.plan.steps[0].reason,
        Some(format!(
            "slug taken by #{second}; project kept: the slug alpha is taken by #{second}"
        ))
    );
}

#[test]
fn a_taken_slug_stays() {
    let app = common::open(common::config());
    let first = create(&app, &Caller::Human, "alpha", "First.", vec![]);
    at(&app, T1);
    update(
        &app,
        &Caller::Human,
        first,
        vec![Operation::SetSlug {
            slug: "gamma".to_string(),
        }],
    );
    at(&app, T2);
    let second = create(&app, &Caller::Human, "alpha", "Second.", vec![]);

    let plan = plan_of(&app, T0, Some(first));
    assert_eq!(
        plan.items[0].notes,
        vec![format!("slug taken by #{second}")]
    );
    let diff = plan.items[0].diff.as_ref().unwrap();
    assert!(diff.item_changed.is_none());

    let result = apply_restore(&app.use_cases, &plan).unwrap();
    assert_eq!(state(&app, first).item.slug, "gamma");
    assert_eq!(state(&app, second).item.slug, "alpha");
    assert_eq!(result.restored, 0);
}

#[test]
fn a_relation_that_was_removed_is_back() {
    let app = common::open(common::config());
    let second = create(&app, &Caller::Human, "second", "Second.", vec![]);
    let first = create(
        &app,
        &Caller::Human,
        "first",
        "First.",
        vec![RelationInput {
            type_: RelationType("see-also".to_string()),
            to: second.to_string(),
        }],
    );
    assert_eq!(state(&app, first).relations.len(), 1);

    // The relation is removed at T1.
    at(&app, T1);
    update(
        &app,
        &Caller::Human,
        first,
        vec![Operation::RemoveRelation {
            type_: RelationType("see-also".to_string()),
            to: second.to_string(),
        }],
    );
    assert!(state(&app, first).relations.is_empty());

    // The state at T0 has the relation, and the restore adds it again.
    assert_eq!(state_at(&app, first, T0).unwrap().relations.len(), 1);
    let plan = plan_of(&app, T0, Some(first));
    assert_eq!(
        plan.items[0].diff.as_ref().unwrap().relations_to_add.len(),
        1
    );
    apply_restore(&app.use_cases, &plan).unwrap();
    assert_eq!(state(&app, first).relations.len(), 1);
    assert_eq!(
        operations(&app, first),
        vec![
            "item_create",
            "block_insert",
            "relation_add",
            "relation_remove",
            "relation_add",
            "restore",
        ]
    );
}

#[test]
fn a_purged_item_is_unavailable() {
    let app = common::open(common::config());
    let id = create(&app, &Caller::Human, "purged", "Text.", vec![]);
    at(&app, T1);
    app.use_cases
        .delete_item(
            &Caller::Human,
            DeleteItemRequest {
                id,
                expected_version: state(&app, id).item.version,
            },
        )
        .unwrap();
    app.use_cases
        .store
        .transaction(|tx| purge::delete_items(tx, &[id]))
        .unwrap();
    assert!(
        app.use_cases
            .store
            .read(|conn| items::get(conn, id))
            .unwrap()
            .is_none()
    );

    let plan = plan_of(&app, T0, Some(id));
    assert_eq!(plan.items.len(), 1);
    assert_eq!(plan.items[0].diff, None);
    assert_eq!(plan.items[0].notes, vec!["unavailable"]);
    // The apply changes nothing.
    let seq = app.use_cases.store.max_seq().unwrap();
    let result = apply_restore(&app.use_cases, &plan).unwrap();
    assert_eq!(result.unavailable, 1);
    assert_eq!(result.restored, 0);
    assert_eq!(app.use_cases.store.max_seq().unwrap(), seq);
}

#[test]
fn restore_twice_shows_no_difference() {
    let app = common::open(common::config());
    let id = create(
        &app,
        &Caller::Human,
        "twice",
        "One.\n\nTwo.\n\nThree.",
        vec![],
    );
    let before = state(&app, id);
    at(&app, T1);
    let one = before.blocks[0].id.clone();
    let three = before.blocks[2].id.clone();
    update(
        &app,
        &Caller::Human,
        id,
        vec![
            Operation::ReplaceBlock {
                block_id: one,
                markdown: "Changed.".to_string(),
            },
            Operation::DeleteBlock { block_id: three },
            Operation::SetTitle {
                title: "Changed".to_string(),
            },
            Operation::SetTags {
                tags: vec!["new".to_string()],
            },
        ],
    );
    let plan = plan_of(&app, T0, Some(id));
    let diff = plan.items[0].diff.as_ref().unwrap();
    assert_eq!(diff.blocks_to_replace.len(), 1);
    assert_eq!(diff.blocks_to_insert.len(), 1);
    assert_eq!(diff.item_changed.as_ref().unwrap().title, "TWICE");
    apply_restore(&app.use_cases, &plan).unwrap();

    // The page is the page of T0, with the old ids and in the old order, and the item has
    // the system fields of T0.
    let after = state(&app, id);
    assert_eq!(ids(&app, id), common::block_ids(&before.blocks));
    assert_eq!(after.item.title, before.item.title);
    assert_eq!(after.item.tags, before.item.tags);
    assert_eq!(after.item.version, before.item.version + 2);

    // `restore --to T --apply`, then `restore --to T` shows no difference.
    let again = plan_of(&app, T0, Some(id));
    let diff = again.items[0].diff.as_ref().unwrap();
    assert!(!diff.has_changes(), "{diff:#?}");
    let result = apply_restore(&app.use_cases, &again).unwrap();
    assert_eq!(result.restored, 0);
    assert_eq!(result.unchanged, 1);
    assert_eq!(state(&app, id).item.version, after.item.version);
}

#[test]
fn a_status_and_the_fields_are_the_usual_entries() {
    let app = common::open(common::config());
    let id = create(&app, &Caller::Human, "status", "Text.", vec![]);
    let statuses = app
        .use_cases
        .current()
        .schema
        .statuses(Kind::Memory)
        .to_vec();
    let target = statuses[statuses.len() - 1].clone();
    at(&app, T1);
    update(
        &app,
        &Caller::Human,
        id,
        vec![
            Operation::SetStatus {
                status: target.clone(),
            },
            Operation::SetFields { fields: Map::new() },
        ],
    );
    assert_eq!(state(&app, id).item.status, target);
    let old_status = state_at(&app, id, T0).unwrap().item.status;
    assert_ne!(old_status, target);

    let plan = plan_of(&app, T0, Some(id));
    let result = apply_restore(&app.use_cases, &plan).unwrap();
    assert_eq!(result.restored, 1);
    assert_eq!(state(&app, id).item.status, old_status);
    let operations = operations(&app, id);
    assert_eq!(
        operations,
        [
            "item_create",
            "block_insert",
            "set_status",
            "set_fields",
            "set_status",
            "restore",
        ]
    );
}

#[test]
fn a_change_of_the_project_is_a_usual_entry_and_the_restore_gives_the_old_project() {
    let app = common::open(common::config());
    let id = create(&app, &Caller::Human, "project", "Text.", vec![]);
    assert_eq!(state(&app, id).item.project, None);
    at(&app, T1);
    update(
        &app,
        &Caller::Human,
        id,
        vec![Operation::SetProject {
            project: "nazarick".to_string(),
        }],
    );
    assert_eq!(state(&app, id).item.project.as_deref(), Some("nazarick"));
    assert_eq!(state_at(&app, id, T0).unwrap().item.project, None);

    let plan = plan_of(&app, T0, Some(id));
    let result = apply_restore(&app.use_cases, &plan).unwrap();

    assert_eq!(result.restored, 1);
    assert_eq!(state(&app, id).item.project, None);
    // The restore of a project is one entry `set_project`, then the entry `restore`.
    assert_eq!(
        operations(&app, id),
        [
            "item_create",
            "block_insert",
            "set_project",
            "set_project",
            "restore"
        ]
    );
}

#[test]
fn undo_of_a_set_project_gives_the_old_project() {
    let app = common::open(common::config());
    let a = agent(&app, "a", "f1", "g1");

    // The human creates the item before T0, then A sets its project at T1.
    at(&app, BEFORE_T0);
    let id = create(&app, &Caller::Human, "undo-project", "Text.", vec![]);
    at(&app, T1);
    update(
        &app,
        &a,
        id,
        vec![Operation::SetProject {
            project: "nazarick".to_string(),
        }],
    );
    let after = state(&app, id);
    assert_eq!(after.item.project.as_deref(), Some("nazarick"));

    // The plan has one step: the reversal of the entry `set_project`.
    let plan = undo_plan(&app, "a", T0);
    let names: Vec<&str> = plan
        .steps
        .iter()
        .map(|step| step.operation.as_str())
        .collect();
    assert_eq!(names, ["set_project"]);
    assert_eq!(plan.steps[0].action, UndoAction::Reverse);
    assert_eq!(plan.steps[0].item_id, Some(id));

    at(&app, T3);
    let result = apply_undo(&app.use_cases, &plan).unwrap();

    assert_eq!(result.reversed, 1);
    assert_eq!(result.skipped, 0);
    let undone = state(&app, id);
    assert_eq!(undone.item.project, None);
    assert_eq!(undone.item.version, after.item.version + 1);
    assert_eq!(undone.item.updated_at, T3);
    assert_eq!(undone.blocks, after.blocks);
}

/// The plan of `undo` for the identity with the name `name` from the time `since`.
fn undo_plan(app: &App, name: &str, since: &str) -> UndoPlan {
    app.use_cases
        .store
        .read(|conn| plan_undo(conn, name, since))
        .unwrap()
}

/// The entries `undo` of the history, the newest first.
fn undo_entries(app: &App) -> Vec<HistoryRow> {
    common::history(app)
        .into_iter()
        .filter(|row| row.operation == "undo")
        .collect()
}

/// The rows of the history before the time `time`, the newest first.
fn history_before(app: &App, time: &str) -> Vec<HistoryRow> {
    common::history(app)
        .into_iter()
        .filter(|row| row.at.as_str() < time)
        .collect()
}

/// The `seq` of the only row of the history `rows` that has the operation `operation`.
fn seq_of(rows: &[HistoryRow], operation: &str) -> i64 {
    let seqs: Vec<i64> = rows
        .iter()
        .filter(|row| row.operation == operation)
        .map(|row| row.seq)
        .collect();
    assert_eq!(seqs.len(), 1, "one entry `{operation}`: {seqs:?}");
    seqs[0]
}

/// The `entity` of a snapshot of the history.
fn entity_of(snapshot: &Option<serde_json::Value>) -> &str {
    snapshot.as_ref().unwrap()["entity"].as_str().unwrap()
}

/// The `state` of a snapshot of the history.
fn state_of(snapshot: &Option<serde_json::Value>) -> &serde_json::Value {
    &snapshot.as_ref().unwrap()["state"]
}

#[test]
fn undo_removes_the_inserted_blocks_and_returns_the_old_text() {
    let app = common::open(common::config());
    let a = agent(&app, "a", "f1", "g1");

    // The human creates the item before T0.
    at(&app, BEFORE_T0);
    let id = create(&app, &Caller::Human, "undo", "One.\n\nTwo.", vec![]);
    let before = state(&app, id);
    let two = before.blocks[1].id.clone();

    // A inserts 3 blocks at T1, then replaces 1 block at T2.
    at(&app, T1);
    update(
        &app,
        &a,
        id,
        vec![Operation::InsertBlocks {
            after: InsertPoint::End,
            markdown: "Three.\n\nFour.\n\nFive.".to_string(),
        }],
    );
    at(&app, T2);
    update(
        &app,
        &a,
        id,
        vec![Operation::ReplaceBlock {
            block_id: two.clone(),
            markdown: "Changed.".to_string(),
        }],
    );
    let after = state(&app, id);
    assert_eq!(after.blocks.len(), 5);
    assert_eq!(after.blocks[1].markdown, "Changed.");
    // The page is longer: the count of its tokens grew.
    assert!(after.item.token_count > before.item.token_count);
    let old_history = history_before(&app, T0);
    assert!(!old_history.is_empty());

    // The plan has one step for each entry of A, the newest first. It changes nothing.
    let bytes = common::database_bytes(&app);
    let seq = app.use_cases.store.max_seq().unwrap();
    let plan = undo_plan(&app, "a", T0);
    assert_eq!(plan.identity, "a");
    assert_eq!(plan.since, T0);
    assert!(!plan.applied);
    let step_operations: Vec<&str> = plan
        .steps
        .iter()
        .map(|step| step.operation.as_str())
        .collect();
    assert_eq!(
        step_operations,
        [
            "block_replace",
            "block_insert",
            "block_insert",
            "block_insert"
        ]
    );
    for step in &plan.steps {
        assert_eq!(step.action, UndoAction::Reverse);
        assert_eq!(step.entity, "block");
        assert_eq!(step.item_id, Some(id));
        assert_eq!(step.reason, None);
    }
    assert_eq!(plan.steps[0].block_id, Some(two.clone()));
    assert_eq!(plan.steps[0].at, T2);
    assert_eq!(plan.steps[3].at, T1);
    assert!(plan.steps[0].seq > plan.steps[3].seq);
    assert_eq!(common::database_bytes(&app), bytes);
    assert_eq!(app.use_cases.store.max_seq().unwrap(), seq);

    // `--apply`: the 3 blocks are gone, and the replaced block has its old text.
    at(&app, T3);
    let result = apply_undo(&app.use_cases, &plan).unwrap();
    assert_eq!(result.reversed, 4);
    assert_eq!(result.skipped, 0);
    assert!(result.plan.applied);
    assert_eq!(result.plan.steps, plan.steps);
    let undone = state(&app, id);
    assert_eq!(ids(&app, id), common::block_ids(&before.blocks));
    assert_eq!(undone.blocks[1].markdown, "Two.");
    assert_eq!(undone.blocks[1].gate, None);
    // The page is the page of the start: the count of its tokens is the count of the start.
    assert_eq!(undone.item.token_count, before.item.token_count);
    let positions: Vec<i64> = undone.blocks.iter().map(|block| block.position).collect();
    assert_eq!(positions, [0, 1]);
    assert_eq!(undone.item.version, after.item.version + 1);
    assert_eq!(undone.item.updated_at, T3);

    // Each reversal is one entry `undo` by the human identity, with `ref_seq`, and with the
    // state of the block before and after the reversal. The 3 inserts are in one
    // transaction, thus their entries `undo` have the same `ref_seq`.
    let undos = undo_entries(&app);
    assert_eq!(undos.len(), plan.steps.len());
    for step in &plan.steps {
        let of_seq = plan
            .steps
            .iter()
            .filter(|other| other.seq == step.seq)
            .count();
        let entries: Vec<&HistoryRow> = undos
            .iter()
            .filter(|row| row.ref_seq == Some(step.seq))
            .collect();
        assert_eq!(entries.len(), of_seq);
        let mut block_ids: Vec<Option<BlockId>> =
            entries.iter().map(|row| row.block_id.clone()).collect();
        let mut expected: Vec<Option<BlockId>> = plan
            .steps
            .iter()
            .filter(|other| other.seq == step.seq)
            .map(|other| other.block_id.clone())
            .collect();
        // The history is the newest first.
        block_ids.sort();
        expected.sort();
        assert_eq!(block_ids, expected);
        for entry in &entries {
            assert_eq!(entry.item_id, Some(id));
            assert_eq!(entry.identity.id, 1);
            assert_eq!(entity_of(&entry.before), "block");
        }
    }
    let of_replace = undos
        .iter()
        .find(|row| row.ref_seq == Some(plan.steps[0].seq))
        .unwrap();
    assert_eq!(state_of(&of_replace.before)["markdown"], "Changed.");
    assert_eq!(state_of(&of_replace.before)["gate"], "g1");
    assert_eq!(state_of(&of_replace.after)["markdown"], "Two.");
    for entry in undos
        .iter()
        .filter(|row| row.ref_seq == Some(plan.steps[3].seq))
    {
        assert!(entry.before.is_some());
        assert_eq!(entry.after, None);
    }

    // The history before T0 is the same, and the entries of A stay. Each reversal is one
    // entry `undo`: the undo writes no entry `block_delete`.
    assert_eq!(history_before(&app, T0), old_history);
    let operations = operations(&app, id);
    let count = |name: &str| operations.iter().filter(|op| op == &name).count();
    assert_eq!(count("block_insert"), 5);
    assert_eq!(count("block_replace"), 1);
    assert_eq!(count("block_delete"), 0);
    assert_eq!(count("undo"), 4);
    assert_eq!(operations.last().map(String::as_str), Some("undo"));
}

#[test]
fn undo_of_a_delete_gives_the_block_back_with_its_old_id() {
    let app = common::open(common::config());
    let a = agent(&app, "a", "f1", "g1");
    let id = create(
        &app,
        &Caller::Human,
        "deleted-block",
        "One.\n\nTwo.\n\nThree.",
        vec![],
    );
    let before = state(&app, id);
    let two = before.blocks[1].id.clone();

    // A deletes the second block at T1.
    at(&app, T1);
    update(
        &app,
        &a,
        id,
        vec![Operation::DeleteBlock {
            block_id: two.clone(),
        }],
    );
    assert_eq!(state(&app, id).blocks.len(), 2);

    // The undo gives the block back with its old id.
    let plan = undo_plan(&app, "a", T0);
    assert_eq!(plan.steps.len(), 1);
    assert_eq!(plan.steps[0].operation, "block_delete");
    assert_eq!(plan.steps[0].block_id, Some(two.clone()));
    at(&app, T2);
    let result = apply_undo(&app.use_cases, &plan).unwrap();
    assert_eq!((result.reversed, result.skipped), (1, 0));
    let back = state(&app, id);
    assert_eq!(ids(&app, id), common::block_ids(&before.blocks));
    assert_eq!(back.blocks[1].markdown, "Two.");
    let positions: Vec<i64> = back.blocks.iter().map(|block| block.position).collect();
    assert_eq!(positions, [0, 1, 2]);
    let undos = undo_entries(&app);
    assert_eq!(undos.len(), 1);
    assert_eq!(undos[0].ref_seq, Some(plan.steps[0].seq));
    assert_eq!(undos[0].before, None);
    assert_eq!(state_of(&undos[0].after)["id"], two.0);

    // A deletes the block again at T2, and another item gets a block with that id.
    update(
        &app,
        &a,
        id,
        vec![Operation::DeleteBlock {
            block_id: two.clone(),
        }],
    );
    let other = create(&app, &Caller::Human, "other", "Other.", vec![]);
    app.use_cases
        .store
        .write(1, |tx, _| {
            blocks::insert(
                tx,
                blocks::NewBlock {
                    id: two.clone(),
                    item_id: other,
                    position: 1,
                    kind: nazarick_core::model::BlockKind::Paragraph,
                    gap_before: nazarick_core::model::Gap::Newline,
                    markdown: "Taken.".to_string(),
                    gate_id: None,
                    origin: Origin::Human,
                    now: T2.to_string(),
                },
            )
        })
        .unwrap();

    // The undo gives the block back with a new id, and the plan has the note.
    let plan = undo_plan(&app, "a", T2);
    assert_eq!(plan.steps.len(), 1);
    at(&app, T3);
    let result = apply_undo(&app.use_cases, &plan).unwrap();
    assert_eq!((result.reversed, result.skipped), (1, 0));
    let back = state(&app, id);
    assert_eq!(back.blocks.len(), 3);
    assert_ne!(back.blocks[1].id, two);
    assert_eq!(back.blocks[1].markdown, "Two.");
    let note = format!("block {two} has the new id {}", back.blocks[1].id);
    assert_eq!(result.plan.steps[0].reason.as_deref(), Some(note.as_str()));
    // The block of the other item is the same.
    assert_eq!(ids(&app, other)[1], two);
    assert_eq!(common::blocks_of(&app, other)[1].markdown, "Taken.");
}

#[test]
fn undo_skips_a_block_that_another_identity_changed_later() {
    let app = common::open(common::config());
    let a = agent(&app, "a", "f1", "g1");
    let b = agent(&app, "b", "f2", "g2");
    let id = create(&app, &Caller::Human, "skip", "One.\n\nTwo.", vec![]);
    let two = state(&app, id).blocks[1].id.clone();

    // A changes the block two times, then B changes the same block.
    at(&app, T1);
    update(
        &app,
        &a,
        id,
        vec![Operation::ReplaceBlock {
            block_id: two.clone(),
            markdown: "By A, first.".to_string(),
        }],
    );
    at(&app, T1_BIS);
    update(
        &app,
        &a,
        id,
        vec![Operation::ReplaceBlock {
            block_id: two.clone(),
            markdown: "By A, second.".to_string(),
        }],
    );
    at(&app, T2);
    update(
        &app,
        &b,
        id,
        vec![Operation::ReplaceBlock {
            block_id: two.clone(),
            markdown: "By B.".to_string(),
        }],
    );

    // The step of A is `Skip` with the reason. The older entry of the same block is `Skip`
    // too. The plan changes nothing.
    let seq = app.use_cases.store.max_seq().unwrap();
    let plan = undo_plan(&app, "a", T0);
    assert_eq!(plan.steps.len(), 2);
    assert_eq!(plan.steps[0].operation, "block_replace");
    assert_eq!(plan.steps[0].action, UndoAction::Skip);
    assert_eq!(plan.steps[0].reason.as_deref(), Some("changed later by b"));
    assert_eq!(plan.steps[1].action, UndoAction::Skip);
    let reason = plan.steps[1].reason.clone().unwrap();
    assert!(reason.contains("skipped"), "{reason}");
    assert_eq!(app.use_cases.store.max_seq().unwrap(), seq);

    // The apply changes nothing: the block has the text of B. (`replace_block` keeps the
    // gate of the block over the gate of the caller.)
    at(&app, T3);
    let result = apply_undo(&app.use_cases, &plan).unwrap();
    assert_eq!((result.reversed, result.skipped), (0, 2));
    assert!(result.plan.applied);
    assert_eq!(result.plan.steps, plan.steps);
    assert_eq!(app.use_cases.store.max_seq().unwrap(), seq);
    assert_eq!(state(&app, id).blocks[1].markdown, "By B.");
    assert_eq!(state(&app, id).blocks[1].gate.as_deref(), Some("g1"));
    assert!(undo_entries(&app).is_empty());
}

#[test]
fn undo_of_a_gate_release_gives_the_gate_to_the_blocks_again() {
    let app = common::open(common::config());
    let a = agent(&app, "a", "f1", "g1");

    // A creates an item before T0: its blocks have the gate `g1`.
    at(&app, BEFORE_T0);
    let id = create(&app, &a, "gated", "Gated text.", vec![]);
    assert_eq!(state(&app, id).blocks[0].gate.as_deref(), Some("g1"));

    // A releases the gate at T1: the gate is `released`, and its blocks lose it.
    at(&app, T1);
    app.use_cases.release_gate(&a, &["g1".to_string()]).unwrap();
    assert_eq!(state(&app, id).blocks[0].gate, None);
    let released_version = state(&app, id).item.version;

    // The plan has one step for the entry of the gate.
    let plan = undo_plan(&app, "a", T0);
    assert_eq!(plan.steps.len(), 1);
    let step = &plan.steps[0];
    assert_eq!(step.operation, "gate_release");
    assert_eq!(step.entity, "gate");
    assert_eq!(step.action, UndoAction::Reverse);
    assert_eq!(step.reason, None);
    assert_eq!(step.item_id, None);
    assert_eq!(step.block_id, None);

    // After the undo, the blocks have the gate again, and the gate is `open`.
    at(&app, T2);
    let result = apply_undo(&app.use_cases, &plan).unwrap();
    assert_eq!((result.reversed, result.skipped), (1, 0));
    let gate = app
        .use_cases
        .store
        .read(|conn| gates::get_by_label(conn, "g1"))
        .unwrap()
        .unwrap();
    assert_eq!(gate.state, GateState::Open);
    assert_eq!(gate.closed_at, None);
    assert_eq!(state(&app, id).blocks[0].gate.as_deref(), Some("g1"));
    assert_eq!(state(&app, id).item.version, released_version + 1);
    let undos = undo_entries(&app);
    assert_eq!(undos.len(), 1);
    assert_eq!(undos[0].ref_seq, Some(step.seq));
    assert_eq!(undos[0].item_id, None);
    assert_eq!(entity_of(&undos[0].before), "gate");
    assert_eq!(state_of(&undos[0].before)["state"], "released");
    assert_eq!(state_of(&undos[0].after)["state"], "open");
}

#[test]
fn undo_of_an_unknown_identity_is_not_found() {
    let app = common::open(common::config());
    let error = app
        .use_cases
        .store
        .read(|conn| plan_undo(conn, "nobody", T0))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
}

#[test]
fn undo_has_one_step_for_an_entry_of_restore() {
    // Observation: `apply_restore` always writes as the human identity. Thus a plan of
    // `undo` contains an entry `restore` only when the identity of the undo is the human.
    let app = common::open(common::config());
    at(&app, BEFORE_T0);
    let id = create(
        &app,
        &Caller::Human,
        "restore-undo",
        "One.\n\nTwo.\n\nThree.",
        vec![],
    );
    let before = state(&app, id);

    // The human deletes a block at T1, then restores the item at T2.
    at(&app, T1);
    let two = before.blocks[1].id.clone();
    update(
        &app,
        &Caller::Human,
        id,
        vec![Operation::DeleteBlock {
            block_id: two.clone(),
        }],
    );
    at(&app, T2);
    apply_restore(&app.use_cases, &plan_of(&app, T0, Some(id))).unwrap();
    assert_eq!(ids(&app, id), common::block_ids(&before.blocks));
    let rows: Vec<HistoryRow> = common::history(&app)
        .into_iter()
        .filter(|row| row.item_id == Some(id))
        .collect();
    let delete_seq = seq_of(&rows, "block_delete");
    let restore_seq = seq_of(&rows, "restore");

    // An agent has no step: the entry `restore` is by the human identity (`ada`).
    agent(&app, "a", "f1", "g1");
    assert!(undo_plan(&app, "a", T0).steps.is_empty());

    // The plan of the human has one step for the entry `restore`, then the steps of the
    // entries of the delete.
    let plan = undo_plan(&app, "ada", T1);
    assert_eq!(plan.identity, "ada");
    let entities: Vec<&str> = plan.steps.iter().map(|step| step.entity.as_str()).collect();
    let operations: Vec<&str> = plan
        .steps
        .iter()
        .map(|step| step.operation.as_str())
        .collect();
    assert_eq!(entities, ["restore", "block", "block"]);
    assert_eq!(operations, ["restore", "block_insert", "block_delete"]);
    assert!(
        plan.steps
            .iter()
            .all(|step| step.action == UndoAction::Reverse)
    );
    assert!(plan.steps.iter().all(|step| step.item_id == Some(id)));
    assert_eq!(plan.steps[0].seq, restore_seq);
    assert_eq!(plan.steps[1].seq, restore_seq);
    assert_eq!(plan.steps[2].seq, delete_seq);

    // The apply reverses the restore, then the delete of the human: the block is back with
    // its old id. The entry of the restore that the step of the restore reverses is not
    // reversed two times.
    at(&app, T3);
    let result = apply_undo(&app.use_cases, &plan).unwrap();
    assert_eq!((result.reversed, result.skipped), (2, 1));
    assert_eq!(result.plan.steps[0].action, UndoAction::Reverse);
    assert_eq!(result.plan.steps[1].action, UndoAction::Skip);
    let reason = result.plan.steps[1].reason.clone().unwrap();
    assert!(
        reason.contains(&format!("restore entry of the transaction {restore_seq}")),
        "{reason}"
    );
    assert_eq!(result.plan.steps[2].action, UndoAction::Reverse);
    let after = state(&app, id);
    assert_eq!(ids(&app, id), common::block_ids(&before.blocks));
    assert_eq!(after.blocks[1].markdown, "Two.");
    let undos = undo_entries(&app);
    assert_eq!(undos.len(), 2);
    let of_restore: Vec<&HistoryRow> = undos
        .iter()
        .filter(|row| row.ref_seq == Some(restore_seq))
        .collect();
    assert_eq!(of_restore.len(), 1);
    // The entry `undo` of the restore has the list of the changes of the undo.
    assert_eq!(entity_of(&of_restore[0].before), "restore");
    let changes = state_of(&of_restore[0].before)["changes"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0]["operation"], "block_delete");
    assert_eq!(changes[0]["block_id"], two.0);
    assert_eq!(entity_of(&of_restore[0].after), "restore");
    let of_delete: Vec<&HistoryRow> = undos
        .iter()
        .filter(|row| row.ref_seq == Some(delete_seq))
        .collect();
    assert_eq!(of_delete.len(), 1);
    assert_eq!(of_delete[0].before, None);
    assert_eq!(state_of(&of_delete[0].after)["id"], two.0);
}
