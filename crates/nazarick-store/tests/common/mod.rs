//! The helpers of the tests of the blocks, of the full-text index, of the purge, of the
//! gates and of the history.
//!
//! Each test opens a database file in a directory of `tempfile::tempdir`. The directory
//! lives as long as the [`Database`].

#![allow(dead_code)]

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use nazarick_core::error::Result;
use nazarick_core::model::{Block, BlockId, BlockKind, Item, ItemId, Kind, Origin, Status};
use nazarick_store::error_map::SqlResultExt;
use nazarick_store::ids;
use nazarick_store::repo::{blocks, identities, items};
use nazarick_store::store::{Clock, HistoryEntry, Store};
use rusqlite::{Connection, Transaction, params};
use serde_json::Value;

/// The time of the writes of the tests.
pub const NOW: &str = "2026-11-26T10:00:00.001Z";

/// A time after [`NOW`].
pub const LATER: &str = "2026-11-26T10:00:00.002Z";

/// A database file in its own directory.
pub struct Database {
    pub dir: tempfile::TempDir,
    pub store: Store,
}

/// Opens a database file in a new temporary directory.
pub fn open() -> Database {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    Database { dir, store }
}

/// Opens a database file in a new temporary directory, with the clock `clock` for the time
/// of each write.
pub fn open_with_clock(clock: Clock) -> Database {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None)
        .unwrap()
        .with_clock(clock);
    Database { dir, store }
}

/// A clock for the tests of the history: each write gets the next time of `times`, in
/// order. The last time repeats. `times` has one time at least.
pub fn clock(times: &'static [&'static str]) -> Clock {
    let writes = Arc::new(AtomicUsize::new(0));
    Arc::new(move || {
        let index = writes.fetch_add(1, Ordering::SeqCst).min(times.len() - 1);
        times[index].to_string()
    })
}

