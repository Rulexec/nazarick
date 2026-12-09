//! `restore --snapshot <file>` (FR-65): the database file is replaced with a snapshot.
//!
//! The command is the only one that opens the database file directly. The daemon must be
//! stopped: the CLI makes that test before the call of [`restore_from_snapshot`].

use std::path::{Path, PathBuf};

use nazarick_core::config::Config;
use nazarick_core::error::{Error, Result};
use nazarick_store::error_map::SqlResultExt;
use nazarick_store::migrate::{TARGET_VERSION, current_version};
use nazarick_store::rusqlite::{Connection, OpenFlags, OptionalExtension, Row};
use nazarick_store::snapshot::SnapshotReason;
use serde::{Deserialize, Serialize};

use crate::clock::Clock;
use crate::snapshots::SnapshotManager;

/// The last part of the name of a temporary file of the restore.
const TEMP_SUFFIX: &str = ".restore.tmp";

/// The result of `restore --snapshot`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotRestoreResult {
    /// The path of the snapshot.
    pub snapshot: PathBuf,
    /// The path of the snapshot of the database that the restore replaced (the reason
    /// `before-restore`).
    pub before_restore: PathBuf,
    /// The number of the last transaction of the restored database. A database without a
    /// write has 0.
    pub max_seq: i64,
    /// The time of that transaction, as RFC 3339 text in UTC. It is empty when the
    /// database has no transaction.
    pub at: String,
}

/// Replaces the database `<data dir>/nazarick.db` of the config with the snapshot
/// `snapshot_path` (FR-65).
///
/// 1. The snapshot must exist (`not_found`) and must be a database of Nazarick with a
///    schema version that this version knows: the function opens it read-only and reads
///    `schema_migrations` before it changes anything. Another file gives `invalid_argument`.
/// 2. It makes a snapshot of the current database with the reason `BeforeRestore`, then it
///    prunes the snapshots. A failure of the snapshot gives an error, and nothing changes.
/// 3. It checkpoints the write-ahead log (`PRAGMA wal_checkpoint(TRUNCATE)`), closes the
///    database, and removes `nazarick.db-wal` and `nazarick.db-shm` when they stay.
/// 4. It copies the snapshot to a temporary file in the directory of the database, then it
///    renames the temporary file to `nazarick.db`.
/// 5. It opens the database and reads the maximum `seq` of `transactions` with the `at` of
///    that transaction.
///
/// `clock` is the clock of the use cases; the snapshot of step 2 has the time of the system.
pub fn restore_from_snapshot(
    config: &Config,
    snapshot_path: &Path,
    clock: &dyn Clock,
) -> Result<SnapshotRestoreResult> {
    // The time of the snapshot of step 2 comes from the clock of the system.
    let _ = clock;
    let data_dir = config.data_dir();
    let db_path = data_dir.join("nazarick.db");
    if !db_path.exists() {
        return Err(Error::not_found("database", db_path.display().to_string()));
    }
    if !snapshot_path.exists() {
        return Err(Error::not_found(
            "snapshot",
            snapshot_path.display().to_string(),
        ));
    }

    // 1. The snapshot is a database of Nazarick, before any change.
    check_snapshot(snapshot_path)?;

    // 2. The snapshot of the current database.
    let manager = SnapshotManager::new(config)?;
    let conn = open(&db_path)?;
    let before_restore = manager.make(&conn, SnapshotReason::BeforeRestore)?;
    manager.prune()?;

    // 3. The checkpoint, then the close. No data stays in the write-ahead log.
    checkpoint(&conn)?;
    conn.close().map_err(|(_, error)| error).internal()?;
    remove_side_files(&db_path)?;

    // 4. The copy, then the rename.
    let temp_path = copy_to_temp(snapshot_path, data_dir, &db_path)?;
    if let Err(error) = std::fs::rename(&temp_path, &db_path) {
        let _ = std::fs::remove_file(&temp_path);
        return Err(nazarick_store::error_map::io(
            "The restore cannot replace the database file",
            error,
        ));
    }

    // 5. The state of the restored database.
    let (max_seq, at) = read_last_transaction(&db_path)?;
    Ok(SnapshotRestoreResult {
        snapshot: snapshot_path.to_path_buf(),
        before_restore: before_restore.path,
        max_seq,
        at,
    })
}

