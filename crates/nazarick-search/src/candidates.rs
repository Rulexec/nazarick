//! The candidate blocks of the terms of a query, and the filters of the items (step 1 of
//! the execution of the search, and steps 3 to 5).
//!
//! [`validate`] checks the request. [`candidates`] runs the candidate queries: one query for
//! each column of each tier of a term. [`filter_blocks`] gives the blocks that agree with
//! `tags`, `mentions` and `related_to`. [`intersect`] keeps the blocks that each set has.

use std::collections::HashSet;

use nazarick_core::config::SearchConfig;
use nazarick_core::error::{Error, ErrorCode, Result};
use nazarick_core::model::{ItemId, Kind, StatusFilter};
use nazarick_core::schema::Schema;
use nazarick_store::error_map::SqlResultExt;
use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, params_from_iter};

use crate::query::{Term, TermKind};
use crate::types::{How, Reader, SearchInput};

/// A column of the index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Column {
    /// The title of the item.
    Title,
    /// The field `when_to_read` of the item.
    MetaHigh,
    /// The other meta fields of the item.
    MetaLow,
    /// The Markdown of the block.
    Body,
    /// The stems of the words of the block.
    Stems,
    /// The identifiers of the block.
    Identifiers,
}

impl Column {
    /// The name of the column in the tables of the index.
    fn as_str(self) -> &'static str {
        match self {
            Column::Title => "title",
            Column::MetaHigh => "meta_high",
            Column::MetaLow => "meta_low",
            Column::Body => "body",
            Column::Stems => "stems",
            Column::Identifiers => "identifiers",
        }
    }
}

/// A block that a candidate query returned.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    /// The rowid of the block. It is the rowid of its two index rows.
    pub rowid: i64,
    /// The best way the block matched the term.
    pub how: How,
    /// The best column in which the block matched the term.
    pub column: Column,
    /// The `bm25(..)` of the index row in the candidate query that kept the block. FTS5 gives
    /// the most negative value to the best match.
    pub bm25: f64,
}

/// The text columns of the index, in the order of the ranking.
const TEXT_COLUMNS: [Column; 4] = [
    Column::Title,
    Column::MetaHigh,
    Column::MetaLow,
    Column::Body,
];

/// The weight of the column `stems` in `bm25`.
const WEIGHT_STEMS: f64 = 0.7;

/// The weight of the column `identifiers` in `bm25`.
const WEIGHT_IDENTIFIERS: f64 = 1.0;

/// The minimum of the limit of rows of one candidate query.
const MIN_CANDIDATE_LIMIT: i64 = 200;

/// Validates `input`: the step 1 of the execution of the search. `projects` is not
/// validated: a project that does not exist gives no candidate.
pub fn validate(schema: &Schema, input: &SearchInput) -> Result<()> {
    if input.kinds.is_empty() {
        return Err(Error::new(
            ErrorCode::InvalidArgument,
            "kinds has no kind",
            serde_json::json!({
                "field": "query",
                "kinds": Kind::ALL.iter().map(|kind| kind.as_str()).collect::<Vec<_>>(),
            }),
        ));
    }
    for kind in &input.kinds {
        if schema.kind_schema(*kind).is_none() {
            return Err(Error::invalid(
                "kinds",
                format!("{} is not a kind of the schema", kind.as_str()),
            ));
        }
    }
    if input.query.trim().is_empty() {
        return Err(Error::invalid("query", "query is empty"));
    }
    if input.limit == 0 {
        return Err(Error::invalid("limit", "limit is 0"));
    }
    if let StatusFilter::Only(statuses) = &input.status {
        for status in statuses {
            let known = input
                .kinds
                .iter()
                .any(|kind| schema.statuses(*kind).contains(status));
            if !known {
                return Err(Error::invalid(
                    "status",
                    format!("{} is not a status of any of the kinds", status.as_str()),
                ));
            }
        }
    }
    if let Some(related_to) = &input.related_to
        && let Some(type_) = &related_to.type_
        && schema.relation(type_.as_str()).is_none()
    {
        return Err(Error::invalid(
            "related_to.type",
            format!("{} is not a relation type of the schema", type_.as_str()),
        ));
    }
    Ok(())
}

/// The limit of rows of one candidate query: `limit * 10`, and 200 at the minimum.
pub fn candidate_limit(limit: i64) -> i64 {
    (limit * 10).max(MIN_CANDIDATE_LIMIT)
}

/// The text of the filters of the items and its parameters.
struct Filters {
    /// The SQL of the conditions. Each condition starts with `AND`.
    sql: String,
    /// The parameters of `sql`, in their order.
    params: Vec<SqlValue>,
}

