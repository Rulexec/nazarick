//! The repository of the history: the table `history`, with the transaction of each row.
//!
//! A row of `history` is the change of one entity in one transaction (FR-29). Its
//! transaction gives the `seq`, the time and the identity of the row.
//!
//! No function of this crate changes a row of the history, and one function removes rows:
//! [`delete_of_items`], for the purge (FR-66). Each query gives the newest row first.

use nazarick_core::error::Result;
use nazarick_core::model::{BlockId, Identity, ItemId};
use rusqlite::types::{Type, Value as SqlValue};
use rusqlite::{Connection, Row, Transaction, params, params_from_iter};
use serde_json::Value;

use crate::error_map::SqlResultExt;

/// The columns of a row of the history, with the time of its transaction and the identity
/// of that transaction, in the order of [`row_from_row`].
const COLUMNS: &str = "h.id, h.seq, t.at, i.id, i.name, i.workspace, i.project, i.branch, g.label,
                       h.item_id, h.block_id, h.operation, h.before, h.after, h.ref_seq";

/// The tables of a query of the history.
const FROM: &str = "FROM history h
                    JOIN transactions t ON t.seq = h.seq
                    JOIN identities i ON i.id = t.identity_id
                    LEFT JOIN gates g ON g.id = i.gate_id";

/// The newest row first: the id of a row grows with each entry.
const NEWEST_FIRST: &str = "ORDER BY h.id DESC";

/// One row of the history.
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryRow {
    /// The id of the row. It grows with each entry.
    pub id: i64,
    /// The `seq` of the transaction of the change.
    pub seq: i64,
    /// The time of the transaction of the change.
    pub at: String,
    /// The identity of the transaction of the change.
    pub identity: Identity,
    /// The item of the change, or `None` when the change is for no item.
    pub item_id: Option<ItemId>,
    /// The block of the change, or `None` when the change is for no block.
    pub block_id: Option<BlockId>,
    /// The name of the operation: one constant of [`crate::ops`].
    pub operation: String,
    /// The state of the entity before the change, or `None` when the entity did not exist.
    pub before: Option<Value>,
    /// The state of the entity after the change, or `None` when the entity no longer
    /// exists.
    pub after: Option<Value>,
    /// For an undo entry: the `seq` of the entry that it reverses.
    pub ref_seq: Option<i64>,
}

/// The state of one column of the row at the index `index`: `None` when the column is
/// `NULL`, else the JSON text of the column.
fn state_from_column(row: &Row<'_>, index: usize) -> rusqlite::Result<Option<Value>> {
    let text: Option<String> = row.get(index)?;
    text.map(|text| serde_json::from_str(&text))
        .transpose()
        .map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(index, Type::Text, Box::new(error))
        })
}

/// The row of one result of [`COLUMNS`].
fn row_from_row(row: &Row<'_>) -> rusqlite::Result<HistoryRow> {
    Ok(HistoryRow {
        id: row.get(0)?,
        seq: row.get(1)?,
        at: row.get(2)?,
        identity: Identity {
            id: row.get(3)?,
            name: row.get(4)?,
            workspace: row.get(5)?,
            project: row.get(6)?,
            branch: row.get(7)?,
            gate: row.get(8)?,
        },
        item_id: row.get::<_, Option<i64>>(9)?.map(ItemId),
        block_id: row.get::<_, Option<String>>(10)?.map(BlockId),
        operation: row.get(11)?,
        before: state_from_column(row, 12)?,
        after: state_from_column(row, 13)?,
        ref_seq: row.get(14)?,
    })
}

/// The rows of the history that agree with `condition`, the newest first.
fn rows(
    conn: &Connection,
    condition: &str,
    params: impl rusqlite::Params,
) -> Result<Vec<HistoryRow>> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {COLUMNS} {FROM} WHERE {condition} {NEWEST_FIRST}"
        ))
        .internal()?;
    let rows = stmt.query_map(params, row_from_row).internal()?;
    let mut history = Vec::new();
    for row in rows {
        history.push(row.internal()?);
    }
    Ok(history)
}

/// The rows of the history of the item `id`, the newest first: the highest id first.
pub fn for_item(conn: &Connection, id: ItemId) -> Result<Vec<HistoryRow>> {
    rows(conn, "h.item_id = ?1", params![id.0])
}

