//! The repository of the gates: the table `gates`.
//!
//! A gate is a label for the blocks that are not in trunk (FR-20). An identity picks one
//! gate. A block has one gate, or no gate after the release of its gate.

use nazarick_core::error::{Error, Result};
use nazarick_core::model::{GateState, Identity};
use rusqlite::types::Type;
use rusqlite::{Connection, Row, Transaction, params};

use crate::error_map::{SqlResultExt, optional};
use crate::repo::identities;

/// The columns of a gate, in the order of [`gate_from_row`].
const COLUMNS: &str = "g.id, g.label, g.state, g.created_at, g.closed_at";

/// One gate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gate {
    /// The id of the gate.
    pub id: i64,
    /// The label of the gate. It is unique.
    pub label: String,
    /// The state of the gate.
    pub state: GateState,
    /// The time of the creation of the gate.
    pub created_at: String,
    /// The time of the close of the gate: `None` when the gate is open.
    pub closed_at: Option<String>,
}

/// One gate with the numbers and the times that the list of the gates gives (FR-20).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateRow {
    /// The gate.
    pub gate: Gate,
    /// The number of blocks that have the gate.
    pub block_count: i64,
    /// The number of items that have a block with the gate.
    pub item_count: i64,
    /// The identities that picked the gate, in the order of their ids.
    pub identities: Vec<Identity>,
    /// The earliest creation time of the blocks with the gate. An empty string when the
    /// gate has no block.
    pub first_write: String,
    /// The latest change time of the blocks with the gate. An empty string when the gate
    /// has no block.
    pub last_write: String,
}

/// The gate of one row of [`COLUMNS`].
fn gate_from_row(row: &Row<'_>) -> rusqlite::Result<Gate> {
    let state: String = row.get(2)?;
    Ok(Gate {
        id: row.get(0)?,
        label: row.get(1)?,
        state: GateState::parse(&state).ok_or_else(|| {
            rusqlite::Error::FromSqlConversionFailure(
                2,
                Type::Text,
                format!("The database has a gate with a state that is not of the model: `{state}`")
                    .into(),
            )
        })?,
        created_at: row.get(3)?,
        closed_at: row.get(4)?,
    })
}

/// The gate with the id `id`, or `None` when the database does not have it.
fn by_id(conn: &Connection, id: i64) -> Result<Option<Gate>> {
    optional(conn.query_row(
        &format!("SELECT {COLUMNS} FROM gates g WHERE g.id = ?1"),
        params![id],
        gate_from_row,
    ))
}

/// The time of the close of a gate in the state `state` at the time `now`: `None` when the
/// gate is open.
fn closed_at(now: &str, state: GateState) -> Option<String> {
    (state != GateState::Open).then(|| now.to_string())
}

/// Inserts a gate with the label `label` in the state `state`, and returns it.
///
/// The label is unique: a label that exists gives an error. `now` is the time of the creation.
/// A gate that is not open has that time as its time of close.
pub fn insert(tx: &Transaction<'_>, label: &str, state: GateState, now: &str) -> Result<Gate> {
    tx.execute(
        "INSERT INTO gates (label, state, created_at, closed_at) VALUES (?1, ?2, ?3, ?4)",
        params![label, state.as_str(), now, closed_at(now, state)],
    )
    .internal()?;
    by_id(tx, tx.last_insert_rowid())?
        .ok_or_else(|| Error::internal("The gate is missing after its insert"))
}

/// The gate with the label `label`, or `None` when the database does not have it.
pub fn get_by_label(conn: &Connection, label: &str) -> Result<Option<Gate>> {
    optional(conn.query_row(
        &format!("SELECT {COLUMNS} FROM gates g WHERE g.label = ?1"),
        params![label],
        gate_from_row,
    ))
}

/// Puts the gate `id` in the state `state` at the time `now`.
///
/// A gate that is not open gets `now` as its time of close. An open gate has no time of
/// close. A gate that does not exist changes nothing.
pub fn set_state(tx: &Transaction<'_>, id: i64, state: GateState, now: &str) -> Result<()> {
    tx.execute(
        "UPDATE gates SET state = ?2, closed_at = ?3 WHERE id = ?1",
        params![id, state.as_str(), closed_at(now, state)],
    )
    .internal()?;
    Ok(())
}

/// The gates in the state `state` (each gate when `state` is `None`), by label.
///
/// With `branch`, the result keeps the gates that an identity of that branch picked. Each
/// row has the number of its blocks, the number of the items that have a block with the
/// gate, the identities that picked the gate, and the earliest creation time and the latest
/// change time of its blocks.
pub fn list(
    conn: &Connection,
    state: Option<GateState>,
    branch: Option<&str>,
) -> Result<Vec<GateRow>> {
    let rows = {
        let mut stmt = conn
            .prepare(
                "SELECT g.id, g.label, g.state, g.created_at, g.closed_at,
                        COUNT(b.id), COUNT(DISTINCT b.item_id), MIN(b.created_at), MAX(b.updated_at)
                 FROM gates g
                 LEFT JOIN blocks b ON b.gate_id = g.id
                 WHERE (?1 IS NULL OR g.state = ?1)
                   AND (?2 IS NULL OR EXISTS (
                        SELECT 1 FROM identities i
                        WHERE i.gate_id = g.id AND i.branch = ?2))
                 GROUP BY g.id
                 ORDER BY g.label",
            )
            .internal()?;
        let rows = stmt
            .query_map(
                params![state.as_ref().map(GateState::as_str), branch],
                |row| {
                    Ok((
                        gate_from_row(row)?,
                        row.get::<_, i64>(5)?,
                        row.get::<_, i64>(6)?,
                        row.get::<_, Option<String>>(7)?,
                        row.get::<_, Option<String>>(8)?,
                    ))
                },
            )
            .internal()?;
        rows.collect::<rusqlite::Result<Vec<_>>>().internal()?
    };

    let mut gates = Vec::new();
    for (gate, block_count, item_count, first_write, last_write) in rows {
        gates.push(GateRow {
            identities: identities::by_gate(conn, gate.id)?,
            gate,
            block_count,
            item_count,
            first_write: first_write.unwrap_or_default(),
            last_write: last_write.unwrap_or_default(),
        });
    }
    Ok(gates)
}

/// Gives the gate `to_id` to each identity that picked the gate `from_id`.
///
/// The blocks with the gate `from_id` keep their gate.
pub fn merge_identities(tx: &Transaction<'_>, from_id: i64, to_id: i64) -> Result<()> {
    tx.execute(
        "UPDATE identities SET gate_id = ?2 WHERE gate_id = ?1",
        params![from_id, to_id],
    )
    .internal()?;
    Ok(())
}
