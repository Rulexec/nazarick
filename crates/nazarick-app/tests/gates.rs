//! The use cases of the gates: `gates`, `release_gate`, `discard_gate` and `rename_gate`
//! (FR-20, FR-21), and the entries of their history.

mod common;

use std::collections::BTreeSet;

use common::{
    App, T0, T1, block_ids, blocks_of, config, history, identity_request, insert_block,
    insert_item, labels, open, with_gate,
};
use nazarick_app::caller::Caller;
use nazarick_app::dto::{GateState, GateView, GatesRequest, IdentityView};
use nazarick_app::use_cases::auth;
use nazarick_core::error::ErrorCode;
use nazarick_core::model::{Block, Identity, Item, ItemId};
use nazarick_store::error_map::SqlResultExt as _;
use nazarick_store::repo::gates;
use nazarick_store::repo::{blocks, items};
use nazarick_store::rusqlite;
use serde_json::json;

/// The identity of the agent `x` on the branch `f1` with the gate `b-gate`.
fn identity_x() -> IdentityView {
    IdentityView {
        name: "x".to_string(),
        workspace: "ws-other".to_string(),
        project: None,
        branch: Some("f1".to_string()),
        gate: Some("b-gate".to_string()),
    }
}

/// The identity of the agent `y` on the branch `f2` with the gate `a-gate`.
fn identity_y() -> IdentityView {
    IdentityView {
        name: "y".to_string(),
        workspace: "ws-other".to_string(),
        project: None,
        branch: Some("f2".to_string()),
        gate: Some("a-gate".to_string()),
    }
}

/// The database of the tests of the gates.
///
/// The gates `b-gate` (the agent `x`) and `a-gate` (the agent `y`) exist, made at `T0`. The
/// item `one` has two blocks with `b-gate` (at `T0` and at `T1`); the item `two` has one
/// block with `b-gate` (at `T1`), one block with `a-gate` (at `T1`) and one block with no
/// gate; the item `three` has one block with `b-gate` only (at `T1`). The clock is at `T1`.
struct Pages {
    app: App,
    one: ItemId,
    two: ItemId,
    three: ItemId,
    /// The blocks with `b-gate`, in the order of the items and of the positions.
    b_gate_blocks: Vec<Block>,
    a_gate_block: Block,
}

/// Makes the database of the tests of the gates.
fn pages() -> Pages {
    let app = open(config());
    let x = app
        .use_cases
        .identity(with_gate(identity_request("x", "ws-other", "f1"), "b-gate"))
        .unwrap()
        .identity;
    let y = app
        .use_cases
        .identity(with_gate(identity_request("y", "ws-other", "f2"), "a-gate"))
        .unwrap()
        .identity;
    assert_eq!(x, identity_x());
    assert_eq!(y, identity_y());

    let one = insert_item(&app, "one").id;
    let two = insert_item(&app, "two").id;
    let three = insert_item(&app, "three").id;
    let b0 = insert_block(&app, one, 0, "one a", Some("b-gate"));
    app.clock.set(T1);
    let b1 = insert_block(&app, one, 1, "one b", Some("b-gate"));
    let b2 = insert_block(&app, two, 0, "two a", Some("b-gate"));
    let a0 = insert_block(&app, two, 1, "two b", Some("a-gate"));
    insert_block(&app, two, 2, "two c", None);
    let b3 = insert_block(&app, three, 0, "three a", Some("b-gate"));
    Pages {
        app,
        one,
        two,
        three,
        b_gate_blocks: vec![b0, b1, b2, b3],
        a_gate_block: a0,
    }
}

/// The gates, with the filters of the request `request`.
fn list(app: &App, request: GatesRequest) -> Vec<GateView> {
    app.use_cases.gates(request).unwrap().gates
}

/// All the gates, by label.
fn all(app: &App) -> Vec<GateView> {
    list(app, GatesRequest::default())
}

/// The labels of a list of views.
fn labels_of(gates: &[GateView]) -> Vec<&str> {
    gates.iter().map(|gate| gate.label.as_str()).collect()
}

