//! The snapshots: copies of the whole database file (FR-64).
//!
//! A snapshot has two files in the directory of the snapshots:
//!
//! - `nazarick-<UTC time>.db`: the copy of the database, made with the backup API of SQLite;
//! - `nazarick-<UTC time>.meta.json`: the reason, the time, the size and `max_seq`.
//!
//! The time in a name is `YYYYMMDDTHHMMSSZ`. When a name exists, the new snapshot has the
//! suffix `-<counter>` (for example `nazarick-20261126T100000Z-1.db`), thus two snapshots in
//! one second have different names.

use std::fs;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use nazarick_core::error::{Error, Result};
use nazarick_core::time::format_rfc3339;
use rusqlite::Connection;

use crate::error_map::{SqlResultExt, io, json};

/// The first part of the name of each file of a snapshot.
const PREFIX: &str = "nazarick-";

/// The last part of the name of the copy of the database.
const DB_SUFFIX: &str = ".db";

/// The last part of the name of the metadata file.
const META_SUFFIX: &str = ".meta.json";

/// The format of the time in the name of a file.
const STAMP: &str = "%Y%m%dT%H%M%SZ";

/// The reason of a snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SnapshotReason {
    /// The snapshot before the first write of a calendar day.
    Daily,
    /// The snapshot before an import.
    Import,
    /// The snapshot before a migration of the schema.
    Migration,
    /// A snapshot that the user made by hand.
    Manual,
    /// The snapshot before a restore.
    BeforeRestore,
}

impl SnapshotReason {
    /// The five reasons.
    pub const ALL: [SnapshotReason; 5] = [
        SnapshotReason::Daily,
        SnapshotReason::Import,
        SnapshotReason::Migration,
        SnapshotReason::Manual,
        SnapshotReason::BeforeRestore,
    ];

    /// The name of the reason in JSON and in a metadata file.
    pub fn as_str(&self) -> &'static str {
        match self {
            SnapshotReason::Daily => "daily",
            SnapshotReason::Import => "import",
            SnapshotReason::Migration => "migration",
            SnapshotReason::Manual => "manual",
            SnapshotReason::BeforeRestore => "before-restore",
        }
    }

    /// The reason with its name, or `None` when the name is not a reason.
    pub fn parse(name: &str) -> Option<SnapshotReason> {
        SnapshotReason::ALL
            .iter()
            .copied()
            .find(|reason| reason.as_str() == name)
    }
}

/// The policy of the snapshots: the directory of the snapshots and the number of snapshots
/// that Nazarick keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotPolicy {
    /// The directory of the snapshot files.
    pub dir: PathBuf,
    /// The number of the newest snapshots that stay after `prune_snapshots`.
    pub keep: u32,
}

/// One snapshot, from its metadata file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotInfo {
    /// The path of the copy of the database.
    pub path: PathBuf,
    /// The time of the snapshot, as RFC 3339 text in UTC.
    pub at: String,
    /// The size of the copy of the database, in bytes.
    pub size: u64,
    /// The name of the reason.
    pub reason: String,
}

/// The time of a snapshot in the form of the names of its files.
fn stamp(at: Timestamp) -> String {
    at.strftime(STAMP).to_string()
}

/// The path of the metadata file of a snapshot.
fn meta_path_of(db_path: &Path) -> PathBuf {
    let name = db_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let stem = name.strip_suffix(DB_SUFFIX).unwrap_or(name);
    db_path.with_file_name(format!("{stem}{META_SUFFIX}"))
}

/// Reports that the path has the name of a metadata file of a snapshot.
fn is_meta_path(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    name.starts_with(PREFIX) && name.ends_with(META_SUFFIX)
}

/// The counter of the name of a file of a snapshot: 0 when the name has no suffix.
fn counter_of(path: &Path) -> u64 {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let name = name.trim_start_matches(PREFIX);
    let name = name
        .trim_end_matches(META_SUFFIX)
        .trim_end_matches(DB_SUFFIX);
    name.rsplit('-')
        .next()
        .and_then(|counter| counter.parse().ok())
        .unwrap_or(0)
}

