//! The repository of the gates: the table `gates`.

mod common;

use common::{NOW, insert_block, insert_identity, insert_item, insert_with, read, rows, write};
use nazarick_core::error::ErrorCode;
use nazarick_core::model::GateState::*;
use nazarick_core::model::{BlockId, BlockKind, GateState, ItemId};
use nazarick_store::error_map::SqlResultExt;
use nazarick_store::repo::blocks;
use nazarick_store::repo::gates::{self, GateRow};
use nazarick_store::repo::identities;
use nazarick_store::store::Store;
use rusqlite::params;

/// A time before [`NOW`].
const EARLIEST: &str = "2026-11-26T09:00:00.000Z";

/// A time after [`EARLIEST`] and before [`NOW`].
const MIDDLE: &str = "2026-11-26T09:30:00.000Z";

/// A time after [`NOW`].
const LATEST: &str = "2026-11-26T11:00:00.000Z";

/// Inserts a gate in one write.
fn insert(store: &Store, label: &str, state: GateState) -> gates::Gate {
    write(store, |tx| gates::insert(tx, label, state, NOW))
}

/// The gates of the list that have the state `state` (each gate when `state` is `None`)
/// and that an identity of the branch `branch` picked.
fn list(store: &Store, state: Option<GateState>, branch: Option<&str>) -> Vec<GateRow> {
    read(store, |conn| gates::list(conn, state, branch))
}

/// The labels of the gates of a list.
fn labels(gates: &[GateRow]) -> Vec<&str> {
    gates.iter().map(|row| row.gate.label.as_str()).collect()
}

/// The ids and the names of the identities of a row.
fn identities(row: &GateRow) -> Vec<(i64, &str)> {
    row.identities
        .iter()
        .map(|identity| (identity.id, identity.name.as_str()))
        .collect()
}

/// Puts the times `created_at` and `updated_at` on the block `id`.
fn set_times(store: &Store, id: &BlockId, created_at: &str, updated_at: &str) {
    write(store, |tx| {
        tx.execute(
            "UPDATE blocks SET created_at = ?1, updated_at = ?2 WHERE id = ?3",
            params![created_at, updated_at, id.0],
        )
        .internal()
    });
}

#[test]
fn insert_sets_the_state_and_the_time_of_close_and_a_label_is_unique() {
    let db = common::open();
    let store = &db.store;

    let open = insert(store, "gate-a", Open);
    assert_eq!(open.id, 1);
    assert_eq!(open.label, "gate-a");
    assert_eq!(open.state, Open);
    assert_eq!(open.created_at.len(), 24, "{}", open.created_at);
    assert_eq!(open.closed_at, None);

    // A gate that is not open has the time of its creation as its time of close.
    for state in [Released, Discarded, Merged] {
        let gate = insert(store, &format!("gate-{state:?}"), state);
        assert_eq!(gate.state, state);
        assert_eq!(gate.closed_at, Some(gate.created_at.clone()));
    }

    // A label is unique: the second gate with the label is an error, and it adds no row.
    let error = store
        .write(1, |tx, _| gates::insert(tx, "gate-a", Discarded, NOW))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Internal);
    assert!(error.message.contains("gates.label"), "{}", error.message);
    assert_eq!(rows(store, "gates"), 4);

    // The label finds the gate.
    assert_eq!(
        read(store, |conn| gates::get_by_label(conn, "gate-a")),
        Some(open)
    );
    assert_eq!(
        read(store, |conn| gates::get_by_label(conn, "no-such-gate")),
        None
    );
}

#[test]
fn set_state_sets_each_state_and_its_time_of_close() {
    let db = common::open();
    let store = &db.store;
    let gate = insert(store, "gate", Open);

    for state in [Released, Discarded, Merged] {
        write(store, |tx| gates::set_state(tx, gate.id, state, NOW));
        let changed = read(store, |conn| gates::get_by_label(conn, "gate")).unwrap();
        assert_eq!(changed.state, state);
        let closed_at = changed.closed_at.as_deref().unwrap_or_default();
        assert_eq!(closed_at.len(), 24, "the gate {state:?} is closed");
        assert_eq!(changed.created_at, gate.created_at);
        assert_eq!(changed.id, gate.id);
    }

    // An open gate has no time of close.
    write(store, |tx| gates::set_state(tx, gate.id, Open, NOW));
    let changed = read(store, |conn| gates::get_by_label(conn, "gate")).unwrap();
    assert_eq!(changed, gate);
    write(store, |tx| gates::set_state(tx, gate.id, Open, NOW));
    assert_eq!(
        read(store, |conn| gates::get_by_label(conn, "gate")),
        Some(gate)
    );

    // A gate that does not exist changes nothing.
    write(store, |tx| gates::set_state(tx, 999, Released, NOW));
    assert_eq!(rows(store, "gates"), 1);
}