/// The view with the label `label`.
fn view<'a>(gates: &'a [GateView], label: &str) -> &'a GateView {
    gates
        .iter()
        .find(|gate| gate.label == label)
        .unwrap_or_else(|| panic!("the gate `{label}` is not in the list"))
}

/// The gate with the label `label`.
fn gate(app: &App, label: &str) -> gates::Gate {
    app.use_cases
        .store
        .read(|conn| gates::get_by_label(conn, label))
        .unwrap()
        .unwrap_or_else(|| panic!("the gate `{label}` does not exist"))
}

/// The block with the id `id`, after a change.
fn block_after(app: &App, id: &nazarick_core::model::BlockId) -> Option<Block> {
    app.use_cases
        .store
        .read(|conn| blocks::get(conn, id))
        .unwrap()
}

/// The item `id`.
fn item(app: &App, id: ItemId) -> Item {
    app.use_cases
        .store
        .read(|conn| items::get(conn, id))
        .unwrap()
        .unwrap()
}

/// The `seq` of the last transaction.
fn max_seq(app: &App) -> i64 {
    app.use_cases.store.max_seq().unwrap()
}

/// The state of the gate `label` in the entry of the history.
fn gate_snapshot(label: &str, state: &str, blocks: &[Block]) -> serde_json::Value {
    json!({
        "entity": "gate",
        "state": { "label": label, "state": state, "block_ids": block_ids(blocks) }
    })
}

#[test]
fn gates_gives_the_counts_the_identities_and_the_times() {
    let pages = pages();
    let app = &pages.app;

    // Each gate, by label.
    let gates = all(app);
    assert_eq!(labels_of(&gates), vec!["a-gate", "b-gate"]);

    let a = view(&gates, "a-gate");
    assert_eq!(a.state, GateState::Open);
    assert_eq!(a.block_count, 1);
    assert_eq!(a.item_count, 1);
    assert_eq!(a.identities, vec![identity_y()]);
    assert_eq!(a.first_write.as_deref(), Some(T1));
    assert_eq!(a.last_write.as_deref(), Some(T1));
    assert_eq!(a.created_at, T0);

    let b = view(&gates, "b-gate");
    assert_eq!(b.block_count, 4);
    assert_eq!(b.item_count, 3);
    assert_eq!(b.identities, vec![identity_x()]);
    assert_eq!(b.first_write.as_deref(), Some(T0));
    assert_eq!(b.last_write.as_deref(), Some(T1));
    assert_eq!(b.created_at, T0);

    // The filter of the state.
    let request = |state: Option<GateState>, branch: Option<&str>| GatesRequest {
        state,
        branch: branch.map(str::to_string),
    };
    assert_eq!(
        labels_of(&list(app, request(Some(GateState::Open), None))),
        vec!["a-gate", "b-gate"]
    );
    assert!(list(app, request(Some(GateState::Released), None)).is_empty());

    // The filter of the branch keeps the gates that an identity of that branch picked. The
    // row keeps each identity of the gate.
    let of_f1 = list(app, request(None, Some("f1")));
    assert_eq!(labels_of(&of_f1), vec!["b-gate"]);
    assert_eq!(of_f1[0].identities, vec![identity_x()]);
    assert_eq!(
        labels_of(&list(app, request(None, Some("f2")))),
        vec!["a-gate"]
    );
    assert!(list(app, request(None, Some("main"))).is_empty());
    assert!(list(app, request(Some(GateState::Released), Some("f1"))).is_empty());
}

#[test]
fn a_gate_without_block_has_no_write_time() {
    let app = open(config());
    app.use_cases
        .identity(with_gate(identity_request("x", "ws-other", "f1"), "g1"))
        .unwrap();
    let gates = all(&app);
    assert_eq!(gates.len(), 1);
    assert_eq!(gates[0].label, "g1");
    assert_eq!(gates[0].first_write, None);
    assert_eq!(gates[0].last_write, None);
    assert_eq!(gates[0].block_count, 0);
    assert_eq!(gates[0].item_count, 0);
    assert_eq!(gates[0].created_at, T0);
}

