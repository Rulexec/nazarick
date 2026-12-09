//! The counts of use of the values of the config: the projects, the statuses, the fields and
//! the relation types that the items of the base have.
//!
//! The reload of the config uses these counts to refuse a file that removes a value in use
//! (`UseCases::apply_config` in `nazarick-app`). The counts include the items that are
//! deleted: a deleted item keeps its values, and `undelete_item` brings them back.

use std::collections::BTreeMap;

use nazarick_core::error::{Error, Result};
use nazarick_core::model::Kind;
use rusqlite::Connection;

use crate::error_map::{SqlResultExt, json};

/// The count of the items or of the relations that have one value, known by its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedCount {
    /// The name of the value: a project, or a relation type.
    pub name: String,
    /// The number of items or of relations that have the value.
    pub count: i64,
}

/// The count of the items that have one value of a kind, known by its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KindCount {
    /// The kind of the items.
    pub kind: Kind,
    /// The name of the value: a status, or a field.
    pub name: String,
    /// The number of items that have the value.
    pub count: i64,
}

/// The values of the config that the items of the base have, with their counts. Each list is
/// in the order of the names (and for a kind, in the order of `Kind`, then of the names). A
/// value that no item has is not in its list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Usage {
    /// The projects of the items.
    pub projects: Vec<NamedCount>,
    /// The statuses of the items, for each kind.
    pub statuses: Vec<KindCount>,
    /// The fields that the items have, for each kind.
    pub fields: Vec<KindCount>,
    /// The types of the relations, with the dangling relations.
    pub relation_types: Vec<NamedCount>,
}

/// Reads the counts of use of the values of the config. The counts include the items that are
/// deleted.
pub fn usage(conn: &Connection) -> Result<Usage> {
    let projects = name_counts(
        conn,
        "SELECT project, COUNT(*) FROM items WHERE project IS NOT NULL GROUP BY project",
    )?;
    let statuses = kind_counts(
        conn,
        "SELECT kind, status, COUNT(*) FROM items GROUP BY kind, status",
    )?;

    let mut fields: BTreeMap<(Kind, String), i64> = BTreeMap::new();
    for (kind, text) in rows_2(conn, "SELECT kind, fields FROM items ORDER BY id")? {
        let kind = kind_of(&kind)?;
        let value: serde_json::Value = serde_json::from_str(&text)
            .map_err(|error| json("The store cannot read the fields of an item", error))?;
        let serde_json::Value::Object(map) = value else {
            return Err(Error::internal(
                "The store cannot read the fields of an item: the value is not an object",
            ));
        };
        for name in map.keys() {
            *fields.entry((kind, name.clone())).or_insert(0) += 1;
        }
    }

    let mut relation_types: BTreeMap<String, i64> = BTreeMap::new();
    for table in ["relations", "dangling_relations"] {
        let sql = format!("SELECT type, COUNT(*) FROM {table} GROUP BY type");
        for (name, count) in name_counts(conn, &sql)? {
            *relation_types.entry(name).or_insert(0) += count;
        }
    }

    Ok(Usage {
        projects: named(projects),
        statuses: statuses
            .into_iter()
            .map(|((kind, name), count)| KindCount { kind, name, count })
            .collect(),
        fields: fields
            .into_iter()
            .map(|((kind, name), count)| KindCount { kind, name, count })
            .collect(),
        relation_types: named(relation_types),
    })
}

/// The counts of a query with two columns: the name and the count. The result is in the order
/// of the names.
fn name_counts(conn: &Connection, sql: &str) -> Result<BTreeMap<String, i64>> {
    let mut counts: BTreeMap<String, i64> = BTreeMap::new();
    let mut statement = conn.prepare(sql).internal()?;
    let rows = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })
        .internal()?;
    for row in rows {
        let (name, count) = row.internal()?;
        *counts.entry(name).or_insert(0) += count;
    }
    Ok(counts)
}

