//! The repository of the import keys: the table `import_keys`.
//!
//! An import key is the pair (source, key) of a file of an import. It gives the item of the
//! file, and the SHA-256 of the file of the last import.

use nazarick_core::error::Result;
use nazarick_core::model::ItemId;
use rusqlite::{Connection, Row, Transaction, params};

use crate::error_map::{SqlResultExt, optional};

/// One row of `import_keys`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportKeyRow {
    /// The name of the import source.
    pub source: String,
    /// The key of the file in the source.
    pub key: String,
    /// The item of the file.
    pub item_id: ItemId,
    /// The SHA-256 of the file of the last import, or `None`.
    pub hash: Option<String>,
}

/// The row of one line of the table.
fn row_from_row(row: &Row<'_>) -> rusqlite::Result<ImportKeyRow> {
    Ok(ImportKeyRow {
        source: row.get(0)?,
        key: row.get(1)?,
        item_id: ItemId(row.get(2)?),
        hash: row.get(3)?,
    })
}

/// The row of the key `key` of the source `source`, or `None` when the database does not have
/// it.
pub fn get(conn: &Connection, source: &str, key: &str) -> Result<Option<ImportKeyRow>> {
    optional(conn.query_row(
        "SELECT source, key, item_id, hash FROM import_keys WHERE source = ?1 AND key = ?2",
        params![source, key],
        row_from_row,
    ))
}

/// Puts the key `key` of the source `source` for the item `item_id`, with the hash `hash`.
/// A row of the key that exists takes the new item and the new hash.
pub fn put(
    tx: &Transaction<'_>,
    source: &str,
    key: &str,
    item_id: ItemId,
    hash: Option<&str>,
) -> Result<()> {
    tx.execute(
        "INSERT INTO import_keys (source, key, item_id, hash) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (source, key) DO UPDATE SET item_id = ?3, hash = ?4",
        params![source, key, item_id.0, hash],
    )
    .internal()?;
    Ok(())
}

/// Removes the key `key` of the source `source`. A key that the database does not have is not
/// an error.
pub fn remove(tx: &Transaction<'_>, source: &str, key: &str) -> Result<()> {
    tx.execute(
        "DELETE FROM import_keys WHERE source = ?1 AND key = ?2",
        params![source, key],
    )
    .internal()?;
    Ok(())
}

/// The rows of each key of the source `source`, in the order of the keys.
pub fn all_of(conn: &Connection, source: &str) -> Result<Vec<ImportKeyRow>> {
    let mut stmt = conn
        .prepare(
            "SELECT source, key, item_id, hash FROM import_keys WHERE source = ?1 ORDER BY key",
        )
        .internal()?;
    let rows = stmt.query_map(params![source], row_from_row).internal()?;
    let mut rows_out = Vec::new();
    for row in rows {
        rows_out.push(row.internal()?);
    }
    Ok(rows_out)
}