/// The names of the two files of a new snapshot in `dir`: the first name that is free.
fn free_paths(dir: &Path, at: Timestamp) -> (PathBuf, PathBuf) {
    let stamp = stamp(at);
    let mut counter = 0u64;
    loop {
        let name = if counter == 0 {
            format!("{PREFIX}{stamp}")
        } else {
            format!("{PREFIX}{stamp}-{counter}")
        };
        let db_path = dir.join(format!("{name}{DB_SUFFIX}"));
        let meta_path = dir.join(format!("{name}{META_SUFFIX}"));
        if !db_path.exists() && !meta_path.exists() {
            return (db_path, meta_path);
        }
        counter += 1;
    }
}

/// The number of the last transaction of the database: `max_seq`. A database without the
/// table `transactions` has 0.
fn max_seq(conn: &Connection) -> Result<i64> {
    let has_table: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'transactions')",
            [],
            |row| row.get(0),
        )
        .internal()?;
    if !has_table {
        return Ok(0);
    }
    conn.query_row(
        "SELECT COALESCE(MAX(seq), 0) FROM transactions",
        [],
        |row| row.get(0),
    )
    .internal()
}

/// Removes a file when it exists. A file that does not exist is not an error.
fn remove_if_exists(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io("The store cannot delete a file of a snapshot", error)),
    }
}

/// Makes a snapshot of the database of `conn` in `dir`, with the reason `reason`.
///
/// The snapshot has a consistent copy of the whole database. The function returns the path of
/// the copy. A failure returns an error and leaves no file of the snapshot. The caller decides
/// what happens next (FR-43, FR-64).
pub fn make_snapshot(conn: &Connection, dir: &Path, reason: SnapshotReason) -> Result<PathBuf> {
    fs::create_dir_all(dir).map_err(|error| {
        io(
            "The store cannot create the directory of the snapshots",
            error,
        )
    })?;
    let at = Timestamp::now();
    let (db_path, meta_path) = free_paths(dir, at);

    let made = (|| -> Result<serde_json::Value> {
        conn.backup(rusqlite::MAIN_DB, &db_path, rusqlite::backup::NO_PROGRESS)
            .internal()?;
        let size = fs::metadata(&db_path)
            .map_err(|error| io("The store cannot read the size of a snapshot", error))?
            .len();
        Ok(serde_json::json!({
            "reason": reason.as_str(),
            "at": format_rfc3339(at),
            "size": size,
            "max_seq": max_seq(conn)?,
        }))
    })();

    let metadata = match made {
        Ok(metadata) => metadata,
        Err(error) => {
            // A snapshot without its metadata file is not a snapshot.
            let _ = remove_if_exists(&db_path);
            return Err(error);
        }
    };

    let text = serde_json::to_string_pretty(&metadata)
        .map_err(|error| json("The store cannot write the metadata of a snapshot", error))?;
    if let Err(error) = fs::write(&meta_path, text) {
        let _ = remove_if_exists(&db_path);
        return Err(io(
            "The store cannot write the metadata of a snapshot",
            error,
        ));
    }
    Ok(db_path)
}

/// Reads the metadata file of one snapshot.
fn read_metadata(meta_path: &Path) -> Result<SnapshotInfo> {
    let context = "The store cannot read the metadata of a snapshot";
    let text = fs::read_to_string(meta_path).map_err(|error| io(context, error))?;
    let value: serde_json::Value =
        serde_json::from_str(&text).map_err(|error| json(context, error))?;
    let field = |name: &str| -> Result<&serde_json::Value> {
        value.get(name).ok_or_else(|| {
            Error::internal(format!(
                "{context}: {} has no field `{name}`",
                meta_path.display()
            ))
        })
    };
    let at = field("at")?
        .as_str()
        .ok_or_else(|| Error::internal(format!("{context}: `at` is not text")))?
        .to_string();
    let size = field("size")?
        .as_u64()
        .ok_or_else(|| Error::internal(format!("{context}: `size` is not a number")))?;
    let reason = field("reason")?
        .as_str()
        .ok_or_else(|| Error::internal(format!("{context}: `reason` is not text")))?
        .to_string();
    Ok(SnapshotInfo {
        path: db_path_of(meta_path),
        at,
        size,
        reason,
    })
}

