//! The snapshots (FR-64), `restore --snapshot` (FR-65) and `purge` (FR-66). This is the step
//! 8c of phase 8: the rows `Daily snapshot`, `Retention`, `restore --snapshot` and `purge`.
//!
//! Each test has its database, its snapshot directory and its files in a directory of
//! `tempfile::tempdir`. The config gives an absolute `snapshots.dir` there, thus the use
//! cases have a `SnapshotManager`.
//!
//! The name and the time `at` of a snapshot file come from the clock of the system
//! (`make_snapshot`), and the calendar day of the daily rule comes from the mock clock. The
//! mock clock is at dates that are far from the date of any run of the tests.

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::MockClock;
use nazarick_app::caller::Caller;
use nazarick_app::dto::{CreateItemRequest, DeleteItemRequest, RelationInput};
use nazarick_app::recovery::{
    PurgeResult, SnapshotRestoreResult, apply_purge, count_history_rows, plan_purge,
    restore_from_snapshot,
};
use nazarick_app::snapshots::SnapshotManager;
use nazarick_app::use_cases::UseCases;
use nazarick_core::config::Config;
use nazarick_core::error::ErrorCode;
use nazarick_core::model::{BlockId, ItemId, Kind, RelationType};
use nazarick_store::repo::{blocks, items};
use nazarick_store::rusqlite::Connection;
use nazarick_store::snapshot::SnapshotInfo;
use tempfile::TempDir;

/// A time in a calendar day after [`common::T0`]: 36 days later. It is far from the date
/// of the system clock, thus the snapshot files of the first part of a test (made with the
/// time of the system) never have this local date.
const ANOTHER_DAY: &str = "2027-01-01T10:00:00.000Z";

/// A database in a directory of a test, with the use cases and the clock.
struct Setup {
    dir: TempDir,
    clock: Arc<MockClock>,
    config: Config,
    app: Option<UseCases>,
}

/// The database with the config `config` in a new directory. The directory of the data is
/// `<dir>/data`, and the snapshots are in `<dir>/data/snapshots`.
fn setup_with(config: impl FnOnce(&Path) -> Config) -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let config = config(&dir.path().join("data"));
    let clock = Arc::new(MockClock::at(common::T0));
    let app = open(&config, &clock);
    Setup {
        dir,
        clock,
        config,
        app: Some(app),
    }
}

/// The database with the config of the tests.
fn setup() -> Setup {
    setup_with(|data| common::config().with_data_dir(data))
}

/// Opens the database `<data dir>/nazarick.db` of the config with the clock `clock`.
fn open(config: &Config, clock: &Arc<MockClock>) -> UseCases {
    UseCases::open(
        &config.data_dir().join("nazarick.db"),
        "ada",
        None,
        config.clone(),
        clock.clone(),
    )
    .unwrap()
}

impl Setup {
    fn app(&self) -> &UseCases {
        self.app.as_ref().expect("the use cases are open")
    }

    /// Closes the use cases: the database has no connection.
    fn close(&mut self) {
        self.app = None;
    }

    /// The path of the database file.
    fn db_path(&self) -> PathBuf {
        self.config.data_dir().join("nazarick.db")
    }
}

/// Creates an item of the kind `memory` with the Markdown `markdown` and the relations
/// `relations`, as the human identity. The result is its id.
fn create(app: &UseCases, slug: &str, markdown: &str, relations: Vec<RelationInput>) -> ItemId {
    app.create_item(
        &Caller::HUMAN,
        CreateItemRequest {
            kind: Kind::Memory,
            title: slug.to_uppercase(),
            project: None,
            status: None,
            slug: Some(slug.to_string()),
            tags: None,
            fields: None,
            markdown: Some(markdown.to_string()),
            relations: Some(relations),
            gate: None,
        },
    )
    .unwrap()
    .id
}

/// Deletes the item `id` as the human identity, with the current version.
fn delete(app: &UseCases, id: ItemId) {
    let version = app
        .store
        .read(|conn| items::get(conn, id))
        .unwrap()
        .expect("the item exists")
        .version;
    app.delete_item(
        &Caller::HUMAN,
        DeleteItemRequest {
            id,
            expected_version: version,
        },
    )
    .unwrap();
}

