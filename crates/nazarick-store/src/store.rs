//! The store: one SQLite file behind one connection.
//!
//! The store is the only way to the database. One read-write connection is behind a
//! `std::sync::Mutex`: each call of the store keeps the lock for its duration, thus each call
//! must be short, and the lock must stay inside this crate.
//!
//! A write ([`Store::write`]) is one transaction: it starts with `BEGIN IMMEDIATE`, it puts
//! one row in `transactions`, and it gives the caller a [`HistoryLog`] for the entries of the
//! history. When the caller returns an error, the transaction rolls back: the database has no
//! row of it in `transactions` and in `history`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use nazarick_core::error::Result;
use nazarick_core::model::{BlockId, ItemId};
use nazarick_core::time::now_rfc3339;
use rusqlite::{Connection, Transaction, TransactionBehavior, params};
use serde_json::Value;

use crate::error_map::{SqlResultExt, io, json};
use crate::migrate;
use crate::repo;
use crate::snapshot::SnapshotPolicy;

/// The time in milliseconds that a call waits for the lock of the database file.
const BUSY_TIMEOUT_MS: u64 = 5000;

/// The clock of the store: a function that gives the current time as RFC 3339 text in UTC
/// with milliseconds, for example `2026-11-26T10:00:00.123Z`.
pub type Clock = Arc<dyn Fn() -> String + Send + Sync>;

/// The clock that the store has when the caller gives none: the time of the system.
fn system_clock() -> String {
    now_rfc3339()
}

/// The store: the path of the database file and its connection behind a mutex.
///
/// A mutex of a thread that panicked stays usable: the store takes the connection from the
/// poisoned guard.
pub struct Store {
    db_path: PathBuf,
    connection: Mutex<Connection>,
    clock: Clock,
}

