//! The repository of the items: the table `items`, with the tags of `item_tags`.
//!
//! Each function takes `&Connection` for a read and `&Transaction` for a write. The times are
//! RFC 3339 text in UTC; the caller gives the time of a write in `now`.

use std::collections::HashSet;

use nazarick_core::error::{Error, Result};
use nazarick_core::model::{Item, ItemId, Kind, Status};
use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, Row, Transaction, params, params_from_iter};
use serde_json::{Map, Value};

use crate::error_map::{SqlResultExt, json, optional};
use crate::repo::{blocks, index};

/// The separator of the tags in the last column of [`COLUMNS`]. A tag has no such character.
const TAG_SEPARATOR: char = '\u{1f}';

/// The columns of an item, in the order of [`item_from_row`]. The last column has the tags of
/// the item in the order of the text, after the separator [`TAG_SEPARATOR`].
const COLUMNS: &str = "i.id, i.kind, i.slug, i.title, i.project, i.status, i.fields, i.source, \
     i.version, i.created_at, i.updated_at, i.deleted_at, \
     (SELECT string_agg(t.tag, char(31)) FROM item_tags t WHERE t.item_id = i.id), \
     i.token_count";

/// The index of each column of [`COLUMNS`]. The last column has the count of the tokens of
/// the page of the item.
#[derive(Clone, Copy)]
enum Column {
    Id = 0,
    Kind = 1,
    Slug = 2,
    Title = 3,
    Project = 4,
    Status = 5,
    Fields = 6,
    Source = 7,
    Version = 8,
    CreatedAt = 9,
    UpdatedAt = 10,
    DeletedAt = 11,
    Tags = 12,
    TokenCount = 13,
}

/// The error of a value of a column that is not of the model.
fn bad_value(column: Column, text: String) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        column as usize,
        rusqlite::types::Type::Text,
        format!("The database has a value that is not of the model: {text}").into(),
    )
}

/// The item of one row of [`COLUMNS`].
fn item_from_row(row: &Row<'_>) -> rusqlite::Result<Item> {
    let kind: String = row.get(Column::Kind as usize)?;
    let status: String = row.get(Column::Status as usize)?;
    let fields: String = row.get(Column::Fields as usize)?;
    let tags: Option<String> = row.get(Column::Tags as usize)?;
    Ok(Item {
        id: ItemId(row.get(Column::Id as usize)?),
        kind: Kind::parse(&kind).ok_or_else(|| bad_value(Column::Kind, kind))?,
        slug: row.get(Column::Slug as usize)?,
        title: row.get(Column::Title as usize)?,
        project: row.get(Column::Project as usize)?,
        status: Status(status),
        tags: tags
            .map(|tags| tags.split(TAG_SEPARATOR).map(str::to_string).collect())
            .unwrap_or_default(),
        fields: serde_json::from_str(&fields).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                Column::Fields as usize,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?,
        source: row.get(Column::Source as usize)?,
        version: row.get(Column::Version as usize)?,
        created_at: row.get(Column::CreatedAt as usize)?,
        updated_at: row.get(Column::UpdatedAt as usize)?,
        deleted_at: row.get(Column::DeletedAt as usize)?,
        token_count: row.get(Column::TokenCount as usize)?,
    })
}

/// The SQL of a query of items with the condition `condition` after `WHERE`.
fn select(condition: impl std::fmt::Display) -> String {
    format!("SELECT {COLUMNS} FROM items i WHERE {condition} ORDER BY i.id")
}

/// Reads the items of a query of [`select`].
fn query_items(conn: &Connection, sql: &str, params: impl rusqlite::Params) -> Result<Vec<Item>> {
    let mut stmt = conn.prepare(sql).internal()?;
    let rows = stmt.query_map(params, item_from_row).internal()?;
    let mut items = Vec::new();
    for row in rows {
        items.push(row.internal()?);
    }
    Ok(items)
}

/// Makes the text of the JSON of the fields.
fn encode_fields(fields: &Map<String, Value>) -> Result<String> {
    serde_json::to_string(fields)
        .map_err(|error| json("The store cannot write the fields of an item", error))
}

