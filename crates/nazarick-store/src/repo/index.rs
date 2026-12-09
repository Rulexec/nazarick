//! The maintenance of the full-text index (decision 6 of the grand plan).
//!
//! The store builds the index when it writes a block ([`crate::repo::blocks`]). An index row
//! belongs to one block: [`index_block`] puts the two rows of a block in `fts_words` and in
//! `fts_trigram`, and [`unindex_block`] takes them out. The rowid of the block is the rowid of
//! its two index rows. The column `block_id` is for the output only.
//!
//! - `fts_words` has the text after the tokenization, in the columns `title`, `meta_high`,
//!   `meta_low`, `body`, `stems` and `identifiers`. The index row of the first block of an
//!   item (position 0) has the title and the meta fields of the item. Each other block has
//!   these three columns empty.
//! - `fts_trigram` has the raw text in lowercase, in the columns `title`, `meta_high`,
//!   `meta_low` and `body`.
//! - `vocab` has one row for each surface word of the four text columns, and `vocab_stems`
//!   one row for each stem of the column `stems`. `df` is the number of index rows that have
//!   the word.
//! - `block_mentions` has one row for each mention of the Markdown of a block, and
//!   `item_mentions` one row for each value of `code_paths`.
//!
//! The SQL of the search queries is in `nazarick-search` (phase 4).

use std::collections::BTreeSet;

use nazarick_core::error::{Error, Result};
use nazarick_core::model::{BlockId, Item, ItemId};
use nazarick_text::Analyzer;
use rusqlite::{Connection, Transaction, params};
use serde_json::{Map, Value};

use crate::error_map::{SqlResultExt, optional};

/// The meta field of the column `meta_high`.
const WHEN_TO_READ: &str = "when_to_read";

/// The meta fields of the column `meta_low`.
const META_LOW_FIELDS: [&str; 3] = ["description", "trigger", "summary"];

/// The field of the item mentions: a list of paths.
const CODE_PATHS: &str = "code_paths";

/// The columns of the two index rows of a block.
///
/// The first six columns are the text after the tokenization of [`Analyzer::index_text`]:
/// letters, digits and one space between the words. The four columns with the prefix `raw_`
/// are the raw text in lowercase.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IndexedColumns {
    /// The words of the title of the item. Only the first block of an item has them.
    pub title: String,
    /// The words of `when_to_read`. Only the first block of an item has them.
    pub meta_high: String,
    /// The words of `description`, `trigger`, `summary`, the slug and the tags. Only the
    /// first block of an item has them.
    pub meta_low: String,
    /// The surface words of the Markdown of the block.
    pub body: String,
    /// The stems of the words of `body`, in the same order.
    pub stems: String,
    /// For each identifier of the Markdown: its text, then its parts.
    pub identifiers: String,
    /// The title of the item, in lowercase.
    pub raw_title: String,
    /// The text of `when_to_read`, in lowercase.
    pub raw_meta_high: String,
    /// The text of `description`, `trigger`, `summary`, the slug words and the tags, in
    /// lowercase.
    pub raw_meta_low: String,
    /// The Markdown of the block, in lowercase.
    pub raw_body: String,
}

/// Computes the index columns of the block with the Markdown `markdown` at the position
/// `position` of the page of the item `item` with the tags `tags`.
///
/// The block at position 0 is the first block of the item: its columns have the title and
/// the meta fields. Each other block has these columns empty.
pub fn columns(item: &Item, tags: &[String], position: i64, markdown: &str) -> IndexedColumns {
    let analyzer = Analyzer::new();
    let text = analyzer.index_text(markdown);
    let mut columns = IndexedColumns {
        body: text.surface,
        stems: text.stems,
        identifiers: text.identifiers,
        raw_body: markdown.to_lowercase(),
        ..IndexedColumns::default()
    };
    if position == 0 {
        let head = Head::of(&analyzer, item, tags);
        columns.title = head.title;
        columns.meta_high = head.meta_high;
        columns.meta_low = head.meta_low;
        columns.raw_title = head.raw_title;
        columns.raw_meta_high = head.raw_meta_high;
        columns.raw_meta_low = head.raw_meta_low;
    }
    columns
}

/// Puts the two index rows of the block with the rowid `rowid` and increases the counts of
/// the vocabulary.
///
/// The block is in the table `blocks`: the function reads its id for the column `block_id`.
/// A block has one index row: the function gives an error when the block has one already.
pub fn index_block(tx: &Transaction<'_>, rowid: i64, columns: &IndexedColumns) -> Result<()> {
    let block_id = block_at(tx, rowid)?.0;
    insert_rows(tx, rowid, &block_id, columns)?;
    increase(tx, Vocabulary::Words, word_set(columns.columns()))?;
    increase(tx, Vocabulary::Stems, terms(&columns.stems))
}