/// The reasons of the snapshots, the newest first.
fn reasons(snapshots: &[SnapshotInfo]) -> Vec<&str> {
    snapshots.iter().map(|s| s.reason.as_str()).collect()
}

/// A directory in which nothing can be written (the mode `0500`), or `None` when the user
/// can write in it (the user is root).
fn locked_directory(parent: &Path) -> Option<PathBuf> {
    let locked = parent.join("locked");
    std::fs::create_dir(&locked).unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).unwrap();
    if std::fs::File::create(locked.join("probe")).is_ok() {
        return None;
    }
    Some(locked)
}

/// `true` when the file of the write-ahead log of the database `db_path` has no data: the
/// file does not exist, or it is empty.
fn no_data_in_wal(db_path: &Path) -> bool {
    match std::fs::metadata(db_path.with_extension("db-wal")) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => true,
        Err(error) => panic!("the log of the database is not readable: {error}"),
        Ok(metadata) => metadata.len() == 0,
    }
}

/// The rows of a `COUNT(*)` on the connection of the store.
fn count(app: &UseCases, sql: &str, values: &[i64]) -> i64 {
    app.store
        .read(|conn| {
            use nazarick_store::error_map::SqlResultExt;
            use nazarick_store::rusqlite::params_from_iter;
            conn.query_row(sql, params_from_iter(values.iter().copied()), |row| {
                row.get::<_, i64>(0)
            })
            .internal()
        })
        .unwrap()
}

/// The number of the rows that name the item `id` in the relations and in the dangling
/// relations.
fn relation_rows(app: &UseCases, id: ItemId) -> i64 {
    count(
        app,
        "SELECT (SELECT COUNT(*) FROM relations WHERE from_item = ?1 OR to_item = ?1)
            + (SELECT COUNT(*) FROM dangling_relations WHERE from_item = ?1 OR to_item = ?1)",
        &[id.0],
    )
}

#[test]
fn the_first_write_of_a_day_makes_one_daily_snapshot() {
    let mut s = setup();
    let manager = s
        .app()
        .snapshots
        .as_ref()
        .expect("the config gives a directory");
    assert!(
        manager.list().unwrap().is_empty(),
        "the opening makes no snapshot"
    );

    // The first write of the day: one snapshot with the reason `daily`.
    let first = create(s.app(), "a", "The item A.", vec![]);
    let snapshots = manager.list().unwrap();
    assert_eq!(reasons(&snapshots), ["daily"]);
    assert!(snapshots[0].path.is_file());
    assert!(s.app().store.db_path() != snapshots[0].path);
    assert!(snapshots[0].at.parse::<jiff::Timestamp>().is_ok());

    // The second and the third write on the same day: no snapshot.
    create(s.app(), "b", "The item B.", vec![]);
    delete(s.app(), first);
    assert_eq!(reasons(&manager.list().unwrap()), ["daily"]);

    // The clock goes to another day: the next write makes one snapshot.
    s.clock.set(ANOTHER_DAY);
    create(s.app(), "c", "The item C.", vec![]);
    let snapshots = manager.list().unwrap();
    assert_eq!(reasons(&snapshots), ["daily", "daily"]);
    assert_ne!(snapshots[0].path, snapshots[1].path);
    assert!(snapshots[0].path.is_file() && snapshots[1].path.is_file());
    s.close();
}

#[test]
fn ensure_daily_says_whether_it_made_the_snapshot() {
    let mut s = setup();
    let manager = s
        .app()
        .snapshots
        .as_ref()
        .expect("the config gives a directory");
    assert!(
        manager
            .ensure_daily(&s.app().store, s.clock.as_ref())
            .unwrap()
    );
    assert!(
        !manager
            .ensure_daily(&s.app().store, s.clock.as_ref())
            .unwrap()
    );
    assert_eq!(reasons(&manager.list().unwrap()), ["daily"]);

    // The import notes the snapshot of its day: no daily snapshot then.
    manager.note_snapshot_of_today(s.clock.as_ref());
    assert_eq!(reasons(&manager.list().unwrap()), ["daily"]);
    s.clock.set(ANOTHER_DAY);
    manager.note_snapshot_of_today(s.clock.as_ref());
    assert!(
        !manager
            .ensure_daily(&s.app().store, s.clock.as_ref())
            .unwrap()
    );
    assert_eq!(manager.list().unwrap().len(), 1);
    s.close();
}