/// Makes the filters of the items: `kinds`, `projects`, the hidden projects of the reader,
/// `deleted_at IS NULL`, the status, `updated_after` and `updated_before`. The columns are
/// those of `items`, with the alias `i`.
///
/// The hidden projects are those that a read without an identity does not see. An item with
/// no project is a candidate in each case: no project refuses it.
fn filters(schema: &Schema, input: &SearchInput, reader: &Reader) -> Filters {
    let mut sql = String::new();
    let mut params: Vec<SqlValue> = Vec::new();
    /// Adds the condition `column IN (the list)` to `sql` and its parameters.
    fn condition(sql: &mut String, params: &mut Vec<SqlValue>, column: &str, values: Vec<String>) {
        sql.push_str(&format!(
            " AND {column} IN (SELECT value FROM json_each(?))"
        ));
        params.push(json_array(values));
    }

    let kinds = input.kinds.iter().map(|k| k.as_str().to_string()).collect();
    condition(&mut sql, &mut params, "i.kind", kinds);

    if let Some(projects) = &input.projects {
        condition(&mut sql, &mut params, "i.project", projects.clone());
    }
    if !reader.hidden_projects.is_empty() {
        sql.push_str(
            " AND (i.project IS NULL OR i.project NOT IN (SELECT value FROM json_each(?)))",
        );
        params.push(json_array(reader.hidden_projects.clone()));
    }

    sql.push_str(" AND i.deleted_at IS NULL");

    match &input.status {
        StatusFilter::All => {}
        StatusFilter::Only(statuses) => {
            let names = statuses.iter().map(|s| s.as_str().to_string()).collect();
            condition(&mut sql, &mut params, "i.status", names);
        }
        StatusFilter::Active => {
            let mut pairs = Vec::new();
            for kind in &input.kinds {
                for status in schema.statuses(*kind) {
                    if !schema.is_terminal(*kind, status) {
                        pairs.push(format!("{}:{}", kind.as_str(), status.as_str()));
                    }
                }
            }
            condition(&mut sql, &mut params, "i.kind || ':' || i.status", pairs);
        }
    }

    if let Some(after) = &input.updated_after {
        sql.push_str(" AND i.updated_at >= ?");
        params.push(SqlValue::Text(after.clone()));
    }
    if let Some(before) = &input.updated_before {
        sql.push_str(" AND i.updated_at <= ?");
        params.push(SqlValue::Text(before.clone()));
    }

    Filters { sql, params }
}

/// The JSON text of a list, for `json_each`.
fn json_array(values: Vec<String>) -> SqlValue {
    SqlValue::Text(serde_json::to_string(&values).unwrap_or_else(|_| "[]".to_string()))
}

/// The tier of a candidate query.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tier {
    /// The exact words of the term.
    Exact,
    /// The forms of an identifier.
    Identifier,
    /// The stem of the word.
    Stem,
    /// The text of the term inside a word.
    Substring,
}

/// One candidate query.
struct Query {
    /// The tier.
    tier: Tier,
    /// The column of the match.
    column: Column,
    /// The phrase in double quotes.
    phrase: String,
}

/// Makes the phrase of the SQL: the text in double quotes.
fn phrase(text: &str) -> String {
    format!("\"{text}\"")
}

/// Makes the candidate queries of a term, in the order of the tiers.
fn queries_of(term: &Term) -> Vec<Query> {
    let mut queries = Vec::new();
    match term.kind {
        TermKind::Word => {
            let exact = phrase(&term.exact_words.join(" "));
            for column in TEXT_COLUMNS {
                queries.push(Query {
                    tier: Tier::Exact,
                    column,
                    phrase: exact.clone(),
                });
            }
            if let Some(stem) = &term.stem {
                queries.push(Query {
                    tier: Tier::Stem,
                    column: Column::Stems,
                    phrase: phrase(stem),
                });
            }
        }
        TermKind::Identifier => {
            // One query with the forms as OR: `"form1" OR "form2"`.
            let alternatives: Vec<String> = term
                .identifier_forms
                .iter()
                .map(|form| phrase(form))
                .collect();
            if !alternatives.is_empty() {
                queries.push(Query {
                    tier: Tier::Identifier,
                    column: Column::Identifiers,
                    phrase: alternatives.join(" OR "),
                });
            }
        }
        TermKind::Phrase => {
            let exact = phrase(&term.exact_words.join(" "));
            for column in TEXT_COLUMNS {
                queries.push(Query {
                    tier: Tier::Exact,
                    column,
                    phrase: exact.clone(),
                });
            }
        }
    }
    if let Some(text) = term.substring_form() {
        for column in TEXT_COLUMNS {
            queries.push(Query {
                tier: Tier::Substring,
                column,
                phrase: phrase(&text.to_lowercase()),
            });
        }
    }
    queries
}

/// The `how` of a tier for a term.
fn how_of(tier: Tier, term: &Term) -> How {
    match tier {
        Tier::Exact | Tier::Stem => match &term.typo {
            Some(word) => How::Typo(word.clone()),
            None if tier == Tier::Exact => How::Exact,
            None => How::Stem,
        },
        Tier::Identifier => How::Identifier,
        Tier::Substring => How::Substring,
    }
}

