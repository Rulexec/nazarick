//! The text analysis of Nazarick: the tokenizer, the stemmer, the mention extractor and the
//! edit distance.
//!
//! The store and the search use this crate to build and to query the full-text index.

mod edit_distance;
mod mentions;
mod tokenize;
mod tokens;

pub use edit_distance::damerau_levenshtein;
pub use tokenize::JOINERS;
pub use tokens::token_count;

use std::fmt;

use rust_stemmers::{Algorithm, Stemmer};
use serde::{Deserialize, Serialize};

use tokenize::fold_word;

/// The kind of a token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TokenKind {
    /// A word: lowercase, with `е` in place of `ё`.
    Word,
    /// A run with a joiner, for example `src/_Web.rs`. The text is the run without the
    /// joiners, lowercase.
    Identifier,
}

/// A token of a text. `start` and `end` are the byte offsets of the token in the text: the
/// offsets of the run for an identifier, and the offsets of the word for a word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    /// The text of the token.
    pub text: String,
    /// The kind of the token.
    pub kind: TokenKind,
    /// The byte offset of the first character of the token in the text.
    pub start: usize,
    /// The byte offset after the last character of the token in the text.
    pub end: usize,
}

/// The three columns of the full-text index of a text. Each column has letters, digits and
/// spaces only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexedText {
    /// The words, in order, separated by one space.
    pub surface: String,
    /// The stems of the words, in the same order, separated by one space.
    pub stems: String,
    /// For each identifier: its text, then its parts, separated by one space.
    pub identifiers: String,
}

/// `true` when the character is a letter of the Cyrillic block.
fn is_cyrillic(c: char) -> bool {
    ('\u{0400}'..='\u{052F}').contains(&c)
}

/// `true` when the character is a letter of the Latin blocks.
fn is_latin(c: char) -> bool {
    matches!(
        c,
        '\u{0041}'..='\u{005A}'
            | '\u{0061}'..='\u{007A}'
            | '\u{00C0}'..='\u{024F}'
            | '\u{1E00}'..='\u{1EFF}'
    )
}

/// The analyzer of texts: the tokens, the stems and the columns of the full-text index.
pub struct Analyzer {
    russian: Stemmer,
    english: Stemmer,
}

impl Analyzer {
    /// Makes an analyzer. It holds the two stemmers only, thus it is cheap to make.
    pub fn new() -> Analyzer {
        Analyzer {
            russian: Stemmer::create(Algorithm::Russian),
            english: Stemmer::create(Algorithm::English),
        }
    }

    /// The tokens of the text, in the order of the text. A run with a joiner gives its
    /// identifier, then a token for each of its parts. A run without a joiner and with 2 or
    /// more parts gives the full run, then each part. Each other run gives one token.
    pub fn tokens(&self, text: &str) -> Vec<Token> {
        tokenize::tokenize_runs(text)
            .into_iter()
            .flat_map(|run| run.identifier.into_iter().chain(run.words))
            .collect()
    }

    /// The stem of a word: the Snowball stemmer for Russian when the word has Cyrillic
    /// letters, for English when it has Latin letters, and the word itself in each other
    /// case. The word is lowercase, and `ё` is `е`, before the stemmer.
    pub fn stem(&self, word: &str) -> String {
        let word = fold_word(word);
        if word.chars().any(is_cyrillic) {
            self.russian.stem(&word).into_owned()
        } else if word.chars().any(is_latin) {
            self.english.stem(&word).into_owned()
        } else {
            word
        }
    }

    /// The parts of an identifier, lowercase: the words that the tokenizer gives for the
    /// identifier in a text.
    pub fn identifier_parts(&self, identifier: &str) -> Vec<String> {
        tokenize::parts(identifier, 0)
            .into_iter()
            .map(|(_, part)| fold_word(part))
            .collect()
    }

    /// The three columns of the full-text index of a text: `surface` has the words in
    /// order, `stems` has their stems in the same order, and `identifiers` has for each
    /// identifier its text, then its parts.
    pub fn index_text(&self, text: &str) -> IndexedText {
        let mut surface = Vec::new();
        let mut stems = Vec::new();
        let mut identifiers = Vec::new();
        for run in tokenize::tokenize_runs(text) {
            let is_identifier = run.identifier.is_some();
            if let Some(identifier) = &run.identifier {
                identifiers.push(identifier.text.clone());
            }
            for word in &run.words {
                surface.push(word.text.clone());
                stems.push(self.stem(&word.text));
                if is_identifier {
                    identifiers.push(word.text.clone());
                }
            }
        }
        IndexedText {
            surface: surface.join(" "),
            stems: stems.join(" "),
            identifiers: identifiers.join(" "),
        }
    }

    /// The mentions of a Markdown text: the text of each inline code span with no space and
    /// at most 200 characters, and the URL of each link. The result has no duplicates and
    /// keeps the order of the first occurrence.
    pub fn mentions(markdown: &str) -> Vec<String> {
        mentions::mentions(markdown)
    }
}

impl Default for Analyzer {
    fn default() -> Analyzer {
        Analyzer::new()
    }
}

impl Clone for Analyzer {
    fn clone(&self) -> Analyzer {
        Analyzer::new()
    }
}

