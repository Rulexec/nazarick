//! The generation of the ids of blocks.

use getrandom::fill;

use crate::error::{Error, Result};
use crate::model::BlockId;

/// The first character of an id: a lowercase letter.
const FIRST: &[u8; 26] = b"abcdefghijklmnopqrstuvwxyz";

/// Each other character of an id: a lowercase letter or a digit.
const REST: &[u8; 36] = b"abcdefghijklmnopqrstuvwxyz0123456789";

/// The number of attempts before the generation stops with an error.
const MAX_ATTEMPTS: u32 = 128;

/// The first byte value that a modulo would make more frequent than the lower values. The
/// generation rejects the values from this one on, thus each character has the same chance.
fn limit(alphabet_len: usize) -> u8 {
    (256 - (256 % alphabet_len)) as u8
}

/// Draws one id at random. Each id has the same chance.
fn draw_id() -> Result<String> {
    loop {
        let mut bytes = [0u8; 8];
        fill(&mut bytes).map_err(Error::internal)?;
        if bytes[0] >= limit(FIRST.len())
            || bytes[1..].iter().any(|byte| *byte >= limit(REST.len()))
        {
            continue;
        }
        let mut id = String::with_capacity(8);
        id.push(FIRST[usize::from(bytes[0]) % FIRST.len()] as char);
        for byte in &bytes[1..] {
            id.push(REST[usize::from(*byte) % REST.len()] as char);
        }
        return Ok(id);
    }
}

/// Generates the id of a new block (decision 14 of the grand plan): 8 characters that agree
/// with `^[a-z][a-z0-9]{7}$`.
///
/// The caller gives `is_used`, a test that reports that an id is in the table `blocks` or in
/// the table `history`. The function does not return an id that the test reports as used.
/// The test can fail, for example when it cannot read the database.
///
/// The error has the code `internal`: the source of randomness of the operating system failed,
/// or the test failed, or each attempt gave an id that the test reports as used.
pub fn new_block_id(mut is_used: impl FnMut(&str) -> Result<bool>) -> Result<BlockId> {
    for _ in 0..MAX_ATTEMPTS {
        let id = draw_id()?;
        if !is_used(&id)? {
            return Ok(BlockId(id));
        }
    }
    Err(Error::internal(format!(
        "The generation of a block id found a used id in each of {MAX_ATTEMPTS} attempts."
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorCode;
    use std::collections::HashSet;

    /// `true` when the id agrees with `^[a-z][a-z0-9]{7}$`.
    fn agrees_with_pattern(id: &str) -> bool {
        let bytes = id.as_bytes();
        bytes.len() == 8
            && bytes[0].is_ascii_lowercase()
            && bytes[1..]
                .iter()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    }

    #[test]
    fn the_id_agrees_with_the_regular_expression() {
        let mut ids = HashSet::new();
        for _ in 0..200 {
            let id = new_block_id(|_| Ok(false)).unwrap();
            assert!(agrees_with_pattern(id.as_str()), "{}", id.as_str());
            assert!(ids.insert(id), "the generation gave the same id two times");
        }
    }

    #[test]
    fn the_first_character_is_a_letter_and_digits_appear_after_it() {
        let mut first = HashSet::new();
        let mut rest = HashSet::new();
        for _ in 0..2000 {
            let id = new_block_id(|_| Ok(false)).unwrap();
            let mut characters = id.as_str().chars();
            first.insert(characters.next().expect("an id has 8 characters"));
            rest.extend(characters);
        }
        assert_eq!(first, (b'a'..=b'z').map(char::from).collect());
        let letters_and_digits = (b'a'..=b'z').chain(b'0'..=b'9').map(char::from).collect();
        assert_eq!(rest, letters_and_digits);
    }

    #[test]
    fn an_id_that_the_test_reports_as_used_is_not_returned() {
        // The test reports the first five candidates as used.
        let mut used = HashSet::new();
        let id = new_block_id(|candidate| Ok(used.len() < 5 && used.insert(candidate.to_string())))
            .unwrap();
        assert_eq!(used.len(), 5);
        assert!(!used.contains(id.as_str()));
        assert!(agrees_with_pattern(id.as_str()));
    }

    #[test]
    fn the_generation_stops_with_an_internal_error_when_each_id_is_used() {
        let mut calls = 0;
        let error = new_block_id(|_| {
            calls += 1;
            Ok(true)
        })
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::Internal);
        assert_eq!(calls, MAX_ATTEMPTS);
    }

    #[test]
    fn an_error_of_the_test_is_the_error_of_the_generation() {
        let error = new_block_id(|_| Err(Error::internal("The database is closed"))).unwrap_err();
        assert_eq!(error.code, ErrorCode::Internal);
        assert_eq!(error.message, "The database is closed");
    }

    #[test]
    fn the_limits_reject_only_the_values_that_a_modulo_would_favor() {
        assert_eq!(limit(FIRST.len()), 234);
        assert_eq!(limit(REST.len()), 252);
        assert_eq!(256 % FIRST.len(), 22);
        assert_eq!(256 % REST.len(), 4);
    }
}
