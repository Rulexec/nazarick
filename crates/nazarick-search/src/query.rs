//! The parser of a query, and the resolver of the typos of its words (FR-32).
//!
//! [`parse_query`] divides a query into terms: the words, the identifiers with joiners and
//! the phrases. [`resolve_typos`] gives the forms of each tier of the search for each term,
//! and it replaces a word that has no exact match and no stem match by the nearest word of
//! the vocabulary.

use rusqlite::Connection;

use nazarick_core::error::Result;
use nazarick_store::error_map::SqlResultExt;
use nazarick_text::{Analyzer, JOINERS, Token, TokenKind, damerau_levenshtein};

/// `true` when the character is a joiner.
fn is_joiner(c: char) -> bool {
    JOINERS.contains(&c)
}

/// A term of the query before the resolution of the typos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RawTerm {
    /// A word: its surface form (lowercase, `е` for `ё`) and its stem.
    Word { surface: String, stem: String },
    /// A run with a joiner. `text` is the term as the query has it, in lowercase, with
    /// its joiners. `glued` is the run without its joiners. `parts` are its parts.
    Identifier {
        text: String,
        glued: String,
        parts: Vec<String>,
    },
    /// The text between two `"`: the surface forms of its words.
    Phrase(Vec<String>),
}

/// The kind of a term of the query.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TermKind {
    Word,
    Identifier,
    Phrase,
}

/// A term of the query after the resolution of the typos: the forms of each tier of the
/// search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Term {
    /// The term as the query has it: the word, the identifier with its joiners, or the
    /// phrase with one space between its words.
    pub text: String,
    /// The kind of the term.
    pub kind: TermKind,
    /// The words of the exact tier: one word, or the words of the phrase. Empty for an
    /// identifier.
    pub exact_words: Vec<String>,
    /// The stem for the stem tier: the stem of the word that the exact tier uses. `None`
    /// for an identifier and for a phrase.
    pub stem: Option<String>,
    /// The forms of the identifier tier: the glued form, then each part. Empty for the
    /// other kinds.
    pub identifier_forms: Vec<String>,
    /// The word of the vocabulary that replaced the word of the query, when the resolver
    /// of the typos made a substitution.
    pub typo: Option<String>,
}

impl Term {
    /// The text for the substring tier: `Some` for a word and for an identifier with 3
    /// characters or more. `None` for a phrase and for a shorter text. The joiners are not
    /// characters of an identifier: `a/b` is an identifier of 2 characters.
    pub fn substring_form(&self) -> Option<&str> {
        if self.kind == TermKind::Phrase {
            return None;
        }
        let characters = match self.kind {
            TermKind::Identifier => self.text.chars().filter(|c| !is_joiner(*c)).count(),
            _ => self.text.chars().count(),
        };
        (characters >= 3).then_some(&self.text)
    }
}

/// Divides the query `query` into terms, in the order of the query.
pub fn parse_query(analyzer: &Analyzer, query: &str) -> Vec<RawTerm> {
    let mut terms = Vec::new();
    // The text that the loop did not read yet.
    let mut rest = query;
    while let Some(open) = rest.find('"') {
        let (before, after) = rest.split_at(open);
        // `after` starts with the opening `"`.
        let Some(len) = after[1..].find('"') else {
            // A `"` with no `"` after it is an ordinary character.
            break;
        };
        push_words(analyzer, before, &mut terms);
        let words = phrase_words(analyzer, &after[1..1 + len]);
        if !words.is_empty() {
            terms.push(RawTerm::Phrase(words));
        }
        rest = &after[len + 2..];
    }
    push_words(analyzer, rest, &mut terms);
    terms
}

/// The surface words of the text of a phrase, in order.
fn phrase_words(analyzer: &Analyzer, text: &str) -> Vec<String> {
    analyzer
        .index_text(text)
        .surface
        .split(' ')
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect()
}

/// Adds one term for each word and for each identifier of `text` to `terms`.
fn push_words(analyzer: &Analyzer, text: &str, terms: &mut Vec<RawTerm>) {
    // The end of the last identifier. The tokens of its parts come after it, and they are
    // not terms.
    let mut identifier_end = 0;
    for token in analyzer.tokens(text) {
        match token.kind {
            TokenKind::Identifier => {
                identifier_end = token.end;
                terms.push(identifier_term(analyzer, text, &token));
            }
            // A word is a part of the last identifier when its start is inside the byte
            // range of the identifier.
            TokenKind::Word if token.start >= identifier_end => {
                let stem = analyzer.stem(&token.text);
                terms.push(RawTerm::Word {
                    surface: token.text,
                    stem,
                });
            }
            TokenKind::Word => {}
        }
    }
}

