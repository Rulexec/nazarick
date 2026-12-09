//! The purge of items (FR-66): the removal of each row of the items from the database.
//!
//! The purge is for deleted items. It removes the blocks with their index rows and their
//! mentions, the relations, the tags, the import keys and the history rows of the items,
//! then the items. The history rows go through [`history::delete_of_items`], the only
//! function that removes a row of the history. The ids of the items and of the blocks are
//! never used again: `items.id` has `AUTOINCREMENT`, and the history keeps the ids of the
//! blocks that it had.

use nazarick_core::error::Result;
use nazarick_core::model::ItemId;
use rusqlite::types::Value as SqlValue;
use rusqlite::{Transaction, params_from_iter};

use crate::error_map::SqlResultExt;
use crate::repo::{history, index};

/// Removes each row of the items `ids` from the database.
///
/// The function takes the index rows of the blocks of the items out first: the counts of
/// `vocab` and of `vocab_stems` follow. Then it removes the history rows of the items (the
/// rows with the id of an item, and the rows with the id of a block of an item), the
/// mentions, the relations from and to the items (in `relations` and in
/// `dangling_relations`), the blocks, the tags, the import keys, and the items. An empty
/// list changes nothing.
pub fn delete_items(tx: &Transaction<'_>, ids: &[ItemId]) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let list = vec!["?"; ids.len()].join(", ");
    let values: Vec<SqlValue> = ids.iter().map(|id| SqlValue::Integer(id.0)).collect();
    let twice = || values.iter().chain(values.iter());

    // 1. The index rows of the blocks, with the rows of their mentions.
    let rowids = {
        let mut stmt = tx
            .prepare(&format!(
                "SELECT rowid FROM blocks WHERE item_id IN ({list}) ORDER BY rowid"
            ))
            .internal()?;
        let rows = stmt
            .query_map(params_from_iter(values.iter()), |row| row.get::<_, i64>(0))
            .internal()?;
        rows.collect::<rusqlite::Result<Vec<i64>>>().internal()?
    };
    for rowid in rowids {
        index::unindex_block(tx, rowid)?;
    }

    // 2. The history rows of the items and of their blocks. The blocks are still in the
    //    table for the query of the function.
    history::delete_of_items(tx, ids)?;

    // 3. The mentions.
    remove(
        tx,
        &format!("DELETE FROM item_mentions WHERE item_id IN ({list})"),
        &values,
    )?;
    remove(
        tx,
        &format!(
            "DELETE FROM block_mentions
             WHERE block_id IN (SELECT id FROM blocks WHERE item_id IN ({list}))"
        ),
        &values,
    )?;

    // 4. The relations, from and to the items.
    remove(
        tx,
        &format!("DELETE FROM relations WHERE from_item IN ({list}) OR to_item IN ({list})"),
        twice(),
    )?;
    remove(
        tx,
        &format!(
            "DELETE FROM dangling_relations WHERE from_item IN ({list}) OR to_item IN ({list})"
        ),
        twice(),
    )?;

    // 5. The blocks, the tags, the import keys, then the items.
    remove(
        tx,
        &format!("DELETE FROM blocks WHERE item_id IN ({list})"),
        &values,
    )?;
    remove(
        tx,
        &format!("DELETE FROM item_tags WHERE item_id IN ({list})"),
        &values,
    )?;
    remove(
        tx,
        &format!("DELETE FROM import_keys WHERE item_id IN ({list})"),
        &values,
    )?;
    remove(
        tx,
        &format!("DELETE FROM items WHERE id IN ({list})"),
        &values,
    )
}

/// Runs a DELETE of the purge with the values `values` for the placeholders.
fn remove<'a>(
    tx: &Transaction<'_>,
    sql: &str,
    values: impl IntoIterator<Item = &'a SqlValue>,
) -> Result<()> {
    tx.execute(sql, params_from_iter(values)).internal()?;
    Ok(())
}