/// The item with the id that the last insert made.
fn inserted(tx: &Transaction<'_>, id: ItemId) -> Result<Item> {
    get(tx, id)?
        .ok_or_else(|| Error::internal(format!("The item {id} is missing after its insert")))
}

/// An item before its insert. The version starts at 1, and `now` is the time of the creation
/// and of the last change.
#[derive(Debug, Clone, PartialEq)]
pub struct NewItem {
    /// The kind of the item.
    pub kind: Kind,
    /// The slug: kebab-case, unique in one scope (a project, or the items that have no
    /// project), in each kind.
    pub slug: String,
    /// The title.
    pub title: String,
    /// The name of a configured project, or `None`.
    pub project: Option<String>,
    /// The status.
    pub status: Status,
    /// The values of the fields of the kind.
    pub fields: Map<String, Value>,
    /// The name of the import source, `stub`, or `None`.
    pub source: Option<String>,
    /// The time of the insert.
    pub now: String,
}

/// The changes of an item. Each field is `None` when the change does not touch it. `project`
/// and `source` are `Some(None)` when the change removes the value.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemChanges {
    /// The new slug.
    pub slug: Option<String>,
    /// The new title.
    pub title: Option<String>,
    /// The new project: `None` for no change, `Some(None)` for no project.
    pub project: Option<Option<String>>,
    /// The new status.
    pub status: Option<Status>,
    /// The new values of all the fields.
    pub fields: Option<Map<String, Value>>,
    /// The new source: `None` for no change, `Some(None)` for no source.
    pub source: Option<Option<String>>,
    /// The time of the change.
    pub now: String,
}

/// The filter of [`list`]. Each field is `None` when the filter does not use it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemFilter {
    /// The kind of the items.
    pub kind: Option<Kind>,
    /// The project of the items.
    pub project: Option<String>,
    /// The statuses of the items. An empty list matches no item.
    pub statuses: Option<Vec<Status>>,
    /// The statuses that the items do not have.
    pub exclude_statuses: Option<Vec<Status>>,
    /// `true` leaves out the deleted items.
    pub not_deleted: bool,
    /// The maximum number of the items, in the order of the ids.
    pub limit: Option<i64>,
    /// The items with `updated_at` above this time.
    pub updated_after: Option<String>,
    /// The items with `updated_at` below this time.
    pub updated_before: Option<String>,
    /// The items with `token_count` at or above this number.
    pub min_token_count: Option<i64>,
}

/// Inserts an item and returns it. The version of a new item is 1. The mentions of the item
/// follow the values of `code_paths` in the table `item_mentions`.
///
/// A second item with the same slug in the same scope gives an error with the code
/// `internal` and the message of SQLite. A use case makes sure that the slug is free in
/// the scope before the insert.
pub fn insert(tx: &Transaction<'_>, new: NewItem) -> Result<Item> {
    let fields = encode_fields(&new.fields)?;
    tx.execute(
        "INSERT INTO items (kind, slug, title, project, status, fields, source, version, created_at, updated_at, deleted_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8, ?8, NULL)",
        params![
            new.kind.as_str(),
            new.slug,
            new.title,
            new.project,
            new.status.as_str(),
            fields,
            new.source,
            new.now,
        ],
    )
    .internal()?;
    let item = inserted(tx, ItemId(tx.last_insert_rowid()))?;
    index::index_item_mentions(tx, item.id, &index::code_paths(&item.fields))?;
    Ok(item)
}

/// The item with the id `id`, or `None` when the database does not have it.
pub fn get(conn: &Connection, id: ItemId) -> Result<Option<Item>> {
    optional(conn.query_row(&select("i.id = ?1"), params![id.0], item_from_row))
}