/// The rows of the history of the item `id` in the transactions after the time `time`
/// (`at > time`), the newest first.
pub fn for_item_since(conn: &Connection, id: ItemId, time: &str) -> Result<Vec<HistoryRow>> {
    rows(conn, "h.item_id = ?1 AND t.at > ?2", params![id.0, time])
}

/// The rows of the history in the transactions from the time `time` (`at >= time`), the
/// newest first.
pub fn since(conn: &Connection, time: &str) -> Result<Vec<HistoryRow>> {
    rows(conn, "t.at >= ?1", params![time])
}

/// The rows of the history of the transactions of the identity `identity_id` from the time
/// `time` (`at >= time`), the newest first.
pub fn by_identity(conn: &Connection, identity_id: i64, since: &str) -> Result<Vec<HistoryRow>> {
    rows(
        conn,
        "t.identity_id = ?1 AND t.at >= ?2",
        params![identity_id, since],
    )
}

/// The rows of the history of the transactions of each identity with the name `name`, from
/// the time `time` (`at >= time`), the newest first.
pub fn by_identity_name(conn: &Connection, name: &str, since: &str) -> Result<Vec<HistoryRow>> {
    rows(
        conn,
        "t.identity_id IN (SELECT id FROM identities WHERE name = ?1) AND t.at >= ?2",
        params![name, since],
    )
}

/// The rows of the history of the block `block_id`, the newest first.
pub fn for_block(conn: &Connection, block_id: &BlockId) -> Result<Vec<HistoryRow>> {
    rows(conn, "h.block_id = ?1", params![block_id.0])
}

/// Tells whether a row of the history of the entity comes from a transaction with a `seq`
/// after `after_seq` and from an identity that differs from `identity_id`.
///
/// The entity is the block `block_id` when the caller gives one. Else it is the item
/// `item_id`. The result is `false` when the caller gives no entity.
pub fn changed_after_by_other(
    conn: &Connection,
    item_id: Option<ItemId>,
    block_id: Option<&BlockId>,
    after_seq: i64,
    identity_id: i64,
) -> Result<bool> {
    let (column, value) = match (block_id, item_id) {
        (Some(block_id), _) => ("h.block_id", SqlValue::Text(block_id.0.clone())),
        (None, Some(item_id)) => ("h.item_id", SqlValue::Integer(item_id.0)),
        (None, None) => return Ok(false),
    };
    let changed: i64 = conn
        .query_row(
            &format!(
                "SELECT EXISTS (
                    SELECT 1 FROM history h
                    JOIN transactions t ON t.seq = h.seq
                    WHERE t.seq > ?1 AND t.identity_id != ?2 AND {column} = ?3)"
            ),
            params![after_seq, identity_id, value],
            |row| row.get(0),
        )
        .internal()?;
    Ok(changed != 0)
}

/// The `limit` newest rows of the history.
pub fn latest(conn: &Connection, limit: u32) -> Result<Vec<HistoryRow>> {
    let mut stmt = conn
        .prepare(&format!("SELECT {COLUMNS} {FROM} {NEWEST_FIRST} LIMIT ?1"))
        .internal()?;
    let rows = stmt.query_map(params![limit], row_from_row).internal()?;
    let mut history = Vec::new();
    for row in rows {
        history.push(row.internal()?);
    }
    Ok(history)
}

/// Removes the rows of the history of the items `ids`: the rows with the item, and the rows
/// with a block of an item (the blocks are still in the table for the query). An empty
/// list changes nothing.
///
/// This is the only function of the crate that removes a row of the history. It is for
/// [`crate::repo::purge`] (FR-66).
pub fn delete_of_items(tx: &Transaction<'_>, ids: &[ItemId]) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let list = vec!["?"; ids.len()].join(", ");
    let values: Vec<SqlValue> = ids.iter().map(|id| SqlValue::Integer(id.0)).collect();
    tx.execute(
        &format!(
            "DELETE FROM history
             WHERE item_id IN ({list})
                OR block_id IN (SELECT id FROM blocks WHERE item_id IN ({list}))"
        ),
        params_from_iter(values.iter().chain(values.iter())),
    )
    .internal()?;
    Ok(())
}