#[test]
fn release_gate_clears_the_mark_of_each_block() {
    let pages = pages();
    let app = &pages.app;
    app.clock.set("2026-11-26T12:00:00.000Z");

    let response = app
        .use_cases
        .release_gate(&Caller::Human, &labels(&["b-gate"]))
        .unwrap();

    // The response: the gate after the release, and the number of the changed blocks.
    assert_eq!(response.blocks_changed, 4);
    assert_eq!(response.gates.len(), 1);
    let released = &response.gates[0];
    assert_eq!(released.label, "b-gate");
    assert_eq!(released.state, GateState::Released);
    assert_eq!(released.block_count, 0);
    assert_eq!(released.item_count, 0);
    assert_eq!(released.identities, vec![identity_x()]);
    assert_eq!(released.first_write, None);
    assert_eq!(released.last_write, None);
    assert_eq!(released.created_at, T0);

    // Each block with the gate lost its gate. The block itself did not change.
    for block in &pages.b_gate_blocks {
        let after = block_after(app, &block.id).unwrap();
        assert_eq!(after.gate, None, "{}", block.id);
        assert_eq!(after.markdown, block.markdown);
        assert_eq!(after.updated_at, block.updated_at);
    }
    assert_eq!(pages.a_gate_block.gate.as_deref(), Some("a-gate"));
    assert_eq!(gate(app, "a-gate").state, GateState::Open);
    assert_eq!(gate(app, "b-gate").state, GateState::Released);
    assert_eq!(
        gate(app, "b-gate").closed_at.as_deref(),
        Some("2026-11-26T12:00:00.000Z")
    );

    // Each item with a changed block gets `version` plus one.
    for id in [pages.one, pages.two, pages.three] {
        assert_eq!(item(app, id).version, 2);
        assert_eq!(item(app, id).updated_at, "2026-11-26T12:00:00.000Z");
    }
}

#[test]
fn release_gate_puts_one_entry_in_the_history_for_the_gate() {
    let pages = pages();
    let app = &pages.app;
    let seq = max_seq(app) + 1;

    app.use_cases
        .release_gate(&Caller::Human, &labels(&["b-gate"]))
        .unwrap();

    let rows = history(app);
    assert_eq!(rows.len(), 1);
    let entry = &rows[0];
    assert_eq!(entry.seq, seq);
    assert_eq!(entry.operation, "gate_release");
    assert_eq!(entry.item_id, None);
    assert_eq!(entry.block_id, None);
    assert_eq!(entry.identity.id, 1);
    assert_eq!(entry.at, T1);
    assert_eq!(entry.ref_seq, None);
    assert_eq!(
        entry.before,
        Some(gate_snapshot("b-gate", "open", &pages.b_gate_blocks))
    );
    assert_eq!(entry.after, Some(gate_snapshot("b-gate", "released", &[])));

    // The time of the transaction is the time of the clock.
    let at: String = app
        .use_cases
        .store
        .read(|conn| {
            conn.query_row(
                "SELECT at FROM transactions WHERE seq = ?1",
                rusqlite::params![seq],
                |row| row.get(0),
            )
            .internal()
        })
        .unwrap();
    assert_eq!(at, T1);
}

