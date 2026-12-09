//! The use case `ask` (FR-36 to FR-39): the answer to a question.

use nazarick_core::error::Result;
use nazarick_search::MAX_LIMIT;

use super::UseCases;
use super::search::reader_of;
use crate::caller::Caller;
use crate::dto::{AskAnswer, AskInput};

impl UseCases {
    /// The answer to a question (FR-36 to FR-39). The version 1 has no model: the answer is
    /// the lexical answer, and it says that it is a fallback.
    pub fn ask(&self, caller: &Caller, input: AskInput) -> Result<AskAnswer> {
        // `ask.max_blocks` is a `usize` in the config; the limit of a search is at most 100.
        let current = self.current();
        let max_blocks = current.config.ask.max_blocks.min(MAX_LIMIT as usize) as u32;
        self.store.read(|conn| {
            nazarick_ask::ask(
                conn,
                &current.schema,
                &current.config.search,
                max_blocks,
                &input,
                &reader_of(caller),
            )
        })
    }
}