/// Runs a write as the human identity.
pub fn write<T>(store: &Store, f: impl FnOnce(&Transaction<'_>) -> Result<T>) -> T {
    store.write(1, |tx, _| f(tx)).unwrap()
}

/// Runs a read.
pub fn read<T>(store: &Store, f: impl FnOnce(&Connection) -> Result<T>) -> T {
    store.read(f).unwrap()
}

/// An item of the kind `memory` before its insert, with the fields `fields`.
pub fn memory(slug: &str, title: &str, fields: Value) -> items::NewItem {
    items::NewItem {
        kind: Kind::Memory,
        slug: slug.to_string(),
        title: title.to_string(),
        project: None,
        status: Status("Active".to_string()),
        fields: serde_json::from_value(fields).unwrap(),
        source: None,
        now: NOW.to_string(),
    }
}

/// Inserts an item of the kind `memory` with the fields `fields`.
pub fn insert_item(store: &Store, slug: &str, title: &str, fields: Value) -> Item {
    write(store, |tx| items::insert(tx, memory(slug, title, fields)))
}

/// A block of the item `item_id` before its insert. A human wrote it, it has no gate, and
/// the gap before it is one newline.
pub fn new_block(
    tx: &Transaction<'_>,
    item_id: ItemId,
    position: i64,
    kind: BlockKind,
    markdown: &str,
) -> blocks::NewBlock {
    blocks::NewBlock {
        id: ids::next_block_id(tx).unwrap(),
        item_id,
        position,
        kind,
        gap_before: nazarick_core::model::Gap::Newline,
        markdown: markdown.to_string(),
        gate_id: None,
        origin: Origin::Human,
        now: NOW.to_string(),
    }
}

/// Inserts a block of the item `item_id` at the position `position`.
pub fn insert_block(
    store: &Store,
    item_id: ItemId,
    position: i64,
    kind: BlockKind,
    markdown: &str,
) -> Block {
    insert_with(store, item_id, position, kind, markdown, |_| {})
}

/// Inserts a block of the item `item_id` at the position `position`, after the change
/// `change` of the block before its insert.
pub fn insert_with(
    store: &Store,
    item_id: ItemId,
    position: i64,
    kind: BlockKind,
    markdown: &str,
    change: impl FnOnce(&mut blocks::NewBlock),
) -> Block {
    write(store, |tx| {
        let mut new = new_block(tx, item_id, position, kind, markdown);
        change(&mut new);
        blocks::insert(tx, new)
    })
}

/// Inserts a block row by SQL, without its index rows. The function returns the rowid of
/// the block.
pub fn insert_block_row(
    store: &Store,
    item_id: ItemId,
    position: i64,
    id: &str,
    markdown: &str,
) -> i64 {
    write(store, |tx| {
        tx.execute(
            "INSERT INTO blocks (id, item_id, position, kind, gap_before, markdown, gate_id, origin, created_at, updated_at)
             VALUES (?1, ?2, ?3, 'paragraph', 'newline', ?4, NULL, '{\"human\":true}', ?5, ?5)",
            params![id, item_id.0, position, markdown, NOW],
        )
        .internal()?;
        rowid(tx, id)
    })
}

/// The rowid of the block `id`: the rowid of its index rows.
pub fn rowid(conn: &Connection, id: &str) -> Result<i64> {
    conn.query_row(
        "SELECT rowid FROM blocks WHERE id = ?1",
        params![id],
        |row| row.get(0),
    )
    .internal()
}

/// Inserts a gate with the label `label` in the state `open`, and returns its id.
pub fn insert_gate(store: &Store, label: &str) -> i64 {
    write(store, |tx| {
        tx.execute(
            "INSERT INTO gates (label, state, created_at) VALUES (?1, 'open', ?2)",
            params![label, NOW],
        )
        .internal()?;
        Ok(tx.last_insert_rowid())
    })
}

/// The number of the agent identities that the tests made: each one has a different hash.
static AGENTS: AtomicU64 = AtomicU64::new(0);

/// Inserts an agent identity with the name `name`, the branch `branch` and the gate
/// `gate_id`, and returns its id.
pub fn insert_identity(
    store: &Store,
    name: &str,
    branch: Option<&str>,
    gate_id: Option<i64>,
) -> i64 {
    let mut token_hash = vec![0u8; 32];
    token_hash[..8].copy_from_slice(&AGENTS.fetch_add(1, Ordering::SeqCst).to_le_bytes());
    write(store, |tx| {
        Ok(identities::insert(
            tx,
            identities::NewIdentity {
                name: name.to_string(),
                workspace: "workspace".to_string(),
                project: None,
                branch: branch.map(str::to_string),
                gate_id,
                token_hash,
                now: NOW.to_string(),
            },
        )?
        .id)
    })
}

/// The state of an entity in an entry of the history of the tests: the title is `title`.
pub fn state(title: &str) -> Value {
    serde_json::json!({ "entity": "item", "state": { "title": title } })
}

/// An entry of the history for the change `operation` of the item `item_id` and, when
/// `block_id` is `Some`, of the block `block_id`. `before` and `after` are each `None` or
/// the state of the entity at that moment.
pub fn entry(
    item_id: Option<ItemId>,
    block_id: Option<&str>,
    operation: &'static str,
    before: Option<Value>,
    after: Option<Value>,
) -> HistoryEntry {
    HistoryEntry {
        item_id,
        block_id: block_id.map(|id| BlockId(id.to_string())),
        operation,
        before,
        after,
        ref_seq: None,
    }
}

/// Puts the entries `entries` in the history in one write of the identity `identity_id`.
/// The function returns the `seq` of the write.
pub fn record(store: &Store, identity_id: i64, entries: Vec<HistoryEntry>) -> i64 {
    store
        .write(identity_id, |_, log| {
            for entry in entries {
                log.record(entry)?;
            }
            Ok(log.seq())
        })
        .unwrap()
}

/// The number of rows of the table `table`.
pub fn rows(store: &Store, table: &str) -> i64 {
    read(store, |conn| {
        conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .internal()
    })
}

/// The number of rows that the query `sql` gives for the value `value`.
pub fn count(store: &Store, sql: &str, value: impl rusqlite::ToSql) -> i64 {
    read(store, |conn| {
        conn.query_row(sql, params![value], |row| row.get(0))
            .internal()
    })
}

/// The Markdown of the blocks of the page of the item `item_id`, in the order of the
/// positions.
pub fn markdowns(store: &Store, item_id: ItemId) -> Vec<String> {
    read(store, |conn| {
        Ok(blocks::list(conn, item_id)?
            .into_iter()
            .map(|block| block.markdown)
            .collect())
    })
}

/// The blocks of the page of the item `item_id`, in the order of the positions.
pub fn list(store: &Store, item_id: ItemId) -> Vec<Block> {
    read(store, |conn| blocks::list(conn, item_id))
}
