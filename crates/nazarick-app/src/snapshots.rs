//! The snapshots of the process (FR-64): the daily snapshot, the manual snapshot, the list
//! and the retention.
//!
//! [`SnapshotManager`] keeps the policy of the config and the local date of the last daily
//! snapshot. One instance lives in each process: the daemon and the command
//! `restore --snapshot` ([`crate::recovery::snapshot_file`]).
//!
//! The files of the snapshots are made by [`nazarick_store::snapshot`]. The name of a file
//! and the time `at` of a snapshot come from the clock of the system; the calendar day of
//! the daily rule comes from the [`Clock`] of the use cases, in the zone of the system.

use std::sync::{Mutex, MutexGuard, PoisonError};

use jiff::Timestamp;
use nazarick_core::config::Config;
use nazarick_core::error::{Error, Result};
use nazarick_store::rusqlite::Connection;
use nazarick_store::snapshot::{
    SnapshotInfo, SnapshotPolicy, SnapshotReason, list_snapshots, make_snapshot, prune_snapshots,
};
use nazarick_store::store::Store;

use crate::clock::Clock;

/// The reason of the daily snapshot, as the metadata file names it.
const DAILY: &str = "daily";

/// The manager of the snapshots of one process.
#[derive(Debug)]
pub struct SnapshotManager {
    /// The directory of the snapshots and the number that stay.
    policy: SnapshotPolicy,
    /// The local date of the last daily snapshot (`YYYY-MM-DD`), or `None` at the start.
    last_day: Mutex<Option<String>>,
}

impl SnapshotManager {
    /// Makes the manager with the policy of the config: the directory `snapshots.dir` and
    /// the number `snapshots.keep`.
    pub fn new(config: &Config) -> Result<SnapshotManager> {
        Ok(SnapshotManager {
            policy: SnapshotPolicy {
                dir: config.snapshot_dir().to_path_buf(),
                keep: config.snapshot_keep(),
            },
            last_day: Mutex::new(None),
        })
    }

    /// The manager of the config, or `None` when the config gives no directory that the
    /// automatic snapshots can use: `snapshots.dir` is relative.
    ///
    /// A config from a file has an absolute directory: the loader resolves `~` and makes a
    /// relative path relative to the directory of the file. The form `~/.local/share/nazarick`
    /// of [`Config::default`] is relative: it is a placeholder, and a value built by hand
    /// that keeps it makes no daily snapshot.
    pub fn of_config(config: &Config) -> Result<Option<SnapshotManager>> {
        if config.snapshot_dir().is_absolute() {
            Ok(Some(SnapshotManager::new(config)?))
        } else {
            Ok(None)
        }
    }

    /// The directory of the snapshots.
    pub fn dir(&self) -> &std::path::Path {
        &self.policy.dir
    }

    /// Makes the daily snapshot when the process made none in the calendar day of `clock`
    /// (FR-64). The result is `true` when the function made a snapshot.
    ///
    /// The call runs before each write use case. The local date is the date of the time of
    /// `clock` in the zone of the system. When the manager already made the snapshot of that
    /// date, the function does nothing. Else it looks for a snapshot with the reason `daily`
    /// of that date (a snapshot of an earlier run of the daemon); when there is none, it
    /// makes one. Then it prunes the snapshots. A failure gives an error and changes nothing
    /// in the database: the caller logs the error and continues, thus the next write tries
    /// again.
    pub fn ensure_daily(&self, store: &Store, clock: &dyn Clock) -> Result<bool> {
        let today = local_date(clock.now());
        // The guard stays until the end: two writes at the same time make one snapshot.
        let mut last_day = self.lock_day();
        if last_day.as_deref() == Some(today.as_str()) {
            return Ok(false);
        }
        let made = store.read(|conn| {
            if self.has_daily_of(&today)? {
                return Ok(false);
            }
            self.make(conn, SnapshotReason::Daily)?;
            Ok(true)
        })?;
        *last_day = Some(today);
        Ok(made)
    }

    /// Makes a snapshot with the reason `Manual`, then prunes the snapshots. The result is
    /// the snapshot (the admin operation `snapshot`).
    ///
    /// `clock` is the clock of the use cases; the name of the files and the time `at` of the
    /// snapshot come from the clock of the system.
    pub fn manual(&self, store: &Store, clock: &dyn Clock) -> Result<SnapshotInfo> {
        let _ = clock;
        let snapshot = store.read(|conn| self.make(conn, SnapshotReason::Manual))?;
        self.prune()?;
        Ok(snapshot)
    }

    /// Makes a snapshot of the database of `conn` with the reason `reason`. The function
    /// does not prune: the caller prunes.
    pub fn make(&self, conn: &Connection, reason: SnapshotReason) -> Result<SnapshotInfo> {
        let path = make_snapshot(conn, &self.policy.dir, reason)?;
        // The metadata of the new snapshot, from the list: the path is the key.
        let snapshot = list_snapshots(&self.policy.dir)?
            .into_iter()
            .find(|snapshot| snapshot.path == path)
            .ok_or_else(|| {
                Error::internal(format!(
                    "The snapshot {} has no metadata file",
                    path.display()
                ))
            })?;
        Ok(snapshot)
    }

    /// Keeps the newest `snapshots.keep` snapshots and deletes the other.
    pub fn prune(&self) -> Result<()> {
        prune_snapshots(&self.policy.dir, self.policy.keep).map(|_| ())
    }

    /// The snapshots, the newest first: time, size and reason (the admin operation
    /// `snapshots`).
    pub fn list(&self) -> Result<Vec<SnapshotInfo>> {
        list_snapshots(&self.policy.dir)
    }

    /// Notes that the process has a snapshot in the calendar day of `clock`: the next write
    /// of that day makes no daily snapshot. The import calls it after its own snapshot.
    pub fn note_snapshot_of_today(&self, clock: &dyn Clock) {
        *self.lock_day() = Some(local_date(clock.now()));
    }

    /// `true` when a snapshot with the reason `daily` has the local date `day`. A snapshot
    /// whose `at` is not RFC 3339 text does not count.
    fn has_daily_of(&self, day: &str) -> Result<bool> {
        Ok(self.list()?.iter().any(|snapshot| {
            snapshot.reason == DAILY
                && snapshot
                    .at
                    .parse::<Timestamp>()
                    .is_ok_and(|at| local_date(at) == day)
        }))
    }

    /// The lock of the last day. A mutex of a thread that panicked stays usable.
    fn lock_day(&self) -> MutexGuard<'_, Option<String>> {
        self.last_day.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The local date of `time` in the zone of the system: `YYYY-MM-DD`.
pub fn local_date(time: Timestamp) -> String {
    time.to_zoned_datetime(jiff::tz::TimeZone::system())
        .strftime("%Y-%m-%d")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_local_date_is_a_calendar_date() {
        let date = local_date("2026-11-26T10:00:00.000Z".parse().unwrap());
        assert_eq!(date.len(), 10);
        assert!(date.starts_with("2026-11-2"), "the date is {date}");
    }

    #[test]
    fn a_config_with_a_relative_directory_has_no_manager() {
        let dir = tempfile::tempdir().unwrap();
        assert!(
            SnapshotManager::of_config(&Config::default())
                .unwrap()
                .is_none()
        );
        let config = Config::default().with_data_dir(dir.path());
        let manager = SnapshotManager::of_config(&config).unwrap().unwrap();
        assert_eq!(manager.dir(), dir.path().join("snapshots"));
        assert!(manager.list().unwrap().is_empty());
    }
}
