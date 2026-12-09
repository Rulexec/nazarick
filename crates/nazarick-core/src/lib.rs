//! The domain of Nazarick: the types of the model, the schema, the errors and the block ids.
//!
//! The crate holds the domain types, the schema with kinds, statuses, fields and relation
//! types, the validation, the error type, the generation of block ids, the form of the times,
//! and the block grammar that divides a page into blocks and joins the blocks back.

pub mod blocks;
pub mod config;
pub mod error;
pub mod ids;
pub mod model;
pub mod schema;
pub mod slug;
pub mod time;