/// The text of one candidate query. The first parameter is the phrase of the match.
fn query_sql(
    table: &str,
    column: Column,
    filters: &Filters,
    weights: &[String],
    limit: i64,
) -> String {
    format!(
        "SELECT f.rowid, bm25({table}, {weights}) AS rank FROM {table} f \
         JOIN blocks b ON b.rowid = f.rowid \
         JOIN items i ON i.id = b.item_id \
         WHERE f.{column} MATCH ?{filters} \
         ORDER BY bm25({table}, {weights}) ASC \
         LIMIT {limit}",
        column = column.as_str(),
        filters = filters.sql,
        weights = weights.join(", "),
    )
}

/// The `how` of the candidate blocks of one term.
fn term_candidates(
    conn: &Connection,
    config: &SearchConfig,
    filters: &Filters,
    limit: i64,
    term: &Term,
) -> Result<Vec<Candidate>> {
    let weights = &config.weights;
    let text_weights = [
        weights.title,
        weights.when_to_read,
        weights.meta,
        weights.body,
    ];
    let text: Vec<String> = text_weights
        .iter()
        .map(|weight| weight.to_string())
        .collect();
    let words_weights: Vec<String> = text
        .iter()
        .cloned()
        .chain([
            WEIGHT_STEMS.to_string(),
            WEIGHT_IDENTIFIERS.to_string(),
            "0.0".to_string(),
        ])
        .collect();
    let trigram_weights: Vec<String> = text.iter().cloned().chain(["0.0".to_string()]).collect();

    let mut found: Vec<Candidate> = Vec::new();
    let mut seen: HashSet<i64> = HashSet::new();
    for query in queries_of(term) {
        let (table, weights) = match query.tier {
            Tier::Substring => ("fts_trigram", trigram_weights.as_slice()),
            _ => ("fts_words", words_weights.as_slice()),
        };
        let sql = query_sql(table, query.column, filters, weights, limit);
        let mut parameters: Vec<SqlValue> = vec![SqlValue::Text(query.phrase.clone())];
        parameters.extend(filters.params.iter().cloned());
        let mut statement = conn.prepare(&sql).internal()?;
        let rows = statement
            .query_map(params_from_iter(parameters), |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, f64>(1)?))
            })
            .internal()?;
        let how = how_of(query.tier, term);
        for row in rows {
            let (rowid, bm25) = row.internal()?;
            // A rowid keeps the first tier and the first column in which it appears.
            if seen.insert(rowid) {
                found.push(Candidate {
                    rowid,
                    how: how.clone(),
                    column: query.column,
                    bm25,
                });
            }
        }
    }
    Ok(found)
}

/// For each term, the set of the candidate blocks, each with its best `how` and column. The
/// result has one list for each term, in the order of `terms`.
pub fn candidates(
    conn: &Connection,
    schema: &Schema,
    config: &SearchConfig,
    input: &SearchInput,
    reader: &Reader,
    terms: &[Term],
) -> Result<Vec<Vec<Candidate>>> {
    let filters = filters(schema, input, reader);
    let limit = candidate_limit(i64::from(input.limit));
    terms
        .iter()
        .map(|term| term_candidates(conn, config, &filters, limit, term))
        .collect()
}

/// The tables of the queries on the blocks: `blocks b` joined to `items i`, with the items
/// that are not deleted.
const FILTER_FROM: &str =
    "FROM blocks b JOIN items i ON i.id = b.item_id WHERE i.deleted_at IS NULL";

/// Reads the rowids of a prepared query that returns one integer in its first column.
fn rowids_of(
    statement: &mut rusqlite::Statement<'_>,
    parameters: impl rusqlite::Params,
) -> Result<Vec<i64>> {
    let rows = statement
        .query_map(parameters, |row| row.get::<_, i64>(0))
        .internal()?;
    rows.collect::<rusqlite::Result<Vec<i64>>>().internal()
}

/// The blocks of the items that have each tag of `tags`.
fn blocks_with_tags(conn: &Connection, tags: &[String]) -> Result<Vec<i64>> {
    let sql = format!(
        "SELECT b.rowid {FILTER_FROM} \
         AND NOT EXISTS (SELECT 1 FROM json_each(?1) t \
                         WHERE NOT EXISTS (SELECT 1 FROM item_tags it \
                                           WHERE it.item_id = i.id AND it.tag = t.value))"
    );
    let mut statement = conn.prepare(&sql).internal()?;
    rowids_of(&mut statement, [json_array(tags.to_vec())])
}

/// The blocks that agree with one mention: the block is in `block_mentions`, or its item
/// is in `item_mentions`. The comparison is exact.
fn blocks_with_mention(conn: &Connection, mention: &str) -> Result<Vec<i64>> {
    let sql = format!(
        "SELECT b.rowid {FILTER_FROM} \
           AND (EXISTS (SELECT 1 FROM block_mentions bm \
                        WHERE bm.mention = ?1 AND bm.block_id = b.id) \
             OR EXISTS (SELECT 1 FROM item_mentions im \
                        WHERE im.mention = ?1 AND im.item_id = i.id))"
    );
    let mut statement = conn.prepare(&sql).internal()?;
    rowids_of(&mut statement, [mention])
}

