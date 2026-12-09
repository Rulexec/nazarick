//! The step 8d of phase 8: the admin use cases `restore`, `undo`, `snapshot`, `snapshots` and
//! `purge`; and the gaps of `undo` in the tests: a rename of a gate, a relation, the entries
//! of an item, and the note of a step of a gate.

mod common;

use std::path::Path;

use common::{App, T0};
use nazarick_app::caller::Caller;
use nazarick_app::dto::{
    CreateItemRequest, DeleteItemRequest, Operation, PurgeInput, RestoreInput, UndoInput,
    UpdateItemRequest,
};
use nazarick_app::recovery::{ItemState, UndoAction, UndoPlan, apply_undo, plan_undo, read_state};
use nazarick_app::use_cases::auth::authenticate;
use nazarick_core::error::ErrorCode;
use nazarick_core::model::{ItemId, Kind, RelationType, Status};
use nazarick_store::repo::gates;
use nazarick_store::repo::items;

/// A time before [`T0`], for the writes that no plan of `undo` with `--since T0` takes.
const BEFORE_T0: &str = "2026-11-26T09:00:00.000Z";

const T1: &str = "2026-11-26T11:00:00.000Z";
const T2: &str = "2026-11-26T12:00:00.000Z";
const T3: &str = "2026-11-26T13:00:00.000Z";

/// An agent with a gate: its identity is in the database, and the gate exists.
fn agent(app: &App, name: &str, branch: &str, gate: &str) -> Caller {
    let ask = common::with_gate(common::identity_request(name, "ws-naz", branch), gate);
    let response = app.use_cases.identity(ask).unwrap();
    authenticate(&app.use_cases, &response.token).unwrap()
}

