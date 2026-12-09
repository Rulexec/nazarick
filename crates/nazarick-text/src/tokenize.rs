//! The tokenizer: the runs of a text, with their identifiers and their words.
//!
//! A *run* is a maximal sequence of letters, digits and joiners (`_`, `-`, `.`, `/`, `\`,
//! `:`) that starts and ends with a letter or a digit. The *parts* of a run are the pieces
//! between the joiners, split at a change from a lowercase letter to an uppercase letter and
//! at a change from a digit to a letter. A run with a joiner is an *identifier*: its text is
//! the run without the joiners, lowercase, and each part is a word. A run without a joiner
//! and with 2 or more parts gives the full run as a word, then each part. Each other run is
//! one word.

use crate::{Token, TokenKind};

/// The joiners: the characters that join the parts of an identifier.
pub const JOINERS: [char; 6] = ['_', '-', '.', '/', '\\', ':'];

/// The tokens of one run: the identifier, when the run has a joiner, and the words.
pub(crate) struct Run {
    /// The identifier of the run, or `None` when the run has no joiner.
    pub identifier: Option<Token>,
    /// The words, in order.
    pub words: Vec<Token>,
}

fn is_joiner(c: char) -> bool {
    JOINERS.contains(&c)
}

fn is_alphanumeric(c: char) -> bool {
    c.is_alphabetic() || c.is_numeric()
}

/// Makes a word lowercase, and changes `ё` to `е`.
pub(crate) fn fold_word(text: &str) -> String {
    text.to_lowercase().replace('ё', "е")
}

/// The byte ranges of the runs of the text.
fn run_ranges(text: &str) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    // The offset of the first alphanumeric character of the run, and the offset after its
    // last alphanumeric character. The joiners after the last one are not in the run.
    let mut start: Option<usize> = None;
    let mut end = 0;
    for (offset, c) in text.char_indices() {
        if is_alphanumeric(c) {
            if start.is_none() {
                start = Some(offset);
            }
            end = offset + c.len_utf8();
        } else if !is_joiner(c)
            && let Some(start) = start.take()
        {
            ranges.push((start, end));
        }
    }
    if let Some(start) = start {
        ranges.push((start, end));
    }
    ranges
}

/// `true` when a new part starts at `current`: the character before it is a lowercase
/// letter and `current` is an uppercase letter, or the character before it is a digit and
/// `current` is a letter. Digits stay on the word before them, as in `v3` and `sha256`.
fn is_part_boundary(previous: char, current: char) -> bool {
    (previous.is_lowercase() && current.is_uppercase())
        || (previous.is_numeric() && current.is_alphabetic())
}

/// Splits a piece of a run (a piece has no joiner) into its parts. Each item holds the
/// offset of the part in the text; `base` is the offset of the piece in the text.
fn split_piece(piece: &str, base: usize) -> Vec<(usize, &str)> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut previous: Option<char> = None;
    for (offset, c) in piece.char_indices() {
        if previous.is_some_and(|previous| is_part_boundary(previous, c)) {
            parts.push((base + start, &piece[start..offset]));
            start = offset;
        }
        previous = Some(c);
    }
    parts.push((base + start, &piece[start..]));
    parts
}

/// The parts of the run, with the offset of each part in the text. A part is never empty.
/// `base` is the offset of the run in the text.
pub(crate) fn parts(run: &str, base: usize) -> Vec<(usize, &str)> {
    let mut parts = Vec::new();
    let mut start = 0;
    for (offset, c) in run.char_indices() {
        if is_joiner(c) {
            if offset > start {
                parts.extend(split_piece(&run[start..offset], base + start));
            }
            start = offset + c.len_utf8();
        }
    }
    if start < run.len() {
        parts.extend(split_piece(&run[start..], base + start));
    }
    parts
}

