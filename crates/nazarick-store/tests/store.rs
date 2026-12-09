//! The tests of the store of phase 2. Each test uses a database file in a directory of
//! `tempfile::tempdir`.

use std::sync::Arc;

use nazarick_core::error::{Error, ErrorCode, Result};
use nazarick_core::model::{BlockId, Identity, Item, ItemId, Kind, Status};
use nazarick_store::error_map::SqlResultExt;
use nazarick_store::migrate;
use nazarick_store::repo::{identities, import_keys, items, tags};
use nazarick_store::snapshot::{
    SnapshotPolicy, SnapshotReason, list_snapshots, make_snapshot, prune_snapshots,
};
use nazarick_store::store::{Clock, HistoryEntry, Store};
use nazarick_store::{ids, ops};
use rusqlite::{Connection, params};
use serde_json::json;

/// A time in the form of the database.
const T1: &str = "2026-11-26T10:00:00.001Z";
const T2: &str = "2026-11-26T10:00:00.002Z";
const T3: &str = "2026-11-26T10:00:00.003Z";
const T4: &str = "2026-11-26T10:00:00.004Z";
const T5: &str = "2026-11-26T10:00:00.005Z";

/// Makes a status.
fn status(name: &str) -> Status {
    Status(name.to_string())
}

/// Makes the item of a test, with no fields and no source.
fn new_item(kind: Kind, slug: &str, title: &str, now: &str) -> items::NewItem {
    items::NewItem {
        kind,
        slug: slug.to_string(),
        title: title.to_string(),
        project: None,
        status: status("Initial"),
        fields: serde_json::Map::new(),
        source: None,
        now: now.to_string(),
    }
}

/// Inserts an item in a write of the human identity and returns it.
fn insert_item(store: &Store, new: items::NewItem) -> Item {
    store
        .write(1, |tx, log| {
            let item = items::insert(tx, new)?;
            log.record(HistoryEntry {
                item_id: Some(item.id),
                block_id: None,
                operation: ops::ITEM_CREATE,
                before: None,
                after: Some(json!({ "entity": "item", "state": { "id": item.id.0 } })),
                ref_seq: None,
            })?;
            Ok(item)
        })
        .unwrap()
}

/// Counts the rows of a table.
fn count(store: &Store, table: &str) -> i64 {
    store
        .read(|conn| {
            conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .internal()
        })
        .unwrap()
}

/// The plan that SQLite makes for a query.
fn query_plan(conn: &Connection, sql: &str, value: &str) -> Vec<String> {
    conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
        .unwrap()
        .query_map(params![value], |row| row.get::<_, String>(3))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

/// The names of the tables and the indexes of the schema, without the ones of SQLite.
fn schema_names(conn: &Connection) -> Vec<String> {
    conn.prepare("SELECT name FROM sqlite_master WHERE name NOT LIKE 'sqlite_%' ORDER BY name")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

// ---------------------------------------------------------------------------------------------
// open

#[test]
fn open_creates_the_file_and_the_schema_in_a_new_directory() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("data").join("nazarick.db");
    assert!(!db_path.exists());

    let store = Store::open(&db_path, "ada", None).unwrap();

    assert!(db_path.is_file());
    assert_eq!(store.db_path(), db_path);
    store
        .read(|conn| {
            let versions: Vec<(i64, String)> = conn
                .prepare("SELECT version, applied_at FROM schema_migrations")
                .unwrap()
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            assert_eq!(versions.len(), 3);
            assert_eq!(versions[0].0, 1);
            assert_eq!(versions[1].0, 2);
            assert_eq!(versions[2].0, 3);
            assert_eq!(versions[0].1.len(), "2026-11-26T10:00:00.123Z".len());

            let names = schema_names(conn);
            for expected in [
                "gates",
                "identities",
                "items",
                // The index of the slug by scope: the migration 3 replaced
                // `items_kind_slug`.
                "items_slug_project",
                "item_tags",
                "import_keys",
                "dangling_relations",
                "blocks",
                "relations",
                "transactions",
                "history",
                "fts_words",
                "fts_trigram",
                "vocab",
                "vocab_stems",
                "block_mentions",
                "item_mentions",
            ] {
                assert!(
                    names.iter().any(|name| name == expected),
                    "{expected} is missing"
                );
            }
            assert_eq!(store_max_seq(conn), 0);
            Ok(())
        })
        .unwrap();
}

fn store_max_seq(conn: &Connection) -> i64 {
    conn.query_row(
        "SELECT COALESCE(MAX(seq), 0) FROM transactions",
        [],
        |row| row.get(0),
    )
    .unwrap()
}

#[test]
fn open_a_second_time_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("nazarick.db");
    let first = Store::open(&db_path, "ada", None).unwrap();
    let before = snapshot_of_open(&first);
    let names_before = first.read(|conn| Ok(schema_names(conn))).unwrap();

    let second = Store::open(&db_path, "ada", None).unwrap();

    assert_eq!(snapshot_of_open(&second), before);
    assert_eq!(
        second.read(|conn| Ok(schema_names(conn))).unwrap(),
        names_before
    );
    assert_eq!(second.max_seq().unwrap(), 0);
}

/// The state that a second open must not change.
fn snapshot_of_open(store: &Store) -> Vec<(i64, i64, String, String, String)> {
    store
        .read(|conn| {
            let rows: Vec<(i64, i64, String, String, String)> = conn
                .prepare(
                    "SELECT id, (SELECT COUNT(*) FROM schema_migrations), name, created_at, last_used_at
                     FROM identities ORDER BY id",
                )
                .unwrap()
                .query_map([], |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                })
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            Ok(rows)
        })
        .unwrap()
}

#[test]
fn open_sets_the_mode_and_the_pragmas_of_the_connection() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    store
        .read(|conn| {
            let mode: String = conn
                .query_row("PRAGMA journal_mode", [], |row| row.get(0))
                .unwrap();
            assert_eq!(mode, "wal");
            let foreign_keys: i64 = conn
                .query_row("PRAGMA foreign_keys", [], |row| row.get(0))
                .unwrap();
            assert_eq!(foreign_keys, 1);
            let busy_timeout: i64 = conn
                .query_row("PRAGMA busy_timeout", [], |row| row.get(0))
                .unwrap();
            assert_eq!(busy_timeout, 5000);
            Ok(())
        })
        .unwrap();
}

#[test]
fn open_makes_the_human_identity_with_id_1_and_the_workspace_host() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();

    let human = store
        .read(|conn| identities::get(conn, identities::HUMAN_ID))
        .unwrap()
        .unwrap();
    assert_eq!(
        human,
        Identity {
            id: 1,
            name: "ada".to_string(),
            workspace: "host".to_string(),
            project: None,
            branch: None,
            gate: None,
        }
    );
    store
        .read(|conn| {
            // The human has no token: the hash is a placeholder of 32 bytes.
            let (hash_len, created, used): (i64, String, String) = conn
                .query_row(
                    "SELECT LENGTH(token_hash), created_at, last_used_at FROM identities WHERE id = 1",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .unwrap();
            assert_eq!(hash_len, 32);
            assert_eq!(created.len(), "2026-11-26T10:00:00.123Z".len());
            assert_eq!(used, created);
            assert_eq!(count_rows(conn, "identities"), 1);
            Ok(())
        })
        .unwrap();
}