/// Creates an item of the kind `memory` with the Markdown `markdown`, as `caller`.
fn create(app: &App, caller: &Caller, slug: &str, markdown: &str) -> ItemId {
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
                relations: None,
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

/// The plan of `undo` for the identity with the name `name` from the time `since`.
fn undo_plan(app: &App, name: &str, since: &str) -> UndoPlan {
    app.use_cases
        .store
        .read(|conn| plan_undo(conn, name, since))
        .unwrap()
}

/// Puts the clock at the time `time`.
fn at(app: &App, time: &str) {
    app.clock.set(time);
}

/// The config of the tests with an absolute data directory under `home`: the snapshots have
/// a manager.
fn config_with_data(home: &Path) -> nazarick_core::config::Config {
    let projects = common::config().projects;
    nazarick_core::config::Config {
        projects,
        ..nazarick_core::config::Config::default().with_data_dir(home.join("data"))
    }
}

/// An app whose config has a directory for the snapshots.
fn open_with_snapshots(home: &Path) -> App {
    common::open(config_with_data(home))
}

/// The request of `restore` to the time `to`.
fn restore_to(to: &str) -> RestoreInput {
    RestoreInput {
        to: Some(to.to_string()),
        item: None,
        snapshot: None,
        apply: false,
    }
}

/// The request of `undo` for the identity `name` from [`T0`].
fn undo_of(name: &str) -> UndoInput {
    UndoInput {
        identity: name.to_string(),
        since: T0.to_string(),
        apply: false,
    }
}

/// A status of the kind `memory` that is not `current`.
fn other_status(current: &str) -> Status {
    nazarick_core::schema::builtin_statuses(Kind::Memory)
        .into_iter()
        .find(|status| status.as_str() != current)
        .expect("a second status")
}

#[test]
fn the_use_case_restore_gives_the_plan_or_applies_it() {
    let home = tempfile::tempdir().unwrap();
    let app = open_with_snapshots(home.path());
    let a = agent(&app, "a", "f1", "g1");
    at(&app, BEFORE_T0);
    let id = create(&app, &a, "use-case", "One.\n\nTwo.");
    at(&app, T1);
    update(
        &app,
        &a,
        id,
        vec![Operation::SetTitle {
            title: "Changed".to_string(),
        }],
    );

    // Without `apply`: the plan, with `applied` false and no counts. Nothing changes.
    let plan = app.use_cases.restore(restore_to(BEFORE_T0)).unwrap();
    assert!(!plan.applied);
    assert!(plan.result.is_none());
    assert_eq!(plan.to, BEFORE_T0);
    assert_eq!(plan.items.len(), 1);
    assert_eq!(plan.items[0].item_id, id);
    assert_eq!(state(&app, id).item.title, "Changed");

    // With `item`: one item. With `apply`: the counts, and the item is back.
    let request = RestoreInput {
        item: Some(id),
        apply: true,
        ..restore_to(BEFORE_T0)
    };
    let applied = app.use_cases.restore(request).unwrap();
    assert!(applied.applied);
    assert_eq!(applied.items.len(), 1);
    let counts = applied.result.as_ref().unwrap();
    assert_eq!(
        (counts.restored, counts.unchanged, counts.unavailable),
        (1, 0, 0)
    );
    assert_eq!(state(&app, id).item.title, "USE-CASE");

    // Neither `to` nor `snapshot`, and both: `invalid_argument`.
    for (to, snapshot) in [(None, None), (Some(BEFORE_T0), Some("/tmp/s.db"))] {
        let request = RestoreInput {
            to: to.map(str::to_string),
            item: None,
            snapshot: snapshot.map(str::to_string),
            apply: false,
        };
        let error = app.use_cases.restore(request).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
    }

    // `snapshot`: `conflict`, with the instruction to stop the daemon.
    let request = RestoreInput {
        to: None,
        item: None,
        snapshot: Some("/tmp/s.db".to_string()),
        apply: false,
    };
    let error = app.use_cases.restore(request).unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(
        error.message,
        "restore --snapshot needs the daemon to be stopped: run it with the CLI"
    );
}

#[test]
fn the_use_case_undo_gives_the_plan_or_applies_it() {
    let home = tempfile::tempdir().unwrap();
    let app = open_with_snapshots(home.path());
    let a = agent(&app, "a", "f1", "g1");
    at(&app, BEFORE_T0);
    let id = create(&app, &Caller::Human, "use-undo", "One.\n\nTwo.");
    at(&app, T1);
    update(
        &app,
        &a,
        id,
        vec![Operation::SetTitle {
            title: "Changed".to_string(),
        }],
    );

    // The plan: `applied` false, no counts, nothing changes.
    let plan = app.use_cases.undo(undo_of("a")).unwrap();
    assert_eq!(plan.identity, "a");
    assert_eq!(plan.since, T0);
    assert!(!plan.applied);
    assert!(plan.result.is_none());
    assert_eq!(plan.steps.len(), 1);
    assert_eq!(state(&app, id).item.title, "Changed");

    // The apply: the counts, and the old title.
    at(&app, T2);
    let applied = app
        .use_cases
        .undo(UndoInput {
            apply: true,
            ..undo_of("a")
        })
        .unwrap();
    assert!(applied.applied);
    let counts = applied.result.as_ref().unwrap();
    assert_eq!((counts.reversed, counts.skipped), (1, 0));
    assert_eq!(state(&app, id).item.title, "USE-UNDO");

    // An unknown identity gives `not_found`.
    assert_eq!(
        app.use_cases.undo(undo_of("nobody")).unwrap_err().code,
        ErrorCode::NotFound
    );
}

#[test]
fn the_use_case_snapshot_is_in_the_list_newest_first_with_the_reason_manual() {
    let home = tempfile::tempdir().unwrap();
    let app = open_with_snapshots(home.path());

    // Before any snapshot, the list is empty.
    assert!(app.use_cases.snapshots().unwrap().is_empty());

    // The first snapshot: the reason `manual`, and a file that exists.
    let first = app.use_cases.snapshot().unwrap();
    assert_eq!(first.reason, "manual");
    assert!(first.path.is_file(), "{}", first.path.display());
    assert!(first.size > 0);
    assert!(!first.at.is_empty());
    assert_eq!(app.use_cases.snapshots().unwrap(), vec![first.clone()]);

    // A second snapshot right after the first is the first of the list: two snapshots in
    // one second have different names, and the one with the higher counter is the newer.
    let second = app.use_cases.snapshot().unwrap();
    assert_ne!(second.path, first.path);
    let list = app.use_cases.snapshots().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0], second);
    assert_eq!(list[1], first);
    assert!(
        list[0].at >= list[1].at,
        "{} and {}",
        list[0].at,
        list[1].at
    );
    assert!(list.iter().all(|snapshot| snapshot.reason == "manual"));

    // A config without a directory for the snapshots gives `invalid_argument`.
    let plain = common::open(common::config());
    for error in [
        plain.use_cases.snapshot().unwrap_err(),
        plain.use_cases.snapshots().unwrap_err(),
    ] {
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(
            error.message.contains("no directory for the snapshots"),
            "{}",
            error.message
        );
    }
}

