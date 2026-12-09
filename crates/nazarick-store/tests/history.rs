//! The repository of the history: the queries of `history`, and the removal of the purge.

mod common;

use common::{
    clock, entry, insert_block, insert_identity, insert_item, read, record, rows, state, write,
};
use nazarick_core::model::{BlockId, BlockKind, Identity, ItemId};
use nazarick_store::ops;
use nazarick_store::repo::blocks;
use nazarick_store::repo::history::{self, HistoryRow};
use nazarick_store::repo::identities;
use serde_json::json;

/// The id of the human identity of the tests: `ada`.
const ADA: i64 = 1;

/// A time before each write of the tests.
const BEFORE: &str = "2026-11-26T09:00:00.000Z";

/// The times of the writes: the write number `n` (from 0) gets `TIMES[n]`. Thus the write
/// with the `seq` `s` has the time `at(s)`.
const TIMES: &[&str] = &[
    "2026-11-26T10:00:00.000Z",
    "2026-11-26T10:00:00.001Z",
    "2026-11-26T10:00:00.002Z",
    "2026-11-26T10:00:00.003Z",
    "2026-11-26T10:00:00.004Z",
    "2026-11-26T10:00:00.005Z",
    "2026-11-26T10:00:00.006Z",
    "2026-11-26T10:00:00.007Z",
    "2026-11-26T10:00:00.008Z",
    "2026-11-26T10:00:00.009Z",
    "2026-11-26T10:00:00.010Z",
    "2026-11-26T10:00:00.011Z",
    "2026-11-26T10:00:00.012Z",
    "2026-11-26T10:00:00.013Z",
];

/// The time of the write with the `seq` `seq`.
fn at(seq: i64) -> String {
    TIMES[(seq - 1) as usize].to_string()
}

/// The block of the entries of the tests. No block of the database has this id.
const BLOCK: &str = "aaaaaaaa";

/// The database of the tests, with its items, its identities and the `seq` of its writes
/// that have an entry in the history.
struct Scenario {
    db: common::Database,
    /// The first item.
    a: ItemId,
    /// The second item.
    b: ItemId,
    /// The agent identity `bob`.
    bob: Identity,
    /// The `seq` of `set_title` of the item `a`, by ada.
    title: i64,
    /// The `seq` of `block_insert` of the block [`BLOCK`] of the item `a`, by ada.
    inserted: i64,
    /// The `seq` of `set_status` of the item `a`, by bob.
    status: i64,
    /// The `seq` of `set_tags` of the item `b`, by bob.
    tags: i64,
    /// The `seq` of the `undo` of the entry `title`, by ada.
    undo: i64,
}

/// The database of most tests.
///
/// The first three writes make the item `a`, the item `b` and the identity `bob`. Then five
/// writes put one entry each in the history:
///
/// | Row | Identity | Entry |
/// |-----|----------|-------|
/// | 1 | ada | `set_title` of the item `a` |
/// | 2 | ada | `block_insert` of the block [`BLOCK`] of the item `a` |
/// | 3 | bob | `set_status` of the item `a` |
/// | 4 | bob | `set_tags` of the item `b` |
/// | 5 | ada | `undo` of the row 1 |
fn scenario() -> Scenario {
    let db = common::open_with_clock(clock(TIMES));
    let store = &db.store;
    let a = insert_item(store, "a", "A", json!({})).id;
    let b = insert_item(store, "b", "B", json!({})).id;
    let bob_id = insert_identity(store, "bob", Some("feature/b"), None);
    let bob = read(store, |conn| identities::get(conn, bob_id)).unwrap();

    let title = record(
        store,
        ADA,
        vec![entry(
            Some(a),
            None,
            ops::SET_TITLE,
            Some(state("old")),
            Some(state("new")),
        )],
    );
    let inserted = record(
        store,
        ADA,
        vec![entry(
            Some(a),
            Some(BLOCK),
            ops::BLOCK_INSERT,
            None,
            Some(state("text")),
        )],
    );
    let status = record(
        store,
        bob.id,
        vec![entry(
            Some(a),
            None,
            ops::SET_STATUS,
            Some(state("Initial")),
            Some(state("Draft")),
        )],
    );
    let tags = record(
        store,
        bob.id,
        vec![entry(
            Some(b),
            None,
            ops::SET_TAGS,
            Some(state("b")),
            Some(state("b")),
        )],
    );
    let mut undo = entry(
        Some(a),
        None,
        ops::UNDO,
        Some(state("new")),
        Some(state("old")),
    );
    undo.ref_seq = Some(title);
    let undo = record(store, ADA, vec![undo]);

    Scenario {
        db,
        a,
        b,
        bob,
        title,
        inserted,
        status,
        tags,
        undo,
    }
}

