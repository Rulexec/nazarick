//! The migrations of the schema.
//!
//! Each migration makes one version of the schema. [`apply`] runs each pending migration in
//! one transaction and puts its version in `schema_migrations` with the time of the end.
//!
//! A migration on a database that exists (it has `schema_migrations` with a version below the
//! target) gets a snapshot before it, with the reason `Migration`, when the caller gives a
//! policy of the snapshots.

use nazarick_core::error::{Error, Result};
use nazarick_core::time::now_rfc3339;
use rusqlite::{Connection, Transaction, TransactionBehavior, params};

use crate::error_map::SqlResultExt;
use crate::repo;
use crate::schema;
use crate::snapshot::{SnapshotPolicy, SnapshotReason, make_snapshot};

/// One migration: a version of the schema, the SQL that makes it, and the function that
/// fills the data after the SQL. The type has no `PartialEq`: a value of a function pointer
/// does not compare in a way that is stable.
#[derive(Debug, Clone, Copy)]
pub struct Migration {
    /// The version of the schema after the migration.
    pub version: i64,
    /// The SQL of the migration.
    pub sql: &'static str,
    /// The function that fills the data of the new columns, or `None` when the migration
    /// needs none. [`apply_one`] calls it after the SQL and before the row of the version,
    /// in the same transaction.
    pub fill: Option<fn(&Transaction<'_>) -> Result<()>>,
}

/// The migrations, in the order of the versions. Version 2 adds the column of the count of
/// the tokens of each item, and fills it for the items that are in the database. Version 3
/// makes the slug of an item unique in one scope (`schema::V3`).
pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        sql: schema::V1,
        fill: None,
    },
    Migration {
        version: 2,
        sql: schema::V2,
        fill: Some(repo::items::fill_token_counts),
    },
    Migration {
        version: 3,
        sql: schema::V3,
        fill: None,
    },
];

/// The version of the schema after the last migration.
pub const TARGET_VERSION: i64 = 3;

/// The current version of the schema of the database: `None` when the database has no table
/// `schema_migrations` (a new database, or a database without a schema).
pub fn current_version(conn: &Connection) -> Result<Option<i64>> {
    let has_table: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'schema_migrations')",
            [],
            |row| row.get(0),
        )
        .internal()?;
    if !has_table {
        return Ok(None);
    }
    let version: Option<i64> = conn
        .query_row("SELECT MAX(version) FROM schema_migrations", [], |row| {
            row.get(0)
        })
        .internal()?;
    Ok(version)
}

/// Applies the migrations that the database of `conn` does not have yet.
///
/// A new database gets the schema without a snapshot. A database that exists and has a version
/// below [`TARGET_VERSION`] gets a snapshot before its first pending migration, with the
/// reason `Migration`, when `snapshots` is `Some`.
pub fn apply(conn: &mut Connection, snapshots: Option<&SnapshotPolicy>) -> Result<()> {
    let current = current_version(conn)?;
    let pending: Vec<Migration> = match current {
        None => MIGRATIONS.to_vec(),
        Some(version) if version >= TARGET_VERSION => return Ok(()),
        Some(version) => {
            let pending: Vec<Migration> = MIGRATIONS
                .iter()
                .copied()
                .filter(|migration| migration.version > version)
                .collect();
            if pending.is_empty() {
                return Err(Error::internal(format!(
                    "The database has the schema version {version}, and no migration of \
                     nazarick-store makes the version {TARGET_VERSION} from it."
                )));
            }
            if let Some(policy) = snapshots {
                make_snapshot(conn, &policy.dir, SnapshotReason::Migration)?;
            }
            pending
        }
    };
    for migration in pending {
        apply_one(conn, migration)?;
    }
    Ok(())
}