/// The blocks of the items that have a relation to or from the item `id`, of the type
/// `type_` or of any type when it is `None`.
fn blocks_related_to(conn: &Connection, id: ItemId, type_: Option<&str>) -> Result<Vec<i64>> {
    let mut conditions = Vec::new();
    for table in ["relations", "dangling_relations"] {
        for (from, to) in [("from_item", "to_item"), ("to_item", "from_item")] {
            let mut condition = format!("{table}.{from} = ?1");
            if type_.is_some() {
                condition.push_str(&format!(" AND {table}.type = ?2"));
            }
            conditions.push(format!(
                "b.item_id IN (SELECT {to} FROM {table} WHERE {condition})"
            ));
        }
    }
    let sql = format!(
        "SELECT b.rowid {FILTER_FROM} AND ({})",
        conditions.join(" OR ")
    );
    let mut statement = conn.prepare(&sql).internal()?;
    match type_ {
        Some(type_) => rowids_of(
            &mut statement,
            [SqlValue::Integer(id.0), SqlValue::Text(type_.to_string())],
        ),
        None => rowids_of(&mut statement, [SqlValue::Integer(id.0)]),
    }
}

/// Keeps the rowids that are in each list of `lists`. The result is in ascending order.
fn keep_common(lists: Vec<Vec<i64>>) -> Vec<i64> {
    let mut sets: Vec<HashSet<i64>> = lists
        .iter()
        .map(|list| list.iter().copied().collect())
        .collect();
    sets.sort_by_key(|set| set.len());
    let Some(first) = sets.first().cloned() else {
        return Vec::new();
    };
    let mut common: Vec<i64> = first
        .into_iter()
        .filter(|rowid| sets[1..].iter().all(|set| set.contains(rowid)))
        .collect();
    common.sort_unstable();
    common
}

/// The set of the blocks that agree with `tags`, `mentions` and `related_to`, or `None`
/// when the input has none of these 3 filters. The result is in ascending order.
pub fn filter_blocks(conn: &Connection, input: &SearchInput) -> Result<Option<Vec<i64>>> {
    let mut lists: Vec<Vec<i64>> = Vec::new();
    if let Some(tags) = &input.tags {
        lists.push(blocks_with_tags(conn, tags)?);
    }
    if let Some(mentions) = &input.mentions {
        for mention in mentions {
            lists.push(blocks_with_mention(conn, mention)?);
        }
    }
    if let Some(related_to) = &input.related_to {
        lists.push(blocks_related_to(
            conn,
            related_to.id,
            related_to.type_.as_ref().map(|type_| type_.as_str()),
        )?);
    }
    Ok((!lists.is_empty()).then(|| keep_common(lists)))
}