#[test]
fn a_not_writable_directory_does_not_stop_the_write() {
    // A directory that the user cannot write in (the mode `0500`). The directory lives as
    // long as the test.
    let locked_dir = tempfile::tempdir().unwrap();
    let Some(locked) = locked_directory(locked_dir.path()) else {
        return;
    };
    let mut s = setup_with(|data| {
        let mut config = common::config().with_data_dir(data);
        config.snapshots.dir = locked.join("snapshots");
        config
    });
    let manager = s
        .app()
        .snapshots
        .as_ref()
        .expect("the directory is absolute");

    // The write continues.
    let id = create(s.app(), "a", "The item A.", vec![]);
    assert!(
        s.app()
            .store
            .read(|conn| items::get(conn, id))
            .unwrap()
            .is_some()
    );

    // The error of the daily snapshot is there, and no snapshot exists.
    let error = manager
        .ensure_daily(&s.app().store, s.clock.as_ref())
        .expect_err("the directory is not writable");
    assert_eq!(error.code, ErrorCode::Internal);
    assert!(manager.list().unwrap().is_empty());
    s.close();
}

#[test]
fn the_newest_thirty_snapshots_stay() {
    let mut s = setup();
    assert_eq!(s.config.snapshot_keep(), 30);
    let manager = s
        .app()
        .snapshots
        .as_ref()
        .expect("the config gives a directory");

    let mut made: Vec<SnapshotInfo> = Vec::new();
    for _ in 0..35 {
        made.push(manager.manual(&s.app().store, s.clock.as_ref()).unwrap());
    }

    let kept = manager.list().unwrap();
    // The name of a pruned snapshot is free again: a later snapshot can have the path of
    // an older one. Thus the comparison is on the snapshots (time and path), not on the
    // existence of the paths of the first snapshots.
    let mut expected: Vec<SnapshotInfo> = made[5..].to_vec();
    expected.reverse();
    assert_eq!(kept, expected, "the newest 30, the newest first");
    let kept_times: Vec<&str> = kept.iter().map(|s| s.at.as_str()).collect();
    for snapshot in &made[..5] {
        assert!(
            !kept_times.contains(&snapshot.at.as_str()),
            "the snapshot of {} is gone",
            snapshot.at
        );
    }
    let files = std::fs::read_dir(manager.dir()).unwrap().count();
    assert_eq!(files, 60, "30 copies of the database and 30 metadata files");
    for snapshot in &kept {
        assert!(snapshot.path.is_file(), "{} stays", snapshot.path.display());
    }
    s.close();
}

#[test]
fn the_manual_snapshot_has_the_reason_manual() {
    let s = setup();
    let manager = s
        .app()
        .snapshots
        .as_ref()
        .expect("the config gives a directory");
    let snapshot = manager.manual(&s.app().store, s.clock.as_ref()).unwrap();
    assert_eq!(snapshot.reason, "manual");
    assert_eq!(
        snapshot.size,
        std::fs::metadata(&snapshot.path).unwrap().len()
    );
    assert_eq!(manager.list().unwrap(), vec![snapshot]);
}