/// Counts the rows of a table on a connection.
fn count_rows(conn: &Connection, table: &str) -> i64 {
    conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
        row.get(0)
    })
    .unwrap()
}

#[test]
fn open_changes_the_name_of_the_human_when_the_os_user_name_changes() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("nazarick.db");
    Store::open(&db_path, "ada", None).unwrap();
    let before = Store::open(&db_path, "ada", None)
        .unwrap()
        .read(|conn| identities::get(conn, 1))
        .unwrap()
        .unwrap();

    let store = Store::open(&db_path, "grace", None).unwrap();

    let human = store
        .read(|conn| identities::get(conn, 1))
        .unwrap()
        .unwrap();
    assert_eq!(human.name, "grace");
    assert_eq!(human.workspace, before.workspace);
    assert_eq!(
        store
            .read(|conn| Ok(count_rows(conn, "identities")))
            .unwrap(),
        1
    );
}

#[test]
fn open_of_a_new_database_makes_no_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let snapshots = dir.path().join("snapshots");
    let policy = SnapshotPolicy {
        dir: snapshots.clone(),
        keep: 30,
    };
    Store::open(&dir.path().join("nazarick.db"), "ada", Some(&policy)).unwrap();
    assert!(list_snapshots(&snapshots).unwrap().is_empty());
}

// ---------------------------------------------------------------------------------------------
// write

#[test]
fn a_write_that_returns_an_error_leaves_no_row() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();

    let error = store
        .write(1, |tx, log| {
            let item = items::insert(tx, new_item(Kind::Task, "a", "A", T1))?;
            log.record(HistoryEntry {
                item_id: Some(item.id),
                block_id: None,
                operation: ops::ITEM_CREATE,
                before: None,
                after: None,
                ref_seq: None,
            })?;
            Err::<(), _>(Error::internal("The use case stops here"))
        })
        .unwrap_err();

    assert_eq!(error.message, "The use case stops here");
    assert_eq!(count(&store, "transactions"), 0);
    assert_eq!(count(&store, "history"), 0);
    assert_eq!(count(&store, "items"), 0);
    assert_eq!(store.max_seq().unwrap(), 0);
    // The connection is in no transaction after the rollback.
    store
        .read(|conn| {
            assert!(conn.is_autocommit());
            Ok(())
        })
        .unwrap();
}

#[test]
fn two_writes_give_the_seq_1_and_2() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();

    let first = store.write(1, |_, log| Ok(log.seq())).unwrap();
    let second = store.write(1, |_, log| Ok(log.seq())).unwrap();

    assert_eq!((first, second), (1, 2));
    assert_eq!(store.max_seq().unwrap(), 2);
    store
        .read(|conn| {
            let rows: Vec<(i64, String, i64)> = conn
                .prepare("SELECT seq, at, identity_id FROM transactions ORDER BY seq")
                .unwrap()
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0].0, 1);
            assert_eq!(rows[1].0, 2);
            assert_eq!(rows[0].2, 1);
            assert_eq!(rows[0].1.len(), "2026-11-26T10:00:00.123Z".len());
            Ok(())
        })
        .unwrap();
}

#[test]
fn record_writes_the_row_with_the_seq_and_the_time_of_the_log() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    let clock: Clock = Arc::new(|| T2.to_string());
    let store = store.with_clock(clock);

    let (seq, now) = store
        .write(1, |tx, log| {
            let item = items::insert(tx, new_item(Kind::Task, "a", "A", log.now()))?;
            let entry = HistoryEntry {
                item_id: Some(item.id),
                block_id: Some(BlockId("abcd1234".to_string())),
                operation: ops::BLOCK_REPLACE,
                before: Some(json!({ "entity": "block", "state": { "markdown": "old" } })),
                after: Some(json!({ "entity": "block", "state": { "markdown": "new" } })),
                ref_seq: Some(7),
            };
            log.record(entry.clone())?;
            Ok((log.seq(), log.now().to_string()))
        })
        .unwrap();

    assert_eq!((seq, now.as_str()), (1, T2));
    store
        .read(|conn| {
            let row: (i64, i64, String, String, String, String, i64) = conn
                .query_row(
                    "SELECT seq, item_id, block_id, operation, before, after, ref_seq
                     FROM history",
                    [],
                    |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                            row.get(5)?,
                            row.get(6)?,
                        ))
                    },
                )
                .unwrap();
            assert_eq!(row.0, 1);
            assert_eq!(row.1, 1);
            assert_eq!(row.2, "abcd1234");
            assert_eq!(row.3, "block_replace");
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&row.4).unwrap(),
                json!({ "entity": "block", "state": { "markdown": "old" } })
            );
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&row.5).unwrap(),
                json!({ "entity": "block", "state": { "markdown": "new" } })
            );
            assert_eq!(row.6, 7);
            let at: String = conn
                .query_row("SELECT at FROM transactions WHERE seq = 1", [], |row| {
                    row.get(0)
                })
                .unwrap();
            assert_eq!(at, T2);
            Ok(())
        })
        .unwrap();
}

#[test]
fn a_panic_in_a_write_rolls_back_and_the_store_stays_usable() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        store.write(1, |tx, _| -> Result<()> {
            items::insert(tx, new_item(Kind::Task, "a", "A", T1))?;
            panic!("A use case fails");
        })
    }));
    assert!(result.is_err());

    assert_eq!(count(&store, "transactions"), 0);
    assert_eq!(count(&store, "items"), 0);
    // The store takes the connection from the poisoned mutex.
    assert_eq!(store.write(1, |_, log| Ok(log.seq())).unwrap(), 1);
}

#[test]
fn a_write_with_an_unknown_identity_is_an_internal_error() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();

    let error = store.write(99, |_, _| Ok(())).unwrap_err();

    assert_eq!(error.code, ErrorCode::Internal);
    assert!(error.message.contains("FOREIGN KEY"), "{}", error.message);
    assert_eq!(count(&store, "transactions"), 0);
}

// ---------------------------------------------------------------------------------------------
// items

