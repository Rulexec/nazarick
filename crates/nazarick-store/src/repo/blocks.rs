//! The repository of the blocks: the table `blocks`, with the maintenance of the full-text
//! index.
//!
//! The store builds the index when it writes a block (decision 1 of the grand plan). Thus
//! each write of this module keeps the index of [`crate::repo::index`] in agreement with the
//! table `blocks`:
//!
//! - [`insert`] builds the index row of the new block and its rows of mentions. The index
//!   row of the first block of an item (position 0) has the title and the meta fields of the
//!   item; when a new block takes the position 0, the old first block loses them.
//! - [`replace`] builds the index of the block again when the Markdown changes. The origin
//!   and the gate are not in the index.
//! - [`delete`] takes the index of the block out. When the first block leaves, the new
//!   first block gets the title and the meta fields of the item.
//! - Each write that changes the Markdown of a page sets `items.token_count`: the count of
//!   the tokens of the page ([`refresh_token_count`]).
//!
//! Each function takes `&Connection` for a read and `&Transaction` for a write. The times
//! are RFC 3339 text in UTC; the caller gives the time of a write in `now`. After each
//! write, the positions of a page are `0` to `n - 1` in the order of the page.

use std::collections::HashMap;

use nazarick_core::blocks::render_with_ids;
use nazarick_core::error::{Error, Result};
use nazarick_core::model::{Block, BlockId, BlockKind, Gap, ItemId, Origin};
use nazarick_text::token_count;
use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, Row, Transaction, params, params_from_iter};

use crate::error_map::{SqlResultExt, json, optional};
use crate::repo::{index, items};

/// The columns of a block, in the order of [`block_from_row`]. The gate of a block is the
/// label of its gate.
const COLUMNS: &str = "b.id, b.item_id, b.position, b.kind, b.gap_before, b.markdown, \
     g.label, b.origin, b.created_at, b.updated_at";

/// The SQL of a query of blocks with the condition `condition` after `WHERE`.
fn select(condition: &str) -> String {
    format!(
        "SELECT {COLUMNS} FROM blocks b LEFT JOIN gates g ON g.id = b.gate_id WHERE {condition}"
    )
}

