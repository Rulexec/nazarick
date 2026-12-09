//! The lexical search over the blocks of Nazarick.
//!
//! The crate has the query parser, the candidate blocks, the verification, the ranking and the
//! snippets, and the types of the request and of the answer.

pub mod candidates;
pub mod query;
pub mod rank;
pub mod search;
pub mod snippet;
pub mod types;
pub mod verify;
pub use candidates::{
    Candidate, Column, candidate_limit, candidates, filter_blocks, intersect, validate,
};
pub use query::{RawTerm, Term, TermKind, parse_query, resolve_typos};
pub use rank::{ARCHIVED_FACTOR, block_score, bm25_part, column_weight, how_factor};
pub use search::search;
pub use snippet::make_snippet;
pub use types::{
    DEFAULT_LIMIT, Hit, How, ItemHits, MAX_LIMIT, Matched, Reader, SearchInput, SearchResults,
};
pub use verify::{IndexRow, Verified, read_index_rows, verify_term};