impl Store {
    /// Opens the database file `db_path` and makes sure that it has the current schema.
    ///
    /// The function creates the directory of the file when it is necessary. The connection
    /// has `journal_mode = WAL`, `foreign_keys = ON` and `busy_timeout = 5000`. The migrations
    /// apply to a database that does not have the current version; a database that exists
    /// gets a snapshot before a migration when `snapshots` is `Some`. The function makes sure
    /// that the human identity (id 1) exists with the name `human_name` (the OS user name of
    /// the caller) and the workspace `host`.
    pub fn open(
        db_path: &Path,
        human_name: &str,
        snapshots: Option<&SnapshotPolicy>,
    ) -> Result<Store> {
        if let Some(parent) = db_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|error| {
                io(
                    "The store cannot create the directory of the database",
                    error,
                )
            })?;
        }
        let mut conn = Connection::open(db_path).internal()?;
        conn.busy_timeout(Duration::from_millis(BUSY_TIMEOUT_MS))
            .internal()?;
        conn.pragma_update(None, "journal_mode", "WAL").internal()?;
        conn.pragma_update(None, "foreign_keys", "ON").internal()?;

        migrate::apply(&mut conn, snapshots)?;

        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .internal()?;
        repo::identities::ensure_human(&tx, human_name)?;
        tx.commit().internal()?;

        Ok(Store {
            db_path: db_path.to_path_buf(),
            connection: Mutex::new(conn),
            clock: Arc::new(system_clock),
        })
    }

    /// The same store with the clock `clock` in the place of the clock of the system.
    ///
    /// The time of each transaction ([`Store::write`]) comes from the clock.
    pub fn with_clock(mut self, clock: Clock) -> Store {
        self.clock = clock;
        self
    }

    /// The path of the database file.
    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    /// Runs a read `f` on the connection of the store. The connection is in no transaction.
    pub fn read<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let conn = self.lock();
        f(&conn)
    }

    /// Runs a write `f` in one transaction, for the identity `identity_id`.
    ///
    /// The transaction starts with `BEGIN IMMEDIATE`. It has one row in `transactions`, with
    /// the time of the clock of the store and the identity. The history log of `f` puts each
    /// change in `history` with the `seq` of that row. When `f` returns an error, or when the
    /// commit fails, the transaction rolls back and the function returns the error.
    pub fn write<T>(
        &self,
        identity_id: i64,
        f: impl FnOnce(&Transaction<'_>, &mut HistoryLog<'_>) -> Result<T>,
    ) -> Result<T> {
        let mut conn = self.lock();
        let now = (self.clock)();
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .internal()?;
        tx.execute(
            "INSERT INTO transactions (at, identity_id) VALUES (?1, ?2)",
            params![now, identity_id],
        )
        .internal()?;
        let seq = tx.last_insert_rowid();

        let result = {
            let mut log = HistoryLog {
                tx: &tx,
                seq,
                now: now.as_str(),
            };
            f(&tx, &mut log)
        };

        match result {
            Ok(value) => {
                tx.commit().internal()?;
                Ok(value)
            }
            // The transaction rolls back when `tx` drops.
            Err(error) => Err(error),
        }
    }

    /// Runs a write `f` in one transaction, with no row in `transactions` and no history
    /// log: `f` writes its own rows in `transactions` and in `history`.
    ///
    /// The transaction starts with `BEGIN IMMEDIATE`. When `f` returns an error, or when the
    /// commit fails, the transaction rolls back and the function returns the error.
    pub fn transaction<T>(&self, f: impl FnOnce(&Transaction<'_>) -> Result<T>) -> Result<T> {
        let mut conn = self.lock();
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .internal()?;
        match f(&tx) {
            Ok(value) => {
                tx.commit().internal()?;
                Ok(value)
            }
            // The transaction rolls back when `tx` drops.
            Err(error) => Err(error),
        }
    }

    /// The `seq` of the last transaction. A database without a write has 0.
    pub fn max_seq(&self) -> Result<i64> {
        self.read(|conn| {
            conn.query_row(
                "SELECT COALESCE(MAX(seq), 0) FROM transactions",
                [],
                |row| row.get(0),
            )
            .internal()
        })
    }

    /// Takes the lock of the connection. A poisoned mutex does not make the store unusable:
    /// the connection is still valid after a panic of a thread, and each transaction of that
    /// thread has rolled back.
    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// One entry of the history: the change of one entity in one transaction (FR-29).
///
/// `before` and `after` are each `null` or one object `{"entity": <kind>, "state": <snapshot>}`
/// with the full state of the entity. `item_id` and `block_id` are for the queries of the
/// history. `ref_seq` is the `seq` of the entry that an undo entry reverses.
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryEntry {
    /// The item of the entry, when the change is for an item.
    pub item_id: Option<ItemId>,
    /// The block of the entry, when the change is for a block.
    pub block_id: Option<BlockId>,
    /// The name of the operation: one constant of [`crate::ops`].
    pub operation: &'static str,
    /// The state of the entity before the change, or `None` when it did not exist.
    pub before: Option<Value>,
    /// The state of the entity after the change, or `None` when it no longer exists.
    pub after: Option<Value>,
    /// For an undo entry: the `seq` of the entry that it reverses.
    pub ref_seq: Option<i64>,
}

/// The log of the history of one transaction. The store gives it to the closure of
/// [`Store::write`]. Each entry has the `seq` of the transaction.
pub struct HistoryLog<'a> {
    tx: &'a Transaction<'a>,
    seq: i64,
    now: &'a str,
}

impl HistoryLog<'_> {
    /// The `seq` of the transaction in `transactions`.
    pub fn seq(&self) -> i64 {
        self.seq
    }

    /// The time of the transaction, as RFC 3339 text in UTC with milliseconds.
    pub fn now(&self) -> &str {
        self.now
    }

    /// Puts one entry of a change in `history`, with the `seq` of the transaction.
    pub fn record(&mut self, entry: HistoryEntry) -> Result<()> {
        let encode = |state: &Option<Value>| -> Result<Option<String>> {
            state
                .as_ref()
                .map(|value| {
                    serde_json::to_string(value).map_err(|error| {
                        json("The store cannot write an entry of the history", error)
                    })
                })
                .transpose()
        };
        let before = encode(&entry.before)?;
        let after = encode(&entry.after)?;
        self.tx
            .execute(
                "INSERT INTO history (seq, item_id, block_id, operation, before, after, ref_seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    self.seq,
                    entry.item_id.map(|id| id.0),
                    entry.block_id.map(|id| id.0),
                    entry.operation,
                    before,
                    after,
                    entry.ref_seq,
                ],
            )
            .internal()?;
        Ok(())
    }
}
