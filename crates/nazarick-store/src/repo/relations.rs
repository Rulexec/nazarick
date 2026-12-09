//! The repository of the relations: the tables `relations` and `dangling_relations`.
//!
//! A relation is a typed link from one item to another (FR-6). The reads show each relation
//! from both sides: [`outgoing`] gives the relations with the item as the from item,
//! [`incoming`] the relations with the item as the to item, and [`both`] the two.
//!
//! A relation to an item that the database does not have (FR-46) is in `dangling_relations`,
//! which has no foreign key on the to item. The reads show it with `dangling: true`.
//! [`take_dangling`] moves these rows to `relations` when the item exists.

use std::collections::HashSet;

use nazarick_core::error::Result;
use nazarick_core::model::{ItemId, RelationType};
use rusqlite::{Connection, Transaction, params};

use crate::error_map::{SqlResultExt, optional};

/// The side of an item in a relation, for a read of the relations of that item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// The item is the from item of the relation.
    Out,
    /// The item is the to item of the relation.
    In,
}

/// One relation, seen from one item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelationRow {
    /// The from item.
    pub from: ItemId,
    /// The type of the relation.
    pub type_: RelationType,
    /// The to item. For a dangling relation, the database does not have this item.
    pub to: ItemId,
    /// The side of the item of the read.
    pub direction: Direction,
    /// `true` when the relation is in `dangling_relations`: the database does not have
    /// the to item.
    pub dangling: bool,
}

/// The two tables of the relations, in one list. `dangling` is 1 for a row of
/// `dangling_relations`.
const SIDES: &str = "SELECT from_item, type, to_item, 0 AS dangling FROM relations
                     UNION ALL
                     SELECT from_item, type, to_item, 1 AS dangling FROM dangling_relations";

/// The row of a relation that the query of [`SIDES`] gives, seen from the side `direction`.
fn row_of(direction: Direction) -> impl FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<RelationRow> {
    move |row| {
        Ok(RelationRow {
            from: ItemId(row.get(0)?),
            type_: RelationType(row.get(1)?),
            to: ItemId(row.get(2)?),
            direction,
            dangling: row.get(3)?,
        })
    }
}

/// The relations that have the item `id` on the side `direction`, in the order of the type
/// and of the item on the other side.
fn side(conn: &Connection, id: ItemId, direction: Direction) -> Result<Vec<RelationRow>> {
    let (column, other) = match direction {
        Direction::Out => ("from_item", "to_item"),
        Direction::In => ("to_item", "from_item"),
    };
    let mut stmt = conn
        .prepare(&format!(
            "SELECT * FROM ({SIDES}) WHERE {column} = ?1 ORDER BY type, {other}"
        ))
        .internal()?;
    let rows = stmt
        .query_map(params![id.0], row_of(direction))
        .internal()?;
    let mut relations = Vec::new();
    for row in rows {
        relations.push(row.internal()?);
    }
    Ok(relations)
}

/// The key of a relation: two rows with the same key are the same relation.
fn key(row: &RelationRow) -> (ItemId, RelationType, ItemId, bool) {
    (row.from, row.type_.clone(), row.to, row.dangling)
}

/// Puts the relation in `relations` with `now` as its time of creation. A row that exists
/// does not change. The function returns `true` when it put a row.
fn put(
    tx: &Transaction<'_>,
    from: ItemId,
    type_: &RelationType,
    to: ItemId,
    now: &str,
) -> Result<bool> {
    tx.execute(
        "INSERT OR IGNORE INTO relations (from_item, type, to_item, created_at)
         VALUES (?1, ?2, ?3, ?4)",
        params![from.0, type_.as_str(), to.0, now],
    )
    .internal()?;
    Ok(tx.changes() == 1)
}

/// Adds the relation from the item `from` to the item `to`, with `now` as its time of
/// creation.
///
/// A relation that exists does not change, and it is not an error: the use case checks first.
/// The two items must exist: the table has a foreign key on each one.
pub fn add(
    tx: &Transaction<'_>,
    from: ItemId,
    type_: &RelationType,
    to: ItemId,
    now: &str,
) -> Result<()> {
    put(tx, from, type_, to, now)?;
    Ok(())
}

/// Removes the relation from the item `from` to the item `to`. A relation that does not exist
/// changes nothing.
pub fn remove(tx: &Transaction<'_>, from: ItemId, type_: &RelationType, to: ItemId) -> Result<()> {
    tx.execute(
        "DELETE FROM relations WHERE from_item = ?1 AND type = ?2 AND to_item = ?3",
        params![from.0, type_.as_str(), to.0],
    )
    .internal()?;
    Ok(())
}

/// The relations with the item `id` as the from item, with the dangling relations.
pub fn outgoing(conn: &Connection, id: ItemId) -> Result<Vec<RelationRow>> {
    side(conn, id, Direction::Out)
}

/// The relations with the item `id` as the to item, with the dangling relations.
pub fn incoming(conn: &Connection, id: ItemId) -> Result<Vec<RelationRow>> {
    side(conn, id, Direction::In)
}

/// Each relation of the table `relations`, one time, in the order of the from item, then
/// of the type, then of the to item. Each row has the direction [`Direction::Out`].
///
/// A relation of `dangling_relations` is not in the result: the database does not have its
/// to item. A relation to a deleted item is in the result: the item is in the table.
pub fn all(conn: &Connection) -> Result<Vec<RelationRow>> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT * FROM ({SIDES}) WHERE dangling = 0 ORDER BY from_item, type, to_item"
        ))
        .internal()?;
    let rows = stmt.query_map([], row_of(Direction::Out)).internal()?;
    let mut relations = Vec::new();
    for row in rows {
        relations.push(row.internal()?);
    }
    Ok(relations)
}