/// Takes the two index rows of the block with the rowid `rowid` out, with the rows of its
/// mentions in `block_mentions`.
///
/// Before the function deletes the row of `fts_words`, it reads the columns and decreases
/// `vocab.df` of each word and `vocab_stems.df` of each stem. It removes a row with `df` 0.
/// A block without an index row gives no error.
pub fn unindex_block(tx: &Transaction<'_>, rowid: i64) -> Result<()> {
    if let Some(row) = words_row(tx, rowid)? {
        decrease(tx, Vocabulary::Words, row.words())?;
        decrease(tx, Vocabulary::Stems, terms(&row.stems))?;
    }
    delete_rows(tx, rowid)?;
    tx.execute(
        "DELETE FROM block_mentions WHERE block_id = (SELECT id FROM blocks WHERE rowid = ?1)",
        params![rowid],
    )
    .internal()?;
    Ok(())
}

/// Sets the title and the meta columns of the index row of the first block of the item
/// `item`, from the item and its tags `tags`, after a change of the title, the slug, a meta
/// field or the tags.
///
/// The columns `body`, `stems` and `identifiers` do not change, and the counts of
/// `vocab_stems` do not change. The function gives an error when the block is not in the
/// table `blocks`, and it does nothing when the block has no index row.
pub fn reindex_item(
    tx: &Transaction<'_>,
    item: &Item,
    tags: &[String],
    first_block_rowid: i64,
) -> Result<()> {
    replace_head(
        tx,
        first_block_rowid,
        Head::of(&Analyzer::new(), item, tags),
    )
}

/// Removes the title and the meta columns from the index row of the block with the rowid
/// `rowid`: the block is no longer the first block of its item.
///
/// The columns of the body do not change. The function gives an error when the block is not
/// in the table `blocks`, and it does nothing when the block has no index row.
pub fn clear_title_and_meta(tx: &Transaction<'_>, rowid: i64) -> Result<()> {
    replace_head(tx, rowid, Head::default())
}

/// Puts one row in `block_mentions` for each mention of the Markdown `markdown` of the
/// block `block_id`. [`unindex_block`] takes the rows out.
pub fn index_block_mentions(
    tx: &Transaction<'_>,
    block_id: &BlockId,
    markdown: &str,
) -> Result<()> {
    let mut insert = tx
        .prepare_cached("INSERT OR IGNORE INTO block_mentions (mention, block_id) VALUES (?1, ?2)")
        .internal()?;
    for mention in Analyzer::mentions(markdown) {
        insert.execute(params![mention, block_id.0]).internal()?;
    }
    Ok(())
}

/// Puts one row in `item_mentions` for each value of `mentions`. A value that is two times
/// in the list is one time in the database.
pub fn index_item_mentions(
    tx: &Transaction<'_>,
    item_id: ItemId,
    mentions: &[String],
) -> Result<()> {
    let mut insert = tx
        .prepare_cached("INSERT OR IGNORE INTO item_mentions (mention, item_id) VALUES (?1, ?2)")
        .internal()?;
    for mention in mentions {
        insert.execute(params![mention, item_id.0]).internal()?;
    }
    Ok(())
}

/// Takes the rows of the item `item_id` out of `item_mentions`.
pub fn unindex_item_mentions(tx: &Transaction<'_>, item_id: ItemId) -> Result<()> {
    tx.execute(
        "DELETE FROM item_mentions WHERE item_id = ?1",
        params![item_id.0],
    )
    .internal()?;
    Ok(())
}

/// One mention of one block of a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockMention {
    /// The id of the block.
    pub block_id: BlockId,
    /// The mention: the text of an inline code span, or the URL of a link.
    pub mention: String,
}

