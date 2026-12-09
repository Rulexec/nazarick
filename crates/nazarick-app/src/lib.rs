//! The use cases of Nazarick.
//!
//! The crate holds the use cases, the request and response types, and the [`Api`] trait. The
//! daemon runs the use cases in its process with [`DirectApi`]. The CLI reaches them through
//! the daemon with [`RemoteApi`]. The tests call them with [`DirectApi`].
//!
//! A use case is short: it validates its arguments, then it makes one call to
//! [`nazarick_store::store::Store::read`] or to [`nazarick_store::store::Store::write`]. A use
//! case never calls the store inside the closure of another call of the store: the mutex of the
//! store is not reentrant, and the call would block forever.

pub mod api;
pub mod block_view;
pub mod caller;
pub mod clock;
pub mod dto;
pub mod editing;
pub mod recovery;
pub mod snapshots;
pub mod time_args;
pub mod use_cases;

pub use api::{Api, Auth, DirectApi, RemoteApi};
