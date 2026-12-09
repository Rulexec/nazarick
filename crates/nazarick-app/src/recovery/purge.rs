//! `purge` (FR-66): the plan of the deleted items, and its apply.
//!
//! - [`plan_purge`] changes nothing: it lists the deleted items with the counts of their
//!   blocks and of their history rows.
//! - [`apply_purge`] makes a snapshot with the reason `Manual`, then removes each row of the
//!   items of the plan in one transaction.

use nazarick_core::error::{Error, Result};
use nazarick_core::model::{ItemId, Kind};
use nazarick_store::error_map::SqlResultExt;
use nazarick_store::repo::identities::HUMAN_ID;
use nazarick_store::repo::{items, purge};
use nazarick_store::rusqlite::types::Value as SqlValue;
use nazarick_store::rusqlite::{Connection, OptionalExtension, params_from_iter};
use nazarick_store::snapshot::SnapshotInfo;
use serde::{Deserialize, Serialize};

use crate::use_cases::UseCases;

/// The plan of `purge`: the deleted items and the counts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PurgePlan {
    /// The deleted items, in the order of the ids.
    pub items: Vec<PurgeItem>,
    /// The number of the blocks of these items.
    pub blocks: usize,
    /// The number of the history rows of these items: the rows with the id of an item, and
    /// the rows with the id of a block of an item.
    pub history_rows: usize,
    /// `true` when the plan was applied.
    pub applied: bool,
}

/// One deleted item of a plan of `purge`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PurgeItem {
    /// The id of the item.
    pub id: ItemId,
    /// The kind of the item.
    pub kind: Kind,
    /// The title of the item.
    pub title: String,
    /// The time of the deletion, as RFC 3339 text in UTC.
    pub deleted_at: String,
}

/// The result of the apply of a plan of `purge`. It has no form for JSON: the admin
/// operation `purge` makes its answer ([`crate::dto::PurgeAnswer`]) from its fields.
#[derive(Debug, Clone, PartialEq)]
pub struct PurgeResult {
    /// The plan, with `applied` = `true`.
    pub plan: PurgePlan,
    /// The snapshot that the apply made before the transaction.
    pub snapshot: Option<SnapshotInfo>,
    /// The number of the items that the apply removed.
    pub purged: usize,
}

/// Makes the plan of `purge` (FR-66). Changes nothing.
///
/// The plan has each item with `deleted_at`, in the order of the ids, with the number of its
/// blocks and the number of the history rows that go with the items.
pub fn plan_purge(conn: &Connection) -> Result<PurgePlan> {
    let mut plan = PurgePlan {
        items: Vec::new(),
        blocks: 0,
        history_rows: 0,
        applied: false,
    };
    let mut ids: Vec<ItemId> = Vec::new();
    for item in items::list(conn, items::ItemFilter::default())? {
        let Some(deleted_at) = item.deleted_at else {
            continue;
        };
        ids.push(item.id);
        plan.items.push(PurgeItem {
            id: item.id,
            kind: item.kind,
            title: item.title,
            deleted_at,
        });
    }
    if !ids.is_empty() {
        plan.blocks = count_blocks(conn, &ids)?;
        plan.history_rows = count_history_rows(conn, &ids)?;
    }
    Ok(plan)
}

/// The number of the blocks of the items `ids`.
pub fn count_blocks(conn: &Connection, ids: &[ItemId]) -> Result<usize> {
    count(
        conn,
        &format!(
            "SELECT COUNT(*) FROM blocks WHERE item_id IN ({})",
            placeholders(ids)
        ),
        ids.iter().map(|id| SqlValue::Integer(id.0)),
    )
}

/// The number of the history rows of the items `ids`: the rows with the id of an item, and
/// the rows with the id of a block of an item. The definition is the one of
/// `history::delete_of_items`.
pub fn count_history_rows(conn: &Connection, ids: &[ItemId]) -> Result<usize> {
    let list = placeholders(ids);
    count(
        conn,
        &format!(
            "SELECT COUNT(*) FROM history
             WHERE item_id IN ({list})
                OR block_id IN (SELECT id FROM blocks WHERE item_id IN ({list}))"
        ),
        ids.iter()
            .chain(ids.iter())
            .map(|id| SqlValue::Integer(id.0)),
    )
}

/// The placeholders of a list of ids: `?, ?, ?`.
fn placeholders(ids: &[ItemId]) -> String {
    vec!["?"; ids.len()].join(", ")
}

/// Runs a `COUNT(*)` with the values `values`.
fn count(
    conn: &Connection,
    sql: &str,
    values: impl IntoIterator<Item = SqlValue>,
) -> Result<usize> {
    let count: i64 = conn
        .query_row(sql, params_from_iter(values), |row| row.get(0))
        .internal()?;
    Ok(count as usize)
}

/// `true` when the item `id` is in the database with `deleted_at`.
fn deleted_now(conn: &Connection, id: ItemId) -> Result<bool> {
    let deleted: Option<bool> = conn
        .query_row(
            "SELECT deleted_at IS NOT NULL FROM items WHERE id = ?1",
            [id.0],
            |row| row.get(0),
        )
        .optional()
        .internal()?;
    Ok(deleted.unwrap_or(false))
}

/// Applies the plan `plan` (FR-66): the items of the plan that are deleted now go with
/// their blocks, their relations and their history rows, in one transaction.
///
/// The apply makes a snapshot with the reason `Manual` first. When the snapshot fails, the
/// purge does not start: the error is `internal`, and nothing changes. A plan with no item
/// makes no snapshot and no transaction. An item of the plan that is not deleted now (it
/// came back with `undelete`) stays, and it is not in `purged`. The ids of the purged items
/// never come back (`AUTOINCREMENT`).
pub fn apply_purge(use_cases: &UseCases, plan: &PurgePlan) -> Result<PurgeResult> {
    let mut result = PurgeResult {
        plan: PurgePlan {
            applied: true,
            ..plan.clone()
        },
        snapshot: None,
        purged: 0,
    };
    if plan.items.is_empty() {
        return Ok(result);
    }

    // 1. The snapshot. The purge does not start when it fails.
    let manager = use_cases.snapshots.as_ref().ok_or_else(|| {
        Error::internal(
            "The purge cannot make the snapshot: the config has no directory for the snapshots",
        )
    })?;
    let snapshot = manager
        .manual(&use_cases.store, use_cases.clock.as_ref())
        .map_err(|error| {
            Error::internal(format!(
                "The purge cannot make the snapshot: {}",
                error.message
            ))
        })?;
    result.snapshot = Some(snapshot);

    // 2. The transaction: one row in `transactions` for the human identity.
    let ids: Vec<ItemId> = plan.items.iter().map(|item| item.id).collect();
    result.purged = use_cases.store.write(HUMAN_ID, |tx, _| {
        let mut deleted: Vec<ItemId> = Vec::new();
        for id in &ids {
            if deleted_now(tx, *id)? {
                deleted.push(*id);
            }
        }
        purge::delete_items(tx, &deleted)?;
        Ok(deleted.len())
    })?;
    Ok(result)
}
