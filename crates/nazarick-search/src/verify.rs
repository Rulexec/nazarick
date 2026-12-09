//! The verification of the candidate blocks against the text of their index rows (step 6
//! of the execution of the search).
//!
//! A candidate query can return a block that does not agree with the term. [`verify_term`]
//! reads the index row and gives the best tier in the best column, or `None`.

use std::collections::HashMap;

use nazarick_core::error::Result;
use nazarick_store::error_map::SqlResultExt;
use rusqlite::Connection;
use serde_json::to_string;

use crate::candidates::Column;
use crate::query::{Term, TermKind};
use crate::types::How;

/// The index row of a block.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IndexRow {
    /// The words of the title of the item. Only the first block of an item has them.
    pub title: String,
    /// The words of `when_to_read`.
    pub meta_high: String,
    /// The words of the other meta fields.
    pub meta_low: String,
    /// The words of the Markdown of the block.
    pub body: String,
    /// The stems of the words of `body`.
    pub stems: String,
    /// The identifiers of the block: the glued forms and their parts.
    pub identifiers: String,
    /// `fts_trigram`: title, meta_high, meta_low, body, in lowercase.
    pub raw: [String; 4],
}

impl IndexRow {
    /// The text columns in the order `title`, `meta_high`, `meta_low`, `body`.
    fn text_columns(&self) -> [&str; 4] {
        [&self.title, &self.meta_high, &self.meta_low, &self.body]
    }

    /// The column of the index with the position `index` of the 4 text columns.
    fn column(index: usize) -> Column {
        [
            Column::Title,
            Column::MetaHigh,
            Column::MetaLow,
            Column::Body,
        ][index]
    }
}

/// A match of one term in one block, verified against the text of the index row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verified {
    /// The best tier that agrees.
    pub how: How,
    /// The best column of that tier.
    pub column: Column,
}

/// `true` when `text` has `word` between two spaces. The index separates the words by one
/// space: a space at the start and at the end of `text` makes the first and the last word
/// equal to the others.
fn has_word(text: &str, word: &str) -> bool {
    !word.is_empty() && format!(" {text} ").contains(&format!(" {word} "))
}

/// The `how` of the exact tier or of the stem tier: `Typo(word)` when the term has a
/// substitution, else `how`.
fn exact_or_typo(term: &Term, how: How) -> How {
    match &term.typo {
        Some(word) => How::Typo(word.clone()),
        None => how,
    }
}

/// Reads the index rows of `rowids` (one query per table, with `json_each`). The result is
/// in the order of `rowids`. A rowid without an index row gives a row with empty columns.
pub fn read_index_rows(conn: &Connection, rowids: &[i64]) -> Result<Vec<IndexRow>> {
    let json = to_string(rowids).map_err(|error| {
        nazarick_core::error::Error::internal(format!("the rowids of the index: {error}"))
    })?;

    let mut statement = conn
        .prepare(
            "SELECT f.rowid, f.title, f.meta_high, f.meta_low, f.body, f.stems, f.identifiers \
             FROM fts_words f JOIN json_each(?1) j ON j.value = f.rowid",
        )
        .internal()?;
    let rows = statement
        .query_map([&json], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                IndexRow {
                    title: row.get(1)?,
                    meta_high: row.get(2)?,
                    meta_low: row.get(3)?,
                    body: row.get(4)?,
                    stems: row.get(5)?,
                    identifiers: row.get(6)?,
                    raw: Default::default(),
                },
            ))
        })
        .internal()?;
    let mut by_rowid: HashMap<i64, IndexRow> = HashMap::new();
    for row in rows {
        let (rowid, index_row) = row.internal()?;
        by_rowid.insert(rowid, index_row);
    }

    let mut statement = conn
        .prepare(
            "SELECT f.rowid, f.title, f.meta_high, f.meta_low, f.body \
             FROM fts_trigram f JOIN json_each(?1) j ON j.value = f.rowid",
        )
        .internal()?;
    let raws = statement
        .query_map([&json], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                [
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ],
            ))
        })
        .internal()?;
    let mut raw_by_rowid: HashMap<i64, [String; 4]> = HashMap::new();
    for raw in raws {
        let (rowid, raw) = raw.internal()?;
        raw_by_rowid.insert(rowid, raw);
    }

    Ok(rowids
        .iter()
        .map(|rowid| {
            let mut row = by_rowid.remove(rowid).unwrap_or_default();
            row.raw = raw_by_rowid.remove(rowid).unwrap_or_default();
            row
        })
        .collect())
}