/// The ids of the rows.
fn ids(history: &[HistoryRow]) -> Vec<i64> {
    history.iter().map(|row| row.id).collect()
}

/// The operations of the rows.
fn operations(history: &[HistoryRow]) -> Vec<&str> {
    history.iter().map(|row| row.operation.as_str()).collect()
}

/// The identity of the human `ada`.
fn ada() -> Identity {
    Identity {
        id: ADA,
        name: "ada".to_string(),
        workspace: "host".to_string(),
        project: None,
        branch: None,
        gate: None,
    }
}

#[test]
fn record_writes_the_row_with_the_seq_of_the_log() {
    let s = scenario();
    let store = &s.db.store;

    let all = read(store, |conn| history::since(conn, BEFORE));
    assert_eq!(ids(&all), vec![5, 4, 3, 2, 1]);

    // The first row, with each column.
    assert_eq!(
        all[4],
        HistoryRow {
            id: 1,
            seq: s.title,
            at: at(s.title),
            identity: ada(),
            item_id: Some(s.a),
            block_id: None,
            operation: "set_title".to_string(),
            before: Some(state("old")),
            after: Some(state("new")),
            ref_seq: None,
        }
    );
    // A row of a block has the item and the block.
    assert_eq!(
        all[3],
        HistoryRow {
            id: 2,
            seq: s.inserted,
            at: at(s.inserted),
            identity: ada(),
            item_id: Some(s.a),
            block_id: Some(BlockId(BLOCK.to_string())),
            operation: "block_insert".to_string(),
            before: None,
            after: Some(state("text")),
            ref_seq: None,
        }
    );
    // A row of another identity has that identity.
    assert_eq!(
        all[2],
        HistoryRow {
            id: 3,
            seq: s.status,
            at: at(s.status),
            identity: s.bob.clone(),
            item_id: Some(s.a),
            block_id: None,
            operation: "set_status".to_string(),
            before: Some(state("Initial")),
            after: Some(state("Draft")),
            ref_seq: None,
        }
    );
    // An undo entry has its reference.
    assert_eq!(all[0].ref_seq, Some(s.title));
    assert_eq!(all[0].operation, "undo");
    assert_eq!(all[0].seq, s.undo);

    // The seq of each row is the seq of its write.
    let seqs = [s.title, s.inserted, s.status, s.tags, s.undo];
    for (seq, row) in seqs.iter().zip(all.iter().rev()) {
        assert_eq!(row.seq, *seq);
        assert_eq!(row.at, at(*seq));
    }

    // The entries of one write have the seq of that write.
    let seq = record(
        store,
        ADA,
        vec![
            entry(Some(s.a), None, ops::SET_SLUG, None, Some(state("a2"))),
            entry(Some(s.b), None, ops::SET_SLUG, None, Some(state("b2"))),
        ],
    );
    let written: Vec<i64> = read(store, |conn| history::since(conn, &at(seq)))
        .into_iter()
        .map(|row| row.seq)
        .collect();
    assert_eq!(written, vec![seq, seq]);
    assert_eq!(rows(store, "history"), 7);
}

