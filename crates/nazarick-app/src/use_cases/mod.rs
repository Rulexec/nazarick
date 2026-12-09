//! The use cases.
//!
//! A use case is a method of [`UseCases`]. It validates its arguments, then it makes one call
//! to [`nazarick_store::store::Store::read`] or to [`nazarick_store::store::Store::write`].
//! Inside a write, the time of the change is the time of the transaction
//! ([`nazarick_store::store::HistoryLog::now`]), thus `transactions.at` and the times of the
//! entities agree.
//!
//! The modules:
//!
//! - [`ask`]: `ask`, the answer to a question (FR-36 to FR-39).
//! - [`auth`]: the tokens and the authentication.
//! - [`config`]: `apply_config`, the change of the config in effect (the reload of the
//!   config of the daemon).
//! - [`describe`]: `describe`, and the names of the tools and of the commands of the CLI.
//! - [`gates`]: `gates`, `release_gate`, `discard_gate` and `rename_gate`.
//! - [`identity`]: `identity`, `whoami` and `identity_release`.
//! - [`item_full`]: the builder of `ItemFull`, the item with its page and its relations.
//! - [`items`]: the write use cases of the items: `create_item`.
//! - [`load_skill`]: `load_skill`, the page of a skill for an agent.
//! - [`reads`]: the read use cases: `get_item`, `list_items`, `graph` and `history`.
//! - [`recovery`]: the admin operations `restore`, `undo`, `snapshot`, `snapshots` and `purge`.
//! - [`relations`]: the targets of a relation and the stubs (FR-25).
//! - [`search`]: the lexical search (FR-30 to FR-32).
//! - [`slug`]: the validation of a slug, and the slug that is free for a kind.
//! - [`state`]: the snapshots of the entities for the history.
//! - [`transfer`]: the admin operations `export` and `import`.

pub mod ask;
pub mod auth;
pub mod config;
pub mod describe;
pub mod gates;
pub mod identity;
pub mod item_full;
pub mod items;
pub mod load_skill;
pub mod reads;
pub mod recovery;
pub mod relations;
pub mod search;
pub mod skill;
pub mod slug;
pub mod state;
pub mod transfer;

use std::path::Path;
use std::sync::{Arc, PoisonError, RwLock};

use nazarick_core::config::Config;
use nazarick_core::error::{Error, ErrorCode, Result};
use nazarick_core::model::GateState;
use nazarick_core::schema::Schema;
use nazarick_store::snapshot::SnapshotPolicy;
use nazarick_store::store::Store;
use serde_json::json;

use crate::clock::Clock;
use crate::snapshots::SnapshotManager;
use crate::time_args;

/// The config in effect and the schema built from it, as the use cases see them at one call.
///
/// The two values are in one struct because the schema comes from the config: a use case that
/// reads one reads the other, and the two agree always. [`UseCases::current`] gives them.
#[derive(Debug)]
pub struct Current {
    /// The config in effect.
    pub config: Config,
    /// The schema built from [`Current::config`].
    pub schema: Schema,
}

/// The use cases with their dependencies: the store, the schema, the config and the clock.
pub struct UseCases {
    /// The store. Its clock is the clock of the use cases.
    pub store: Store,
    /// The config in effect and the schema built from it. [`UseCases::current`] gives a clone
    /// of the `Arc`: a call reads it one time, and uses that clone for the full call.
    current: RwLock<Arc<Current>>,
    /// The clock of each time of the app.
    pub clock: Arc<dyn Clock>,
    /// The manager of the snapshots (FR-64). It is `None` when the config has no directory
    /// that the automatic snapshots can use (a relative `snapshots.dir`): then the write use
    /// cases make no daily snapshot, and `purge` with an apply refuses with `internal`.
    /// A reload of the config does not change it: it gets the keys `snapshots.*` of the start.
    pub snapshots: Option<SnapshotManager>,
}

impl UseCases {
    /// Makes the use cases on the store `store`. The store takes the clock `clock` for the
    /// time of each transaction.
    pub fn new(store: Store, config: Config, clock: Arc<dyn Clock>) -> Result<UseCases> {
        let schema = Schema::build(&config)?;
        let clock_of_store = clock.clone();
        let store = store.with_clock(Arc::new(move || {
            time_args::now_rfc3339(clock_of_store.as_ref())
        }));
        let snapshots = SnapshotManager::of_config(&config)?;
        Ok(UseCases {
            store,
            current: RwLock::new(Arc::new(Current { config, schema })),
            snapshots,
            clock,
        })
    }