#[test]
fn the_use_case_purge_without_apply_changes_nothing_and_with_apply_the_items_are_gone() {
    let home = tempfile::tempdir().unwrap();
    let app = open_with_snapshots(home.path());
    at(&app, BEFORE_T0);
    let gone = create(&app, &Caller::Human, "gone", "To purge.");
    let stays = create(&app, &Caller::Human, "stays", "It stays.");
    at(&app, T1);
    app.use_cases
        .delete_item(
            &Caller::Human,
            DeleteItemRequest {
                id: gone,
                expected_version: state(&app, gone).item.version,
            },
        )
        .unwrap();
    let snapshots_before = app.use_cases.snapshots().unwrap().len();

    // Without `apply`: the counts of the plan, no snapshot, and the item is still there
    // (deleted).
    let plan = app.use_cases.purge(PurgeInput { apply: false }).unwrap();
    assert!(!plan.applied);
    assert!(plan.result.is_none());
    assert_eq!(plan.items.len(), 1);
    assert_eq!(plan.items[0].id, gone);
    assert_eq!(plan.blocks, 1);
    assert!(plan.history_rows > 0);
    assert!(
        app.use_cases
            .store
            .read(|conn| items::get(conn, gone))
            .unwrap()
            .expect("the item is still there")
            .deleted_at
            .is_some()
    );
    assert_eq!(app.use_cases.snapshots().unwrap().len(), snapshots_before);

    // With `apply`: the item is gone with its blocks and its history rows, the other item
    // stays, and a snapshot with the reason `manual` exists.
    at(&app, T2);
    let applied = app.use_cases.purge(PurgeInput { apply: true }).unwrap();
    assert!(applied.applied);
    let counts = applied.result.as_ref().unwrap();
    assert_eq!(counts.purged, 1);
    assert_eq!(counts.snapshot.as_ref().unwrap().reason, "manual");
    assert!(
        app.use_cases
            .store
            .read(|conn| items::get(conn, gone))
            .unwrap()
            .is_none()
    );
    assert!(common::blocks_of(&app, gone).is_empty());
    assert_eq!(state(&app, stays).blocks.len(), 1);
    let history_rows: Vec<_> = common::history(&app)
        .into_iter()
        .filter(|row| row.item_id == Some(gone))
        .collect();
    assert!(history_rows.is_empty());
    let snapshots = app.use_cases.snapshots().unwrap();
    assert_eq!(snapshots.len(), snapshots_before + 1);
    assert_eq!(snapshots[0].reason, "manual");

    // A plan with no item: the apply makes no snapshot.
    let empty = app.use_cases.purge(PurgeInput { apply: true }).unwrap();
    assert!(empty.applied);
    let counts = empty.result.as_ref().unwrap();
    assert_eq!(counts.purged, 0);
    assert!(counts.snapshot.is_none());
    assert_eq!(
        app.use_cases.snapshots().unwrap().len(),
        snapshots_before + 1
    );
}

#[test]
fn undo_of_a_gate_rename_gives_the_old_gate_to_the_blocks_again() {
    let app = common::open(common::config());
    let a = agent(&app, "a", "f1", "g1");

    // A creates an item before T0: its blocks have the gate `g1`.
    at(&app, BEFORE_T0);
    let id = create(&app, &a, "renamed", "One.\n\nTwo.");
    assert_eq!(state(&app, id).blocks[0].gate.as_deref(), Some("g1"));

    // A renames the gate at T1: the blocks have the gate `g2`.
    at(&app, T1);
    app.use_cases.rename_gate(&a, "g1", "g2").unwrap();
    let gates_now: Vec<_> = state(&app, id)
        .blocks
        .iter()
        .map(|block| block.gate.clone())
        .collect();
    assert_eq!(
        gates_now,
        vec![Some("g2".to_string()), Some("g2".to_string())]
    );

    // The plan has one step for the entry of the gate.
    let plan = undo_plan(&app, "a", T0);
    assert_eq!(plan.steps.len(), 1, "{plan:?}");
    assert_eq!(plan.steps[0].operation, "gate_rename");
    assert_eq!(plan.steps[0].entity, "gate");
    assert_eq!(plan.steps[0].action, UndoAction::Reverse);

    // After the undo, the blocks have the gate `g1` again.
    at(&app, T2);
    let result = apply_undo(&app.use_cases, &plan).unwrap();
    assert_eq!((result.reversed, result.skipped), (1, 0));
    let gates_after: Vec<_> = state(&app, id)
        .blocks
        .iter()
        .map(|block| block.gate.clone())
        .collect();
    assert_eq!(
        gates_after,
        vec![Some("g1".to_string()), Some("g1".to_string())]
    );
    let gate = app
        .use_cases
        .store
        .read(|conn| gates::get_by_label(conn, "g1"))
        .unwrap()
        .expect("the gate `g1` is back");
    assert_eq!(gate.state, nazarick_core::model::GateState::Open);
}