#[test]
fn for_item_gives_the_rows_of_the_item_newest_first() {
    let s = scenario();
    let store = &s.db.store;

    let of_a = read(store, |conn| history::for_item(conn, s.a));
    assert_eq!(ids(&of_a), vec![5, 3, 2, 1]);
    assert_eq!(
        operations(&of_a),
        vec!["undo", "set_status", "block_insert", "set_title"]
    );
    assert_eq!(of_a[2].block_id, Some(BlockId(BLOCK.to_string())));

    assert_eq!(
        ids(&read(store, |conn| history::for_item(conn, s.b))),
        vec![4]
    );
    assert!(read(store, |conn| history::for_item(conn, ItemId(9999))).is_empty());
}

#[test]
fn for_item_since_gives_the_rows_after_the_time() {
    let s = scenario();
    let store = &s.db.store;
    let since = |time: &str| read(store, |conn| history::for_item_since(conn, s.a, time));

    // The time is exclusive: the row of the `seq` `title` is at that time, and it is not
    // in the list.
    assert_eq!(ids(&since(&at(s.title))), vec![5, 3, 2]);
    assert_eq!(ids(&since(&at(s.inserted))), vec![5, 3]);
    assert_eq!(ids(&since(&at(s.status))), vec![5]);
    assert!(since(&at(s.undo)).is_empty());
    assert_eq!(ids(&since(BEFORE)), vec![5, 3, 2, 1]);
}

#[test]
fn since_gives_the_rows_from_the_time_newest_first() {
    let s = scenario();
    let store = &s.db.store;
    let since = |time: &str| read(store, |conn| history::since(conn, time));

    assert_eq!(ids(&since(BEFORE)), vec![5, 4, 3, 2, 1]);
    // The time is inclusive.
    assert_eq!(ids(&since(&at(s.title))), vec![5, 4, 3, 2, 1]);
    assert_eq!(ids(&since(&at(s.inserted))), vec![5, 4, 3, 2]);
    assert_eq!(ids(&since(&at(s.tags))), vec![5, 4]);
    assert_eq!(ids(&since(&at(s.undo))), vec![5]);
    assert!(since(&at(s.undo + 1)).is_empty());
}

#[test]
fn by_identity_gives_the_rows_of_the_identity_from_the_time() {
    let s = scenario();
    let store = &s.db.store;
    let of = |identity_id: i64, since: &str| {
        read(store, |conn| history::by_identity(conn, identity_id, since))
    };

    assert_eq!(ids(&of(s.bob.id, BEFORE)), vec![4, 3]);
    // The time is inclusive.
    assert_eq!(ids(&of(s.bob.id, &at(s.status))), vec![4, 3]);
    assert_eq!(ids(&of(s.bob.id, &at(s.tags))), vec![4]);
    assert!(of(s.bob.id, &at(s.undo)).is_empty());

    assert_eq!(ids(&of(ADA, BEFORE)), vec![5, 2, 1]);
    assert_eq!(ids(&of(ADA, &at(s.inserted))), vec![5, 2]);
    assert!(of(999, BEFORE).is_empty());
}