#[test]
fn insert_and_get_read_each_column() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    let mut fields = serde_json::Map::new();
    fields.insert("priority".to_string(), json!("High"));
    fields.insert("estimate".to_string(), json!(3));

    let item = insert_item(
        &store,
        items::NewItem {
            kind: Kind::Task,
            slug: "fix-login".to_string(),
            title: "Fix the login".to_string(),
            project: Some("demo_web_app".to_string()),
            status: status("Initial"),
            fields: fields.clone(),
            source: Some("work".to_string()),
            now: T1.to_string(),
        },
    );

    let expected = Item {
        id: item.id,
        kind: Kind::Task,
        slug: "fix-login".to_string(),
        title: "Fix the login".to_string(),
        project: Some("demo_web_app".to_string()),
        status: status("Initial"),
        tags: Vec::new(),
        fields,
        source: Some("work".to_string()),
        version: 1,
        created_at: T1.to_string(),
        updated_at: T1.to_string(),
        deleted_at: None,
        // The item has no block: its page has no token.
        token_count: 0,
    };
    assert_eq!(item, expected);
    assert_eq!(
        store.read(|conn| items::get(conn, item.id)).unwrap(),
        Some(expected)
    );
    assert_eq!(
        store
            .read(|conn| items::get_by_slug(conn, "fix-login", Some("demo_web_app")))
            .unwrap(),
        Some(item.clone())
    );
    // The slug is not in the scope of the items that have no project.
    assert_eq!(
        store
            .read(|conn| items::get_by_slug(conn, "fix-login", None))
            .unwrap(),
        None
    );
    assert_eq!(
        store.read(|conn| items::get(conn, ItemId(999))).unwrap(),
        None
    );
    assert_eq!(store.read(items::all_ids).unwrap(), vec![item.id]);
}

#[test]
fn a_second_item_with_the_same_slug_in_the_same_scope_gives_an_internal_error() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    insert_item(&store, new_item(Kind::Task, "a", "A", T1));

    let error = store
        .write(1, |tx, _| {
            items::insert(tx, new_item(Kind::Task, "a", "A again", T2))?;
            Ok(())
        })
        .unwrap_err();

    assert_eq!(error.code, ErrorCode::Internal);
    assert!(
        error.message.contains("UNIQUE constraint failed"),
        "{}",
        error.message
    );
    assert_eq!(count(&store, "items"), 1);
    assert_eq!(count(&store, "transactions"), 1);

    // The same slug in another kind of the same scope is refused too: a slug is unique
    // in one scope, in each kind.
    let error = store
        .write(1, |tx, _| {
            items::insert(tx, new_item(Kind::Plan, "a", "A", T2))?;
            Ok(())
        })
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Internal);

    // The same slug in another scope is free.
    let mut other = new_item(Kind::Plan, "a", "A", T2);
    other.project = Some("nazarick".to_string());
    let other = insert_item(&store, other);
    assert_eq!(other.kind, Kind::Plan);
}

#[test]
fn the_same_slug_is_accepted_in_two_scopes_and_refused_in_one_scope_in_two_kinds() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    let without_project = insert_item(&store, new_item(Kind::Memory, "notes", "N", T1));
    let mut in_project = new_item(Kind::Memory, "notes", "N", T2);
    in_project.project = Some("nazarick".to_string());
    let in_project = insert_item(&store, in_project);
    assert_ne!(without_project.id, in_project.id);

    assert_eq!(
        store
            .read(|conn| items::get_by_slug(conn, "notes", None))
            .unwrap(),
        Some(without_project.clone())
    );
    assert_eq!(
        store
            .read(|conn| items::get_by_slug(conn, "notes", Some("nazarick")))
            .unwrap(),
        Some(in_project.clone())
    );
    assert_eq!(
        store
            .read(|conn| items::get_by_slug(conn, "notes", Some("sample_app")))
            .unwrap(),
        None
    );
    // The items that have the slug: one for each scope, in the order of the ids.
    assert_eq!(
        store
            .read(|conn| items::find_by_slug(conn, "notes"))
            .unwrap(),
        [without_project, in_project]
    );

    // A third item with the slug `notes` in the project `nazarick`, of another kind.
    let mut third = new_item(Kind::Task, "notes", "N", T2);
    third.project = Some("nazarick".to_string());
    let error = store
        .write(1, |tx, _| {
            items::insert(tx, third)?;
            Ok(())
        })
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Internal);
    assert_eq!(count(&store, "items"), 2);
}

#[test]
fn update_versioned_increments_the_version_and_sets_each_change() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    let item = insert_item(
        &store,
        items::NewItem {
            project: Some("p1".to_string()),
            source: Some("work".to_string()),
            ..new_item(Kind::Task, "a", "A", T1)
        },
    );

    store
        .write(1, |tx, _| {
            items::update_versioned(
                tx,
                item.id,
                1,
                items::ItemChanges {
                    slug: Some("new-slug".to_string()),
                    title: Some("New title".to_string()),
                    project: Some(Some("p2".to_string())),
                    status: Some(status("Done")),
                    fields: Some(
                        vec![("key".to_string(), json!("NAZ-1"))]
                            .into_iter()
                            .collect(),
                    ),
                    source: Some(Some("stub".to_string())),
                    now: T2.to_string(),
                },
            )
        })
        .unwrap();

    let changed = store
        .read(|conn| items::get(conn, item.id))
        .unwrap()
        .unwrap();
    assert_eq!(changed.version, 2);
    assert_eq!(changed.slug, "new-slug");
    assert_eq!(changed.title, "New title");
    assert_eq!(changed.project.as_deref(), Some("p2"));
    assert_eq!(changed.status, status("Done"));
    assert_eq!(changed.fields["key"], json!("NAZ-1"));
    assert_eq!(changed.source.as_deref(), Some("stub"));
    assert_eq!(changed.created_at, T1);
    assert_eq!(changed.updated_at, T2);
    assert_eq!(changed.deleted_at, None);

    // A change of no field adds one to the version. `Some(None)` removes the value.
    store
        .write(1, |tx, _| {
            items::update_versioned(
                tx,
                item.id,
                2,
                items::ItemChanges {
                    slug: None,
                    title: None,
                    project: Some(None),
                    status: None,
                    fields: None,
                    source: Some(None),
                    now: T3.to_string(),
                },
            )
        })
        .unwrap();
    let changed = store
        .read(|conn| items::get(conn, item.id))
        .unwrap()
        .unwrap();
    assert_eq!(changed.version, 3);
    assert_eq!(changed.project, None);
    assert_eq!(changed.source, None);
    assert_eq!(changed.slug, "new-slug");
    assert_eq!(changed.fields["key"], json!("NAZ-1"));
    assert_eq!(changed.updated_at, T3);
}

#[test]
fn update_versioned_with_an_old_version_gives_conflict_with_the_current_version() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    let item = insert_item(&store, new_item(Kind::Task, "a", "A", T1));
    let changes = items::ItemChanges {
        slug: None,
        title: Some("New title".to_string()),
        project: None,
        status: None,
        fields: None,
        source: None,
        now: T2.to_string(),
    };
    store
        .write(1, |tx, _| {
            items::update_versioned(tx, item.id, 1, changes.clone())
        })
        .unwrap();

    let error = store
        .write(1, |tx, _| items::update_versioned(tx, item.id, 1, changes))
        .unwrap_err();

    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(error.details, json!({ "current_version": 2 }));
    // Nothing changed.
    let after = store
        .read(|conn| items::get(conn, item.id))
        .unwrap()
        .unwrap();
    assert_eq!(after.version, 2);
    assert_eq!(after.title, "New title");
    assert_eq!(after.updated_at, T2);

    // A version that is above the current version is a conflict too.
    let error = store
        .write(1, |tx, _| {
            items::update_versioned(
                tx,
                item.id,
                9,
                items::ItemChanges {
                    slug: None,
                    title: None,
                    project: None,
                    status: None,
                    fields: None,
                    source: None,
                    now: T3.to_string(),
                },
            )
        })
        .unwrap_err();
    assert_eq!(error.details, json!({ "current_version": 2 }));
}