#[test]
fn restore_from_a_snapshot_gives_the_database_of_the_snapshot() {
    let mut s = setup();
    let manager = s
        .app()
        .snapshots
        .as_ref()
        .expect("the config gives a directory");
    let a = create(s.app(), "a", "The item A.\n\nA second paragraph.", vec![]);
    let b = create(
        s.app(),
        "b",
        "The item B.",
        vec![RelationInput {
            type_: RelationType("see-also".to_string()),
            to: a.to_string(),
        }],
    );
    let snapshot = manager.manual(&s.app().store, s.clock.as_ref()).unwrap();
    let blocks_of_a: Vec<BlockId> = s
        .app()
        .store
        .read(|conn| blocks::list(conn, a))
        .unwrap()
        .into_iter()
        .map(|block| block.id)
        .collect();
    let seq_of_snapshot = s.app().store.max_seq().unwrap();
    let at_of_snapshot = s.app().store.read(last_at).unwrap();

    // The item C is in the database, not in the snapshot.
    let c = create(s.app(), "c", "The item C.", vec![]);
    assert!(s.app().store.max_seq().unwrap() > seq_of_snapshot);
    s.close();

    // The daemon is stopped: the database has no connection.
    let result: SnapshotRestoreResult =
        restore_from_snapshot(&s.config, &snapshot.path, s.clock.as_ref()).unwrap();
    assert_eq!(result.snapshot, snapshot.path);
    assert_eq!(
        result.max_seq, seq_of_snapshot,
        "the maximum `seq` of the snapshot"
    );
    assert_eq!(result.at, at_of_snapshot, "the time of that transaction");

    // The snapshot `before-restore` exists, with the database that had the item C.
    let before_restore = result.before_restore.clone();
    assert_eq!(
        reasons(
            &nazarick_app::snapshots::SnapshotManager::new(&s.config)
                .unwrap()
                .list()
                .unwrap()
        ),
        ["before-restore", "manual", "daily"]
    );
    assert!(before_restore.is_file());
    let conn = Connection::open(&before_restore).unwrap();
    assert!(items::get(&conn, c).unwrap().is_some());

    // No data stays in the write-ahead log of the replaced database.
    assert!(no_data_in_wal(&s.db_path()), "the log has no data");

    // The database has A and B, and not C.
    s.app = Some(open(&s.config, &s.clock));
    assert!(
        items::get(&conn, c).unwrap().is_some(),
        "the snapshot is not changed"
    );
    drop(conn);
    let present = |id: ItemId| s.app().store.read(|conn| items::get(conn, id)).unwrap();
    assert!(present(a).is_some(), "A is in the database");
    assert!(present(b).is_some(), "B is in the database");
    assert!(present(c).is_none(), "C is not in the database");
    assert_eq!(
        s.app()
            .store
            .read(|conn| blocks::list(conn, a))
            .unwrap()
            .into_iter()
            .map(|block| block.id)
            .collect::<Vec<_>>(),
        blocks_of_a,
        "the blocks of A have their ids"
    );
    assert_eq!(
        relation_rows(s.app(), b),
        1,
        "the relation of B to A is back"
    );
    assert_eq!(s.app().store.max_seq().unwrap(), seq_of_snapshot);
}

/// The time of the last transaction of the database, or an empty string.
fn last_at(conn: &Connection) -> nazarick_core::error::Result<String> {
    use nazarick_store::error_map::SqlResultExt;
    conn.query_row(
        "SELECT at FROM transactions ORDER BY seq DESC LIMIT 1",
        [],
        |row| row.get(0),
    )
    .internal()
}

#[test]
fn restore_refuses_a_snapshot_that_is_not_a_database_of_nazarick() {
    let mut s = setup();
    create(s.app(), "a", "The item A.", vec![]);
    s.close();
    let db_path = s.db_path();
    let bytes = std::fs::read(&db_path).unwrap();

    // A snapshot that does not exist.
    let error = restore_from_snapshot(&s.config, &s.dir.path().join("no.db"), s.clock.as_ref())
        .expect_err("the snapshot does not exist");
    assert_eq!(error.code, ErrorCode::NotFound);

    // A file that is not a snapshot: nothing changes, and no snapshot `before-restore`.
    let text = s.dir.path().join("text.db");
    std::fs::write(&text, "This is not a database.").unwrap();
    let error = restore_from_snapshot(&s.config, &text, s.clock.as_ref()).expect_err("a text file");
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(
        std::fs::read(&db_path).unwrap(),
        bytes,
        "the database is not replaced"
    );
    let manager = SnapshotManager::new(&s.config).unwrap();
    // The daily snapshot of the write of the test is the only snapshot.
    assert_eq!(reasons(&manager.list().unwrap()), ["daily"]);

    // An empty SQLite database has no schema of Nazarick.
    let empty = s.dir.path().join("empty.db");
    Connection::open(&empty).unwrap();
    let error = restore_from_snapshot(&s.config, &empty, s.clock.as_ref())
        .expect_err("a database without the schema");
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(
        std::fs::read(&db_path).unwrap(),
        bytes,
        "the database is not replaced"
    );
    assert_eq!(reasons(&manager.list().unwrap()), ["daily"]);
}