    /// The config in effect and the schema built from it.
    ///
    /// A use case reads this one time, at the start of its work, and uses the clone for the
    /// full call: no call sees one part of each config when [`Self::apply_config`] runs. A
    /// use case that validates a write with the config or the schema makes the clone inside
    /// the closure of the store: then the write cannot use a config that a reload replaced
    /// while the write waited for the store.
    pub fn current(&self) -> Arc<Current> {
        Arc::clone(&self.current.read().unwrap_or_else(PoisonError::into_inner))
    }

    /// Replaces the config in effect and the schema. The result is the [`Current`] that was in
    /// effect before. Only [`Self::apply_config`] calls this method: it runs inside the
    /// closure of the store, after the check of the values in use.
    pub(crate) fn replace_current(&self, current: Arc<Current>) -> Arc<Current> {
        std::mem::replace(
            &mut *self.current.write().unwrap_or_else(PoisonError::into_inner),
            current,
        )
    }

    /// Makes the daily snapshot of the calendar day (FR-64) before a write use case. Each
    /// write use case of an item, of a gate, `apply_restore` and `apply_undo` calls it.
    ///
    /// When the snapshot fails, the error goes to the log of the daemon and the write
    /// continues: the next write tries the snapshot again.
    pub fn before_write(&self) {
        let Some(snapshots) = &self.snapshots else {
            return;
        };
        if let Err(error) = snapshots.ensure_daily(&self.store, self.clock.as_ref()) {
            tracing::error!(
                code = ?error.code,
                "The daily snapshot fails. The write continues: {}",
                error.message
            );
        }
    }

    /// Opens the database file `db_path` and makes the use cases on it. The arguments are the
    /// arguments of [`Store::open`], then the config and the clock.
    pub fn open(
        db_path: &Path,
        human_name: &str,
        snapshots: Option<&SnapshotPolicy>,
        config: Config,
        clock: Arc<dyn Clock>,
    ) -> Result<UseCases> {
        let store = Store::open(db_path, human_name, snapshots)?;
        UseCases::new(store, config, clock)
    }

    /// Opens `<data dir>/nazarick.db` with the snapshot policy of the config: the directory
    /// `snapshots.dir` and the number `snapshots.keep`. The function makes the data directory
    /// when it does not exist.
    pub fn open_configured(
        config: Config,
        clock: Arc<dyn Clock>,
        human_name: &str,
    ) -> Result<UseCases> {
        let data_dir = config.data_dir();
        std::fs::create_dir_all(data_dir).map_err(|error| {
            Error::internal(format!(
                "Cannot make the data directory {}: {error}",
                data_dir.display()
            ))
        })?;
        let db_path = data_dir.join("nazarick.db");
        let policy = SnapshotPolicy {
            dir: config.snapshot_dir().to_path_buf(),
            keep: config.snapshot_keep(),
        };
        UseCases::open(&db_path, human_name, Some(&policy), config, clock)
    }

    /// The current time of the clock, as RFC 3339 text in UTC with milliseconds.
    ///
    /// Inside a write, use the time of the transaction ([`nazarick_store::store::HistoryLog::now`]).
    pub fn now(&self) -> String {
        time_args::now_rfc3339(self.clock.as_ref())
    }
}

/// The error of an argument that names a gate which is not open or which does not exist:
/// `invalid_argument` with `details.field`, `details.gate` and `details.gate_state` (the
/// state of the gate, or `null` when the gate does not exist).
pub(crate) fn gate_error(
    field: &str,
    label: &str,
    state: Option<GateState>,
    message: String,
) -> Error {
    Error::new(
        ErrorCode::InvalidArgument,
        message,
        json!({ "field": field, "gate": label, "gate_state": state }),
    )
}

/// The largest number of characters of the label of a gate (FR-21).
pub(crate) const LABEL_MAX_CHARS: usize = 200;

/// Validates the label of a gate: 1 to [`LABEL_MAX_CHARS`] characters after the trim. The
/// argument is already trimmed. The error is an `invalid_argument` error for the field
/// `field`.
pub(crate) fn gate_label(label: &str, field: &str) -> Result<String> {
    let chars = label.chars().count();
    if chars == 0 || chars > LABEL_MAX_CHARS {
        return Err(Error::invalid(
            field,
            format!(
                "A label of a gate has 1 to {LABEL_MAX_CHARS} characters; this label has {chars}."
            ),
        ));
    }
    Ok(label.to_string())
}
