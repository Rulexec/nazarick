//! The use case `search` (FR-30 to FR-32): the lexical search.

use nazarick_core::error::Result;
use nazarick_search::{Reader, SearchInput, SearchResults};

use super::UseCases;
use crate::caller::Caller;

impl UseCases {
    /// The lexical search (FR-30 to FR-32). The caller reads as the human or as its agent
    /// identity: the flags of FR-19 are the flags of the caller. A read without an identity
    /// gets no candidate in the projects that it does not see.
    pub fn search(&self, caller: &Caller, input: SearchInput) -> Result<SearchResults> {
        let current = self.current();
        self.store.read(|conn| {
            nazarick_search::search(
                conn,
                &current.schema,
                &current.config.search,
                &input,
                &reader_of(caller),
            )
        })
    }
}

/// The reader of a search. The human identity has no branch and no gate. An agent reads with
/// its branch and its gate, the same source as the flags of FR-19 of `get_item`. A read
/// without an identity has the view of the human, and hides its projects.
pub(super) fn reader_of(caller: &Caller) -> Reader {
    Reader {
        branch: caller.branch().map(str::to_string),
        gate: caller.gate().map(str::to_string),
        hidden_projects: caller.hidden_projects().iter().cloned().collect(),
    }
}