#[test]
fn the_plan_of_the_purge_counts_and_changes_nothing() {
    let mut s = setup();
    let x = create(s.app(), "x", "The item X.\n\nA second paragraph.", vec![]);
    let y = create(
        s.app(),
        "y",
        "The item Y.\n\nA second paragraph.",
        vec![RelationInput {
            type_: RelationType("see-also".to_string()),
            to: x.to_string(),
        }],
    );
    delete(s.app(), y);
    let blocks_of_y = s.app().store.read(|conn| blocks::list(conn, y)).unwrap();
    assert_eq!(blocks_of_y.len(), 2);
    let rows_of_y = s
        .app()
        .store
        .read(|conn| count_history_rows(conn, &[y]))
        .unwrap();
    assert!(
        rows_of_y >= 2,
        "the create and the delete are in the history of Y"
    );
    let rows_of_x = s
        .app()
        .store
        .read(|conn| count_history_rows(conn, &[x]))
        .unwrap();
    assert!(rows_of_x >= 1, "the create is in the history of X");
    let seq = s.app().store.max_seq().unwrap();

    let plan = s.app().store.read(plan_purge).unwrap();
    assert!(!plan.applied);
    assert_eq!(plan.items.len(), 1, "the deleted item only");
    assert_eq!(plan.items[0].id, y);
    assert_eq!(plan.items[0].kind, Kind::Memory);
    assert_eq!(plan.items[0].title, "Y");
    assert_eq!(plan.items[0].deleted_at, common::T0);
    assert_eq!(plan.blocks, 2);
    assert_eq!(plan.history_rows, rows_of_y);

    // No change: the daily snapshot of the write is the only snapshot.
    assert!(
        s.app()
            .store
            .read(|conn| items::get(conn, y))
            .unwrap()
            .is_some()
    );
    assert_eq!(s.app().store.max_seq().unwrap(), seq);
    let manager = s.app().snapshots.as_ref().unwrap();
    assert_eq!(reasons(&manager.list().unwrap()), ["daily"]);
    s.close();
}