#[test]
fn update_versioned_of_an_unknown_item_gives_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();

    let error = store
        .write(1, |tx, _| {
            items::update_versioned(
                tx,
                ItemId(42),
                1,
                items::ItemChanges {
                    slug: None,
                    title: None,
                    project: None,
                    status: None,
                    fields: None,
                    source: None,
                    now: T1.to_string(),
                },
            )
        })
        .unwrap_err();

    assert_eq!(error.code, ErrorCode::NotFound);
    assert_eq!(error.details, json!({ "what": "item", "id": 42 }));
}

/// The items of the tests of `list`.
fn items_for_the_filter(store: &Store) -> Vec<ItemId> {
    let items = vec![
        insert_item(
            store,
            items::NewItem {
                project: Some("p1".to_string()),
                ..new_item(Kind::Task, "a", "A", T1)
            },
        )
        .id,
        insert_item(
            store,
            items::NewItem {
                project: Some("p1".to_string()),
                status: status("Done"),
                ..new_item(Kind::Task, "b", "B", T2)
            },
        )
        .id,
        insert_item(
            store,
            items::NewItem {
                status: status("Draft"),
                ..new_item(Kind::Plan, "c", "C", T3)
            },
        )
        .id,
        insert_item(
            store,
            items::NewItem {
                project: Some("p2".to_string()),
                ..new_item(Kind::Task, "d", "D", T4)
            },
        )
        .id,
        insert_item(
            store,
            items::NewItem {
                status: status("Note"),
                ..new_item(Kind::Memory, "e", "E", T5)
            },
        )
        .id,
    ];
    // The fourth item is deleted.
    store
        .write(1, |tx, _| {
            items::set_deleted_at(tx, items[3], Some(T4.to_string()))
        })
        .unwrap();
    items
}

#[test]
fn list_with_each_filter() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    let ids = items_for_the_filter(&store);
    let list = |filter: items::ItemFilter| -> Vec<i64> {
        store
            .read(|conn| items::list(conn, filter))
            .unwrap()
            .into_iter()
            .map(|item| item.id.0)
            .collect()
    };
    let id = |positions: &[usize]| positions.iter().map(|&p| ids[p].0).collect::<Vec<_>>();

    assert_eq!(list(items::ItemFilter::default()), id(&[0, 1, 2, 3, 4]));

    assert_eq!(
        list(items::ItemFilter {
            kind: Some(Kind::Task),
            ..Default::default()
        }),
        id(&[0, 1, 3])
    );
    assert_eq!(
        list(items::ItemFilter {
            kind: Some(Kind::Plan),
            ..Default::default()
        }),
        id(&[2])
    );

    assert_eq!(
        list(items::ItemFilter {
            project: Some("p1".to_string()),
            ..Default::default()
        }),
        id(&[0, 1])
    );
    assert_eq!(
        list(items::ItemFilter {
            project: Some("no".to_string()),
            ..Default::default()
        }),
        Vec::<i64>::new()
    );

    assert_eq!(
        list(items::ItemFilter {
            statuses: Some(vec![status("Initial")]),
            ..Default::default()
        }),
        id(&[0, 3])
    );
    assert_eq!(
        list(items::ItemFilter {
            statuses: Some(vec![status("Initial"), status("Note")]),
            ..Default::default()
        }),
        id(&[0, 3, 4])
    );
    assert_eq!(
        list(items::ItemFilter {
            statuses: Some(Vec::<Status>::new()),
            ..Default::default()
        }),
        Vec::<i64>::new()
    );

    assert_eq!(
        list(items::ItemFilter {
            exclude_statuses: Some(vec![status("Initial")]),
            ..Default::default()
        }),
        id(&[1, 2, 4])
    );
    assert_eq!(
        list(items::ItemFilter {
            exclude_statuses: Some(Vec::new()),
            ..Default::default()
        }),
        id(&[0, 1, 2, 3, 4])
    );

    assert_eq!(
        list(items::ItemFilter {
            not_deleted: true,
            ..Default::default()
        }),
        id(&[0, 1, 2, 4])
    );

    assert_eq!(
        list(items::ItemFilter {
            limit: Some(2),
            ..Default::default()
        }),
        id(&[0, 1])
    );
    assert_eq!(
        list(items::ItemFilter {
            limit: Some(99),
            ..Default::default()
        }),
        id(&[0, 1, 2, 3, 4])
    );

    assert_eq!(
        list(items::ItemFilter {
            updated_after: Some(T2.to_string()),
            ..Default::default()
        }),
        id(&[2, 3, 4])
    );
    assert_eq!(
        list(items::ItemFilter {
            updated_before: Some(T3.to_string()),
            ..Default::default()
        }),
        id(&[0, 1])
    );

    assert_eq!(
        list(items::ItemFilter {
            kind: Some(Kind::Task),
            statuses: Some(vec![status("Initial"), status("Done")]),
            not_deleted: true,
            limit: Some(1),
            ..Default::default()
        }),
        id(&[0])
    );

    // A deleted item stays in the list without `not_deleted`, with its time of deletion.
    let deleted = store
        .read(|conn| {
            items::list(
                conn,
                items::ItemFilter {
                    project: Some("p2".to_string()),
                    ..Default::default()
                },
            )
        })
        .unwrap();
    assert_eq!(deleted.len(), 1);
    assert_eq!(deleted[0].deleted_at.as_deref(), Some(T4));
}

#[test]
fn set_tags_replaces_the_tags_and_the_item_has_them() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    let item = insert_item(&store, new_item(Kind::Task, "a", "A", T1));

    store
        .write(1, |tx, _| {
            items::set_tags(tx, item.id, &["b".to_string(), "a".to_string()])
        })
        .unwrap();
    assert_eq!(
        store
            .read(|conn| items::get(conn, item.id))
            .unwrap()
            .unwrap()
            .tags,
        vec!["a".to_string(), "b".to_string()]
    );

    // A tag two times in the list is one row.
    store
        .write(1, |tx, _| {
            items::set_tags(
                tx,
                item.id,
                &["a".to_string(), "a".to_string(), "c".to_string()],
            )
        })
        .unwrap();
    assert_eq!(
        store
            .read(|conn| items::get(conn, item.id))
            .unwrap()
            .unwrap()
            .tags,
        vec!["a".to_string(), "c".to_string()]
    );
    assert_eq!(count(&store, "item_tags"), 2);

    store
        .write(1, |tx, _| items::set_tags(tx, item.id, &[]))
        .unwrap();
    assert!(
        store
            .read(|conn| items::get(conn, item.id))
            .unwrap()
            .unwrap()
            .tags
            .is_empty()
    );
}