impl fmt::Debug for Analyzer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Analyzer")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words of the text, in order.
    fn words(text: &str) -> Vec<String> {
        tokens(text, TokenKind::Word)
    }

    /// The texts of the tokens of the kind, in order.
    fn tokens(text: &str, kind: TokenKind) -> Vec<String> {
        Analyzer::new()
            .tokens(text)
            .into_iter()
            .filter(|token| token.kind == kind)
            .map(|token| token.text)
            .collect()
    }

    #[test]
    fn workforce_filter_store_gives_the_words_and_no_identifier() {
        assert_eq!(
            words("workforceFilterStore"),
            ["workforcefilterstore", "workforce", "filter", "store"]
        );
        assert!(tokens("workforceFilterStore", TokenKind::Identifier).is_empty());
    }

    #[test]
    fn a_path_with_underscores_gives_the_identifier_and_its_parts() {
        assert_eq!(
            tokens("src/_Web/_adapters/_workforce", TokenKind::Identifier),
            ["srcwebadaptersworkforce"]
        );
        assert_eq!(
            words("src/_Web/_adapters/_workforce"),
            ["src", "web", "adapters", "workforce"]
        );
    }

    #[test]
    fn a_ticket_key_gives_the_identifier_and_its_parts() {
        assert_eq!(
            tokens("PRINTER-2256", TokenKind::Identifier),
            ["printer2256"]
        );
        assert_eq!(words("PRINTER-2256"), ["printer", "2256"]);
    }

    #[test]
    fn a_version_prefix_stays_with_its_digit() {
        assert_eq!(words("v3Count"), ["v3count", "v3", "count"]);
        assert!(tokens("v3Count", TokenKind::Identifier).is_empty());
    }

    #[test]
    fn the_forms_of_a_russian_word_have_the_same_stem() {
        let analyzer = Analyzer::new();
        let stem = analyzer.stem("фильтр");
        assert_eq!(stem, "фильтр");
        assert_eq!(analyzer.stem("фильтры"), stem);
        assert_eq!(analyzer.stem("фильтров"), stem);

        // The English stemmer removes the endings, and each other script gives the word.
        assert_eq!(analyzer.stem("running"), "run");
        assert_eq!(analyzer.stem("runs"), analyzer.stem("run"));
        assert_eq!(analyzer.stem("αβγ"), "αβγ");
        assert_eq!(analyzer.stem("日本語"), "日本語");
    }

    #[test]
    fn yo_becomes_e_before_stemming_and_in_the_words() {
        let analyzer = Analyzer::new();
        assert_eq!(words("Ёлка"), words("елка"));
        assert_eq!(words("Ёлка"), ["елка"]);
        assert_eq!(analyzer.stem("Ёлка"), analyzer.stem("елка"));
        assert_eq!(analyzer.stem("ёлка"), analyzer.stem("елка"));
        assert_eq!(analyzer.stem("Hello"), analyzer.stem("hello"));
    }

    #[test]
    fn index_text_gives_the_three_columns_in_order() {
        let analyzer = Analyzer::new();
        let text = "Workforce filters running, see `PRINTER-2256` and v3Count.";
        let indexed = analyzer.index_text(text);
        assert_eq!(
            indexed.surface,
            "workforce filters running see printer 2256 and v3count v3 count"
        );
        let stems: Vec<String> = indexed
            .surface
            .split(' ')
            .map(|word| analyzer.stem(word))
            .collect();
        assert_eq!(indexed.stems, stems.join(" "));
        assert_eq!(indexed.identifiers, "printer2256 printer 2256");
        // The stems column has the stems: the count of the stems is the count of the words,
        // and at least one stem differs from its word.
        assert_eq!(
            indexed.stems.split(' ').count(),
            indexed.surface.split(' ').count()
        );
        assert!(indexed.stems.split(' ').any(|stem| stem == "run"));
        assert!(!indexed.stems.contains("running"));

        // The columns have letters, digits and spaces only.
        for column in [&indexed.surface, &indexed.stems, &indexed.identifiers] {
            assert!(
                column.chars().all(|c| c.is_alphanumeric() || c == ' '),
                "{column}"
            );
        }
    }

    #[test]
    fn index_text_of_a_text_with_no_token_is_empty() {
        let indexed = Analyzer::new().index_text("... --- ***");
        assert_eq!(
            indexed,
            IndexedText {
                surface: String::new(),
                stems: String::new(),
                identifiers: String::new(),
            }
        );
    }

    #[test]
    fn indexed_text_keeps_its_json_form() {
        let indexed = IndexedText {
            surface: "a b".to_string(),
            stems: "a b".to_string(),
            identifiers: "ab a b".to_string(),
        };
        let json = serde_json::to_value(&indexed).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "surface": "a b", "stems": "a b", "identifiers": "ab a b" })
        );
        let back: IndexedText = serde_json::from_value(json).unwrap();
        assert_eq!(back, indexed);
    }

    #[test]
    fn identifier_parts_gives_the_words_of_the_identifier() {
        let analyzer = Analyzer::new();
        assert_eq!(
            analyzer.identifier_parts("src/_Web/_adapters/_workforce"),
            ["src", "web", "adapters", "workforce"]
        );
        assert_eq!(
            analyzer.identifier_parts("PRINTER-2256"),
            ["printer", "2256"]
        );
        assert_eq!(
            analyzer.identifier_parts("workforceFilterStore"),
            ["workforce", "filter", "store"]
        );
        assert!(analyzer.identifier_parts("").is_empty());
        assert_eq!(analyzer.identifier_parts("Ёлка"), ["елка"]);
    }

    #[test]
    fn a_mention_is_a_code_span_or_a_link() {
        let markdown = "The ticket `PRINTER-2256` is in `src/app.rs`, see the note `has space` \
                        and [the pull request 12](https://github.com/org/repo/pull/12).";
        assert_eq!(
            Analyzer::mentions(markdown),
            [
                "PRINTER-2256",
                "src/app.rs",
                "https://github.com/org/repo/pull/12",
            ]
        );
    }

    #[test]
    fn the_analyzer_has_the_default_clone_and_debug() {
        let analyzer = Analyzer::default();
        assert_eq!(analyzer.clone().stem("running"), "run");
        assert_eq!(format!("{analyzer:?}"), "Analyzer");
    }
}