/// Runs one migration in a transaction: its SQL, its fill of the data, then the row of its
/// version.
fn apply_one(conn: &mut Connection, migration: Migration) -> Result<()> {
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .internal()?;
    tx.execute_batch(migration.sql).internal()?;
    if let Some(fill) = migration.fill {
        fill(&tx)?;
    }
    tx.execute(
        "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
        params![migration.version, now_rfc3339()],
    )
    .internal()?;
    tx.commit().internal()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nazarick_core::model::Kind;
    use rusqlite::Connection;

    #[test]
    fn the_migrations_are_in_the_order_of_the_versions_and_start_at_one() {
        assert_eq!(
            MIGRATIONS.first().map(|migration| migration.version),
            Some(1)
        );
        assert_eq!(
            MIGRATIONS.last().map(|migration| migration.version),
            Some(TARGET_VERSION)
        );
        for pair in MIGRATIONS.windows(2) {
            assert!(pair[0].version < pair[1].version);
        }
    }

    #[test]
    fn a_new_database_gets_the_last_version_and_a_second_apply_changes_nothing() {
        let mut conn = Connection::open_in_memory().unwrap();
        assert_eq!(current_version(&conn).unwrap(), None);

        apply(&mut conn, None).unwrap();
        assert_eq!(current_version(&conn).unwrap(), Some(TARGET_VERSION));
        let applied: Vec<(i64, String)> = conn
            .prepare("SELECT version, applied_at FROM schema_migrations ORDER BY version")
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(applied.len(), 3);
        assert_eq!(applied[0].0, 1);
        assert_eq!(applied[1].0, 2);
        assert_eq!(applied[2].0, 3);
        assert_eq!(applied[0].1.len(), "2026-11-26T10:00:00.123Z".len());

        apply(&mut conn, None).unwrap();
        let mut count: i64 = conn
            .query_row("SELECT COUNT(*) FROM schema_migrations", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(count, 3);

        apply(&mut conn, None).unwrap();
        count = conn
            .query_row("SELECT COUNT(*) FROM schema_migrations", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(count, 3);
    }

    /// A database with the schema of version 1 and the row of the version 1.
    fn base_of_version_one() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(schema::V1).unwrap();
        conn.execute_batch(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (1, '2026-11-26T10:00:00.000Z')",
        )
        .unwrap();
        conn
    }

    /// Puts an item in the table `items` by SQL, and returns its id. The schema refuses a
    /// slug that an item of the same scope has.
    fn insert_raw(
        conn: &Connection,
        kind: Kind,
        slug: &str,
        project: Option<&str>,
    ) -> rusqlite::Result<i64> {
        conn.execute(
            "INSERT INTO items (kind, slug, title, project, status, created_at, updated_at)
             VALUES (?1, ?2, ?2, ?3, 'Active', '2026-11-26T10:00:00.000Z', '2026-11-26T10:00:00.000Z')",
            params![kind.as_str(), slug, project],
        )?;
        Ok(conn.last_insert_rowid())
    }

    #[test]
    fn a_base_with_items_gets_the_last_version_and_the_index_of_the_slug_by_scope() {
        let mut conn = base_of_version_one();
        // The index of the version 1 is (kind, slug): each row has another kind.
        let rows = [
            (Kind::Memory, "notes", Some("nazarick")),
            (Kind::Task, "notes", None),
            (Kind::Plan, "other", Some("nazarick")),
            (Kind::Doc, "other", None),
        ];
        let ids: Vec<i64> = rows
            .iter()
            .map(|(kind, slug, project)| insert_raw(&conn, *kind, slug, *project).unwrap())
            .collect();

        apply(&mut conn, None).unwrap();

        assert_eq!(current_version(&conn).unwrap(), Some(3));
        let indexes: Vec<String> = conn
            .prepare(
                "SELECT name FROM sqlite_master WHERE type = 'index' AND name LIKE 'items_%slug%'",
            )
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(indexes, ["items_slug_project"]);
        // Each item is in the new index: the lookup by its slug and its scope gives it.
        for ((kind, slug, project), id) in rows.iter().zip(&ids) {
            let found = crate::repo::items::get_by_slug(&conn, slug, *project).unwrap();
            assert_eq!(
                found.map(|item| (item.id.0, item.kind)),
                Some((*id, *kind)),
                "{slug}"
            );
        }
        // The new index refuses one slug in two kinds of one scope.
        assert!(
            insert_raw(&conn, Kind::Doc, "notes", Some("nazarick")).is_err(),
            "the scope `nazarick` has the slug `notes`"
        );
        assert!(
            insert_raw(&conn, Kind::Doc, "notes", None).is_err(),
            "the scope with no project has the slug `notes`"
        );
        // The same slug in two scopes is accepted.
        insert_raw(&conn, Kind::Pr, "fresh", Some("sample_app")).unwrap();
        insert_raw(&conn, Kind::Branch, "fresh", None).unwrap();
    }

    #[test]
    fn a_base_with_one_slug_in_two_kinds_of_a_scope_refuses_the_migration() {
        let mut conn = base_of_version_one();
        insert_raw(&conn, Kind::Memory, "notes", Some("nazarick")).unwrap();
        // The schema of version 1 accepts the same slug in another kind of the project.
        insert_raw(&conn, Kind::Task, "notes", Some("nazarick")).unwrap();

        let error = apply(&mut conn, None).unwrap_err();

        assert_eq!(error.code, nazarick_core::error::ErrorCode::Internal);
        // The transaction of the migration 3 rolled back, and it left no version: the base
        // stays at the version 2, with its old index. The migration 2 is already there.
        assert_eq!(current_version(&conn).unwrap(), Some(2));
        let old: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name = 'items_kind_slug'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(old, 1);
    }

    #[test]
    fn an_empty_database_that_is_not_new_has_no_version() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = Connection::open(dir.path().join("empty.db")).unwrap();
        // The file exists, but it has no schema: the database is new for the migrations.
        assert_eq!(current_version(&conn).unwrap(), None);
        let snapshots = dir.path().join("snapshots");
        apply(
            &mut conn,
            Some(&SnapshotPolicy {
                dir: snapshots.clone(),
                keep: 30,
            }),
        )
        .unwrap();
        assert!(!snapshots.exists());
    }

    #[test]
    fn a_failed_migration_leaves_no_version_behind() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = Connection::open(dir.path().join("failed.db")).unwrap();
        apply(&mut conn, None).unwrap();
        conn.execute_batch("INSERT INTO schema_migrations (version, applied_at) VALUES (4, '2026-11-26T10:00:00.000Z')").unwrap();
        let error = apply_one(
            &mut conn,
            Migration {
                version: 5,
                sql: "THIS IS NOT SQL;",
                fill: None,
            },
        )
        .unwrap_err();
        assert_eq!(error.code, nazarick_core::error::ErrorCode::Internal);
        let versions: Vec<i64> = conn
            .prepare("SELECT version FROM schema_migrations ORDER BY version")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(versions, vec![1, 2, 3, 4]);
        assert!(conn.is_autocommit());
    }

    #[test]
    fn the_migration_2_fills_the_count_of_each_item() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(schema::V1).unwrap();
        // A database of version 1, with its row of the version.
        conn.execute_batch(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (1, '2026-11-26T10:00:00.000Z');
             INSERT INTO identities (id, name, workspace, created_at, last_used_at, token_hash)
                 VALUES (1, 'ada', 'host', '2026-11-26T10:00:00.000Z', '2026-11-26T10:00:00.000Z', X'00');
             INSERT INTO items (id, kind, slug, title, status, created_at, updated_at)
                 VALUES (1, 'task', 'a', 'A', 'Initial', '2026-11-26T10:00:00.000Z', '2026-11-26T10:00:00.000Z');
             INSERT INTO items (id, kind, slug, title, status, created_at, updated_at)
                 VALUES (2, 'task', 'b', 'B', 'Initial', '2026-11-26T10:00:00.000Z', '2026-11-26T10:00:00.000Z');
             INSERT INTO blocks (id, item_id, position, kind, gap_before, markdown, gate_id, origin, created_at, updated_at)
                 VALUES ('abcd1234', 1, 0, 'heading', 'blank', '# Title', NULL, '{\"human\":true}', '2026-11-26T10:00:00.000Z', '2026-11-26T10:00:00.000Z');
             INSERT INTO blocks (id, item_id, position, kind, gap_before, markdown, gate_id, origin, created_at, updated_at)
                 VALUES ('wxyz5678', 1, 1, 'paragraph', 'blank', 'One paragraph.', NULL, '{\"human\":true}', '2026-11-26T10:00:00.000Z', '2026-11-26T10:00:00.000Z');",
        )
        .unwrap();

        apply(&mut conn, None).unwrap();

        let item = repo::items::get(&conn, nazarick_core::model::ItemId(1))
            .unwrap()
            .unwrap();
        assert!(item.token_count > 0);
        assert_eq!(
            item.token_count as usize,
            repo::blocks::page_token_count(&repo::blocks::list(&conn, item.id).unwrap())
        );
        assert_eq!(item.version, 1);
        // The item with no block has no token.
        let empty = repo::items::get(&conn, nazarick_core::model::ItemId(2))
            .unwrap()
            .unwrap();
        assert_eq!(empty.token_count, 0);
    }
}