/// The block of one row of [`COLUMNS`].
fn block_from_row(row: &Row<'_>) -> rusqlite::Result<Block> {
    let kind: String = row.get(3)?;
    let gap_before: String = row.get(4)?;
    let origin: String = row.get(7)?;
    // The error for a value of a column that is not of the model.
    let bad = |index: usize, name: &str, text: String| {
        rusqlite::Error::FromSqlConversionFailure(
            index,
            rusqlite::types::Type::Text,
            format!("The database has a value that is not of the model: `{name}` is `{text}`")
                .into(),
        )
    };
    Ok(Block {
        id: BlockId(row.get(0)?),
        item_id: ItemId(row.get(1)?),
        position: row.get(2)?,
        kind: BlockKind::parse(&kind).ok_or_else(|| bad(3, "kind", kind))?,
        gap_before: Gap::parse(&gap_before).ok_or_else(|| bad(4, "gap_before", gap_before))?,
        markdown: row.get(5)?,
        gate: row.get(6)?,
        origin: serde_json::from_str(&origin).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                7,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

/// Reads the blocks of a query of [`select`].
fn query_blocks(conn: &Connection, sql: &str, params: impl rusqlite::Params) -> Result<Vec<Block>> {
    let mut stmt = conn.prepare(sql).internal()?;
    let rows = stmt.query_map(params, block_from_row).internal()?;
    let mut blocks = Vec::new();
    for row in rows {
        blocks.push(row.internal()?);
    }
    Ok(blocks)
}

/// Makes the text of the JSON of the origin of a block.
fn encode_origin(origin: &Origin) -> Result<String> {
    serde_json::to_string(origin)
        .map_err(|error| json("The store cannot write the origin of a block", error))
}

/// A block before its insert. `now` is the time of the creation and of the last change.
#[derive(Debug, Clone, PartialEq)]
pub struct NewBlock {
    /// The id of the block: the caller draws it with [`crate::ids::next_block_id`].
    pub id: BlockId,
    /// The item that has the block on its page.
    pub item_id: ItemId,
    /// The position of the block on the page, from 0.
    pub position: i64,
    /// The kind of the block.
    pub kind: BlockKind,
    /// The empty space before the block.
    pub gap_before: Gap,
    /// The markup of the block, with its indentation.
    pub markdown: String,
    /// The id of the gate of the block, or `None`.
    pub gate_id: Option<i64>,
    /// Who wrote the block.
    pub origin: Origin,
    /// The time of the insert.
    pub now: String,
}

/// The changes of a block. Each field is `None` when the change does not touch it. `gate_id`
/// is `Some(None)` when the change removes the gate.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockChanges {
    /// The new Markdown.
    pub markdown: Option<String>,
    /// The new kind.
    pub kind: Option<BlockKind>,
    /// The new empty space before the block.
    pub gap_before: Option<Gap>,
    /// The new gate: `None` for no change, `Some(None)` for no gate.
    pub gate_id: Option<Option<i64>>,
    /// The new origin.
    pub origin: Option<Origin>,
    /// The time of the change.
    pub now: String,
}

/// Where a block is: its rowid, its item, its position on the page and its Markdown.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Place {
    rowid: i64,
    item_id: ItemId,
    position: i64,
    markdown: String,
}

/// The place of the block `block_id`, or `None` when the database does not have it.
fn place(conn: &Connection, block_id: &BlockId) -> Result<Option<Place>> {
    optional(conn.query_row(
        "SELECT rowid, item_id, position, markdown FROM blocks WHERE id = ?1",
        params![block_id.0],
        |row| {
            Ok(Place {
                rowid: row.get(0)?,
                item_id: ItemId(row.get(1)?),
                position: row.get(2)?,
                markdown: row.get(3)?,
            })
        },
    ))
}

/// The place of the block `block_id`, or `not_found` when the database does not have it.
fn existing(conn: &Connection, block_id: &BlockId) -> Result<Place> {
    place(conn, block_id)?.ok_or_else(|| Error::not_found("block", block_id))
}

/// The number of blocks of the page of the item `item_id`.
fn count_of(conn: &Connection, item_id: ItemId) -> Result<i64> {
    conn.query_row(
        "SELECT COUNT(*) FROM blocks WHERE item_id = ?1",
        params![item_id.0],
        |row| row.get(0),
    )
    .internal()
}

/// Moves the blocks of the page `item_id` that are at the position `from` or after up by one
/// position: one row at a time, from the last block. The unique index
/// `blocks_item_position` does not permit two blocks with one position.
fn shift_up(tx: &Transaction<'_>, item_id: ItemId, from: i64) -> Result<()> {
    let ids = ids_from(
        tx,
        "SELECT id FROM blocks WHERE item_id = ?1 AND position >= ?2 ORDER BY position DESC",
        from,
        item_id,
    )?;
    for id in ids {
        tx.execute(
            "UPDATE blocks SET position = position + 1 WHERE id = ?1",
            params![id],
        )
        .internal()?;
    }
    Ok(())
}

/// Moves the blocks of the page `item_id` that are after the position `from` down by one
/// position: one row at a time, from the first block.
fn shift_down(tx: &Transaction<'_>, item_id: ItemId, from: i64) -> Result<()> {
    let ids = ids_from(
        tx,
        "SELECT id FROM blocks WHERE item_id = ?1 AND position > ?2 ORDER BY position",
        from,
        item_id,
    )?;
    for id in ids {
        tx.execute(
            "UPDATE blocks SET position = position - 1 WHERE id = ?1",
            params![id],
        )
        .internal()?;
    }
    Ok(())
}

/// The ids of the blocks that the query `sql` gives for the item `item_id` and the
/// position `from`.
fn ids_from(tx: &Transaction<'_>, sql: &str, from: i64, item_id: ItemId) -> Result<Vec<String>> {
    let mut stmt = tx.prepare(sql).internal()?;
    let rows = stmt
        .query_map(params![item_id.0, from], |row| row.get::<_, String>(0))
        .internal()?;
    let mut ids = Vec::new();
    for row in rows {
        ids.push(row.internal()?);
    }
    Ok(ids)
}

/// The rowid of the block `block_id`. The function gives an error when the database does
/// not have the block.
fn rowid_of(conn: &Connection, block_id: &BlockId) -> Result<i64> {
    optional(conn.query_row(
        "SELECT rowid FROM blocks WHERE id = ?1",
        params![block_id.0],
        |row| row.get(0),
    ))?
    .ok_or_else(|| Error::internal(format!("The block {block_id} is not in the table `blocks`")))
}

/// Builds the index of the block `block_id` with the rowid `rowid`. The block is at the
/// position `position` of the page of the item `item_id`.
fn build_index(
    tx: &Transaction<'_>,
    rowid: i64,
    block_id: &BlockId,
    item_id: ItemId,
    position: i64,
    markdown: &str,
) -> Result<()> {
    let item = items::get(tx, item_id)?
        .ok_or_else(|| Error::internal(format!("The item {item_id} is missing")))?;
    index::index_block(
        tx,
        rowid,
        &index::columns(&item, &item.tags, position, markdown),
    )?;
    index::index_block_mentions(tx, block_id, markdown)
}

/// Inserts the block `new` on its page and returns it.
///
/// The block takes the position `position` of [`NewBlock`]. A position below 0 is 0. A
/// position above the number of blocks of the page is that number: the block is the last of
/// the page. The blocks after the insertion point move up by one position. After the
/// insert, the positions of the page are `0` to `n - 1`.
///
/// The function builds the index of the block with the title and the meta fields of the
/// item when the block is at the position 0. In that case the old first block, now at the
/// position 1, loses the title and the meta columns of its index row.
pub fn insert(tx: &Transaction<'_>, new: NewBlock) -> Result<Block> {
    let count = count_of(tx, new.item_id)?;
    let position = new.position.clamp(0, count);
    shift_up(tx, new.item_id, position)?;
    tx.execute(
        "INSERT INTO blocks (id, item_id, position, kind, gap_before, markdown, gate_id, origin, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
        params![
            new.id.0,
            new.item_id.0,
            position,
            new.kind.as_str(),
            new.gap_before.as_str(),
            new.markdown,
            new.gate_id,
            encode_origin(&new.origin)?,
            new.now,
        ],
    )
    .internal()?;
    let rowid = rowid_of(tx, &new.id)?;
    build_index(tx, rowid, &new.id, new.item_id, position, &new.markdown)?;
    if position == 0 && count > 0 {
        // The old first block is at the position 1.
        if let Some(old_first) = rowid_at(tx, new.item_id, 1)? {
            index::clear_title_and_meta(tx, old_first)?;
        }
    }
    refresh_token_count(tx, new.item_id)?;
    get(tx, &new.id)?
        .ok_or_else(|| Error::internal(format!("The block {} is missing after its insert", new.id)))
}

/// The blocks of the page of the item `item_id`, in the order of the positions.
pub fn list(conn: &Connection, item_id: ItemId) -> Result<Vec<Block>> {
    query_blocks(
        conn,
        &select("b.item_id = ?1 ORDER BY b.position"),
        params![item_id.0],
    )
}

/// The ids of the blocks of the page of the item `item_id`, in the order of the positions.
pub fn list_ids(conn: &Connection, item_id: ItemId) -> Result<Vec<BlockId>> {
    let mut stmt = conn
        .prepare("SELECT id FROM blocks WHERE item_id = ?1 ORDER BY position")
        .internal()?;
    let rows = stmt
        .query_map(params![item_id.0], |row| {
            row.get::<_, String>(0).map(BlockId)
        })
        .internal()?;
    let mut ids = Vec::new();
    for row in rows {
        ids.push(row.internal()?);
    }
    Ok(ids)
}

/// The block with the id `block_id`, or `None` when the database does not have it.
pub fn get(conn: &Connection, block_id: &BlockId) -> Result<Option<Block>> {
    optional(conn.query_row(&select("b.id = ?1"), params![block_id.0], block_from_row))
}

/// The blocks with the ids `block_ids`, in the order of `block_ids`. An id that the database
/// does not have is not in the result.
pub fn get_many(conn: &Connection, block_ids: &[BlockId]) -> Result<Vec<Block>> {
    if block_ids.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = vec!["?"; block_ids.len()].join(", ");
    let sql = select(&format!(
        "b.id IN ({placeholders}) ORDER BY b.item_id, b.position"
    ));
    let values: Vec<SqlValue> = block_ids
        .iter()
        .map(|id| SqlValue::Text(id.0.clone()))
        .collect();
    let mut found: HashMap<BlockId, Block> = query_blocks(conn, &sql, params_from_iter(values))?
        .into_iter()
        .map(|block| (block.id.clone(), block))
        .collect();
    let mut blocks = Vec::new();
    for id in block_ids {
        if let Some(block) = found.remove(id) {
            blocks.push(block);
        }
    }
    Ok(blocks)
}

/// The Markdown of the blocks with the kind `heading` of the page of the item `item_id` at
/// a position below `position`, in the order of the positions.
pub fn headings_before(conn: &Connection, item_id: ItemId, position: i64) -> Result<Vec<String>> {
    let mut stmt = conn
        .prepare(
            "SELECT markdown FROM blocks
             WHERE item_id = ?1 AND position < ?2 AND kind = 'heading'
             ORDER BY position",
        )
        .internal()?;
    let rows = stmt
        .query_map(params![item_id.0, position], |row| row.get(0))
        .internal()?;
    let mut headings = Vec::new();
    for row in rows {
        headings.push(row.internal()?);
    }
    Ok(headings)
}

/// Changes the block `block_id`: each part of `changes`, and `updated_at`.
///
/// When the Markdown changes, the function takes the old index of the block out and builds
/// the new index, with the mentions. A block at the position 0 keeps the title and the meta
/// columns of its index row. The origin and the gate are not in the index. The function
/// returns `not_found` when the database does not have the block.
pub fn replace(tx: &Transaction<'_>, block_id: &BlockId, changes: BlockChanges) -> Result<()> {
    let place = existing(tx, block_id)?;
    tx.execute(
        "UPDATE blocks SET
            markdown = COALESCE(?1, markdown),
            kind = COALESCE(?2, kind),
            gap_before = COALESCE(?3, gap_before),
            gate_id = CASE WHEN ?4 THEN ?5 ELSE gate_id END,
            origin = COALESCE(?6, origin),
            updated_at = ?7
         WHERE id = ?8",
        params![
            changes.markdown,
            changes.kind.as_ref().map(BlockKind::as_str),
            changes.gap_before.as_ref().map(Gap::as_str),
            changes.gate_id.is_some(),
            changes.gate_id.flatten(),
            changes.origin.as_ref().map(encode_origin).transpose()?,
            changes.now,
            block_id.0,
        ],
    )
    .internal()?;
    if let Some(markdown) = &changes.markdown
        && markdown != &place.markdown
    {
        index::unindex_block(tx, place.rowid)?;
        build_index(
            tx,
            place.rowid,
            block_id,
            place.item_id,
            place.position,
            markdown,
        )?;
    }
    if changes.markdown.is_some() || changes.kind.is_some() || changes.gap_before.is_some() {
        refresh_token_count(tx, place.item_id)?;
    }
    Ok(())
}

/// Deletes the block `block_id`, with its index and its mentions.
///
/// The blocks after the deleted block move down by one position. When the deleted block was
/// at the position 0 and the page still has a block, the new first block gets the title and
/// the meta fields of the item in its index row. The function returns `not_found` when the
/// database does not have the block.
pub fn delete(tx: &Transaction<'_>, block_id: &BlockId) -> Result<()> {
    let place = existing(tx, block_id)?;
    index::unindex_block(tx, place.rowid)?;
    tx.execute("DELETE FROM blocks WHERE id = ?1", params![block_id.0])
        .internal()?;
    shift_down(tx, place.item_id, place.position)?;
    if place.position == 0 {
        // The new first block gets the title and the meta fields of the item.
        items::refresh_index(tx, place.item_id)?;
    }
    refresh_token_count(tx, place.item_id)?;
    Ok(())
}

/// Sets the gate of the block `block_id`: the id of a gate, or `None` for no gate. The
/// function changes `gate_id` only. It returns `not_found` when the database does not have
/// the block.
pub fn set_gate(tx: &Transaction<'_>, block_id: &BlockId, gate_id: Option<i64>) -> Result<()> {
    let changed = tx
        .execute(
            "UPDATE blocks SET gate_id = ?1 WHERE id = ?2",
            params![gate_id, block_id.0],
        )
        .internal()?;
    if changed == 0 {
        return Err(Error::not_found("block", block_id));
    }
    Ok(())
}

/// The blocks with the gate `gate_id`, in the order of the items and of the positions.
pub fn list_by_gate(conn: &Connection, gate_id: i64) -> Result<Vec<Block>> {
    query_blocks(
        conn,
        &select("b.gate_id = ?1 ORDER BY b.item_id, b.position"),
        params![gate_id],
    )
}

/// The number of blocks with the gate `gate_id`.
pub fn count_by_gate(conn: &Connection, gate_id: i64) -> Result<i64> {
    conn.query_row(
        "SELECT COUNT(*) FROM blocks WHERE gate_id = ?1",
        params![gate_id],
        |row| row.get(0),
    )
    .internal()
}

/// The first block of the page of the item `item_id`, or `None` when the page has no block.
pub fn first(conn: &Connection, item_id: ItemId) -> Result<Option<Block>> {
    optional(conn.query_row(
        &select("b.item_id = ?1 ORDER BY b.position LIMIT 1"),
        params![item_id.0],
        block_from_row,
    ))
}

/// The rowid of the first block of the page of the item `item_id`, or `None` when the page
/// has no block. The rowid of a block is the rowid of its index rows.
pub fn first_rowid(conn: &Connection, item_id: ItemId) -> Result<Option<i64>> {
    optional(conn.query_row(
        "SELECT rowid FROM blocks WHERE item_id = ?1 ORDER BY position LIMIT 1",
        params![item_id.0],
        |row| row.get(0),
    ))
}

/// The rowid of the block of the page `item_id` at the position `position`, or `None`.
fn rowid_at(conn: &Connection, item_id: ItemId, position: i64) -> Result<Option<i64>> {
    optional(conn.query_row(
        "SELECT rowid FROM blocks WHERE item_id = ?1 AND position = ?2",
        params![item_id.0, position],
        |row| row.get(0),
    ))
}

/// The position of the blocks that [`set_positions`] moves away: above each position of a
/// page.
const PARKED_POSITION: i64 = 1_000_000_000;

/// Puts the blocks `order` of the page of the item `item_id` in that order: the block at
/// the index `index` of `order` gets the position `index`.
///
/// `order` has each id one time, and each id is a block of the item. The function is for
/// the recovery (`restore`), which rebuilds the order of a page from the history. The
/// first pass moves each block away from the positions of the page, because the unique
/// index `blocks_item_position` permits no double position during the change. When the
/// first block of the page changes, the search index follows.
pub fn set_positions(tx: &Transaction<'_>, item_id: ItemId, order: &[BlockId]) -> Result<()> {
    for (index, block_id) in order.iter().enumerate() {
        tx.execute(
            "UPDATE blocks SET position = ?2 WHERE id = ?1 AND item_id = ?3",
            params![block_id.0, PARKED_POSITION + index as i64, item_id.0],
        )
        .internal()?;
    }
    for (index, block_id) in order.iter().enumerate() {
        tx.execute(
            "UPDATE blocks SET position = ?2 WHERE id = ?1",
            params![block_id.0, index as i64],
        )
        .internal()?;
    }
    items::refresh_index(tx, item_id)?;
    refresh_token_count(tx, item_id)
}

/// The count of the tokens of the page of the blocks `blocks`, in the order of the list: the
/// count of the Markdown that [`render_with_ids`] makes, with the marker lines. It is the
/// count of the format `markdown` of `get_item`. [`refresh_token_count`] writes it in the
/// column of the item; a caller that has the blocks of an old version of an item uses it on
/// these blocks.
pub fn page_token_count(blocks: &[Block]) -> usize {
    token_count(&render_with_ids(blocks))
}

/// Sets `items.token_count` of the item `item_id` from its page: the count of the tokens of
/// the blocks of the item, in the order of the positions. Each write of this module that
/// changes the Markdown of the page calls the function. The version and the time of the item
/// do not change: the write that calls the function changes them when it must.
pub fn refresh_token_count(tx: &Transaction<'_>, item_id: ItemId) -> Result<()> {
    let count = page_token_count(&list(tx, item_id)?);
    items::set_token_count(tx, item_id, count)
}

/// `true` when the database has a block with the id `block_id`.
pub fn id_exists(conn: &Connection, block_id: &BlockId) -> Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM blocks WHERE id = ?1)",
        params![block_id.0],
        |row| row.get(0),
    )
    .internal()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::migrate;

    const NOW: &str = "2026-11-26T10:00:00.000Z";

    /// A database in memory with the current schema, one identity, one item (the id 1) and
    /// one open gate (the id 1).
    fn open() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate::apply(&mut conn, None).unwrap();
        conn.execute_batch(
            "INSERT INTO gates (id, label, state, created_at)
                 VALUES (1, 'g1', 'open', '2026-11-26T10:00:00.000Z');
             INSERT INTO identities (id, name, workspace, created_at, last_used_at, token_hash)
                 VALUES (1, 'ada', 'host', '2026-11-26T10:00:00.000Z', '2026-11-26T10:00:00.000Z', X'00');
             INSERT INTO items (kind, slug, title, status, created_at, updated_at)
                 VALUES ('task', 'a', 'A', 'Initial', '2026-11-26T10:00:00.000Z', '2026-11-26T10:00:00.000Z');",
        )
        .unwrap();
        conn
    }

    /// A paragraph with the id `id` at the position `position` of the item 1.
    fn new_block(id: &str, position: i64, markdown: &str) -> NewBlock {
        NewBlock {
            id: BlockId(id.to_string()),
            item_id: ItemId(1),
            position,
            kind: BlockKind::Paragraph,
            gap_before: if position == 0 {
                Gap::Blank
            } else {
                Gap::Newline
            },
            markdown: markdown.to_string(),
            gate_id: None,
            origin: Origin::Human,
            now: NOW.to_string(),
        }
    }

    /// `token_count` of the item 1.
    fn count(conn: &Connection) -> i64 {
        items::get(conn, ItemId(1)).unwrap().unwrap().token_count
    }

    /// `page_token_count` of the page of the item 1, as the column of the item has it.
    fn page_count(conn: &Connection) -> i64 {
        page_token_count(&list(conn, ItemId(1)).unwrap()) as i64
    }

    #[test]
    fn insert_replace_and_delete_keep_the_count_of_the_item() -> Result<()> {
        let mut conn = open();
        let tx = conn.transaction().unwrap();

        insert(&tx, new_block("abcd1234", 0, "# Title"))?;
        assert_eq!(count(&tx), page_count(&tx));

        let second = insert(&tx, new_block("wxyz5678", 1, "One paragraph."))?;
        let before = count(&tx);
        assert_eq!(before, page_count(&tx));

        // A longer Markdown: the count grows.
        replace(
            &tx,
            &second.id,
            BlockChanges {
                markdown: Some(
                    "One paragraph, then a second sentence with more words.".to_string(),
                ),
                ..no_change()
            },
        )?;
        let longer = count(&tx);
        assert!(longer > before);
        assert_eq!(longer, page_count(&tx));

        // The same Markdown: the count does not change.
        replace(
            &tx,
            &second.id,
            BlockChanges {
                markdown: Some(
                    "One paragraph, then a second sentence with more words.".to_string(),
                ),
                ..no_change()
            },
        )?;
        assert_eq!(count(&tx), longer);

        // The gate is not in the page.
        set_gate(&tx, &second.id, Some(1))?;
        assert_eq!(count(&tx), longer);

        delete(&tx, &BlockId("abcd1234".to_string()))?;
        assert_eq!(count(&tx), page_count(&tx));
        assert_eq!(list(&tx, ItemId(1))?.len(), 1);
        assert!(count(&tx) < longer);
        Ok(())
    }

    /// The changes of a block that change its time only.
    fn no_change() -> BlockChanges {
        BlockChanges {
            markdown: None,
            kind: None,
            gap_before: None,
            gate_id: None,
            origin: None,
            now: NOW.to_string(),
        }
    }
}