/// The term of an identifier. Its text starts at the first joiner before the run, and it
/// ends after the last joiner that follows the run.
fn identifier_term(analyzer: &Analyzer, text: &str, token: &Token) -> RawTerm {
    let run = &text[token.start..token.end];
    let before = &text[..token.start];
    let after = &text[token.end..];
    // The joiners before the run are at the end of `before`. The joiners after the run are
    // at the start of `after`.
    let start = before.trim_end_matches(is_joiner).len();
    let end = token.end + (after.len() - after.trim_start_matches(is_joiner).len());
    RawTerm::Identifier {
        text: text[start..end].to_lowercase(),
        glued: token.text.clone(),
        parts: analyzer.identifier_parts(run),
    }
}

/// Applies FR-32 to each word of `terms`. The result has one `Term` for each `RawTerm`,
/// in the same order.
pub fn resolve_typos(
    analyzer: &Analyzer,
    conn: &Connection,
    terms: &[RawTerm],
) -> Result<Vec<Term>> {
    terms
        .iter()
        .map(|term| resolve_term(analyzer, conn, term))
        .collect()
}

/// Makes the `Term` of one `RawTerm`.
fn resolve_term(analyzer: &Analyzer, conn: &Connection, raw: &RawTerm) -> Result<Term> {
    match raw {
        RawTerm::Word { surface, stem } => resolve_word(analyzer, conn, surface, stem),
        RawTerm::Identifier { text, glued, parts } => {
            let mut identifier_forms = vec![glued.clone()];
            identifier_forms.extend(parts.iter().cloned());
            Ok(Term {
                text: text.clone(),
                kind: TermKind::Identifier,
                exact_words: Vec::new(),
                stem: None,
                identifier_forms,
                typo: None,
            })
        }
        RawTerm::Phrase(words) => Ok(Term {
            text: words.join(" "),
            kind: TermKind::Phrase,
            exact_words: words.clone(),
            stem: None,
            identifier_forms: Vec::new(),
            typo: None,
        }),
    }
}

/// Makes the `Term` of a word, with the substitution of the typo when there is one.
fn resolve_word(analyzer: &Analyzer, conn: &Connection, surface: &str, stem: &str) -> Result<Term> {
    let typo = nearest_word(conn, surface, stem)?;
    // The exact tier uses the word of the vocabulary, and the stem tier uses its stem.
    let (word, stem) = match &typo {
        Some(word) => (word.clone(), analyzer.stem(word)),
        None => (surface.to_string(), stem.to_string()),
    };
    Ok(Term {
        text: surface.to_string(),
        kind: TermKind::Word,
        exact_words: vec![word],
        stem: Some(stem),
        identifier_forms: Vec::new(),
        typo,
    })
}

/// The word of the vocabulary that replaces `surface`. `None` when the word does not
/// change: `vocab` has the word, or `vocab_stems` has its stem, or the word has fewer than
/// 4 characters, or no word of the vocabulary is near enough.
fn nearest_word(conn: &Connection, surface: &str, stem: &str) -> Result<Option<String>> {
    if is_known(conn, "SELECT 1 FROM vocab WHERE term = ?1", surface)?
        || is_known(conn, "SELECT 1 FROM vocab_stems WHERE stem = ?1", stem)?
    {
        return Ok(None);
    }
    let len = surface.chars().count();
    // The maximum distance: 1 for 4 to 7 characters, 2 for 8 characters or more.
    let max = match len {
        4..=7 => 1,
        8.. => 2,
        _ => return Ok(None),
    };
    // The winner: its distance, its `df` and the word. The rows come in the alphabetical
    // order, thus the first candidate with the same distance and the same `df` stays.
    let mut winner: Option<(usize, i64, String)> = None;
    let mut statement = conn
        .prepare_cached(
            "SELECT term, df FROM vocab WHERE length(term) BETWEEN ?1 AND ?2 ORDER BY term",
        )
        .internal()?;
    let mut rows = statement
        .query([(len - max).max(1) as i64, (len + max) as i64])
        .internal()?;
    while let Some(row) = rows.next().internal()? {
        let term: String = row.get(0).internal()?;
        let df: i64 = row.get(1).internal()?;
        let Some(distance) = damerau_levenshtein(surface, &term, max) else {
            continue;
        };
        let better = winner.as_ref().is_none_or(|(best_distance, best_df, _)| {
            distance < *best_distance || (distance == *best_distance && df > *best_df)
        });
        if better {
            winner = Some((distance, df, term));
        }
    }
    Ok(winner.map(|(_, _, term)| term))
}