/// The mentions of the blocks of the item `item_id`: one [`BlockMention`] for each row of
/// `block_mentions` whose block is a block of the item. The mentions of a block come in the
/// order of the rows, and the blocks come in the order of their positions.
pub fn block_mentions_of_item(conn: &Connection, item_id: ItemId) -> Result<Vec<BlockMention>> {
    let mut stmt = conn
        .prepare_cached(
            "SELECT bm.block_id, bm.mention
             FROM block_mentions bm
             JOIN blocks b ON b.id = bm.block_id
             WHERE b.item_id = ?1
             ORDER BY b.position",
        )
        .internal()?;
    let rows = stmt
        .query_map(params![item_id.0], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .internal()?;
    let mut mentions = Vec::new();
    for row in rows {
        let (block_id, mention) = row.internal()?;
        mentions.push(BlockMention {
            block_id: BlockId(block_id),
            mention,
        });
    }
    Ok(mentions)
}

/// The values of the field `code_paths` of the fields `fields`: the mentions of an item. A
/// value that is not a text is not a mention.
pub fn code_paths(fields: &Map<String, Value>) -> Vec<String> {
    match fields.get(CODE_PATHS) {
        Some(Value::Array(values)) => values
            .iter()
            .filter_map(|value| value.as_str().map(str::to_string))
            .collect(),
        _ => Vec::new(),
    }
}

/// The title and the meta columns of the index row of the first block of an item.
///
/// [`Head::of`] makes the head of an item. The default head has each column empty: it is
/// the head of a block that is not the first block of its item.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Head {
    title: String,
    meta_high: String,
    meta_low: String,
    raw_title: String,
    raw_meta_high: String,
    raw_meta_low: String,
}

impl Head {
    /// The head of the item `item` with the tags `tags`.
    ///
    /// `meta_high` has `when_to_read`. `meta_low` has `description`, `trigger`, `summary`,
    /// the slug words and the tags.
    fn of(analyzer: &Analyzer, item: &Item, tags: &[String]) -> Head {
        let when_to_read = field_text(&item.fields, WHEN_TO_READ);
        let mut meta_low = Vec::new();
        let mut raw_meta_low = Vec::new();
        for name in META_LOW_FIELDS {
            let text = field_text(&item.fields, name);
            if !text.is_empty() {
                meta_low.push(words(analyzer, &text));
                raw_meta_low.push(text);
            }
        }
        let slug = analyzer.identifier_parts(&item.slug).join(" ");
        if !slug.is_empty() {
            meta_low.push(slug.clone());
            raw_meta_low.push(slug);
        }
        for tag in tags {
            let text = words(analyzer, tag);
            if !text.is_empty() {
                meta_low.push(text);
                raw_meta_low.push(tag.clone());
            }
        }
        Head {
            title: words(analyzer, &item.title),
            meta_high: words(analyzer, &when_to_read),
            meta_low: meta_low.join(" "),
            raw_title: item.title.to_lowercase(),
            raw_meta_high: when_to_read.to_lowercase(),
            raw_meta_low: raw_meta_low.join(" ").to_lowercase(),
        }
    }
}

/// An index row of `fts_words`, without the column `block_id`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct WordsRow {
    title: String,
    meta_high: String,
    meta_low: String,
    body: String,
    stems: String,
    identifiers: String,
}

impl WordsRow {
    fn read(row: &rusqlite::Row<'_>) -> rusqlite::Result<WordsRow> {
        Ok(WordsRow {
            title: row.get(0)?,
            meta_high: row.get(1)?,
            meta_low: row.get(2)?,
            body: row.get(3)?,
            stems: row.get(4)?,
            identifiers: row.get(5)?,
        })
    }

    /// The words of the columns `title`, `meta_high`, `meta_low` and `body`, each one time.
    fn words(&self) -> BTreeSet<&str> {
        word_set(self.columns())
    }
}

/// A table of the vocabulary.
#[derive(Debug, Clone, Copy)]
enum Vocabulary {
    Words,
    Stems,
}

impl Vocabulary {
    /// The name of the table.
    fn table(self) -> &'static str {
        match self {
            Vocabulary::Words => "vocab",
            Vocabulary::Stems => "vocab_stems",
        }
    }

    /// The name of the column of the term.
    fn column(self) -> &'static str {
        match self {
            Vocabulary::Words => "term",
            Vocabulary::Stems => "stem",
        }
    }
}

/// The surface words of the text `text`, in order, separated by one space.
fn words(analyzer: &Analyzer, text: &str) -> String {
    analyzer.index_text(text).surface
}

/// The text of the field `name` of the fields `fields`: the text of a string, or of a
/// number. The other values give an empty text.
fn field_text(fields: &Map<String, Value>, name: &str) -> String {
    match fields.get(name) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        _ => String::new(),
    }
}

/// The terms of a column of the index: the words that one space separates.
fn terms(column: &str) -> impl Iterator<Item = &str> {
    column.split(' ').filter(|term| !term.is_empty())
}

/// The words of the four columns of the vocabulary: `title`, `meta_high`, `meta_low` and
/// `body`.
trait HasWords {
    fn columns(&self) -> [&str; 4];
}