/// Reports that `path` is a database of Nazarick with a schema version that this version
/// knows. The function opens the file read-only and reads `schema_migrations`.
fn check_snapshot(path: &Path) -> Result<()> {
    let bad = |why: &str| {
        Error::invalid(
            "snapshot",
            format!(
                "{} is not a snapshot that Nazarick can restore: {why}.",
                path.display()
            ),
        )
    };
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|error| bad(&format!("SQLite cannot open it ({error})")))?;
    let version = current_version(&conn).map_err(|_| bad("it is not a SQLite database"))?;
    match version {
        Some(version) if version <= TARGET_VERSION => Ok(()),
        Some(version) => Err(bad(&format!(
            "its schema has the version {version}, above the version {TARGET_VERSION} of this \
             Nazarick"
        ))),
        None => Err(bad("it has no schema of Nazarick")),
    }
}

/// Opens the database file `path` for the restore. The connection has the foreign keys on.
fn open(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path).internal()?;
    conn.busy_timeout(std::time::Duration::from_millis(5000))
        .internal()?;
    conn.pragma_update(None, "foreign_keys", "ON").internal()?;
    Ok(conn)
}

/// Runs `PRAGMA wal_checkpoint(TRUNCATE)`. A checkpoint that does not end gives an error.
fn checkpoint(conn: &Connection) -> Result<()> {
    let (busy, _log_pages, _checkpointed): (i64, i64, i64) = conn
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row: &Row<'_>| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .internal()?;
    if busy != 0 {
        return Err(Error::internal(
            "The restore cannot checkpoint the write-ahead log: the database is in use.",
        ));
    }
    Ok(())
}

/// Removes `nazarick.db-wal` and `nazarick.db-shm` when they stay.
fn remove_side_files(db_path: &Path) -> Result<()> {
    for name in side_files(db_path) {
        match std::fs::remove_file(&name) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(nazarick_store::error_map::io(
                    "The restore cannot remove a file of the write-ahead log",
                    error,
                ));
            }
        }
    }
    Ok(())
}

/// The paths of `<database>-wal` and `<database>-shm`.
fn side_files(db_path: &Path) -> [PathBuf; 2] {
    let name = db_path
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_default();
    [
        db_path.with_file_name(format!("{}-wal", name.to_string_lossy())),
        db_path.with_file_name(format!("{}-shm", name.to_string_lossy())),
    ]
}

/// Copies `from` to a new temporary file in `dir`, next to the database `db_path`. The
/// caller renames the file or removes it.
fn copy_to_temp(from: &Path, dir: &Path, db_path: &Path) -> Result<PathBuf> {
    let io = |what: &str, error: std::io::Error| {
        nazarick_store::error_map::io(&format!("The restore cannot {what}"), error)
    };
    let mut counter = 0u64;
    loop {
        let name = format!(
            "{}-{}{TEMP_SUFFIX}{counter}",
            db_path
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default(),
            std::process::id()
        );
        let temp_path = dir.join(name);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)
        {
            Ok(mut file) => {
                let copied = (|| -> std::io::Result<u64> {
                    let mut source = std::fs::File::open(from)?;
                    std::io::copy(&mut source, &mut file)
                })()
                .map_err(|error| io("copy the snapshot", error));
                file.sync_all()
                    .map_err(|error| io("write the copy of the snapshot", error))?;
                let size = copied?;
                // The copy has the size of the snapshot, and the size of its metadata.
                let expected = std::fs::metadata(from)
                    .map_err(|error| io("read the size of the snapshot", error))?
                    .len();
                if size != expected {
                    let _ = std::fs::remove_file(&temp_path);
                    return Err(Error::internal(
                        "The restore cannot copy the snapshot: the copy is not complete.",
                    ));
                }
                std::fs::set_permissions(
                    &temp_path,
                    std::fs::metadata(db_path)
                        .map_err(|error| io("read the mode of the database", error))?
                        .permissions(),
                )
                .map_err(|error| io("set the mode of the copy", error))?;
                return Ok(temp_path);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => counter += 1,
            Err(error) => return Err(io("make the temporary file", error)),
        }
    }
}

/// The maximum `seq` of `transactions` of the database `path`, with the `at` of that
/// transaction. A database without a transaction gives 0 and an empty time. The connection
/// checkpoints before its close, thus no data stays in the write-ahead log.
fn read_last_transaction(path: &Path) -> Result<(i64, String)> {
    let conn = open(path)?;
    let (max_seq, at): (i64, Option<String>) = conn
        .query_row(
            "SELECT seq, at FROM transactions ORDER BY seq DESC LIMIT 1",
            [],
            |row: &Row<'_>| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .internal()?
        .unwrap_or((0, None));
    checkpoint(&conn)?;
    conn.close().map_err(|(_, error)| error).internal()?;
    remove_side_files(path)?;
    Ok((max_seq, at.unwrap_or_default()))
}