#[test]
fn the_apply_of_the_purge_removes_each_row_of_the_deleted_items() {
    let mut s = setup();
    let x = create(s.app(), "x", "The item X.\n\nA second paragraph.", vec![]);
    let y = create(
        s.app(),
        "y",
        "The item Y.\n\nA second paragraph.",
        vec![RelationInput {
            type_: RelationType("see-also".to_string()),
            to: x.to_string(),
        }],
    );
    delete(s.app(), y);
    let blocks_of_y: Vec<BlockId> = s
        .app()
        .store
        .read(|conn| blocks::list(conn, y))
        .unwrap()
        .into_iter()
        .map(|block| block.id)
        .collect();
    let blocks_of_x: Vec<BlockId> = s
        .app()
        .store
        .read(|conn| blocks::list(conn, x))
        .unwrap()
        .into_iter()
        .map(|block| block.id)
        .collect();
    let rows_of_x = s
        .app()
        .store
        .read(|conn| count_history_rows(conn, &[x]))
        .unwrap();
    assert!(relation_rows(s.app(), y) == 1, "the relation of Y to X");
    let plan = s.app().store.read(plan_purge).unwrap();
    assert_eq!(plan.items.len(), 1);

    let result: PurgeResult = apply_purge(s.app(), &plan).unwrap();
    assert_eq!(result.purged, 1);
    assert!(result.plan.applied);
    let applied = nazarick_app::recovery::PurgePlan {
        applied: true,
        ..plan.clone()
    };
    assert_eq!(
        result.plan, applied,
        "the plan is in the result with `applied`"
    );
    assert_eq!(result.plan.items[0].id, y);

    // A snapshot with the reason `manual` exists, the newest.
    let manager = s.app().snapshots.as_ref().unwrap();
    let snapshots = manager.list().unwrap();
    assert_eq!(snapshots[0].reason, "manual");
    assert_eq!(result.snapshot.as_ref().unwrap(), &snapshots[0]);
    assert!(snapshots[0].path.is_file());

    // The item, the blocks, the relations and the history rows of Y are gone.
    assert!(
        s.app()
            .store
            .read(|conn| items::get(conn, y))
            .unwrap()
            .is_none()
    );
    for id in &blocks_of_y {
        assert!(
            !s.app()
                .store
                .read(|conn| blocks::id_exists(conn, id))
                .unwrap(),
            "the block {id} is gone"
        );
    }
    assert_eq!(relation_rows(s.app(), y), 0);
    assert_eq!(
        s.app()
            .store
            .read(|conn| count_history_rows(conn, &[y]))
            .unwrap(),
        0
    );
    assert_eq!(
        count(
            s.app(),
            "SELECT COUNT(*) FROM item_tags WHERE item_id = ?1",
            &[y.0]
        ),
        0
    );
    assert_eq!(
        count(
            s.app(),
            "SELECT COUNT(*) FROM block_mentions WHERE block_id IN (SELECT id FROM blocks \
             WHERE item_id = ?1)",
            &[y.0]
        ),
        0
    );
    assert_eq!(
        count(
            s.app(),
            "SELECT COUNT(*) FROM import_keys WHERE item_id = ?1",
            &[y.0]
        ),
        0
    );

    // The rows of the other items stay.
    assert!(
        s.app()
            .store
            .read(|conn| items::get(conn, x))
            .unwrap()
            .is_some()
    );
    let blocks_now: Vec<BlockId> = s
        .app()
        .store
        .read(|conn| blocks::list(conn, x))
        .unwrap()
        .into_iter()
        .map(|block| block.id)
        .collect();
    assert_eq!(blocks_now, blocks_of_x, "the blocks of X stay");
    assert_eq!(
        s.app()
            .store
            .read(|conn| count_history_rows(conn, &[x]))
            .unwrap(),
        rows_of_x,
        "the history rows of X stay"
    );

    // A new item gets a higher id.
    let new = create(s.app(), "z", "The item Z.", vec![]);
    assert!(
        new.0 > y.0,
        "the id of the purged item does not come back: {new:?}"
    );
    s.close();
}

#[test]
fn the_apply_of_an_empty_plan_makes_no_snapshot_and_no_transaction() {
    let mut s = setup();
    create(s.app(), "a", "The item A.", vec![]);
    let plan = s.app().store.read(plan_purge).unwrap();
    assert!(plan.items.is_empty());
    let seq = s.app().store.max_seq().unwrap();

    let result = apply_purge(s.app(), &plan).unwrap();
    assert_eq!(result.purged, 0);
    assert!(result.snapshot.is_none());
    assert!(result.plan.applied);
    assert_eq!(s.app().store.max_seq().unwrap(), seq, "no transaction");
    s.close();
}

#[test]
fn a_plan_for_a_config_without_a_directory_refuses_to_purge() {
    let mut s = setup_with(|data| {
        let mut config = common::config().with_data_dir(data);
        config.snapshots.dir = PathBuf::from("relative/snapshots");
        config
    });
    let y = create(s.app(), "y", "The item Y.", vec![]);
    delete(s.app(), y);
    let plan = s.app().store.read(plan_purge).unwrap();
    let error = apply_purge(s.app(), &plan).expect_err("no directory, no snapshot, no purge");
    assert_eq!(error.code, ErrorCode::Internal);
    assert!(
        s.app()
            .store
            .read(|conn| items::get(conn, y))
            .unwrap()
            .is_some()
    );
    s.close();
}