/// The item that has the slug `slug` in the scope `project`, or `None` when no item of
/// that scope has it. `None` for `project` is the scope of the items that have no project.
/// A deleted item keeps its slug, thus the result can be a deleted item. The query uses
/// the unique index `items_slug_project`: the slug is unique in one scope, in each kind.
pub fn get_by_slug(conn: &Connection, slug: &str, project: Option<&str>) -> Result<Option<Item>> {
    optional(conn.query_row(
        &select("i.slug = ?1 AND COALESCE(i.project, '') = ?2"),
        params![slug, project.unwrap_or("")],
        item_from_row,
    ))
}

/// The items that have the slug `slug`, in the order of the ids. The slug is unique in one
/// scope (a project, or the items that have no project), thus the result has one item for
/// each scope at most.
pub fn find_by_slug(conn: &Connection, slug: &str) -> Result<Vec<Item>> {
    query_items(conn, &select("i.slug = ?1"), params![slug])
}

/// The literal expression of the expression index of an identity field: (kind, field) gives
/// the expression of `json_extract` in the schema. The other (kind, field) pairs have no
/// expression index.
fn indexed_expression(kind: Kind, field: &str) -> Option<&'static str> {
    match (kind, field) {
        (Kind::Ticket, "key") => Some("json_extract(fields, '$.key')"),
        (Kind::Branch, "name") => Some("json_extract(fields, '$.name')"),
        (Kind::Pr, "number") => Some("json_extract(fields, '$.number')"),
        (Kind::Pr, "url") => Some("json_extract(fields, '$.url')"),
        (Kind::Doc, "url") => Some("json_extract(fields, '$.url')"),
        _ => None,
    }
}

/// The items of the kind `kind` with the value `value` in the field `field` of their fields.
///
/// A field of an identity (`key` of a ticket, `name` of a branch, `number` and `url` of a pull
/// request, `url` of a document) has an expression index: the query has the literal kind and
/// the literal expression, and it uses the index. For the other fields the query reads each
/// item of the kind. The type of `value` agrees with the type of the field: text for a text,
/// an integer for an integer.
pub fn find_by_field(
    conn: &Connection,
    kind: Kind,
    field: &str,
    value: impl rusqlite::ToSql,
) -> Result<Vec<Item>> {
    match indexed_expression(kind, field) {
        Some(expression) => query_items(
            conn,
            &select(format!(
                "i.kind = '{}' AND {expression} = ?1",
                kind.as_str()
            )),
            params![value],
        ),
        None => query_items(
            conn,
            &select("i.kind = ?1 AND json_extract(fields, ?2) = ?3"),
            params![kind.as_str(), format!("$.{field}"), value],
        ),
    }
}

/// Changes an item when its version is `expected_version` (FR-26).
///
/// The change sets each part of `changes`, then `version = version + 1` and `updated_at`. The
/// condition of the update has `version = expected_version`. When no row changes, the function
/// changes nothing and returns `conflict` with the current version, or `not_found` when the
/// item does not exist.
pub fn update_versioned(
    tx: &Transaction<'_>,
    id: ItemId,
    expected_version: i64,
    changes: ItemChanges,
) -> Result<()> {
    let changed = tx
        .execute(
            "UPDATE items SET
                slug = COALESCE(?1, slug),
                title = COALESCE(?2, title),
                project = CASE WHEN ?3 THEN ?4 ELSE project END,
                status = COALESCE(?5, status),
                fields = COALESCE(?6, fields),
                source = CASE WHEN ?7 THEN ?8 ELSE source END,
                version = version + 1,
                updated_at = ?9
             WHERE id = ?10 AND version = ?11",
            params![
                changes.slug,
                changes.title,
                changes.project.is_some(),
                changes.project.flatten(),
                changes.status.as_ref().map(Status::as_str),
                changes.fields.as_ref().map(encode_fields).transpose()?,
                changes.source.is_some(),
                changes.source.flatten(),
                changes.now,
                id.0,
                expected_version,
            ],
        )
        .internal()?;
    if changed == 0 {
        return Err(version_mismatch(tx, id)?);
    }
    // The search index follows the title, the slug, the meta fields and `code_paths`.
    if changes.slug.is_some() || changes.title.is_some() || changes.fields.is_some() {
        refresh_index(tx, id)?;
    }
    Ok(())
}