#[test]
fn by_identity_name_gives_the_rows_of_each_identity_with_the_name() {
    let s = scenario();
    let store = &s.db.store;
    let of =
        |name: &str, since: &str| read(store, |conn| history::by_identity_name(conn, name, since));

    assert_eq!(ids(&of("bob", BEFORE)), vec![4, 3]);
    assert_eq!(ids(&of("bob", &at(s.tags))), vec![4]);
    assert_eq!(ids(&of("ada", &at(s.title))), vec![5, 2, 1]);
    assert_eq!(ids(&of("ada", &at(s.inserted))), vec![5, 2]);
    assert!(of("nobody", BEFORE).is_empty());

    // Two identities can have one name: the rows of the two come, the newest first.
    let first_id = insert_identity(store, "dup", Some("feature/1"), None);
    let second_id = insert_identity(store, "dup", Some("feature/2"), None);
    let first = read(store, |conn| identities::get(conn, first_id)).unwrap();
    let second = read(store, |conn| identities::get(conn, second_id)).unwrap();
    record(
        store,
        second.id,
        vec![entry(
            Some(s.a),
            None,
            ops::SET_FIELDS,
            None,
            Some(state("2")),
        )],
    );
    record(
        store,
        first.id,
        vec![entry(
            Some(s.a),
            None,
            ops::SET_FIELDS,
            None,
            Some(state("1")),
        )],
    );
    let of_dup = of("dup", BEFORE);
    assert_eq!(ids(&of_dup), vec![7, 6]);
    assert_eq!(of_dup[0].identity, first);
    assert_eq!(of_dup[1].identity, second);
    assert!(of("dup", &at(of_dup[0].seq + 1)).is_empty());
}

#[test]
fn for_block_gives_the_rows_of_the_block() {
    let s = scenario();
    let store = &s.db.store;
    let block = BlockId(BLOCK.to_string());

    let of_block = read(store, |conn| history::for_block(conn, &block));
    assert_eq!(ids(&of_block), vec![2]);
    assert_eq!(of_block[0].item_id, Some(s.a));
    assert!(
        read(store, |conn| history::for_block(
            conn,
            &BlockId("zzzzzzzz".to_string())
        ))
        .is_empty()
    );
}

#[test]
fn latest_gives_the_newest_rows() {
    let s = scenario();
    let store = &s.db.store;
    let latest = |limit: u32| read(store, |conn| history::latest(conn, limit));

    assert_eq!(ids(&latest(2)), vec![5, 4]);
    assert_eq!(ids(&latest(1)), vec![5]);
    assert!(latest(0).is_empty());
    assert_eq!(ids(&latest(100)), vec![5, 4, 3, 2, 1]);
}

#[test]
fn changed_after_by_other_is_true_only_for_a_later_change_of_a_different_identity() {
    let s = scenario();
    let store = &s.db.store;
    let block = BlockId(BLOCK.to_string());
    let changed = |item_id: Option<ItemId>, block_id: Option<&BlockId>, after_seq: i64, by: i64| {
        read(store, |conn| {
            history::changed_after_by_other(conn, item_id, block_id, after_seq, by)
        })
    };

    // The item. bob changes the item after the `set_title` of ada.
    assert!(changed(Some(s.a), None, s.title, ADA));
    // After the `set_status` of bob, only ada changes the item. Thus no other identity
    // changed it after that entry, for ada.
    assert!(!changed(Some(s.a), None, s.status, ADA));
    // Seen by bob, that `undo` of ada is a change of another identity.
    assert!(changed(Some(s.a), None, s.status, s.bob.id));
    // Nothing comes after the `undo`.
    assert!(!changed(Some(s.a), None, s.undo, s.bob.id));
    // The row of the `seq` is not a later change of itself.
    assert!(!changed(Some(s.b), None, s.tags, s.bob.id));
    assert!(changed(Some(s.b), None, s.tags - 1, ADA));
    assert!(!changed(Some(ItemId(9999)), None, 0, ADA));

    // The block. No change comes after its insert.
    assert!(!changed(None, Some(&block), s.inserted, ADA));
    let replaced = record(
        store,
        s.bob.id,
        vec![entry(
            Some(s.a),
            Some(BLOCK),
            ops::BLOCK_REPLACE,
            Some(state("text")),
            Some(state("new text")),
        )],
    );
    assert!(changed(None, Some(&block), s.inserted, ADA));
    assert!(!changed(None, Some(&block), s.inserted, s.bob.id));
    assert!(!changed(None, Some(&block), replaced, ADA));

    // With a block, the entity is the block: a change of the item alone does not count.
    let title = record(
        store,
        s.bob.id,
        vec![entry(
            Some(s.a),
            None,
            ops::SET_TITLE,
            Some(state("new")),
            Some(state("newer")),
        )],
    );
    assert!(!changed(Some(s.a), Some(&block), replaced, ADA));
    assert!(changed(Some(s.a), None, replaced, ADA));
    assert!(!changed(Some(s.b), Some(&block), title, ADA));

    // Without an entity, no change.
    assert!(!changed(None, None, 0, ADA));
}