#[test]
fn one_unknown_or_closed_label_rejects_the_whole_list() {
    let pages = pages();
    let app = &pages.app;
    let seq = max_seq(app);

    // An unknown label.
    let error = app
        .use_cases
        .release_gate(&Caller::Human, &labels(&["b-gate", "nope"]))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(
        error.details,
        json!({ "field": "gates", "gate": "nope", "gate_state": null })
    );
    // Nothing changed: no write, and the blocks keep their gate.
    assert_eq!(gate(app, "b-gate").state, GateState::Open);
    assert!(
        blocks_of(app, pages.one)
            .iter()
            .all(|block| block.gate.is_some())
    );
    assert_eq!(item(app, pages.one).version, 1);
    assert_eq!(max_seq(app), seq);
    assert!(history(app).is_empty());

    // A closed label.
    app.use_cases
        .release_gate(&Caller::Human, &labels(&["a-gate"]))
        .unwrap();
    let seq = max_seq(app);
    let error = app
        .use_cases
        .release_gate(&Caller::Human, &labels(&["b-gate", "a-gate"]))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(
        error.details,
        json!({ "field": "gates", "gate": "a-gate", "gate_state": "released" })
    );
    assert_eq!(gate(app, "b-gate").state, GateState::Open);
    assert_eq!(max_seq(app), seq);

    // An empty list is not an error, and a label two times is one label.
    let response = app
        .use_cases
        .release_gate(&Caller::Human, &labels(&[]))
        .unwrap();
    assert_eq!(response.blocks_changed, 0);
    assert!(response.gates.is_empty());
    let response = app
        .use_cases
        .release_gate(&Caller::Human, &labels(&["b-gate", " b-gate "]))
        .unwrap();
    assert_eq!(response.blocks_changed, 4);
    assert_eq!(response.gates.len(), 1);
    assert_eq!(gate(app, "b-gate").state, GateState::Released);
}

#[test]
fn discard_gate_with_dry_run_changes_nothing_and_lists_the_blocks() {
    let pages = pages();
    let app = &pages.app;
    // The agent `x` reads: it has the gate of the blocks.
    let x = Caller::agent(Identity {
        id: 2,
        name: "x".to_string(),
        workspace: "ws-other".to_string(),
        project: None,
        branch: Some("f1".to_string()),
        gate: Some("b-gate".to_string()),
    });
    let seq = max_seq(app);

    let response = app
        .use_cases
        .discard_gate(&x, &labels(&["b-gate"]), true)
        .unwrap();

    assert!(response.dry_run);
    assert_eq!(response.deleted, 0);
    assert_eq!(response.gates.len(), 1);
    assert_eq!(response.gates[0].state, GateState::Open);
    assert_eq!(response.gates[0].block_count, 4);
    assert_eq!(
        response
            .blocks
            .iter()
            .map(|block| block.id.clone())
            .collect::<Vec<_>>(),
        block_ids(&pages.b_gate_blocks)
    );
    // The blocks have the gate and the flags of FR-19.
    for block in &response.blocks {
        assert_eq!(block.gate.as_deref(), Some("b-gate"));
        assert!(block.phantom);
        assert!(
            !block.phantom_for_you,
            "the reader has the gate of the block"
        );
    }

    // Nothing changed.
    assert_eq!(gate(app, "b-gate").state, GateState::Open);
    assert_eq!(blocks_of(app, pages.three).len(), 1);
    assert_eq!(max_seq(app), seq);
    assert!(history(app).is_empty());
}