impl HasWords for IndexedColumns {
    fn columns(&self) -> [&str; 4] {
        [&self.title, &self.meta_high, &self.meta_low, &self.body]
    }
}

impl HasWords for WordsRow {
    fn columns(&self) -> [&str; 4] {
        [&self.title, &self.meta_high, &self.meta_low, &self.body]
    }
}

/// The words of the columns `columns`, each one time: an index row counts a word one time,
/// whatever the number of its occurrences.
fn word_set<'a>(columns: impl IntoIterator<Item = &'a str>) -> BTreeSet<&'a str> {
    let mut words = BTreeSet::new();
    for column in columns {
        words.extend(terms(column));
    }
    words
}

/// Increases `df` of each term of `terms` in the vocabulary `vocabulary`, or puts a row with
/// `df` 1 for a new term.
fn increase<'a>(
    tx: &Transaction<'_>,
    vocabulary: Vocabulary,
    terms: impl IntoIterator<Item = &'a str>,
) -> Result<()> {
    let sql = format!(
        "INSERT INTO {} ({}, df) VALUES (?1, 1) ON CONFLICT({}) DO UPDATE SET df = df + 1",
        vocabulary.table(),
        vocabulary.column(),
        vocabulary.column()
    );
    let mut insert = tx.prepare_cached(&sql).internal()?;
    for term in terms {
        insert.execute(params![term]).internal()?;
    }
    Ok(())
}

/// Decreases `df` of each term of `terms` in the vocabulary `vocabulary`, and removes a row
/// with `df` 0.
fn decrease<'a>(
    tx: &Transaction<'_>,
    vocabulary: Vocabulary,
    terms: impl IntoIterator<Item = &'a str>,
) -> Result<()> {
    let column = vocabulary.column();
    let mut update = tx
        .prepare_cached(&format!(
            "UPDATE {} SET df = df - 1 WHERE {column} = ?1",
            vocabulary.table()
        ))
        .internal()?;
    let mut remove = tx
        .prepare_cached(&format!(
            "DELETE FROM {} WHERE {column} = ?1 AND df <= 0",
            vocabulary.table()
        ))
        .internal()?;
    for term in terms {
        update.execute(params![term]).internal()?;
        remove.execute(params![term]).internal()?;
    }
    Ok(())
}

/// The index row of the block with the rowid `rowid` in `fts_words`, or `None`.
fn words_row(conn: &Connection, rowid: i64) -> Result<Option<WordsRow>> {
    optional(conn.query_row(
        "SELECT title, meta_high, meta_low, body, stems, identifiers
         FROM fts_words WHERE rowid = ?1",
        params![rowid],
        WordsRow::read,
    ))
}

/// The id and the Markdown of the block with the rowid `rowid`.
fn block_at(conn: &Connection, rowid: i64) -> Result<(String, String)> {
    optional(conn.query_row(
        "SELECT id, markdown FROM blocks WHERE rowid = ?1",
        params![rowid],
        |row| Ok((row.get(0)?, row.get(1)?)),
    ))?
    .ok_or_else(|| {
        Error::internal(format!(
            "The table `blocks` has no block with the rowid {rowid}"
        ))
    })
}

/// Puts the two index rows of the block `block_id` with the rowid `rowid`.
fn insert_rows(
    tx: &Transaction<'_>,
    rowid: i64,
    block_id: &str,
    columns: &IndexedColumns,
) -> Result<()> {
    tx.execute(
        "INSERT INTO fts_words (rowid, title, meta_high, meta_low, body, stems, identifiers, block_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            rowid,
            columns.title,
            columns.meta_high,
            columns.meta_low,
            columns.body,
            columns.stems,
            columns.identifiers,
            block_id,
        ],
    )
    .internal()?;
    tx.execute(
        "INSERT INTO fts_trigram (rowid, title, meta_high, meta_low, body, block_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            rowid,
            columns.raw_title,
            columns.raw_meta_high,
            columns.raw_meta_low,
            columns.raw_body,
            block_id,
        ],
    )
    .internal()?;
    Ok(())
}

/// Takes the two index rows of the block with the rowid `rowid` out.
fn delete_rows(tx: &Transaction<'_>, rowid: i64) -> Result<()> {
    tx.execute("DELETE FROM fts_words WHERE rowid = ?1", params![rowid])
        .internal()?;
    tx.execute("DELETE FROM fts_trigram WHERE rowid = ?1", params![rowid])
        .internal()?;
    Ok(())
}