/// The path of the copy of the database, from the path of the metadata file.
fn db_path_of(meta_path: &Path) -> PathBuf {
    let name = meta_path
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_default();
    let name = name.to_string_lossy();
    meta_path.with_file_name(format!("{}{DB_SUFFIX}", name.trim_end_matches(META_SUFFIX)))
}

/// Lists the snapshots of `dir`, from their metadata files. The newest is the first.
///
/// A directory that does not exist has no snapshots.
pub fn list_snapshots(dir: &Path) -> Result<Vec<SnapshotInfo>> {
    let mut meta_paths: Vec<PathBuf> = Vec::new();
    match fs::read_dir(dir) {
        Ok(entries) => {
            for entry in entries {
                let path = entry
                    .map_err(|error| {
                        io(
                            "The store cannot read the directory of the snapshots",
                            error,
                        )
                    })?
                    .path();
                if is_meta_path(&path) {
                    meta_paths.push(path);
                }
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(io(
                "The store cannot read the directory of the snapshots",
                error,
            ));
        }
    }

    let mut snapshots = Vec::with_capacity(meta_paths.len());
    for meta_path in meta_paths {
        snapshots.push(read_metadata(&meta_path)?);
    }
    // Two snapshots in one second: the one with the higher counter is the newer.
    snapshots.sort_by(|a, b| {
        b.at.cmp(&a.at)
            .then(counter_of(&b.path).cmp(&counter_of(&a.path)))
    });
    Ok(snapshots)
}

/// Keeps the newest `keep` snapshots of `dir` and deletes the other snapshots with their
/// metadata files. The function returns the paths of the deleted copies of the database.
pub fn prune_snapshots(dir: &Path, keep: u32) -> Result<Vec<PathBuf>> {
    let mut snapshots = list_snapshots(dir)?;
    let kept = (keep as usize).min(snapshots.len());
    let deleted = snapshots.split_off(kept);
    for snapshot in &deleted {
        remove_if_exists(&meta_path_of(&snapshot.path))?;
        for suffix in ["-wal", "-shm"] {
            let side = snapshot.path.with_file_name(format!(
                "{}{suffix}",
                snapshot
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
            ));
            remove_if_exists(&side)?;
        }
        remove_if_exists(&snapshot.path)?;
    }
    Ok(deleted.into_iter().map(|snapshot| snapshot.path).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_of_a_reason_has_the_form_of_the_specification() {
        let names = ["daily", "import", "migration", "manual", "before-restore"];
        assert_eq!(SnapshotReason::ALL.len(), names.len());
        for (reason, name) in SnapshotReason::ALL.iter().zip(names) {
            assert_eq!(reason.as_str(), name);
            assert_eq!(SnapshotReason::parse(name), Some(*reason));
        }
        assert_eq!(SnapshotReason::parse("Daily"), None);
    }

    #[test]
    fn a_time_has_the_form_of_the_name_of_a_file() {
        let at = "2026-11-26T10:00:00.123456789Z".parse().unwrap();
        assert_eq!(stamp(at), "20261126T100000Z");
    }

    #[test]
    fn the_metadata_file_and_the_counter_come_from_the_name_of_the_copy() {
        let dir = Path::new("/snapshots");
        let db = dir.join("nazarick-20261126T100000Z-12.db");
        assert_eq!(
            meta_path_of(&db),
            dir.join("nazarick-20261126T100000Z-12.meta.json")
        );
        assert_eq!(db_path_of(&meta_path_of(&db)), db);
        assert_eq!(counter_of(&db), 12);
        assert_eq!(counter_of(&dir.join("nazarick-20261126T100000Z.db")), 0);
        assert!(is_meta_path(&meta_path_of(&db)));
        assert!(!is_meta_path(&db));
        assert!(!is_meta_path(&dir.join("other.meta.json")));
    }

    #[test]
    fn a_directory_that_does_not_exist_has_no_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        assert!(list_snapshots(&dir.path().join("no")).unwrap().is_empty());
        assert!(
            prune_snapshots(&dir.path().join("no"), 3)
                .unwrap()
                .is_empty()
        );
    }
}