#[test]
fn set_deleted_at_sets_and_removes_the_time_of_the_deletion() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    let item = insert_item(&store, new_item(Kind::Task, "a", "A", T1));

    store
        .write(1, |tx, _| {
            items::set_deleted_at(tx, item.id, Some(T2.to_string()))
        })
        .unwrap();
    assert_eq!(
        store
            .read(|conn| items::get(conn, item.id))
            .unwrap()
            .unwrap()
            .deleted_at
            .as_deref(),
        Some(T2)
    );

    store
        .write(1, |tx, _| items::set_deleted_at(tx, item.id, None))
        .unwrap();
    assert_eq!(
        store
            .read(|conn| items::get(conn, item.id))
            .unwrap()
            .unwrap()
            .deleted_at,
        None
    );
    assert_eq!(count(&store, "items"), 1);
}

#[test]
fn find_by_field_finds_a_ticket_by_its_key() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    let ticket = |key: &str, slug: &str| items::NewItem {
        fields: vec![("key".to_string(), json!(key))].into_iter().collect(),
        ..new_item(Kind::Ticket, slug, key, T1)
    };
    let one = insert_item(&store, ticket("NAZ-1", "one"));
    let two = insert_item(&store, ticket("NAZ-2", "two"));
    // A task with the same key is not a ticket.
    insert_item(
        &store,
        items::NewItem {
            fields: vec![("key".to_string(), json!("NAZ-1"))]
                .into_iter()
                .collect(),
            ..new_item(Kind::Task, "three", "NAZ-1", T1)
        },
    );

    store
        .read(|conn| {
            assert_eq!(items::find_by_field(conn, Kind::Ticket, "key", "NAZ-1").unwrap(), vec![one.clone()]);
            assert_eq!(items::find_by_field(conn, Kind::Ticket, "key", "NAZ-2").unwrap(), vec![two.clone()]);
            assert!(items::find_by_field(conn, Kind::Ticket, "key", "NAZ-3").unwrap().is_empty());

            // The query uses the expression index of the identity field.
            let plan = query_plan(
                conn,
                "SELECT i.id FROM items i WHERE i.kind = 'ticket' AND json_extract(fields, '$.key') = ?1 ORDER BY i.id",
                "NAZ-1",
            );
            assert!(plan.iter().any(|line| line.contains("items_ticket_key")), "{plan:?}");
            Ok(())
        })
        .unwrap();
}

#[test]
fn find_by_field_finds_each_identity_field_and_uses_the_expression_index() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    let field =
        |name: &str, value: serde_json::Value| -> serde_json::Map<String, serde_json::Value> {
            vec![(name.to_string(), value)].into_iter().collect()
        };
    let pr = insert_item(
        &store,
        items::NewItem {
            fields: field("number", json!(123)),
            ..new_item(Kind::Pr, "pr", "A pull request", T1)
        },
    );
    let doc = insert_item(
        &store,
        items::NewItem {
            fields: field("url", json!("https://example.test/doc")),
            ..new_item(Kind::Doc, "doc", "A document", T1)
        },
    );
    let branch = insert_item(
        &store,
        items::NewItem {
            fields: field("name", json!("feature/x")),
            ..new_item(Kind::Branch, "branch", "A branch", T1)
        },
    );

    store
        .read(|conn| {
            // The number of a pull request is an integer: the value has the same type.
            assert_eq!(items::find_by_field(conn, Kind::Pr, "number", 123_i64).unwrap(), vec![pr.clone()]);
            assert!(items::find_by_field(conn, Kind::Pr, "number", "123").unwrap().is_empty());
            assert!(items::find_by_field(conn, Kind::Pr, "url", "https://example.test/no").unwrap().is_empty());
            assert_eq!(items::find_by_field(conn, Kind::Doc, "url", "https://example.test/doc").unwrap(), vec![doc.clone()]);
            assert_eq!(items::find_by_field(conn, Kind::Branch, "name", "feature/x").unwrap(), vec![branch.clone()]);

            for (kind, expression, index, value) in [
                (Kind::Ticket, "json_extract(fields, '$.key')", "items_ticket_key", "NAZ-1"),
                (Kind::Branch, "json_extract(fields, '$.name')", "items_branch_name", "feature/x"),
                (Kind::Pr, "json_extract(fields, '$.number')", "items_pr_number", "123"),
                (Kind::Pr, "json_extract(fields, '$.url')", "items_pr_url", "https://example.test/a"),
                (Kind::Doc, "json_extract(fields, '$.url')", "items_doc_url", "https://example.test/a"),
            ] {
                let plan = query_plan(
                    conn,
                    &format!("SELECT i.id FROM items i WHERE i.kind = '{}' AND {expression} = ?1 ORDER BY i.id", kind.as_str()),
                    value,
                );
                assert!(plan.iter().any(|line| line.contains(index)), "{index}: {plan:?}");
            }
            Ok(())
        })
        .unwrap();
}

#[test]
fn find_by_field_reads_the_items_of_the_kind_for_a_field_without_an_index() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    let mut fields = serde_json::Map::new();
    fields.insert("area".to_string(), json!("auth"));
    let with_area = insert_item(
        &store,
        items::NewItem {
            fields,
            ..new_item(Kind::Task, "a", "A", T1)
        },
    );
    insert_item(&store, new_item(Kind::Task, "b", "B", T1));

    store
        .read(|conn| {
            assert_eq!(
                items::find_by_field(conn, Kind::Task, "area", "auth").unwrap(),
                vec![with_area.clone()]
            );
            assert!(
                items::find_by_field(conn, Kind::Task, "area", "no")
                    .unwrap()
                    .is_empty()
            );
            assert!(
                items::find_by_field(conn, Kind::Task, "no-such-field", "auth")
                    .unwrap()
                    .is_empty()
            );
            Ok(())
        })
        .unwrap();
}

// ---------------------------------------------------------------------------------------------
// tags

#[test]
fn of_item_gives_the_tags_of_an_item() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    let item = insert_item(&store, new_item(Kind::Task, "a", "A", T1));

    assert!(
        store
            .read(|conn| tags::of_item(conn, item.id))
            .unwrap()
            .is_empty()
    );
    store
        .write(1, |tx, _| {
            items::set_tags(
                tx,
                item.id,
                &["zeta".to_string(), "alpha".to_string(), "mid".to_string()],
            )
        })
        .unwrap();
    assert_eq!(
        store.read(|conn| tags::of_item(conn, item.id)).unwrap(),
        vec!["alpha".to_string(), "mid".to_string(), "zeta".to_string()]
    );
    // An item that does not exist has no tags.
    assert!(
        store
            .read(|conn| tags::of_item(conn, ItemId(99)))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn item_ids_with_tags_gives_the_items_that_have_two_tags() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    let a = insert_item(&store, new_item(Kind::Task, "a", "A", T1));
    let b = insert_item(&store, new_item(Kind::Task, "b", "B", T1));
    let c = insert_item(&store, new_item(Kind::Task, "c", "C", T1));
    let tag = |id: ItemId, names: &[&str]| {
        store
            .write(1, |tx, _| {
                let names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
                items::set_tags(tx, id, &names)
            })
            .unwrap();
    };
    tag(a.id, &["auth", "web"]);
    tag(b.id, &["auth"]);
    tag(c.id, &["auth", "web", "urgent"]);

    let with = |names: &[&str]| -> Vec<ItemId> {
        let names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
        store
            .read(|conn| tags::item_ids_with_tags(conn, &names))
            .unwrap()
    };
    assert_eq!(with(&["auth", "web"]), vec![a.id, c.id]);
    assert_eq!(with(&["auth"]), vec![a.id, b.id, c.id]);
    assert_eq!(with(&["web", "auth", "urgent"]), vec![c.id]);
    assert!(with(&["no"]).is_empty());
    assert!(with(&[]).is_empty());
}