/// Updates the search index of the item `id` after a change of its title, its slug, its
/// fields or its tags (decision 6 of the grand plan).
///
/// The index row of the first block of the item gets the new title and the new meta
/// columns, and `item_mentions` gets the values of `code_paths`. When the item has no
/// block, the index row does not change.
pub(crate) fn refresh_index(tx: &Transaction<'_>, id: ItemId) -> Result<()> {
    let Some(item) = get(tx, id)? else {
        return Ok(());
    };
    if let Some(rowid) = blocks::first_rowid(tx, id)? {
        index::reindex_item(tx, &item, &item.tags, rowid)?;
    }
    index::unindex_item_mentions(tx, id)?;
    index::index_item_mentions(tx, id, &index::code_paths(&item.fields))
}

/// The error of an update that changed no row: the item does not exist, or its version is not
/// the expected version.
fn version_mismatch(tx: &Transaction<'_>, id: ItemId) -> Result<Error> {
    let current = optional(tx.query_row(
        "SELECT version FROM items WHERE id = ?1",
        params![id.0],
        |row| row.get::<_, i64>(0),
    ))?;
    Ok(match current {
        Some(current_version) => Error::conflict(current_version),
        None => Error::not_found("item", id),
    })
}

/// Replaces the tags of the item with `tags`. A tag that is two times in the list is one time
/// in the database. The search index of the item follows the new tags.
pub fn set_tags(tx: &Transaction<'_>, id: ItemId, tags: &[String]) -> Result<()> {
    tx.execute("DELETE FROM item_tags WHERE item_id = ?1", params![id.0])
        .internal()?;
    let mut seen: HashSet<&str> = HashSet::new();
    for tag in tags {
        if seen.insert(tag.as_str()) {
            tx.execute(
                "INSERT INTO item_tags (item_id, tag) VALUES (?1, ?2)",
                params![id.0, tag],
            )
            .internal()?;
        }
    }
    refresh_index(tx, id)
}

/// Makes the condition of a list of statuses for the column `column`, and puts the statuses in
/// `values`. An empty list matches no item, or each item for the negation.
fn status_list(
    column: &str,
    statuses: &[Status],
    negated: bool,
    values: &mut Vec<SqlValue>,
) -> String {
    if statuses.is_empty() {
        return if negated { "1 = 1" } else { "1 = 0" }.to_string();
    }
    let placeholders = vec!["?"; statuses.len()].join(", ");
    let operator = if negated { "NOT IN" } else { "IN" };
    values.extend(
        statuses
            .iter()
            .map(|status| SqlValue::Text(status.as_str().to_string())),
    );
    format!("{column} {operator} ({placeholders})")
}

/// The items that agree with `filter`, in the order of the ids.
pub fn list(conn: &Connection, filter: ItemFilter) -> Result<Vec<Item>> {
    let mut conditions: Vec<String> = Vec::new();
    let mut values: Vec<SqlValue> = Vec::new();

    if let Some(kind) = filter.kind {
        conditions.push("i.kind = ?".to_string());
        values.push(SqlValue::Text(kind.as_str().to_string()));
    }
    if let Some(project) = &filter.project {
        conditions.push("i.project = ?".to_string());
        values.push(SqlValue::Text(project.clone()));
    }
    if let Some(statuses) = &filter.statuses {
        conditions.push(status_list("i.status", statuses, false, &mut values));
    }
    if let Some(statuses) = &filter.exclude_statuses {
        conditions.push(status_list("i.status", statuses, true, &mut values));
    }
    if filter.not_deleted {
        conditions.push("i.deleted_at IS NULL".to_string());
    }
    if let Some(after) = &filter.updated_after {
        conditions.push("i.updated_at > ?".to_string());
        values.push(SqlValue::Text(after.clone()));
    }
    if let Some(before) = &filter.updated_before {
        conditions.push("i.updated_at < ?".to_string());
        values.push(SqlValue::Text(before.clone()));
    }
    if let Some(min) = filter.min_token_count {
        conditions.push("i.token_count >= ?".to_string());
        values.push(SqlValue::Integer(min));
    }

    let condition = if conditions.is_empty() {
        "1 = 1".to_string()
    } else {
        conditions.join(" AND ")
    };
    let mut sql = select(condition);
    if let Some(limit) = filter.limit {
        sql.push_str(" LIMIT ?");
        values.push(SqlValue::Integer(limit.max(0)));
    }
    query_items(conn, &sql, params_from_iter(values))
}

