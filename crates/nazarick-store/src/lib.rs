//! The storage of Nazarick: the SQLite schema, the migrations, the repositories, the
//! maintenance of the indexes, the history and the snapshots.
//!
//! The crate has one responsibility: each other crate keeps data in one SQLite file through
//! the API of this crate. The database file is the only source of truth of Nazarick.
//!
//! The SQL of the schema and of the writes is in this crate. `nazarick-search` (phase 4) has
//! the SQL of the search queries.

// The crate of SQLite, for the callers that name the connection in their own functions, for
// example the helpers of the history of `nazarick-app`.
pub use rusqlite;

pub mod error_map;
pub mod ids;
pub mod migrate;
pub mod ops;
pub mod repo {
    pub mod blocks;
    pub mod gates;
    pub mod history;
    pub mod identities;
    pub mod import_keys;
    pub mod index;
    pub mod items;
    pub mod purge;
    pub mod relations;
    pub mod tags;
    pub mod usage;
}
pub mod schema;
pub mod snapshot;
pub mod store;