// ---------------------------------------------------------------------------------------------
// import_keys

#[test]
fn put_get_and_remove_an_import_key() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    let item = insert_item(&store, new_item(Kind::Task, "a", "A", T1));

    assert_eq!(
        store
            .read(|conn| import_keys::get(conn, "work", "notes/a.md"))
            .unwrap(),
        None
    );

    store
        .write(1, |tx, _| {
            import_keys::put(tx, "work", "notes/a.md", item.id, Some("hash-1"))
        })
        .unwrap();
    let row = import_keys::ImportKeyRow {
        source: "work".to_string(),
        key: "notes/a.md".to_string(),
        item_id: item.id,
        hash: Some("hash-1".to_string()),
    };
    assert_eq!(
        store
            .read(|conn| import_keys::get(conn, "work", "notes/a.md"))
            .unwrap(),
        Some(row.clone())
    );

    // A second put of the key changes its hash.
    store
        .write(1, |tx, _| {
            import_keys::put(tx, "work", "notes/a.md", item.id, Some("hash-2"))
        })
        .unwrap();
    let changed = import_keys::ImportKeyRow {
        hash: Some("hash-2".to_string()),
        ..row.clone()
    };
    assert_eq!(
        store
            .read(|conn| import_keys::get(conn, "work", "notes/a.md"))
            .unwrap(),
        Some(changed.clone())
    );
    assert_eq!(count(&store, "import_keys"), 1);

    // The key of another source is another key, and `all_of` gives the keys of one source.
    store
        .write(1, |tx, _| {
            import_keys::put(tx, "plans", "notes/a.md", item.id, None)
        })
        .unwrap();
    assert_eq!(
        store
            .read(|conn| import_keys::all_of(conn, "work"))
            .unwrap(),
        vec![changed.clone()]
    );
    let other = store
        .read(|conn| import_keys::all_of(conn, "plans"))
        .unwrap();
    assert_eq!(other.len(), 1);
    assert_eq!(other[0].hash, None);
    assert!(
        store
            .read(|conn| import_keys::all_of(conn, "no"))
            .unwrap()
            .is_empty()
    );

    store
        .write(1, |tx, _| import_keys::remove(tx, "work", "notes/a.md"))
        .unwrap();
    assert_eq!(
        store
            .read(|conn| import_keys::get(conn, "work", "notes/a.md"))
            .unwrap(),
        None
    );
    assert_eq!(count(&store, "import_keys"), 1);
    // A key that the database does not have is not an error.
    store
        .write(1, |tx, _| import_keys::remove(tx, "work", "notes/a.md"))
        .unwrap();
}

// ---------------------------------------------------------------------------------------------
// identities

/// Inserts a gate by hand, because the repository of the gates is the work of another worker.
fn insert_gate(store: &Store, label: &str) -> i64 {
    store
        .write(1, |tx, _| {
            tx.execute(
                "INSERT INTO gates (label, state, created_at) VALUES (?1, 'open', ?2)",
                params![label, T1],
            )
            .internal()?;
            Ok(tx.last_insert_rowid())
        })
        .unwrap()
}

/// A hash of 32 bytes: the byte `seed` 32 times.
fn hash(seed: u8) -> Vec<u8> {
    vec![seed; 32]
}

#[test]
fn ensure_human_gives_the_same_id_two_times() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();

    let ids: Vec<i64> = store
        .write(1, |tx, _| {
            Ok(vec![
                identities::ensure_human(tx, "ada")?,
                identities::ensure_human(tx, "ada")?,
            ])
        })
        .unwrap();

    assert_eq!(ids, vec![1, 1]);
    assert_eq!(count(&store, "identities"), 1);
    assert_eq!(
        store
            .read(|conn| identities::find_by_name(conn, "ada"))
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn insert_an_agent_identity_and_find_it_by_the_first_8_bytes_of_its_hash() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    let gate_id = insert_gate(&store, "login");

    let agent = store
        .write(1, |tx, _| {
            identities::insert(
                tx,
                identities::NewIdentity {
                    name: "nova".to_string(),
                    workspace: "ws-one".to_string(),
                    project: Some("demo_web_app".to_string()),
                    branch: Some("feature/x".to_string()),
                    gate_id: Some(gate_id),
                    token_hash: hash(7),
                    now: T1.to_string(),
                },
            )
        })
        .unwrap();

    assert_eq!(
        agent,
        Identity {
            id: agent.id,
            name: "nova".to_string(),
            workspace: "ws-one".to_string(),
            project: Some("demo_web_app".to_string()),
            branch: Some("feature/x".to_string()),
            gate: Some("login".to_string()),
        }
    );
    assert_eq!(
        store.read(|conn| identities::get(conn, agent.id)).unwrap(),
        Some(agent.clone())
    );

    // The row has the full hash, and the search needs only the first 8 bytes.
    let rows = store
        .read(|conn| identities::find_by_hash_prefix(conn, &hash(7)[..8]))
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].identity, agent.clone());
    assert_eq!(rows[0].token_hash, hash(7));
    assert!(
        store
            .read(|conn| identities::find_by_hash_prefix(conn, &hash(8)[..8]))
            .unwrap()
            .is_empty()
    );
    assert!(
        store
            .read(|conn| identities::find_by_hash_prefix(conn, &[]))
            .unwrap()
            .is_empty()
    );

    // The names.
    assert_eq!(
        store
            .read(|conn| identities::find_by_name(conn, "nova"))
            .unwrap(),
        vec![agent.clone()]
    );
    assert!(
        store
            .read(|conn| identities::find_by_name(conn, "Nova"))
            .unwrap()
            .is_empty()
    );
    assert_eq!(store.read(|conn| identities::get(conn, 99)).unwrap(), None);
}