/// Sets the time of the deletion of the item. `None` is the return of a deleted item.
///
/// The function changes `deleted_at` only. A use case that needs the rule of FR-26 (the check
/// of the version, and one more on the version) calls [`update_versioned`] in the same
/// transaction.
pub fn set_deleted_at(tx: &Transaction<'_>, id: ItemId, deleted_at: Option<String>) -> Result<()> {
    tx.execute(
        "UPDATE items SET deleted_at = ?1 WHERE id = ?2",
        params![deleted_at, id.0],
    )
    .internal()?;
    Ok(())
}

/// Sets the count of the tokens of the page of the item `id`. The function changes
/// `token_count` only: the version and the time of the item do not change, because the count
/// follows a write of the blocks of the item.
pub fn set_token_count(tx: &Transaction<'_>, id: ItemId, count: usize) -> Result<()> {
    tx.execute(
        "UPDATE items SET token_count = ?1 WHERE id = ?2",
        params![count as i64, id.0],
    )
    .internal()?;
    Ok(())
}

/// Sets `token_count` of each item of the database from its page. The migration of the column
/// calls the function once, in its transaction.
pub fn fill_token_counts(tx: &Transaction<'_>) -> Result<()> {
    for id in all_ids(tx)? {
        let count = blocks::page_token_count(&blocks::list(tx, id)?);
        set_token_count(tx, id, count)?;
    }
    Ok(())
}

/// The ids of all the items, the deleted items included, in the order of the ids.
pub fn all_ids(conn: &Connection) -> Result<Vec<ItemId>> {
    let mut stmt = conn
        .prepare("SELECT id FROM items ORDER BY id")
        .internal()?;
    let rows = stmt
        .query_map([], |row| row.get::<_, i64>(0).map(ItemId))
        .internal()?;
    let mut ids = Vec::new();
    for row in rows {
        ids.push(row.internal()?);
    }
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::migrate;

    /// A database in memory with the current schema, one identity and two items.
    fn open() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate::apply(&mut conn, None).unwrap();
        conn.execute_batch(
            "INSERT INTO identities (id, name, workspace, created_at, last_used_at, token_hash)
                 VALUES (1, 'ada', 'host', '2026-11-26T10:00:00.000Z', '2026-11-26T10:00:00.000Z', X'00');
             INSERT INTO items (kind, slug, title, status, created_at, updated_at)
                 VALUES ('task', 'a', 'A', 'Initial', '2026-11-26T10:00:00.000Z', '2026-11-26T10:00:00.000Z');
             INSERT INTO items (kind, slug, title, status, created_at, updated_at)
                 VALUES ('task', 'b', 'B', 'Initial', '2026-11-26T10:00:00.000Z', '2026-11-26T10:00:00.000Z');",
        )
        .unwrap();
        conn
    }

    #[test]
    fn min_token_count_keeps_the_items_at_or_above_the_value() -> Result<()> {
        let mut conn = open();
        let tx = conn.transaction().unwrap();
        set_token_count(&tx, ItemId(1), 3)?;
        set_token_count(&tx, ItemId(2), 7)?;
        tx.commit().unwrap();

        let ids = |minimum: Option<i64>| -> Result<Vec<i64>> {
            let items = list(
                &conn,
                ItemFilter {
                    min_token_count: minimum,
                    ..ItemFilter::default()
                },
            )?;
            Ok(items.into_iter().map(|item| item.id.0).collect())
        };
        assert_eq!(ids(None)?, vec![1, 2]);
        assert_eq!(ids(Some(5))?, vec![2]);
        assert_eq!(ids(Some(8))?, Vec::<i64>::new());
        Ok(())
    }
}