/// The counts of a query with three columns: the kind, the name and the count. The result is
/// in the order of `Kind`, then of the names.
fn kind_counts(conn: &Connection, sql: &str) -> Result<BTreeMap<(Kind, String), i64>> {
    let mut counts: BTreeMap<(Kind, String), i64> = BTreeMap::new();
    let mut statement = conn.prepare(sql).internal()?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })
        .internal()?;
    for row in rows {
        let (kind, name, count) = row.internal()?;
        *counts.entry((kind_of(&kind)?, name)).or_insert(0) += count;
    }
    Ok(counts)
}

/// The rows of a query with two columns of text.
fn rows_2(conn: &Connection, sql: &str) -> Result<Vec<(String, String)>> {
    let mut statement = conn.prepare(sql).internal()?;
    let rows = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .internal()?;
    rows.map(|row| row.internal()).collect()
}

/// The counts of a map, in the order of the names.
fn named(counts: impl IntoIterator<Item = (String, i64)>) -> Vec<NamedCount> {
    counts
        .into_iter()
        .map(|(name, count)| NamedCount { name, count })
        .collect()
}

/// The kind of an item of the database, or `internal` when the name is not a kind.
fn kind_of(name: &str) -> Result<Kind> {
    Kind::parse(name).ok_or_else(|| {
        Error::internal(format!("The store has an item of an unknown kind `{name}`"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The schema of the store, with no policy of snapshots.
    fn database() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        crate::migrate::apply(&mut conn, None).unwrap();
        conn
    }

    #[test]
    fn the_usage_of_an_empty_base_is_empty() {
        let usage = usage(&database()).unwrap();
        assert_eq!(usage, Usage::default());
    }

    #[test]
    fn the_usage_counts_the_values_of_the_items_and_the_relations() {
        let mut conn = database();
        let tx = conn.transaction().unwrap();
        let now = "2026-01-01T00:00:00.000Z";
        let item = |id: i64, kind: &str, project: Option<&str>, status: &str, fields: &str| {
            tx.execute(
                "INSERT INTO items (id, kind, slug, title, project, status, fields, created_at, \
                 updated_at, deleted_at) VALUES (?1, ?2, ?3, 't', ?4, ?5, ?6, ?7, ?7, ?8)",
                rusqlite::params![
                    id,
                    kind,
                    format!("s{id}"),
                    project,
                    status,
                    fields,
                    now,
                    if id == 3 { Some(now) } else { None }
                ],
            )
            .unwrap();
        };
        item(1, "task", Some("demo"), "Review", r#"{"area": "x"}"#);
        // The item 2 is deleted: its values count too.
        item(
            2,
            "task",
            Some("demo"),
            "Initial",
            r#"{"area": "y", "size": 2}"#,
        );
        item(3, "memory", None, "Initial", "{}");
        tx.execute(
            "INSERT INTO relations (from_item, type, to_item, created_at) VALUES (1, 'depends-on', 3, ?1)",
            [now],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO dangling_relations (from_item, type, to_item) VALUES (1, 'depends-on', 99)",
            [],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO dangling_relations (from_item, type, to_item) VALUES (1, 'depends-on', 98)",
            [],
        )
        .unwrap();

        let usage = usage(&tx).unwrap();

        assert_eq!(
            usage.projects,
            [NamedCount {
                name: "demo".to_string(),
                count: 2
            }]
        );
        let count = |kind: Kind, name: &str, count: i64| KindCount {
            kind,
            name: name.to_string(),
            count,
        };
        assert_eq!(
            usage.statuses,
            // The order is the order of `Kind`, then the order of the names.
            [
                count(Kind::Task, "Initial", 1),
                count(Kind::Task, "Review", 1),
                count(Kind::Memory, "Initial", 1),
            ]
        );
        assert_eq!(
            usage.fields,
            [count(Kind::Task, "area", 2), count(Kind::Task, "size", 1),]
        );
        assert_eq!(
            usage.relation_types,
            [NamedCount {
                name: "depends-on".to_string(),
                count: 3
            }]
        );
    }
}
