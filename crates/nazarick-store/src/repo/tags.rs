//! The repository of the tags: the table `item_tags`.
//!
//! A tag of an item is one row of `item_tags`. The functions read the tags in the order of
//! the text.

use nazarick_core::error::Result;
use nazarick_core::model::ItemId;
use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, params, params_from_iter};

use crate::error_map::SqlResultExt;

/// The tags of the item, in the order of the text.
pub fn of_item(conn: &Connection, id: ItemId) -> Result<Vec<String>> {
    let mut stmt = conn
        .prepare("SELECT tag FROM item_tags WHERE item_id = ?1 ORDER BY tag")
        .internal()?;
    let rows = stmt.query_map(params![id.0], |row| row.get(0)).internal()?;
    let mut tags = Vec::new();
    for row in rows {
        tags.push(row.internal()?);
    }
    Ok(tags)
}

/// The items that have each tag of `tags`, in the order of the ids. An empty list of tags
/// matches no item.
///
/// The query uses the index `item_tags_tag (tag, item_id)` for each tag.
pub fn item_ids_with_tags(conn: &Connection, tags: &[String]) -> Result<Vec<ItemId>> {
    if tags.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = vec!["?"; tags.len()].join(", ");
    let sql = format!(
        "SELECT item_id FROM item_tags WHERE tag IN ({placeholders})
         GROUP BY item_id HAVING COUNT(DISTINCT tag) = ?
         ORDER BY item_id"
    );
    let values: Vec<SqlValue> = tags
        .iter()
        .map(|tag| SqlValue::Text(tag.clone()))
        .chain([SqlValue::Integer(tags.len() as i64)])
        .collect();
    let mut stmt = conn.prepare(&sql).internal()?;
    let rows = stmt
        .query_map(params_from_iter(values), |row| {
            row.get::<_, i64>(0).map(ItemId)
        })
        .internal()?;
    let mut ids = Vec::new();
    for row in rows {
        ids.push(row.internal()?);
    }
    Ok(ids)
}