#[test]
fn discard_gate_without_dry_run_deletes_the_blocks_and_an_item_with_no_block_stays() {
    let pages = pages();
    let app = &pages.app;
    app.clock.set("2026-11-26T12:00:00.000Z");
    let seq = max_seq(app) + 1;

    let response = app
        .use_cases
        .discard_gate(&Caller::Human, &labels(&["b-gate"]), false)
        .unwrap();

    assert!(!response.dry_run);
    assert_eq!(response.deleted, 4);
    assert_eq!(response.blocks.len(), 4);
    assert_eq!(response.gates[0].state, GateState::Discarded);
    assert_eq!(response.gates[0].block_count, 0);
    assert_eq!(
        response.gates[0].identities,
        vec![identity_x()],
        "the identities keep their gate"
    );

    // The blocks are gone. The other blocks stay, and the positions are 0 to n - 1.
    assert!(blocks_of(app, pages.one).is_empty());
    let two = blocks_of(app, pages.two);
    assert_eq!(two.len(), 2);
    assert!(
        two.iter()
            .all(|block| block.gate.as_deref() != Some("b-gate"))
    );
    assert_eq!(
        two.iter().map(|block| block.position).collect::<Vec<_>>(),
        vec![0, 1]
    );
    assert!(blocks_of(app, pages.three).is_empty());

    // The items stay, with their fields and their version.
    assert_eq!(item(app, pages.three).title, "THREE");
    assert_eq!(item(app, pages.three).version, 1);
    assert_eq!(item(app, pages.one).version, 1);
    assert_eq!(gate(app, "b-gate").state, GateState::Discarded);
    assert_eq!(gate(app, "a-gate").state, GateState::Open);

    // Each deleted block has one entry `block_delete`, then the gate has one entry. The
    // newest entry is the entry of the gate.
    let rows = history(app);
    assert_eq!(rows.len(), 5);
    assert_eq!(
        rows.iter().map(|row| row.seq).collect::<Vec<_>>(),
        vec![seq; 5],
        "the entries have the same seq"
    );
    assert_eq!(rows[0].operation, "gate_discard");
    assert_eq!(
        rows[0].before,
        Some(gate_snapshot("b-gate", "open", &pages.b_gate_blocks))
    );
    assert_eq!(
        rows[0].after,
        Some(gate_snapshot("b-gate", "discarded", &[]))
    );
    assert_eq!(rows[0].item_id, None);
    assert_eq!(rows[0].at, "2026-11-26T12:00:00.000Z");
    let mut deleted_ids = Vec::new();
    for row in &rows[1..] {
        assert_eq!(row.operation, "block_delete");
        assert_eq!(row.after, None);
        assert_eq!(row.ref_seq, None);
        let before = row.before.as_ref().unwrap();
        assert_eq!(before["entity"], json!("block"));
        let state = &before["state"];
        assert_eq!(state["id"], json!(row.block_id.clone().unwrap()));
        assert_eq!(state["item_id"], json!(row.item_id.unwrap()));
        assert_eq!(state["gate"], json!("b-gate"));
        assert_eq!(state["origin"], json!({ "human": true }));
        deleted_ids.push(row.block_id.clone().unwrap());
    }
    deleted_ids.sort();
    let mut expected = block_ids(&pages.b_gate_blocks);
    expected.sort();
    assert_eq!(deleted_ids, expected);
}

#[test]
fn discard_gate_with_an_unknown_or_closed_label_changes_nothing() {
    let pages = pages();
    let app = &pages.app;
    // A closed gate.
    app.use_cases
        .identity(with_gate(identity_request("z", "ws-other", "f9"), "old"))
        .unwrap();
    app.use_cases
        .release_gate(&Caller::Human, &labels(&["old"]))
        .unwrap();
    let seq = max_seq(app);

    for dry_run in [true, false] {
        let error = app
            .use_cases
            .discard_gate(&Caller::Human, &labels(&["b-gate", "nope"]), dry_run)
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert_eq!(
            error.details,
            json!({ "field": "gates", "gate": "nope", "gate_state": null })
        );
        let error = app
            .use_cases
            .discard_gate(&Caller::Human, &labels(&["b-gate", "old"]), dry_run)
            .unwrap_err();
        assert_eq!(error.details["gate_state"], json!("released"));
        assert_eq!(max_seq(app), seq);
    }
    assert_eq!(gate(app, "b-gate").state, GateState::Open);
    assert_eq!(blocks_of(app, pages.one).len(), 2);
    assert_eq!(history(app).len(), 1);
}