#[test]
fn list_gives_the_counts_the_identities_and_the_write_times_by_label() {
    let db = common::open();
    let store = &db.store;
    let gate_b = insert(store, "b-gate", Open);
    let gate_a = insert(store, "a-gate", Open);
    let gate_c = insert(store, "c-gate", Discarded);

    let item_1 = insert_item(store, "one", "One", serde_json::json!({})).id;
    let item_2 = insert_item(store, "two", "Two", serde_json::json!({})).id;
    let with = |store: &Store, item_id: ItemId, position: i64, gate_id: i64| {
        insert_with(
            store,
            item_id,
            position,
            BlockKind::Paragraph,
            "text",
            |new| new.gate_id = Some(gate_id),
        )
    };

    // Three blocks have `b-gate`: two on the page of the first item, one on the page of the
    // second item. One block has `a-gate`. One block has no gate. `c-gate` has no block.
    let first = with(store, item_1, 0, gate_b.id);
    let second = with(store, item_1, 1, gate_b.id);
    let third = with(store, item_2, 0, gate_b.id);
    insert_block(store, item_1, 2, BlockKind::Paragraph, "no gate");
    with(store, item_2, 1, gate_a.id);
    set_times(store, &first.id, EARLIEST, MIDDLE);
    set_times(store, &second.id, NOW, LATEST);
    set_times(store, &third.id, MIDDLE, NOW);

    // An identity of each branch picks a gate. The third identity picks no gate.
    let x = insert_identity(store, "x", Some("feature/x"), Some(gate_b.id));
    let y = insert_identity(store, "y", Some("feature/y"), Some(gate_a.id));
    insert_identity(store, "z", Some("feature/x"), None);

    // Each gate, by label.
    let all = list(store, None, None);
    assert_eq!(labels(&all), vec!["a-gate", "b-gate", "c-gate"]);

    let row = &all[0];
    assert_eq!(row.gate, gate_a);
    assert_eq!(row.block_count, 1);
    assert_eq!(row.item_count, 1);
    assert_eq!(identities(row), vec![(y, "y")]);
    assert_eq!(row.first_write, NOW);
    assert_eq!(row.last_write, NOW);

    let row = &all[1];
    assert_eq!(row.gate, gate_b);
    assert_eq!(row.block_count, 3);
    assert_eq!(row.item_count, 2);
    assert_eq!(identities(row), vec![(x, "x")]);
    assert_eq!(row.first_write, EARLIEST);
    assert_eq!(row.last_write, LATEST);

    // A gate without block has no write time and no identity.
    let row = &all[2];
    assert_eq!(row.gate, gate_c);
    assert_eq!(row.block_count, 0);
    assert_eq!(row.item_count, 0);
    assert!(row.identities.is_empty());
    assert_eq!(row.first_write, "");
    assert_eq!(row.last_write, "");

    // The filter of the state.
    assert_eq!(
        labels(&list(store, Some(Open), None)),
        vec!["a-gate", "b-gate"]
    );
    assert_eq!(labels(&list(store, Some(Discarded), None)), vec!["c-gate"]);
    assert!(list(store, Some(Merged), None).is_empty());

    // The filter of the branch keeps the gates that an identity of the branch picked. The
    // row keeps each identity of the gate.
    let of_x = list(store, None, Some("feature/x"));
    assert_eq!(labels(&of_x), vec!["b-gate"]);
    assert_eq!(identities(&of_x[0]), vec![(x, "x")]);
    assert_eq!(
        labels(&list(store, None, Some("feature/y"))),
        vec!["a-gate"]
    );
    assert!(list(store, None, Some("main")).is_empty());

    // The two filters apply together.
    assert!(list(store, Some(Discarded), Some("feature/x")).is_empty());
    assert_eq!(
        labels(&list(store, Some(Open), Some("feature/y"))),
        vec!["a-gate"]
    );

    // A gate that closes stays in the list without the filter of the state.
    write(store, |tx| gates::set_state(tx, gate_a.id, Merged, NOW));
    let all = list(store, None, None);
    assert_eq!(labels(&all), vec!["a-gate", "b-gate", "c-gate"]);
    assert_eq!(all[0].gate.state, Merged);
}

#[test]
fn merge_identities_gives_the_identities_of_one_gate_to_the_other_gate() {
    let db = common::open();
    let store = &db.store;
    let gate_a = insert(store, "a-gate", Open);
    let gate_b = insert(store, "b-gate", Open);

    let x = insert_identity(store, "x", Some("feature/x"), Some(gate_a.id));
    let y = insert_identity(store, "y", Some("feature/y"), Some(gate_b.id));
    let z = insert_identity(store, "z", Some("feature/z"), Some(gate_a.id));
    let item = insert_item(store, "one", "One", serde_json::json!({})).id;
    let block = insert_with(store, item, 0, BlockKind::Paragraph, "text", |new| {
        new.gate_id = Some(gate_a.id)
    });

    let by_gate = |store: &Store, gate_id: i64| -> Vec<i64> {
        read(store, |conn| identities::by_gate(conn, gate_id))
            .into_iter()
            .map(|identity| identity.id)
            .collect()
    };
    assert_eq!(by_gate(store, gate_a.id), vec![x, z]);
    assert_eq!(by_gate(store, gate_b.id), vec![y]);

    write(store, |tx| {
        gates::merge_identities(tx, gate_a.id, gate_b.id)
    });
    assert_eq!(by_gate(store, gate_a.id), Vec::<i64>::new());
    assert_eq!(by_gate(store, gate_b.id), vec![x, y, z]);

    // The identity keeps its other columns.
    let moved = read(store, |conn| identities::get(conn, x)).unwrap();
    assert_eq!(moved.branch.as_deref(), Some("feature/x"));

    // The blocks with the gate `a-gate` keep their gate, and the gates do not change.
    assert_eq!(
        read(store, |conn| blocks::get(conn, &block.id)),
        Some(block)
    );
    assert_eq!(
        read(store, |conn| gates::get_by_label(conn, "a-gate")),
        Some(gate_a)
    );
    assert_eq!(
        read(store, |conn| gates::get_by_label(conn, "b-gate")),
        Some(gate_b)
    );
}