#[test]
fn undo_of_a_relation_removes_it_again() {
    let app = common::open(common::config());
    let a = agent(&app, "a", "f1", "g1");

    // The human creates two items before T0.
    at(&app, BEFORE_T0);
    let one = create(&app, &Caller::Human, "one", "One.");
    let two = create(&app, &Caller::Human, "two", "Two.");
    assert!(state(&app, one).relations.is_empty());

    // A adds a relation from `one` to `two` at T1.
    at(&app, T1);
    update(
        &app,
        &a,
        one,
        vec![Operation::AddRelation {
            type_: RelationType("see-also".to_string()),
            to: two.to_string(),
        }],
    );
    let relations = state(&app, one).relations.clone();
    assert_eq!(relations.len(), 1);
    assert_eq!(relations[0].to, two);

    // The plan has one step for the entry of the relation; the apply removes it.
    let plan = undo_plan(&app, "a", T0);
    assert_eq!(plan.steps.len(), 1, "{plan:?}");
    assert_eq!(plan.steps[0].entity, "relation");
    assert_eq!(plan.steps[0].action, UndoAction::Reverse);
    at(&app, T2);
    let result = apply_undo(&app.use_cases, &plan).unwrap();
    assert_eq!((result.reversed, result.skipped), (1, 0));
    assert!(state(&app, one).relations.is_empty());
}

#[test]
fn undo_of_set_title_and_set_status_gives_the_old_values() {
    let app = common::open(common::config());
    let a = agent(&app, "a", "f1", "g1");

    // The human creates the item before T0.
    at(&app, BEFORE_T0);
    let id = create(&app, &Caller::Human, "fields", "One.");
    let before = state(&app, id).item.clone();
    let new_status = other_status(before.status.as_str());

    // A changes the title at T1 and the status at T2.
    at(&app, T1);
    update(
        &app,
        &a,
        id,
        vec![Operation::SetTitle {
            title: "Changed".to_string(),
        }],
    );
    at(&app, T2);
    update(
        &app,
        &a,
        id,
        vec![Operation::SetStatus {
            status: new_status.clone(),
        }],
    );
    let changed = state(&app, id).item.clone();
    assert_eq!(changed.title, "Changed");
    assert_eq!(changed.status, new_status);

    // The plan has the two entries of the item; the apply gives the old title and the old
    // status.
    let plan = undo_plan(&app, "a", T0);
    assert!(plan.steps.len() >= 2, "{plan:?}");
    assert!(
        plan.steps
            .iter()
            .all(|step| step.entity == "item" && step.action == UndoAction::Reverse),
        "{plan:?}"
    );
    at(&app, T3);
    let result = apply_undo(&app.use_cases, &plan).unwrap();
    assert_eq!(result.skipped, 0);
    let after = state(&app, id).item.clone();
    assert_eq!(after.title, before.title);
    assert_eq!(after.status, before.status);
}

#[test]
fn undo_of_a_gate_step_has_a_note_for_a_block_that_another_identity_changed() {
    let app = common::open(common::config());
    let a = agent(&app, "a", "f1", "g1");
    let b = agent(&app, "b", "f2", "g2");

    // A creates an item with two gated blocks before T0.
    at(&app, BEFORE_T0);
    let id = create(&app, &a, "note", "One.\n\nTwo.");
    let one = state(&app, id).blocks[0].id.clone();

    // A releases the gate at T1, then B changes the first block at T2.
    at(&app, T1);
    app.use_cases.release_gate(&a, &["g1".to_string()]).unwrap();
    at(&app, T2);
    update(
        &app,
        &b,
        id,
        vec![Operation::ReplaceBlock {
            block_id: one.clone(),
            markdown: "By B.".to_string(),
        }],
    );

    // The step of the gate is `Reverse` with a note.
    let plan = undo_plan(&app, "a", T0);
    assert_eq!(plan.steps.len(), 1, "{plan:?}");
    let step = &plan.steps[0];
    assert_eq!(step.operation, "gate_release");
    assert_eq!(step.action, UndoAction::Reverse);
    let reason = step.reason.clone().expect("the step has a note");
    assert!(!reason.is_empty());

    // After the undo, the gate is open: the block of B does not get the gate `g1` again
    // (it has the gate of B), and the other block has it.
    at(&app, T3);
    let result = apply_undo(&app.use_cases, &plan).unwrap();
    assert_eq!((result.reversed, result.skipped), (1, 0));
    let blocks = state(&app, id).blocks;
    assert_eq!(blocks[0].markdown, "By B.");
    assert_ne!(blocks[0].gate.as_deref(), Some("g1"), "the note: {reason}");
    assert_eq!(blocks[1].gate.as_deref(), Some("g1"));
}