#[test]
fn rename_gate_to_a_new_label() {
    let pages = pages();
    let app = &pages.app;
    app.clock.set("2026-11-26T12:00:00.000Z");

    let response = app
        .use_cases
        .rename_gate(&Caller::Human, "b-gate", "c-gate")
        .unwrap();

    // The response is the gate `to` after the change. A new gate has now as its creation
    // time.
    let renamed = &response.gate;
    assert_eq!(renamed.label, "c-gate");
    assert_eq!(renamed.state, GateState::Open);
    assert_eq!(renamed.block_count, 4);
    assert_eq!(renamed.item_count, 3);
    assert_eq!(renamed.created_at, "2026-11-26T12:00:00.000Z");
    assert!(renamed.identities.is_empty());
    assert_eq!(renamed.first_write.as_deref(), Some(T0));
    assert_eq!(renamed.last_write.as_deref(), Some(T1));
    assert_eq!(gate(app, "c-gate").created_at, "2026-11-26T12:00:00.000Z");

    // Each block with `from` has `to`. `from` is merged.
    let from = gate(app, "b-gate");
    assert_eq!(from.state, GateState::Merged);
    assert_eq!(from.closed_at.as_deref(), Some("2026-11-26T12:00:00.000Z"));
    for block in &pages.b_gate_blocks {
        let after = block_after(app, &block.id).unwrap();
        assert_eq!(after.gate.as_deref(), Some("c-gate"));
        assert_eq!(
            after.updated_at, block.updated_at,
            "the block did not change"
        );
    }
    assert_eq!(pages.a_gate_block.gate.as_deref(), Some("a-gate"));

    // The identities keep their gate (FR-12).
    assert_eq!(view(&all(app), "b-gate").identities, vec![identity_x()]);

    // One entry `gate_rename`.
    let rows = history(app);
    assert_eq!(rows.len(), 1);
    let entry = &rows[0];
    assert_eq!(entry.operation, "gate_rename");
    assert_eq!(entry.item_id, None);
    assert_eq!(entry.block_id, None);
    assert_eq!(
        entry.before,
        Some(gate_snapshot("b-gate", "open", &pages.b_gate_blocks))
    );
    assert_eq!(
        entry.after,
        Some(gate_snapshot("c-gate", "open", &pages.b_gate_blocks))
    );
    assert_eq!(entry.at, "2026-11-26T12:00:00.000Z");
}

#[test]
fn rename_gate_to_an_open_label() {
    let pages = pages();
    let app = &pages.app;

    let response = app
        .use_cases
        .rename_gate(&Caller::Human, "a-gate", "b-gate")
        .unwrap();

    // The blocks of `a-gate` have `b-gate`. The gate `to` keeps its creation time.
    assert_eq!(response.gate.label, "b-gate");
    assert_eq!(response.gate.block_count, 5);
    assert_eq!(response.gate.item_count, 3);
    assert_eq!(response.gate.created_at, T0);
    assert_eq!(
        block_after(app, &pages.a_gate_block.id)
            .unwrap()
            .gate
            .as_deref(),
        Some("b-gate")
    );
    assert_eq!(gate(app, "a-gate").state, GateState::Merged);
    assert_eq!(gate(app, "b-gate").state, GateState::Open);
    assert_eq!(view(&all(app), "b-gate").identities, vec![identity_x()]);
    let rows = history(app);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].operation, "gate_rename");
    assert_eq!(
        rows[0].after,
        Some(gate_snapshot(
            "b-gate",
            "open",
            std::slice::from_ref(&pages.a_gate_block)
        ))
    );
}

#[test]
fn rename_gate_to_a_closed_label_is_an_error() {
    let pages = pages();
    let app = &pages.app;
    app.use_cases
        .release_gate(&Caller::Human, &labels(&["a-gate"]))
        .unwrap();
    let seq = max_seq(app);

    let error = app
        .use_cases
        .rename_gate(&Caller::Human, "b-gate", "a-gate")
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(
        error.details,
        json!({ "field": "to", "gate": "a-gate", "gate_state": "released" })
    );
    assert_eq!(gate(app, "b-gate").state, GateState::Open);
    assert_eq!(max_seq(app), seq);
}