/// Verifies that `term` matches the block of `row`. The result is the best tier in the best
/// column, or `None` when no tier agrees.
pub fn verify_term(term: &Term, row: &IndexRow) -> Option<Verified> {
    // 1. The exact tier: a word and a phrase.
    if term.kind != TermKind::Identifier && !term.exact_words.is_empty() {
        let words = format!(" {} ", term.exact_words.join(" "));
        for (index, text) in row.text_columns().into_iter().enumerate() {
            if format!(" {text} ").contains(&words) {
                return Some(Verified {
                    how: exact_or_typo(term, How::Exact),
                    column: IndexRow::column(index),
                });
            }
        }
    }

    // 2. The identifier tier.
    if term.kind == TermKind::Identifier {
        let text = format!(" {} ", row.identifiers);
        for form in &term.identifier_forms {
            if text.contains(&format!(" {form} ")) {
                return Some(Verified {
                    how: How::Identifier,
                    column: Column::Identifiers,
                });
            }
        }
    }

    // 3. The stem tier.
    if let Some(stem) = &term.stem
        && has_word(&row.stems, stem)
    {
        return Some(Verified {
            how: exact_or_typo(term, How::Stem),
            column: Column::Stems,
        });
    }

    // 4. The substring tier.
    if let Some(text) = term.substring_form() {
        let text = text.to_lowercase();
        for (index, raw) in row.raw.iter().enumerate() {
            if raw.contains(&text) {
                return Some(Verified {
                    how: How::Substring,
                    column: IndexRow::column(index),
                });
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An `IndexRow` with the given columns, and the raw text equal to the text columns.
    fn row(
        title: &str,
        meta_high: &str,
        meta_low: &str,
        body: &str,
        stems: &str,
        identifiers: &str,
    ) -> IndexRow {
        let text = [title, meta_high, meta_low, body];
        IndexRow {
            title: title.to_string(),
            meta_high: meta_high.to_string(),
            meta_low: meta_low.to_string(),
            body: body.to_string(),
            stems: stems.to_string(),
            identifiers: identifiers.to_string(),
            raw: text.map(|text| text.to_lowercase()),
        }
    }

    fn term(
        kind: TermKind,
        text: &str,
        exact_words: &[&str],
        stem: Option<&str>,
        forms: &[&str],
    ) -> Term {
        Term {
            text: text.to_string(),
            kind,
            exact_words: exact_words.iter().map(|word| word.to_string()).collect(),
            stem: stem.map(str::to_string),
            identifier_forms: forms.iter().map(|form| form.to_string()).collect(),
            typo: None,
        }
    }

    fn word(text: &str, stem: &str) -> Term {
        term(TermKind::Word, text, &[text], Some(stem), &[])
    }

    #[test]
    fn each_tier_gives_its_how() {
        let exact = row(
            "",
            "",
            "",
            "open the logscanner here",
            "use the logscann here",
            "",
        );
        assert_eq!(
            verify_term(&word("logscanner", "logscann"), &exact),
            Some(Verified {
                how: How::Exact,
                column: Column::Body
            })
        );

        let stem_only = row("", "", "", "logscanners here", "logscanner here", "");
        assert_eq!(
            verify_term(&word("logscanner", "logscanner"), &stem_only),
            Some(Verified {
                how: How::Stem,
                column: Column::Stems
            })
        );

        let identifier = row(
            "",
            "",
            "",
            "see src lib rs",
            "see src lib rs",
            "src/lib src lib",
        );
        let identifier_term = term(
            TermKind::Identifier,
            "src/lib",
            &[],
            None,
            &["src/lib", "src", "lib"],
        );
        assert_eq!(
            verify_term(&identifier_term, &identifier),
            Some(Verified {
                how: How::Identifier,
                column: Column::Identifiers
            })
        );

        let substring = row(
            "",
            "",
            "",
            "see the logscanner here",
            "see the logscann here",
            "",
        );
        let short = word("logsc", "logsc");
        assert_eq!(
            verify_term(&short, &substring),
            Some(Verified {
                how: How::Substring,
                column: Column::Body
            })
        );
    }

    #[test]
    fn the_first_column_gives_the_result() {
        let index_row = row(
            "logscanner guide",
            "",
            "",
            "the logscanner is here",
            "logscann",
            "",
        );
        assert_eq!(
            verify_term(&word("logscanner", "other"), &index_row),
            Some(Verified {
                how: How::Exact,
                column: Column::Title
            })
        );
        let row = row(
            "",
            "",
            "about logscanner",
            "the logscanner is here",
            "logscann",
            "",
        );
        assert_eq!(
            verify_term(&word("logscanner", "other"), &row).map(|verified| verified.column),
            Some(Column::MetaLow)
        );
    }

    #[test]
    fn a_word_with_a_typo_gives_typo() {
        let row = row("", "", "", "the logscanner is here", "logscann", "");
        let mut typo = word("logscanr", "logscanr");
        typo.typo = Some("logscanner".to_string());
        typo.exact_words = vec!["logscanner".to_string()];
        typo.stem = Some("logscann".to_string());
        assert_eq!(
            verify_term(&typo, &row),
            Some(Verified {
                how: How::Typo("logscanner".to_string()),
                column: Column::Body
            })
        );

        let stem_row = super::tests::row("", "", "", "logscanners", "logscann", "");
        assert_eq!(
            verify_term(&typo, &stem_row),
            Some(Verified {
                how: How::Typo("logscanner".to_string()),
                column: Column::Stems
            })
        );
    }

    #[test]
    fn a_term_that_does_not_match_gives_none() {
        let row = row("a guide", "", "", "the widget is here", "widget", "");
        assert_eq!(verify_term(&word("logscanner", "logscann"), &row), None);
    }

    #[test]
    fn the_substring_tier_reads_the_raw_text() {
        // The index row has the lowercase raw text. The term is a short part of a word.
        let row = row("", "", "", "logscanner", "logscann", "");
        let short = word("logsc", "logsc");
        assert_eq!(
            verify_term(&short, &row),
            Some(Verified {
                how: How::Substring,
                column: Column::Body
            })
        );

        let phrase = term(
            TermKind::Phrase,
            "logsc here",
            &["logsc", "here"],
            None,
            &[],
        );
        assert_eq!(verify_term(&phrase, &row), None);
    }

    #[test]
    fn a_word_inside_a_word_is_not_exact() {
        let row = row("", "", "", "logscanners here", "logscanner here", "");
        assert_eq!(
            verify_term(&word("logscanner", "other"), &row),
            Some(Verified {
                how: How::Substring,
                column: Column::Body
            })
        );
    }

    #[test]
    fn a_phrase_needs_its_words_in_a_row() {
        let in_order = row("", "", "", "the log scanner is here", "", "");
        let phrase = term(
            TermKind::Phrase,
            "log scanner",
            &["log", "scanner"],
            None,
            &[],
        );
        assert_eq!(
            verify_term(&phrase, &in_order),
            Some(Verified {
                how: How::Exact,
                column: Column::Body
            })
        );
        let apart = row("", "", "", "the scanner of log is here", "", "");
        assert_eq!(verify_term(&phrase, &apart), None);
    }

    #[test]
    fn read_index_rows_follows_the_order_of_the_rowids() {
        let conn = crate::candidates::tests::open_db();
        let first = crate::candidates::tests::insert_block(
            &conn,
            crate::candidates::tests::insert_item(
                &conn,
                "task",
                &crate::candidates::tests::status("task", 0),
                None,
            ),
            0,
            "Logscanner Guide",
            "open the logscanner",
            "open the logscann",
            "",
        );
        let second = crate::candidates::tests::insert_block(
            &conn,
            crate::candidates::tests::insert_item(
                &conn,
                "task",
                &crate::candidates::tests::status("task", 0),
                None,
            ),
            0,
            "Other",
            "a widget",
            "a widget",
            "",
        );
        let rows = read_index_rows(&conn, &[second, first, 9999]).unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].title, "Other");
        assert_eq!(rows[0].raw[0], "other");
        assert_eq!(rows[1].raw[0], "logscanner guide");
        assert_eq!(rows[1].body, "open the logscanner");
        assert_eq!(rows[2], IndexRow::default());
    }
}