/// The intersection: the rowids that are in each list of `sets`, in ascending order. When
/// `sets` is empty, the result is empty.
pub fn intersect(sets: &[Vec<Candidate>]) -> Vec<i64> {
    let Some(first) = sets.first() else {
        return Vec::new();
    };
    let mut rowids: Vec<i64> = first.iter().map(|candidate| candidate.rowid).collect();
    for set in &sets[1..] {
        let other: HashSet<i64> = set.iter().map(|candidate| candidate.rowid).collect();
        rowids.retain(|rowid| other.contains(rowid));
    }
    rowids.sort_unstable();
    rowids.dedup();
    rowids
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use nazarick_core::config::Config;
    use nazarick_core::model::{ItemId, Kind, RelatedTo, RelationType, Status};
    use nazarick_core::schema::Schema;
    use nazarick_text::Analyzer;
    use rusqlite::params;

    use crate::query::{parse_query, resolve_typos};

    /// Opens the in-memory database with the schema.
    pub(crate) fn open_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(nazarick_store::schema::V1).unwrap();
        conn
    }

    /// The schema built from the default config.
    pub(crate) fn schema() -> Schema {
        Schema::build(&Config::default()).unwrap()
    }

    /// The status of the kind at the position `index`.
    pub(crate) fn status(kind: &str, index: usize) -> String {
        schema().statuses(Kind::parse(kind).unwrap())[index]
            .as_str()
            .to_string()
    }

    /// The first terminal status of the kind.
    pub(crate) fn terminal(kind: &str) -> String {
        schema()
            .kind_schema(Kind::parse(kind).unwrap())
            .unwrap()
            .terminal[0]
            .as_str()
            .to_string()
    }

    /// Inserts an item, and gives its id.
    pub(crate) fn insert_item(
        conn: &Connection,
        kind: &str,
        status: &str,
        project: Option<&str>,
    ) -> i64 {
        conn.execute(
            "INSERT INTO items (kind, slug, title, project, status, created_at, updated_at) \
             VALUES (?1, lower(hex(randomblob(8))), 'A title', ?2, ?3, '2026-01-10T00:00:00Z', \
             '2026-01-10T00:00:00Z')",
            params![kind, project, status],
        )
        .unwrap();
        conn.last_insert_rowid()
    }

    /// Puts the two index rows of the block at `position` of the item `item_id`, and gives
    /// the rowid of the block. The raw text is the lowercase form of the text columns.
    pub(crate) fn insert_block(
        conn: &Connection,
        item_id: i64,
        position: i64,
        title: &str,
        body: &str,
        stems: &str,
        identifiers: &str,
    ) -> i64 {
        insert_index(
            conn,
            item_id,
            position,
            [title, "", "", body, stems, identifiers],
            [
                title.to_lowercase(),
                String::new(),
                String::new(),
                body.to_lowercase(),
            ],
        )
    }

    /// As `insert_block`, with all the text columns and the raw text.
    pub(crate) fn insert_index(
        conn: &Connection,
        item_id: i64,
        position: i64,
        words: [&str; 6],
        raw: [String; 4],
    ) -> i64 {
        let id = format!("block-{item_id}-{position}");
        conn.execute(
            "INSERT INTO blocks (id, item_id, position, kind, gap_before, markdown, origin, \
             created_at, updated_at) VALUES (?1, ?2, ?3, 'paragraph', 'newline', ?4, \
             '{\"human\":true}', '2026-01-10T00:00:00Z', '2026-01-10T00:00:00Z')",
            params![id, item_id, position, raw[3]],
        )
        .unwrap();
        let rowid = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO fts_words (rowid, title, meta_high, meta_low, body, stems, identifiers, block_id) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![rowid, words[0], words[1], words[2], words[3], words[4], words[5], id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO fts_trigram (rowid, title, meta_high, meta_low, body, block_id) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![rowid, raw[0], raw[1], raw[2], raw[3], id],
        )
        .unwrap();
        rowid
    }

    /// A `SearchInput` with the query `query` and the kind `task`.
    fn input(query: &str) -> SearchInput {
        SearchInput {
            query: query.to_string(),
            kinds: vec![Kind::Task],
            projects: None,
            status: StatusFilter::Active,
            tags: None,
            mentions: None,
            related_to: None,
            updated_after: None,
            updated_before: None,
            limit: crate::types::DEFAULT_LIMIT,
        }
    }

    /// The candidate sets of the query of `input`, for the human.
    fn run(conn: &Connection, input: &SearchInput) -> Vec<Vec<Candidate>> {
        run_as(conn, input, &Reader::HUMAN)
    }

    /// The candidate sets of the query of `input`, for the reader `reader`.
    fn run_as(conn: &Connection, input: &SearchInput, reader: &Reader) -> Vec<Vec<Candidate>> {
        let schema = schema();
        let analyzer = Analyzer::new();
        let terms = parse_query(&analyzer, &input.query);
        let terms = resolve_typos(&analyzer, conn, &terms).unwrap();
        candidates(
            conn,
            &schema,
            &SearchConfig::default(),
            input,
            reader,
            &terms,
        )
        .unwrap()
    }

    #[test]
    fn the_items_of_a_hidden_project_are_not_candidates_and_the_items_with_no_project_stay() {
        let conn = open_db();
        let status = status("task", 0);
        let open = insert_item(&conn, "task", &status, Some("open"));
        let secret = insert_item(&conn, "task", &status, Some("secret"));
        let no_project = insert_item(&conn, "task", &status, None);
        for item in [open, secret, no_project] {
            insert_block(&conn, item, 0, "logscanner", "logscanner", "logscanner", "");
        }
        let anonymous = Reader {
            hidden_projects: vec!["secret".to_string()],
            ..Reader::HUMAN
        };
        let sets = run_as(&conn, &input("logscanner"), &anonymous);
        let rowids: Vec<i64> = sets[0].iter().map(|candidate| candidate.rowid).collect();
        assert_eq!(rowids.len(), 2, "the item of `secret` is not a candidate");
        assert!(rowids.contains(&open) && rowids.contains(&no_project));
        // The human sees the item of the hidden project.
        assert_eq!(run(&conn, &input("logscanner"))[0].len(), 3);
        // The filter `projects` of the request and the hidden projects combine.
        let mut only_secret = input("logscanner");
        only_secret.projects = Some(vec!["secret".to_string()]);
        assert!(run_as(&conn, &only_secret, &anonymous)[0].is_empty());
        let mut only_open = input("logscanner");
        only_open.projects = Some(vec!["open".to_string()]);
        assert_eq!(run_as(&conn, &only_open, &anonymous)[0].len(), 1);
    }

    #[test]
    fn validate_refuses_each_bad_input() {
        let schema = schema();
        assert!(validate(&schema, &input("logscanner")).is_ok());

        let mut bad = input("logscanner");
        bad.kinds.clear();
        let error = validate(&schema, &bad).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert_eq!(
            error.details["kinds"].as_array().unwrap().len(),
            Kind::ALL.len()
        );

        assert_eq!(
            validate(&schema, &input("  ")).unwrap_err().details["field"],
            "query"
        );

        let mut bad = input("x");
        bad.limit = 0;
        assert_eq!(
            validate(&schema, &bad).unwrap_err().details["field"],
            "limit"
        );

        let mut bad = input("x");
        bad.status = StatusFilter::Only(vec![Status("NoSuchStatus".to_string())]);
        assert_eq!(
            validate(&schema, &bad).unwrap_err().details["field"],
            "status"
        );

        let mut good = input("x");
        good.status = StatusFilter::Only(vec![schema.statuses(Kind::Task)[0].clone()]);
        assert!(validate(&schema, &good).is_ok());

        let related = |type_: &str| RelatedTo {
            id: ItemId(1),
            type_: Some(RelationType(type_.to_string())),
        };
        let mut bad = input("x");
        bad.related_to = Some(related("no-such-type"));
        assert!(validate(&schema, &bad).is_err());

        let mut good = input("x");
        good.related_to = Some(related(&schema.relation_types()[0].name));
        good.projects = Some(vec!["no-such-project".to_string()]);
        assert!(validate(&schema, &good).is_ok());
    }

    #[test]
    fn candidate_limit_has_a_minimum() {
        assert_eq!(candidate_limit(20), 200);
        assert_eq!(candidate_limit(30), 300);
        assert_eq!(candidate_limit(100), 1000);
    }

    /// Puts a task with the word `logscanner` in the body of its first block and its stem
    /// only in its second block, and a plan with the word in the title. Gives the rowids.
    fn logscanners(conn: &Connection) -> (i64, i64, i64) {
        let task = insert_item(conn, "task", &status("task", 0), None);
        let exact = insert_block(
            conn,
            task,
            0,
            "",
            "open the logscanner here",
            "use the logscann here",
            "",
        );
        let stem = insert_block(conn, task, 1, "", "logscanners here", "logscann here", "");
        let plan = insert_item(conn, "plan", &status("plan", 0), None);
        let title = insert_block(conn, plan, 0, "Logscanner", "", "", "");
        (exact, stem, title)
    }

    #[test]
    fn candidates_give_the_best_tier_and_column() {
        let conn = open_db();
        let (exact, stem, _) = logscanners(&conn);
        let sets = run(&conn, &input("logscanner"));
        assert_eq!(sets.len(), 1);
        let expected = vec![
            (exact, How::Exact, Column::Body),
            (stem, How::Stem, Column::Stems),
        ];
        let mut got: Vec<(i64, How, Column)> = sets[0]
            .iter()
            .map(|candidate| (candidate.rowid, candidate.how.clone(), candidate.column))
            .collect();
        got.sort_by_key(|(rowid, _, _)| *rowid);
        assert_eq!(got, expected);
    }

    #[test]
    fn a_block_keeps_its_first_column() {
        let conn = open_db();
        let task = insert_item(&conn, "task", &status("task", 0), None);
        let title = insert_block(&conn, task, 0, "Logscanner guide", "", "", "");
        let body = insert_block(
            &conn,
            task,
            1,
            "",
            "the logscanner here",
            "the logscann here",
            "",
        );
        let mut got: Vec<(i64, Column)> = run(&conn, &input("logscanner"))[0]
            .iter()
            .map(|candidate| (candidate.rowid, candidate.column))
            .collect();
        got.sort_by_key(|(rowid, _)| *rowid);
        assert_eq!(got, vec![(title, Column::Title), (body, Column::Body)]);
    }

    #[test]
    fn the_result_has_one_list_per_term_in_the_order_of_the_terms() {
        let conn = open_db();
        let task = insert_item(&conn, "task", &status("task", 0), None);
        let first = insert_block(&conn, task, 0, "", "logscanner", "logscanner", "");
        let second = insert_block(&conn, task, 1, "", "widget", "widget", "");
        let sets = run(&conn, &input("widget logscanner"));
        assert_eq!(sets.len(), 2);
        assert_eq!(sets[0][0].rowid, second);
        assert_eq!(sets[1][0].rowid, first);
    }

    #[test]
    fn the_kinds_remove_the_other_items() {
        let conn = open_db();
        let (_, _, title) = logscanners(&conn);
        let sets = run(&conn, &input("logscanner"));
        assert_eq!(sets[0].len(), 2);
        let plans = SearchInput {
            kinds: vec![Kind::Plan],
            ..input("logscanner")
        };
        let sets = run(&conn, &plans);
        assert_eq!(sets[0].len(), 1);
        assert_eq!(sets[0][0].rowid, title);
        assert_eq!(sets[0][0].column, Column::Title);
    }

    #[test]
    fn an_unknown_project_gives_no_candidate() {
        let conn = open_db();
        logscanners(&conn);
        let input = SearchInput {
            projects: Some(vec!["no-such-project".to_string()]),
            ..input("logscanner")
        };
        assert!(run(&conn, &input)[0].is_empty());
    }

    #[test]
    fn the_status_active_removes_a_terminal_item() {
        let conn = open_db();
        let task = insert_item(&conn, "task", &status("task", 0), None);
        let active = insert_block(&conn, task, 0, "", "logscanner", "logscanner", "");
        let old = insert_item(&conn, "task", &terminal("task"), None);
        let cancelled = insert_block(&conn, old, 0, "", "logscanner", "logscanner", "");

        assert_eq!(run(&conn, &input("logscanner"))[0].len(), 1);
        let all = SearchInput {
            status: StatusFilter::All,
            ..input("logscanner")
        };
        assert_eq!(run(&conn, &all)[0].len(), 2);
        let only = SearchInput {
            status: StatusFilter::Only(vec![Status(terminal("task"))]),
            ..input("logscanner")
        };
        let sets = run(&conn, &only);
        assert_eq!(sets[0].len(), 1);
        assert_eq!(sets[0][0].rowid, cancelled);
        assert_ne!(cancelled, active);
    }

    #[test]
    fn a_substring_finds_a_part_of_a_word() {
        let conn = open_db();
        let task = insert_item(&conn, "task", &status("task", 0), None);
        insert_index(
            &conn,
            task,
            0,
            ["", "", "", "see the logscanner here", "", ""],
            [
                String::new(),
                String::new(),
                String::new(),
                "see the Logscanner here".to_string(),
            ],
        );
        insert_index(
            &conn,
            task,
            1,
            ["", "", "", "see the widget here", "", ""],
            [
                String::new(),
                String::new(),
                String::new(),
                "see the widget here".to_string(),
            ],
        );
        let sets = run(&conn, &input("logsc"));
        assert_eq!(sets[0].len(), 1);
        assert_eq!(sets[0][0].how, How::Substring);
        assert_eq!(sets[0][0].column, Column::Body);
    }

    #[test]
    fn an_identifier_matches_its_glued_form_or_a_part() {
        let conn = open_db();
        let task = insert_item(&conn, "task", &status("task", 0), None);
        let glued = insert_block(
            &conn,
            task,
            0,
            "",
            "see the file",
            "",
            "src/lib.rs src lib rs",
        );
        let part = insert_block(&conn, task, 1, "", "see the file", "", "lib");
        let mut got: Vec<i64> = run(&conn, &input("src/lib.rs"))[0]
            .iter()
            .map(|candidate| candidate.rowid)
            .collect();
        got.sort_unstable();
        assert_eq!(got, vec![glued, part]);
        let sets = run(&conn, &input("src/lib.rs"));
        assert_eq!(sets[0][0].how, How::Identifier);
        assert_eq!(sets[0][0].column, Column::Identifiers);
    }

    #[test]
    fn updated_after_and_before_filter_the_items() {
        let conn = open_db();
        let early = insert_item(&conn, "task", &status("task", 0), None);
        let late = insert_item(&conn, "task", &status("task", 0), None);
        conn.execute(
            "UPDATE items SET updated_at = '2026-02-01T00:00:00Z' WHERE id = ?1",
            [late],
        )
        .unwrap();
        insert_block(&conn, early, 0, "", "logscanner", "logscanner", "");
        insert_block(&conn, late, 0, "", "logscanner", "logscanner", "");

        let after = SearchInput {
            updated_after: Some("2026-01-15T00:00:00Z".to_string()),
            ..input("logscanner")
        };
        assert_eq!(run(&conn, &after)[0].len(), 1);
        let before = SearchInput {
            updated_before: Some("2026-01-15T00:00:00Z".to_string()),
            ..input("logscanner")
        };
        let sets = run(&conn, &before);
        assert_eq!(sets[0].len(), 1);
        assert_eq!(sets[0][0].rowid, 1);
    }

    #[test]
    fn a_tag_keeps_only_the_items_that_have_it() {
        let conn = open_db();
        let task = insert_item(&conn, "task", &status("task", 0), None);
        let other = insert_item(&conn, "task", &status("task", 0), None);
        let first = insert_block(&conn, task, 0, "", "logscanner", "logscanner", "");
        let second = insert_block(&conn, task, 1, "", "widget", "widget", "");
        insert_block(&conn, other, 0, "", "logscanner", "logscanner", "");
        conn.execute(
            "INSERT INTO item_tags (item_id, tag) VALUES (?1, 'search')",
            [task],
        )
        .unwrap();

        let input = |tags: &[&str]| SearchInput {
            tags: Some(tags.iter().map(|tag| tag.to_string()).collect()),
            ..input("logscanner")
        };
        assert_eq!(
            filter_blocks(&conn, &input(&["search"])).unwrap(),
            Some(vec![first, second])
        );
        assert_eq!(
            filter_blocks(&conn, &input(&["other-tag"])).unwrap(),
            Some(vec![])
        );
        assert_eq!(
            filter_blocks(&conn, &input(&["search", "other-tag"])).unwrap(),
            Some(vec![])
        );
    }

    #[test]
    fn a_mention_is_on_the_block_or_on_the_item() {
        let conn = open_db();
        let task = insert_item(&conn, "task", &status("task", 0), None);
        let first = insert_block(&conn, task, 0, "", "logscanner", "logscanner", "");
        let second = insert_block(&conn, task, 1, "", "logscanner", "logscanner", "");
        conn.execute(
            "INSERT INTO block_mentions (mention, block_id) VALUES ('#a', ?1)",
            [format!("block-{task}-0")],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO item_mentions (mention, item_id) VALUES ('#b', ?1)",
            [task],
        )
        .unwrap();

        let input = |mentions: &[&str]| SearchInput {
            mentions: Some(mentions.iter().map(|m| m.to_string()).collect()),
            ..input("logscanner")
        };
        assert_eq!(
            filter_blocks(&conn, &input(&["#a"])).unwrap(),
            Some(vec![first])
        );
        assert_eq!(
            filter_blocks(&conn, &input(&["#b"])).unwrap(),
            Some(vec![first, second])
        );
        assert_eq!(
            filter_blocks(&conn, &input(&["#a", "#b"])).unwrap(),
            Some(vec![first])
        );
        assert_eq!(filter_blocks(&conn, &input(&["#A"])).unwrap(), Some(vec![]));
    }

    #[test]
    fn related_to_keeps_the_blocks_of_the_two_items() {
        let conn = open_db();
        let task = insert_item(&conn, "task", &status("task", 0), None);
        let doc = insert_item(&conn, "doc", &status("doc", 0), None);
        let other = insert_item(&conn, "task", &status("task", 0), None);
        let task_block = insert_block(&conn, task, 0, "", "logscanner", "logscanner", "");
        let doc_block = insert_block(&conn, doc, 0, "", "logscanner", "logscanner", "");
        insert_block(&conn, other, 0, "", "logscanner", "logscanner", "");
        let schema = schema();
        let types = schema.relation_types();
        let first_type = types[0].name.clone();
        let second_type = types[1].name.clone();
        conn.execute(
            "INSERT INTO relations (from_item, type, to_item, created_at) VALUES (?1, ?2, ?3, 'x')",
            params![task, first_type, doc],
        )
        .unwrap();
        // A dangling relation `doc -> task` keeps the block of `doc` for `related_to: task`.
        conn.execute(
            "INSERT INTO dangling_relations (from_item, type, to_item) VALUES (?1, 'uses', ?2)",
            params![doc, task],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO dangling_relations (from_item, type, to_item) VALUES (?1, ?2, 5000)",
            params![other, second_type],
        )
        .unwrap();

        let related = |id: i64, type_: Option<String>| SearchInput {
            related_to: Some(RelatedTo {
                id: ItemId(id),
                type_: type_.map(RelationType),
            }),
            ..input("x")
        };
        assert_eq!(
            filter_blocks(&conn, &related(task, None)).unwrap(),
            Some(vec![doc_block])
        );
        assert_eq!(
            filter_blocks(&conn, &related(doc, Some(first_type.clone()))).unwrap(),
            Some(vec![task_block])
        );
        assert_eq!(
            filter_blocks(&conn, &related(other, Some(second_type))).unwrap(),
            Some(vec![])
        );
        assert_eq!(
            filter_blocks(&conn, &related(task, Some("uses".to_string()))).unwrap(),
            Some(vec![doc_block])
        );
        assert_eq!(
            filter_blocks(&conn, &related(doc, None)).unwrap(),
            Some(vec![task_block])
        );
        assert_eq!(filter_blocks(&conn, &input("x")).unwrap(), None);
    }

    #[test]
    fn a_block_with_more_occurrences_has_a_more_negative_bm25() {
        let conn = open_db();
        let task = insert_item(&conn, "task", &status("task", 0), None);
        let many = insert_block(
            &conn,
            task,
            0,
            "",
            "logscanner logscanner logscanner widget",
            "logscanner logscann logscann widget",
            "",
        );
        let one = insert_block(
            &conn,
            task,
            1,
            "",
            "widget logscanner",
            "widget logscann",
            "",
        );
        let sets = run(&conn, &input("logscanner"));
        let bm25 = |rowid: i64| {
            sets[0]
                .iter()
                .find(|candidate| candidate.rowid == rowid)
                .expect("the block is a candidate")
                .bm25
        };
        assert!(bm25(many) < bm25(one));
        assert!(bm25(one) < 0.0);
    }

    #[test]
    fn intersect_keeps_the_common_rowids() {
        let candidate = |rowid: i64| Candidate {
            rowid,
            how: How::Exact,
            column: Column::Body,
            bm25: 0.0,
        };
        let sets = vec![
            vec![candidate(5), candidate(3), candidate(1)],
            vec![candidate(5), candidate(3)],
        ];
        assert_eq!(intersect(&sets), vec![3, 5]);
        let sets = vec![vec![candidate(3)], vec![candidate(4)]];
        assert!(intersect(&sets).is_empty());
        assert!(intersect(&[]).is_empty());
    }
}