#[test]
fn rename_gate_with_bad_labels_is_an_error_and_changes_nothing() {
    let pages = pages();
    let app = &pages.app;
    let seq = max_seq(app);

    // The same gate.
    let error = app
        .use_cases
        .rename_gate(&Caller::Human, "b-gate", " b-gate ")
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(error.details, json!({ "field": "to" }));

    // An unknown `from`, and an empty `from`.
    let error = app
        .use_cases
        .rename_gate(&Caller::Human, "nope", "c-gate")
        .unwrap_err();
    assert_eq!(
        error.details,
        json!({ "field": "from", "gate": "nope", "gate_state": null })
    );
    let error = app
        .use_cases
        .rename_gate(&Caller::Human, " ", "c-gate")
        .unwrap_err();
    assert_eq!(error.details, json!({ "field": "from" }));

    // An empty `to`, and a `to` that is too long.
    let long = "g".repeat(201);
    for to in ["", "   ", long.as_str()] {
        let error = app
            .use_cases
            .rename_gate(&Caller::Human, "b-gate", to)
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert_eq!(error.details["field"], json!("to"), "{to:?}");
    }

    assert_eq!(max_seq(app), seq);
    assert_eq!(gate(app, "b-gate").state, GateState::Open);
    assert!(
        app.use_cases
            .store
            .read(|conn| gates::get_by_label(conn, "c-gate"))
            .unwrap()
            .is_none()
    );
    assert_eq!(blocks_of(app, pages.one)[0].gate.as_deref(), Some("b-gate"));
}

#[test]
fn the_entries_of_one_call_with_many_gates_have_the_same_seq() {
    let pages = pages();
    let app = &pages.app;
    let seq = max_seq(app) + 1;

    let response = app
        .use_cases
        .discard_gate(&Caller::Human, &labels(&["a-gate", "b-gate"]), false)
        .unwrap();
    assert_eq!(response.deleted, 5);
    assert_eq!(labels_of(&response.gates), vec!["a-gate", "b-gate"]);

    // The newest entry is the entry of the last gate of the list.
    let rows = history(app);
    let operations: Vec<&str> = rows.iter().map(|row| row.operation.as_str()).collect();
    assert_eq!(
        operations,
        vec![
            "gate_discard",
            "block_delete",
            "block_delete",
            "block_delete",
            "block_delete",
            "gate_discard",
            "block_delete",
        ]
    );
    let seqs: BTreeSet<i64> = rows.iter().map(|row| row.seq).collect();
    assert_eq!(seqs.into_iter().collect::<Vec<_>>(), vec![seq]);
    let entities: Vec<&str> = rows
        .iter()
        .filter_map(|row| row.before.as_ref())
        .filter_map(|state| state["entity"].as_str())
        .collect();
    assert_eq!(entities.len(), 7);
    assert!(
        entities
            .iter()
            .all(|entity| ["gate", "block"].contains(entity))
    );
}

#[test]
fn the_write_of_a_gate_call_is_for_the_caller() {
    let pages = pages();
    let app = &pages.app;
    let token = app
        .use_cases
        .identity(with_gate(identity_request("y", "ws-other", "f2"), "a-gate"))
        .unwrap()
        .token;
    let caller = auth::authenticate(&app.use_cases, &token).unwrap();

    app.use_cases
        .release_gate(&caller, &labels(&["a-gate"]))
        .unwrap();

    let entry = &history(app)[0];
    assert_eq!(entry.identity.id, caller.identity_id());
    assert_eq!(entry.identity.name, "y");
    let identity_id: i64 = app
        .use_cases
        .store
        .read(|conn| {
            conn.query_row(
                "SELECT identity_id FROM transactions WHERE seq = ?1",
                rusqlite::params![entry.seq],
                |row| row.get(0),
            )
            .internal()
        })
        .unwrap();
    assert_eq!(identity_id, caller.identity_id());
}

#[test]
fn discard_gate_lowers_the_count_and_release_changes_it_not() {
    let pages = pages();
    let app = &pages.app;
    let before_two = item(app, pages.two).token_count;
    let before_three = item(app, pages.three).token_count;
    assert!(before_two > 0 && before_three > 0);

    // The gate is not in the page: the release changes no count.
    app.use_cases
        .release_gate(&Caller::Human, &labels(&["a-gate"]))
        .unwrap();
    assert_eq!(item(app, pages.two).token_count, before_two);
    assert_eq!(item(app, pages.three).token_count, before_three);

    // The discard deletes the blocks: the count follows the page.
    app.use_cases
        .discard_gate(&Caller::Human, &labels(&["b-gate"]), false)
        .unwrap();
    assert!(item(app, pages.two).token_count < before_two);
    // The item `three` has no block now: its page has no token.
    assert_eq!(item(app, pages.three).token_count, 0);
}