#[test]
fn touch_release_and_release_by_name() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    let gate_id = insert_gate(&store, "login");
    let new_identity = |name: &str, gate_id: Option<i64>, seed: u8| identities::NewIdentity {
        name: name.to_string(),
        workspace: "ws-one".to_string(),
        project: None,
        branch: Some("feature/x".to_string()),
        gate_id,
        token_hash: hash(seed),
        now: T1.to_string(),
    };
    let nova = store
        .write(1, |tx, _| {
            identities::insert(tx, new_identity("nova", Some(gate_id), 1))
        })
        .unwrap();
    let orion = store
        .write(1, |tx, _| {
            identities::insert(tx, new_identity("orion", None, 2))
        })
        .unwrap();
    store
        .write(1, |tx, _| {
            identities::insert(tx, new_identity("nova", None, 3))
        })
        .unwrap();

    // `touch` sets the time of the last use.
    store
        .read(|conn| identities::touch(conn, nova.id, T3))
        .unwrap();
    let used: (String, Option<String>) = store
        .read(|conn| {
            conn.query_row(
                "SELECT last_used_at, released_at FROM identities WHERE id = ?1",
                params![nova.id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .internal()
        })
        .unwrap();
    assert_eq!(used, (T3.to_string(), None));

    // `release` sets the time of the release.
    store
        .write(1, |tx, _| identities::release(tx, orion.id, T4))
        .unwrap();
    let released: Option<String> = store
        .read(|conn| {
            conn.query_row(
                "SELECT released_at FROM identities WHERE id = ?1",
                params![orion.id],
                |row| row.get(0),
            )
            .internal()
        })
        .unwrap();
    assert_eq!(released.as_deref(), Some(T4));

    // `release_by_name` releases each identity of the name that is not released.
    let released = store
        .write(1, |tx, _| identities::release_by_name(tx, "nova", T5))
        .unwrap();
    assert_eq!(released, 2);
    let released_again = store
        .write(1, |tx, _| identities::release_by_name(tx, "nova", T5))
        .unwrap();
    assert_eq!(released_again, 0);
    assert_eq!(
        store
            .write(1, |tx, _| identities::release_by_name(tx, "no", T5))
            .unwrap(),
        0
    );
    let last_used: String = store
        .read(|conn| {
            conn.query_row(
                "SELECT last_used_at FROM identities WHERE id = ?1",
                params![nova.id],
                |row| row.get(0),
            )
            .internal()
        })
        .unwrap();
    assert_eq!(last_used, T3);
}

#[test]
fn by_gate_gives_the_identities_of_the_gate_with_the_label() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    let login = insert_gate(&store, "login");
    let other = insert_gate(&store, "other");
    let new_identity = |name: &str, gate_id: Option<i64>, seed: u8| identities::NewIdentity {
        name: name.to_string(),
        workspace: "ws".to_string(),
        project: None,
        branch: None,
        gate_id,
        token_hash: hash(seed),
        now: T1.to_string(),
    };
    let nova = store
        .write(1, |tx, _| {
            identities::insert(tx, new_identity("nova", Some(login), 1))
        })
        .unwrap();
    store
        .write(1, |tx, _| {
            identities::insert(tx, new_identity("orion", Some(other), 2))
        })
        .unwrap();
    let no_gate = store
        .write(1, |tx, _| {
            identities::insert(tx, new_identity("echo", None, 3))
        })
        .unwrap();

    assert_eq!(
        store.read(|conn| identities::by_gate(conn, login)).unwrap(),
        vec![nova.clone()]
    );
    assert_eq!(
        store
            .read(|conn| identities::by_gate(conn, other))
            .unwrap()
            .len(),
        1
    );
    assert!(
        store
            .read(|conn| identities::by_gate(conn, 99))
            .unwrap()
            .is_empty()
    );
    assert_eq!(no_gate.gate, None);
}

// ---------------------------------------------------------------------------------------------
// snapshots

#[test]
fn make_snapshot_writes_the_two_files_and_the_copy_has_the_same_max_seq() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    insert_item(&store, new_item(Kind::Task, "a", "A", T1));
    insert_item(&store, new_item(Kind::Task, "b", "B", T2));
    let snapshots = dir.path().join("snapshots");

    let path = store
        .read(|conn| make_snapshot(conn, &snapshots, SnapshotReason::Manual))
        .unwrap();

    let name = path.file_name().unwrap().to_str().unwrap();
    assert!(
        name.starts_with("nazarick-") && name.ends_with(".db"),
        "{name}"
    );
    let stamp = name.trim_start_matches("nazarick-").trim_end_matches(".db");
    assert_eq!(stamp.len(), "20261126T100000Z".len());
    assert!(stamp.ends_with('Z'));
    let files: Vec<String> = std::fs::read_dir(&snapshots)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(files.len(), 2, "{files:?}");
    assert!(
        files.contains(&format!("nazarick-{stamp}.meta.json")),
        "{files:?}"
    );

    // The snapshot opens, and it has the same data.
    let snapshot = Connection::open(&path).unwrap();
    let max_seq: i64 = snapshot
        .query_row(
            "SELECT COALESCE(MAX(seq), 0) FROM transactions",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(max_seq, store.max_seq().unwrap());
    let items: i64 = snapshot
        .query_row("SELECT COUNT(*) FROM items", [], |row| row.get(0))
        .unwrap();
    assert_eq!(items, 2);

    // The metadata has the reason, the time, the size and `max_seq`.
    let metadata: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(snapshots.join(format!("nazarick-{stamp}.meta.json"))).unwrap(),
    )
    .unwrap();
    assert_eq!(metadata["reason"], json!("manual"));
    assert_eq!(metadata["max_seq"], json!(max_seq));
    assert_eq!(
        metadata["size"],
        json!(std::fs::metadata(&path).unwrap().len())
    );
    let at = metadata["at"].as_str().unwrap();
    assert_eq!(at.len(), "2026-11-26T10:00:00.123Z".len());

    let listed = list_snapshots(&snapshots).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].path, path);
    assert_eq!(listed[0].reason, "manual");
    assert_eq!(listed[0].at, at);
    assert_eq!(listed[0].size, std::fs::metadata(&path).unwrap().len());
}

#[test]
fn snapshots_in_one_second_have_different_names() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    let snapshots = dir.path().join("snapshots");
    // The two names of the time of the next snapshot are already taken.
    let now = jiff::Timestamp::now();
    let stamp = now.strftime("%Y%m%dT%H%M%SZ").to_string();
    std::fs::create_dir_all(&snapshots).unwrap();
    for name in [
        format!("nazarick-{stamp}.db"),
        format!("nazarick-{stamp}-1.db"),
    ] {
        std::fs::write(snapshots.join(name), b"not a database").unwrap();
    }

    let path = store
        .read(|conn| make_snapshot(conn, &snapshots, SnapshotReason::Daily))
        .unwrap();

    // The snapshot does not take a name that exists.
    let name = path.file_name().unwrap().to_str().unwrap();
    assert_ne!(name, format!("nazarick-{stamp}.db"));
    assert_ne!(name, format!("nazarick-{stamp}-1.db"));
    if name.starts_with(&format!("nazarick-{stamp}-")) {
        assert_eq!(name, format!("nazarick-{stamp}-2.db"));
    }
    // A file without its metadata is not a snapshot.
    let listed = list_snapshots(&snapshots).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].path, path);
    assert_eq!(listed[0].reason, "daily");
}