/// `true` when the statement gives a row for `value`.
fn is_known(conn: &Connection, sql: &str, value: &str) -> Result<bool> {
    let mut statement = conn.prepare_cached(sql).internal()?;
    let mut rows = statement.query([value]).internal()?;
    Ok(rows.next().internal()?.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A database in memory, with the schema and the vocabulary that the tests share.
    fn database() -> Connection {
        let conn = Connection::open_in_memory().expect("the database in memory opens");
        conn.execute_batch(nazarick_store::schema::V1)
            .expect("the schema applies");
        conn.execute_batch(
            "INSERT INTO vocab (term, df) VALUES
                 ('logscanner', 3), ('infra', 1), ('the', 9), ('store', 2);
             INSERT INTO vocab_stems (stem, df) VALUES ('фильтр', 2);",
        )
        .expect("the vocabulary loads");
        conn
    }

    /// Adds a word to the vocabulary.
    fn add_word(conn: &Connection, term: &str, df: i64) {
        conn.execute("INSERT INTO vocab (term, df) VALUES (?1, ?2)", (term, df))
            .expect("the word loads");
    }

    /// The one term of the query `query`, after the resolution of the typos.
    fn term(conn: &Connection, query: &str) -> Term {
        let terms = resolve_typos(
            &Analyzer::new(),
            conn,
            &parse_query(&Analyzer::new(), query),
        )
        .expect("the typos resolve");
        assert_eq!(terms.len(), 1, "the query `{query}` gives one term");
        terms.into_iter().next().expect("the term exists")
    }

    /// The surface forms of the words of the query, and an empty string for each other term.
    fn surfaces(terms: &[RawTerm]) -> Vec<&str> {
        terms
            .iter()
            .map(|term| match term {
                RawTerm::Word { surface, .. } => surface.as_str(),
                _ => "",
            })
            .collect()
    }

    #[test]
    fn a_word_gives_one_word_term() {
        let analyzer = Analyzer::new();
        let terms = parse_query(&analyzer, "logscanner");
        assert_eq!(
            terms,
            vec![RawTerm::Word {
                surface: "logscanner".to_string(),
                stem: analyzer.stem("logscanner"),
            }]
        );
    }

    #[test]
    fn a_phrase_gives_one_phrase_term() {
        let terms = parse_query(&Analyzer::new(), "\"load step\"");
        assert_eq!(
            terms,
            vec![RawTerm::Phrase(vec![
                "load".to_string(),
                "step".to_string()
            ])]
        );
    }

    #[test]
    fn an_identifier_with_joiners_gives_one_identifier_term() {
        let terms = parse_query(&Analyzer::new(), "src/printer/api.ts");
        assert_eq!(
            terms,
            vec![RawTerm::Identifier {
                text: "src/printer/api.ts".to_string(),
                glued: "srcprinterapits".to_string(),
                parts: vec![
                    "src".to_string(),
                    "printer".to_string(),
                    "api".to_string(),
                    "ts".to_string()
                ],
            }]
        );
    }

    #[test]
    fn a_camel_case_run_gives_word_terms_and_no_identifier() {
        let analyzer = Analyzer::new();
        let terms = parse_query(&analyzer, "workforceFilterStore");
        let expected: Vec<RawTerm> = ["workforcefilterstore", "workforce", "filter", "store"]
            .into_iter()
            .map(|surface| RawTerm::Word {
                surface: surface.to_string(),
                stem: analyzer.stem(surface),
            })
            .collect();
        assert_eq!(terms, expected);
    }

    #[test]
    fn yo_becomes_ye() {
        let analyzer = Analyzer::new();
        let terms = parse_query(&analyzer, "Ёлка");
        assert_eq!(
            terms,
            vec![RawTerm::Word {
                surface: "елка".to_string(),
                stem: analyzer.stem("елка"),
            }]
        );
    }

    #[test]
    fn the_terms_keep_the_order_of_the_query() {
        let terms = parse_query(&Analyzer::new(), "see \"load step\" src/print/ logscanner");
        assert_eq!(terms.len(), 4);
        assert!(matches!(
            &terms[0],
            RawTerm::Word { surface, .. } if surface == "see"
        ));
        assert_eq!(
            terms[1],
            RawTerm::Phrase(vec!["load".to_string(), "step".to_string()])
        );
        assert_eq!(
            terms[2],
            RawTerm::Identifier {
                text: "src/print/".to_string(),
                glued: "srcprint".to_string(),
                parts: vec!["src".to_string(), "print".to_string()],
            }
        );
        assert!(matches!(
            &terms[3],
            RawTerm::Word { surface, .. } if surface == "logscanner"
        ));
    }

    #[test]
    fn a_text_with_no_word_gives_no_term() {
        for query in ["... --- ***", "\"\"", "   "] {
            assert_eq!(
                parse_query(&Analyzer::new(), query),
                Vec::new(),
                "{query:?}"
            );
        }
    }

    #[test]
    fn a_quote_with_no_end_is_an_ordinary_character() {
        let terms = parse_query(&Analyzer::new(), "a \"b");
        assert_eq!(surfaces(&terms), ["a", "b"]);
        assert_eq!(parse_query(&Analyzer::new(), "\""), Vec::new());
    }

    #[test]
    fn a_term_that_occurs_two_times_stays_two_times() {
        let analyzer = Analyzer::new();
        let terms = parse_query(&analyzer, "the cache the");
        assert_eq!(surfaces(&terms), ["the", "cache", "the"]);
        assert_eq!(terms[0], terms[2]);
        assert_eq!(
            terms[1],
            RawTerm::Word {
                surface: "cache".to_string(),
                stem: analyzer.stem("cache"),
            }
        );
    }

    #[test]
    fn a_word_of_the_vocabulary_gets_no_substitution() {
        let conn = database();
        assert_eq!(
            term(&conn, "logscanner"),
            Term {
                text: "logscanner".to_string(),
                kind: TermKind::Word,
                exact_words: vec!["logscanner".to_string()],
                stem: Some(Analyzer::new().stem("logscanner")),
                identifier_forms: Vec::new(),
                typo: None,
            }
        );
    }

    #[test]
    fn a_word_with_a_stem_in_the_stems_gets_no_substitution() {
        let conn = database();
        // The word is near this word of the vocabulary, and the stem match comes first.
        add_word(&conn, "фильтд", 1);
        let term = term(&conn, "фильтр");
        assert_eq!(term.typo, None);
        assert_eq!(term.exact_words, ["фильтр"]);
    }

    #[test]
    fn a_word_of_8_characters_or_more_gets_a_substitution_at_distance_2() {
        let conn = database();
        let term = term(&conn, "logscanr");
        assert_eq!(term.typo.as_deref(), Some("logscanner"));
        assert_eq!(term.exact_words, ["logscanner"]);
        assert_eq!(term.stem, Some(Analyzer::new().stem("logscanner")));
    }

    #[test]
    fn a_word_of_3_characters_gets_no_substitution() {
        let conn = database();
        add_word(&conn, "day", 1);
        let term = term(&conn, "dat");
        assert_eq!(term.typo, None);
        assert_eq!(term.exact_words, ["dat"]);
    }

    #[test]
    fn a_word_of_4_to_7_characters_gets_a_substitution_at_distance_1_only() {
        let conn = database();
        add_word(&conn, "draft", 1);
        assert_eq!(term(&conn, "drfat").typo.as_deref(), Some("draft"));
        // The distance from `logscan` to `logscanner` is 2.
        let term = term(&conn, "logscan");
        assert_eq!(term.typo, None);
        assert_eq!(term.exact_words, ["logscan"]);
    }

    #[test]
    fn the_highest_df_wins_among_the_candidates_at_the_same_distance() {
        let conn = database();
        add_word(&conn, "cars", 5);
        add_word(&conn, "care", 9);
        assert_eq!(term(&conn, "cares").typo.as_deref(), Some("care"));
    }

    #[test]
    fn the_smallest_distance_wins_over_the_highest_df() {
        let conn = database();
        add_word(&conn, "logscanr", 1);
        conn.execute("UPDATE vocab SET df = 100 WHERE term = 'logscanner'", [])
            .expect("the frequency changes");
        assert_eq!(term(&conn, "logscanrr").typo.as_deref(), Some("logscanr"));
    }

    #[test]
    fn the_first_in_the_alphabetical_order_wins_at_the_same_distance_and_df() {
        let conn = database();
        add_word(&conn, "abcd", 1);
        add_word(&conn, "abce", 1);
        assert_eq!(term(&conn, "abcf").typo.as_deref(), Some("abcd"));
    }

    #[test]
    fn a_word_with_no_candidate_does_not_change() {
        let conn = database();
        let term = term(&conn, "zzzzz");
        assert_eq!(term.typo, None);
        assert_eq!(term.exact_words, ["zzzzz"]);
        assert_eq!(term.stem, Some(Analyzer::new().stem("zzzzz")));
    }

    #[test]
    fn a_phrase_and_an_identifier_get_no_substitution() {
        let conn = database();
        let raw = vec![
            RawTerm::Phrase(vec!["logscanr".to_string(), "x".to_string()]),
            RawTerm::Identifier {
                text: "src/printer/api.ts".to_string(),
                glued: "srcprinterapits".to_string(),
                parts: vec![
                    "src".to_string(),
                    "printer".to_string(),
                    "api".to_string(),
                    "ts".to_string(),
                ],
            },
        ];
        let terms = resolve_typos(&Analyzer::new(), &conn, &raw).expect("the typos resolve");
        assert_eq!(
            terms,
            vec![
                Term {
                    text: "logscanr x".to_string(),
                    kind: TermKind::Phrase,
                    exact_words: vec!["logscanr".to_string(), "x".to_string()],
                    stem: None,
                    identifier_forms: Vec::new(),
                    typo: None,
                },
                Term {
                    text: "src/printer/api.ts".to_string(),
                    kind: TermKind::Identifier,
                    exact_words: Vec::new(),
                    stem: None,
                    identifier_forms: vec![
                        "srcprinterapits".to_string(),
                        "src".to_string(),
                        "printer".to_string(),
                        "api".to_string(),
                        "ts".to_string(),
                    ],
                    typo: None,
                },
            ]
        );
    }

    #[test]
    fn the_result_has_one_term_for_each_raw_term_in_the_order() {
        let conn = database();
        let analyzer = Analyzer::new();
        let raw = parse_query(&analyzer, "see \"load step\" src/print/ logscanr");
        let terms = resolve_typos(&analyzer, &conn, &raw).expect("the typos resolve");
        assert_eq!(terms.len(), raw.len());
        let kinds: Vec<TermKind> = terms.iter().map(|term| term.kind).collect();
        assert_eq!(
            kinds,
            [
                TermKind::Word,
                TermKind::Phrase,
                TermKind::Identifier,
                TermKind::Word
            ]
        );
        let texts: Vec<&str> = terms.iter().map(|term| term.text.as_str()).collect();
        assert_eq!(texts, ["see", "load step", "src/print/", "logscanr"]);
        assert_eq!(terms[3].typo.as_deref(), Some("logscanner"));
        let none = resolve_typos(&analyzer, &conn, &[]).expect("the typos resolve");
        assert_eq!(none, Vec::new());
    }

    #[test]
    fn the_substring_form_needs_three_characters_and_no_phrase() {
        let conn = database();
        assert_eq!(
            term(&conn, "logscanner").substring_form(),
            Some("logscanner")
        );
        assert_eq!(
            term(&conn, "src/print/").substring_form(),
            Some("src/print/")
        );
        assert_eq!(term(&conn, "go").substring_form(), None);
        // The joiners are not characters of an identifier: `a/b` has 2, and `ab/c` has 3.
        assert_eq!(term(&conn, "a/b").substring_form(), None);
        assert_eq!(term(&conn, "ab/c").substring_form(), Some("ab/c"));
        assert_eq!(term(&conn, "\"load step\"").substring_form(), None);
        // A phrase keeps its kind, even when it has one word.
        assert_eq!(term(&conn, "\"logscanner\"").substring_form(), None);
    }
}