/// Each relation of the item `id` one time: the relations that have the item as the from
/// item, then the relations that have the item as the to item.
///
/// A relation of the item with itself is on the two sides. It is in the result one time, as
/// an outgoing relation.
pub fn both(conn: &Connection, id: ItemId) -> Result<Vec<RelationRow>> {
    let mut seen = HashSet::new();
    let mut relations = Vec::new();
    for row in side(conn, id, Direction::Out)?
        .into_iter()
        .chain(side(conn, id, Direction::In)?)
    {
        if seen.insert(key(&row)) {
            relations.push(row);
        }
    }
    Ok(relations)
}

/// The relations of the items that are reachable from the item `id` in at most `depth` steps,
/// in the two directions. The function follows the relations of the table `relations` only.
///
/// The result has each relation one time. The direction of a relation is its side for the
/// item from which the search found it first: the relations of the item `id` come first,
/// then the relations of the items at one step, and so on. A depth of 0 gives no relation.
pub fn reachable(conn: &Connection, id: ItemId, depth: u8) -> Result<Vec<RelationRow>> {
    reachable_where(conn, id, depth, &mut |_| Ok(true))
}

/// [`reachable`] with a condition on the items of the graph. `keep` says whether the item at
/// the other end of a relation is in the graph for the reader. The traversal does not go
/// through an item that `keep` refuses, and the relations that touch it are not in the result.
/// `keep` gets the item at the other end of each relation read: an item that the traversal
/// already visited can come again, the start item `id` too when a relation comes back to it.
pub fn reachable_where(
    conn: &Connection,
    id: ItemId,
    depth: u8,
    keep: &mut dyn FnMut(ItemId) -> Result<bool>,
) -> Result<Vec<RelationRow>> {
    let mut seen = HashSet::new();
    let mut relations = Vec::new();
    let mut visited = HashSet::from([id]);
    let mut frontier = vec![id];
    for _ in 0..depth {
        let mut next = Vec::new();
        for node in frontier {
            for row in both(conn, node)? {
                // The item at the other end of the relation. A dangling relation has no
                // item there, thus the search does not follow it.
                let other = match row.direction {
                    Direction::Out => row.to,
                    Direction::In => row.from,
                };
                if row.dangling || !keep(other)? {
                    // A dangling relation is in the result (see below). An item that the
                    // reader does not see is not in the graph: its relations are not either.
                    if row.dangling && seen.insert(key(&row)) {
                        relations.push(row);
                    }
                    continue;
                }
                if visited.insert(other) {
                    next.push(other);
                }
                if seen.insert(key(&row)) {
                    relations.push(row);
                }
            }
        }
        frontier = next;
    }
    Ok(relations)
}

/// Adds a relation from the item `from` to the item `to_id` that the database does not have.
///
/// The relation goes in `dangling_relations`. A row that exists does not change.
pub fn add_dangling(
    tx: &Transaction<'_>,
    from: ItemId,
    type_: &RelationType,
    to_id: ItemId,
) -> Result<()> {
    tx.execute(
        "INSERT OR IGNORE INTO dangling_relations (from_item, type, to_item)
         VALUES (?1, ?2, ?3)",
        params![from.0, type_.as_str(), to_id.0],
    )
    .internal()?;
    Ok(())
}

/// The dangling relations that have the item `id` as the from item or as the to item.
pub fn dangling(conn: &Connection, id: ItemId) -> Result<Vec<RelationRow>> {
    Ok(both(conn, id)?
        .into_iter()
        .filter(|row| row.dangling)
        .collect())
}

/// Moves the dangling relations to the item `to_id` to `relations`, when the database has
/// the item, and returns the relations that it moved. A moved relation gets `now` as its time
/// of creation.
///
/// When the database does not have the item, the function changes nothing and gives an empty
/// list. A dangling relation that is already in `relations` does not change that relation:
/// the function removes the dangling row, and the result does not have the relation.
pub fn take_dangling(
    tx: &Transaction<'_>,
    to_id: ItemId,
    now: &str,
) -> Result<Vec<(ItemId, RelationType)>> {
    let item = optional(tx.query_row(
        "SELECT 1 FROM items WHERE id = ?1",
        params![to_id.0],
        |row| row.get::<_, i64>(0),
    ))?;
    if item.is_none() {
        return Ok(Vec::new());
    }

    let rows = {
        let mut stmt = tx
            .prepare(
                "SELECT from_item, type FROM dangling_relations
                 WHERE to_item = ?1 ORDER BY from_item, type",
            )
            .internal()?;
        let rows = stmt
            .query_map(params![to_id.0], |row| {
                Ok((ItemId(row.get(0)?), RelationType(row.get(1)?)))
            })
            .internal()?;
        rows.collect::<rusqlite::Result<Vec<_>>>().internal()?
    };

    let mut moved = Vec::new();
    for (from, type_) in rows {
        if put(tx, from, &type_, to_id, now)? {
            moved.push((from, type_));
        }
    }
    tx.execute(
        "DELETE FROM dangling_relations WHERE to_item = ?1",
        params![to_id.0],
    )
    .internal()?;
    Ok(moved)
}