#[test]
fn snapshots_35_with_keep_30_leave_30() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    let snapshots = dir.path().join("snapshots");
    let reasons = [
        SnapshotReason::Daily,
        SnapshotReason::Import,
        SnapshotReason::Migration,
        SnapshotReason::Manual,
        SnapshotReason::BeforeRestore,
    ];
    let mut made = Vec::new();
    for n in 0..35 {
        let reason = reasons[n % reasons.len()];
        made.push(
            store
                .read(|conn| make_snapshot(conn, &snapshots, reason))
                .unwrap(),
        );
    }
    assert_eq!(list_snapshots(&snapshots).unwrap().len(), 35);
    // Each file has its metadata file.
    let files = std::fs::read_dir(&snapshots).unwrap().count();
    assert_eq!(files, 70);

    let deleted = prune_snapshots(&snapshots, 30).unwrap();

    assert_eq!(deleted.len(), 5);
    let left = list_snapshots(&snapshots).unwrap();
    assert_eq!(left.len(), 30);
    // The newest 30 stay: the first 5 are the deleted ones.
    for path in &made[..5] {
        assert!(deleted.contains(path));
        assert!(!path.exists());
    }
    for path in &made[5..] {
        assert!(path.exists());
    }
    let files = std::fs::read_dir(&snapshots).unwrap().count();
    assert_eq!(files, 60);

    // A second prune with the same number deletes nothing.
    assert!(prune_snapshots(&snapshots, 30).unwrap().is_empty());
}

#[test]
fn list_snapshots_gives_the_newest_first() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    let snapshots = dir.path().join("snapshots");
    let mut reasons = Vec::new();
    for reason in [
        SnapshotReason::Daily,
        SnapshotReason::Import,
        SnapshotReason::Migration,
        SnapshotReason::Manual,
        SnapshotReason::BeforeRestore,
    ] {
        store
            .read(|conn| make_snapshot(conn, &snapshots, reason))
            .unwrap();
        reasons.push(reason.as_str());
    }

    let listed = list_snapshots(&snapshots).unwrap();

    assert_eq!(listed.len(), 5);
    let times: Vec<&str> = listed.iter().map(|info| info.at.as_str()).collect();
    let mut sorted = times.clone();
    sorted.sort_unstable();
    sorted.reverse();
    assert_eq!(times, sorted);
    // The newest is the first: the reasons are in the order opposite to the creation.
    reasons.reverse();
    assert_eq!(
        listed
            .iter()
            .map(|info| info.reason.as_str())
            .collect::<Vec<_>>(),
        reasons
    );
}

#[test]
fn list_snapshots_of_a_directory_with_a_bad_metadata_file_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let snapshots = dir.path().join("snapshots");
    std::fs::create_dir_all(&snapshots).unwrap();
    std::fs::write(snapshots.join("nazarick-20261126T100000Z.meta.json"), b"{").unwrap();

    let error = list_snapshots(&snapshots).unwrap_err();

    assert_eq!(error.code, ErrorCode::Internal);
}

// ---------------------------------------------------------------------------------------------
// migrate

#[test]
fn apply_on_a_database_with_the_current_version_changes_nothing_and_makes_no_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    let snapshots = dir.path().join("snapshots");
    let policy = SnapshotPolicy {
        dir: snapshots.clone(),
        keep: 30,
    };

    // `apply` needs `&mut Connection`. The connection of the store is behind the mutex, thus
    // the test opens a second connection on the same file.
    let mut conn = Connection::open(dir.path().join("nazarick.db")).unwrap();
    migrate::apply(&mut conn, Some(&policy)).unwrap();

    assert_eq!(
        migrate::current_version(&conn).unwrap(),
        Some(migrate::TARGET_VERSION)
    );
    assert!(list_snapshots(&snapshots).unwrap().is_empty());
    assert_eq!(count(&store, "schema_migrations"), migrate::TARGET_VERSION);
}

#[test]
fn a_database_of_version_one_with_items_gets_a_snapshot_then_the_last_version() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("nazarick.db");
    let snapshots = dir.path().join("snapshots");
    let policy = SnapshotPolicy {
        dir: snapshots.clone(),
        keep: 30,
    };
    {
        // A database as a daemon of the version 1 made it: the schema of the version 1,
        // its row, and one item.
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(nazarick_store::schema::V1).unwrap();
        conn.execute_batch(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (1, '2026-11-26T10:00:00.000Z');
             INSERT INTO items (kind, slug, title, project, status, created_at, updated_at)
             VALUES ('memory', 'notes', 'Notes', NULL, 'Active', '2026-11-26T10:00:00.000Z', '2026-11-26T10:00:00.000Z');",
        )
        .unwrap();
    }

    let mut conn = Connection::open(&db_path).unwrap();
    migrate::apply(&mut conn, Some(&policy)).unwrap();

    // The item is still there, and it is in the new index.
    assert_eq!(
        items::get_by_slug(&conn, "notes", None)
            .unwrap()
            .map(|item| item.slug),
        Some("notes".to_string())
    );
    assert_eq!(
        migrate::current_version(&conn).unwrap(),
        Some(migrate::TARGET_VERSION)
    );
    let files = list_snapshots(&snapshots).unwrap();
    assert_eq!(files.len(), 1, "{files:?}");
    assert_eq!(files[0].reason, "migration");
}

// ---------------------------------------------------------------------------------------------
// ids

#[test]
fn an_id_that_blocks_has_is_not_returned() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    let item = insert_item(&store, new_item(Kind::Task, "a", "A", T1));
    let used = BlockId("abcd1234".to_string());
    store
        .write(1, |tx, _| {
            tx.execute(
                "INSERT INTO blocks (id, item_id, position, kind, gap_before, markdown, gate_id, origin, created_at, updated_at)
                 VALUES (?1, ?2, 0, 'paragraph', 'newline', 'Text.', NULL, '{\"human\":true}', ?3, ?3)",
                params![used.as_str(), item.id.0, T1],
            )
            .internal()?;
            Ok(())
        })
        .unwrap();

    // The test cannot make the random generation meet a used id. Thus it checks the two parts:
    // the test of `used` on the database, and the form of the result.
    for _ in 0..200 {
        let id = store.read(ids::next_block_id).unwrap();
        assert_ne!(id, used);
        assert_eq!(id.as_str().len(), 8);
    }
}

#[test]
fn an_id_that_history_has_is_not_returned() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    let used = BlockId("wxyz9876".to_string());
    // A row in `history` needs its row in `transactions`, with a valid identity.
    store
        .write(1, |tx, log| {
            tx.execute(
                "INSERT INTO history (seq, block_id, operation) VALUES (?1, ?2, 'block_insert')",
                params![log.seq(), used.as_str()],
            )
            .internal()?;
            Ok(())
        })
        .unwrap();
    assert_eq!(count(&store, "history"), 1);
    assert_eq!(count(&store, "blocks"), 0);

    for _ in 0..200 {
        let id = store.read(ids::next_block_id).unwrap();
        assert_ne!(id, used);
        let again = store.read(ids::next_block_id).unwrap();
        assert_ne!(id, again);
    }
}