/// Divides the text into runs, and gives the tokens of each run.
pub(crate) fn tokenize_runs(text: &str) -> Vec<Run> {
    let mut runs = Vec::new();
    for (start, end) in run_ranges(text) {
        let run = &text[start..end];
        let words: Vec<Token> = parts(run, start)
            .into_iter()
            .map(|(offset, part)| Token {
                text: fold_word(part),
                kind: TokenKind::Word,
                start: offset,
                end: offset + part.len(),
            })
            .collect();

        let has_joiner = run.contains(is_joiner);
        let words = if !has_joiner && words.len() >= 2 {
            // The full run is a word, before its parts.
            let full = Token {
                text: fold_word(run),
                kind: TokenKind::Word,
                start,
                end,
            };
            [full].into_iter().chain(words).collect()
        } else {
            words
        };
        let identifier = has_joiner.then(|| Token {
            text: fold_word(&run.chars().filter(|c| !is_joiner(*c)).collect::<String>()),
            kind: TokenKind::Identifier,
            start,
            end,
        });
        runs.push(Run { identifier, words });
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(text: &str) -> Vec<Token> {
        tokenize_runs(text)
            .into_iter()
            .flat_map(|run| run.identifier.into_iter().chain(run.words))
            .collect()
    }

    /// The texts of the tokens of the kind.
    fn texts(text: &str, kind: TokenKind) -> Vec<String> {
        tokens(text)
            .into_iter()
            .filter(|token| token.kind == kind)
            .map(|token| token.text)
            .collect()
    }

    /// Checks that the offsets of each token are the offsets of its source in the text.
    fn check_offsets(text: &str) {
        for token in tokens(text) {
            let source = &text[token.start..token.end];
            let expected = match token.kind {
                TokenKind::Word => fold_word(source),
                TokenKind::Identifier => fold_word(
                    &source
                        .chars()
                        .filter(|c| !is_joiner(*c))
                        .collect::<String>(),
                ),
            };
            assert_eq!(
                token.text, expected,
                "the offsets of {source:?} in {text:?}"
            );
        }
    }

    #[test]
    fn a_camel_case_run_gives_the_full_word_and_its_parts() {
        let text = "workforceFilterStore";
        assert_eq!(
            texts(text, TokenKind::Word),
            ["workforcefilterstore", "workforce", "filter", "store"]
        );
        assert!(texts(text, TokenKind::Identifier).is_empty());
        let all = tokens(text);
        assert_eq!(
            (all[0].start, all[0].end),
            (0, 20),
            "the full word has the offsets of the run"
        );
        assert_eq!(&text[all[2].start..all[2].end], "Filter");
        check_offsets(text);
    }

    #[test]
    fn a_run_with_joiners_gives_an_identifier_and_its_parts() {
        let text = "src/_Web/_adapters/_workforce";
        assert_eq!(
            texts(text, TokenKind::Identifier),
            ["srcwebadaptersworkforce"]
        );
        assert_eq!(
            texts(text, TokenKind::Word),
            ["src", "web", "adapters", "workforce"]
        );
        let all = tokens(text);
        assert_eq!(all[0].kind, TokenKind::Identifier);
        assert_eq!((all[0].start, all[0].end), (0, 29));
        assert_eq!(&text[all[2].start..all[2].end], "Web");
        assert_eq!(&text[all[4].start..all[4].end], "workforce");
        check_offsets(text);
    }

    #[test]
    fn letters_and_digits_with_a_joiner_give_an_identifier() {
        let text = "PRINTER-2256";
        assert_eq!(texts(text, TokenKind::Identifier), ["printer2256"]);
        assert_eq!(texts(text, TokenKind::Word), ["printer", "2256"]);
        check_offsets(text);
    }

    #[test]
    fn a_digit_stays_on_the_word_before_it() {
        let text = "v3Count";
        assert_eq!(texts(text, TokenKind::Word), ["v3count", "v3", "count"]);
        assert!(texts(text, TokenKind::Identifier).is_empty());
        check_offsets(text);

        // The full forms of the joiners of an identifier.
        let text = "crates/nazarick-core:Cargo.toml";
        assert_eq!(
            texts(text, TokenKind::Identifier),
            ["cratesnazarickcorecargotoml"]
        );
        assert_eq!(
            texts(text, TokenKind::Word),
            ["crates", "nazarick", "core", "cargo", "toml"]
        );
        check_offsets(text);
    }

    #[test]
    fn each_other_run_is_one_word() {
        let text = "Hello, world. Привет, мир! 2026 x86_64-safe";
        assert_eq!(
            texts(text, TokenKind::Word),
            [
                "hello",
                "world",
                "привет",
                "мир",
                "2026",
                "x86",
                "64",
                "safe",
            ]
        );
        assert_eq!(texts(text, TokenKind::Identifier), ["x8664safe"]);
        check_offsets(text);
    }

    #[test]
    fn the_edges_of_the_runs_ignore_the_joiners_without_a_part() {
        let text = "_foo bar- a--b x.y. ... 3d sha256 p2p";
        assert_eq!(
            texts(text, TokenKind::Word),
            [
                "foo", "bar", "a", "b", "x", "y", "3d", "3", "d", "sha256", "p2p", "p2", "p",
            ]
        );
        assert_eq!(texts(text, TokenKind::Identifier), ["ab", "xy"]);
        let all = tokens(text);
        assert_eq!(
            &text[all[0].start..all[0].end],
            "foo",
            "the `_` is not in the run"
        );
        assert_eq!(
            &text[all[1].start..all[1].end],
            "bar",
            "the `-` is not in the run"
        );
        assert_eq!(
            &text[all[5].start..all[5].end],
            "x.y",
            "the last `.` is not in the run"
        );
        check_offsets(text);
    }

    #[test]
    fn a_text_without_letters_and_digits_has_no_tokens() {
        for text in ["", "   ", "_-./\\:", "...", "---", "***", "-> |"] {
            assert!(tokens(text).is_empty(), "{text:?}");
            check_offsets(text);
        }
    }

    #[test]
    fn a_word_is_lowercase_and_yo_becomes_e() {
        assert_eq!(
            texts("Ёлка ЁЛКА елка", TokenKind::Word),
            ["елка", "елка", "елка"]
        );
        assert_eq!(
            texts("Ångström STRASSE", TokenKind::Word),
            ["ångström", "strasse"]
        );
    }

    #[test]
    fn the_offsets_are_byte_offsets() {
        let text = "Привет, мир! См. `src/_Web.rs`";
        check_offsets(text);
        let all = tokens(text);
        assert_eq!(&text[all[2].start..all[2].end], "См");
        assert_eq!(all[3].kind, TokenKind::Identifier);
        assert_eq!(&text[all[3].start..all[3].end], "src/_Web.rs");
        assert_eq!(all[3].text, "srcwebrs");
        assert_eq!(&text[all[4].start..all[4].end], "src");
        assert_eq!(&text[all[5].start..all[5].end], "Web");
        assert_eq!(&text[all[6].start..all[6].end], "rs");
    }

    #[test]
    fn the_parts_of_a_run_are_never_empty() {
        for (offset, part) in parts("a--b..c:/d", 0) {
            assert!(!part.is_empty(), "the part at {offset}");
        }
        assert_eq!(parts("a--b", 0), [(0, "a"), (3, "b")]);
        assert_eq!(
            parts("workforceFilterStore", 5),
            [(5, "workforce"), (14, "Filter"), (20, "Store")]
        );
    }
}