#[test]
fn delete_of_items_removes_the_rows_of_the_items_and_of_their_blocks() {
    let s = scenario();
    let store = &s.db.store;
    // The third item has a block of the database.
    let c = insert_item(store, "c", "C", json!({})).id;
    let block = insert_block(store, c, 0, BlockKind::Paragraph, "text");
    let before = rows(store, "history");

    // A row with the item only, a row with the item and its block, and a row with the
    // block only.
    record(
        store,
        ADA,
        vec![
            entry(
                Some(c),
                None,
                ops::SET_TITLE,
                Some(state("C")),
                Some(state("c")),
            ),
            entry(
                Some(c),
                Some(block.id.as_str()),
                ops::BLOCK_REPLACE,
                None,
                Some(state("text")),
            ),
            entry(
                None,
                Some(block.id.as_str()),
                ops::BLOCK_SET_GATE,
                None,
                Some(state("gate")),
            ),
        ],
    );
    assert_eq!(rows(store, "history"), before + 3);

    // An empty list changes nothing.
    write(store, |tx| history::delete_of_items(tx, &[]));
    assert_eq!(rows(store, "history"), before + 3);

    // The three rows of the item `c` go. The rows of the other items stay.
    write(store, |tx| history::delete_of_items(tx, &[c]));
    assert_eq!(rows(store, "history"), before);
    assert!(read(store, |conn| history::for_item(conn, c)).is_empty());
    assert!(read(store, |conn| history::for_block(conn, &block.id)).is_empty());
    assert_eq!(
        ids(&read(store, |conn| history::for_item(conn, s.a))),
        vec![5, 3, 2, 1]
    );
    assert_eq!(
        ids(&read(store, |conn| history::for_item(conn, s.b))),
        vec![4]
    );

    // The rows of several items go in one call. The row with the item `c` goes also when
    // the block of that row is gone before the call.
    write(store, |tx| blocks::delete(tx, &block.id));
    record(
        store,
        ADA,
        vec![entry(
            Some(c),
            Some(block.id.as_str()),
            ops::BLOCK_DELETE,
            Some(state("text")),
            None,
        )],
    );
    assert_eq!(rows(store, "history"), before + 1);
    write(store, |tx| {
        history::delete_of_items(tx, &[c, s.b, ItemId(9999)])
    });
    assert!(read(store, |conn| history::for_item(conn, c)).is_empty());
    assert!(read(store, |conn| history::for_item(conn, s.b)).is_empty());
    assert_eq!(
        ids(&read(store, |conn| history::for_item(conn, s.a))),
        vec![5, 3, 2, 1]
    );
}

#[test]
fn the_purge_removes_the_history_rows_before_the_items() {
    let s = scenario();
    let store = &s.db.store;
    // `history.item_id` has a foreign key on `items`: the purge must remove the rows of
    // the history before the item.
    assert_eq!(
        ids(&read(store, |conn| history::for_item(conn, s.b))),
        vec![4]
    );
    write(store, |tx| {
        nazarick_store::repo::purge::delete_items(tx, &[s.b])
    });
    assert_eq!(
        read(store, |conn| nazarick_store::repo::items::get(conn, s.b)),
        None
    );
    assert!(read(store, |conn| history::for_item(conn, s.b)).is_empty());
    assert_eq!(rows(store, "history"), 4);
}