/// Sets the title and the meta columns of the index row of the block with the rowid `rowid`
/// to `head`.
///
/// The columns of the body do not change. `vocab` counts only the words that come and the
/// words that leave; `vocab_stems` does not change.
fn replace_head(tx: &Transaction<'_>, rowid: i64, head: Head) -> Result<()> {
    let Some(old) = words_row(tx, rowid)? else {
        return Ok(());
    };
    let (block_id, markdown) = block_at(tx, rowid)?;
    // The body does not change. Thus only the words of the title and of the meta columns
    // leave and come in `vocab`.
    let WordsRow {
        title,
        meta_high,
        meta_low,
        body,
        stems,
        identifiers,
    } = old;
    let before = word_set([title.as_str(), meta_high.as_str(), meta_low.as_str()]);
    let after = word_set([
        head.title.as_str(),
        head.meta_high.as_str(),
        head.meta_low.as_str(),
    ]);
    let leaving: Vec<String> = before
        .difference(&after)
        .map(|word| (*word).to_string())
        .collect();
    let coming: Vec<String> = after
        .difference(&before)
        .map(|word| (*word).to_string())
        .collect();
    let fresh = IndexedColumns {
        title: head.title,
        meta_high: head.meta_high,
        meta_low: head.meta_low,
        body,
        stems,
        identifiers,
        raw_title: head.raw_title,
        raw_meta_high: head.raw_meta_high,
        raw_meta_low: head.raw_meta_low,
        raw_body: markdown.to_lowercase(),
    };
    delete_rows(tx, rowid)?;
    insert_rows(tx, rowid, &block_id, &fresh)?;
    decrease(tx, Vocabulary::Words, leaving.iter().map(String::as_str))?;
    increase(tx, Vocabulary::Words, coming.iter().map(String::as_str))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nazarick_core::model::{ItemId, Kind, Status};

    /// An item of the kind `memory` with the meta fields and the tags of a page.
    fn item() -> Item {
        Item {
            id: ItemId(7),
            kind: Kind::Memory,
            slug: "fix-login-Bug".to_string(),
            title: "Fix the Login Bug".to_string(),
            project: None,
            status: Status("Active".to_string()),
            tags: vec!["rust".to_string(), "SQLite".to_string()],
            fields: serde_json::from_value(serde_json::json!({
                "when_to_read": "Before an auth Change",
                "description": "The session expires",
                "trigger": "",
                "summary": null,
                "code_paths": ["src/login.rs"]
            }))
            .unwrap(),
            source: None,
            version: 1,
            created_at: String::new(),
            updated_at: String::new(),
            deleted_at: None,
            token_count: 0,
        }
    }

    #[test]
    fn the_first_block_has_the_title_and_the_meta_fields_in_its_columns() {
        let columns = columns(
            &item(),
            &["rust".to_string(), "SQLite".to_string()],
            0,
            "Running.",
        );
        assert_eq!(columns.title, "fix the login bug");
        assert_eq!(columns.meta_high, "before an auth change");
        assert_eq!(
            columns.meta_low,
            "the session expires fix login bug rust sqlite"
        );
        assert_eq!(columns.body, "running");
        assert_eq!(columns.stems, "run");
        assert_eq!(columns.identifiers, "");
        assert_eq!(columns.raw_title, "fix the login bug");
        assert_eq!(columns.raw_meta_high, "before an auth change");
        assert_eq!(
            columns.raw_meta_low,
            "the session expires fix login bug rust sqlite"
        );
        assert_eq!(columns.raw_body, "running.");
    }

    #[test]
    fn a_block_that_is_not_the_first_has_no_title_and_no_meta_fields() {
        let columns = columns(&item(), &["rust".to_string()], 2, "See `PRINTER-2256`.");
        assert_eq!(columns.title, "");
        assert_eq!(columns.meta_high, "");
        assert_eq!(columns.meta_low, "");
        assert_eq!(columns.raw_title, "");
        assert_eq!(columns.raw_meta_high, "");
        assert_eq!(columns.raw_meta_low, "");
        assert_eq!(columns.body, "see printer 2256");
        assert_eq!(columns.identifiers, "printer2256 printer 2256");
        assert_eq!(columns.raw_body, "see `printer-2256`.");
    }

    #[test]
    fn code_paths_are_the_texts_of_the_list() {
        let fields = serde_json::from_value(serde_json::json!({
            "code_paths": ["src/a.rs", 7, "src/b.rs"],
            "other": ["x"]
        }))
        .unwrap();
        assert_eq!(code_paths(&fields), ["src/a.rs", "src/b.rs"]);
        let empty = Map::new();
        assert!(code_paths(&empty).is_empty());
    }
}
