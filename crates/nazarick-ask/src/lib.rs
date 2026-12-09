//! `ask`: the answer to a question (FR-36 to FR-39).
//!
//! The version 1 has no model: [`ask`] is the stub. It makes one lexical search on the
//! question, and adds the relations between the items of the answer. Each answer says that
//! it is a fallback (`fallback: true`, `fallback_reason: "no_llm"`).

use std::collections::HashSet;

use nazarick_core::config::SearchConfig;
use nazarick_core::error::{Error, Result};
use nazarick_core::model::{ItemId, Kind, RelationType, Status, StatusFilter};
use nazarick_core::schema::Schema;
use nazarick_search::{ItemHits, MAX_LIMIT, Reader, SearchInput, search};
use nazarick_store::repo::{items, relations};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// The reason of the fallback of the version 1: no model is configured.
pub const NO_LLM: &str = "no_llm";

/// The request of `ask`: `{question, kinds?, projects?, limit?}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AskInput {
    /// The question, in natural language.
    pub question: String,
    /// The kinds of the items. An empty list is all the kinds of the schema.
    #[serde(default)]
    pub kinds: Vec<Kind>,
    /// The names of the projects of the items, or `None` for each project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projects: Option<Vec<String>>,
    /// The maximum number of blocks in the answer, or `None` for `ask.max_blocks` of the
    /// config. 100 at most.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// The answer of `ask`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AskAnswer {
    /// The items that answer the question: the answer of the search.
    pub items: Vec<ItemHits>,
    /// The number of blocks in the answer.
    pub blocks: usize,
    /// `true` when the answer has fewer blocks than the search found.
    pub truncated: bool,
    /// The relations between the items of the answer, and the relations of these items to
    /// other items.
    pub relations: Vec<AskRelation>,
    /// `true` when the answer is a fallback: no model made it.
    pub fallback: bool,
    /// The reason of the fallback, or `None` when a model made the answer.
    pub fallback_reason: Option<String>,
}

/// A relation of at least one item of the answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AskRelation {
    /// The type of the relation.
    #[serde(rename = "type")]
    pub type_: RelationType,
    /// The id of the item where the relation starts.
    pub from: i64,
    /// The id of the item where the relation ends.
    pub to: i64,
    /// The item of the relation that is not in the answer, or `None` when the two items are
    /// in the answer. A dangling relation has no end item: `None`.
    pub outside: Option<Box<ItemRef>>,
}

/// An item that a relation of the answer names, outside the answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemRef {
    /// The id of the item.
    pub id: i64,
    /// The kind of the item.
    pub kind: Kind,
    /// The title of the item.
    pub title: String,
    /// The status of the item.
    pub status: Status,
}

/// The stub of `ask`: one `search` on the question, and the relations between the items of
/// the answer.
///
/// `max_blocks` is `ask.max_blocks` of the config: the limit of the search when the request
/// has no `limit`. A question with no word gives `invalid_argument`, and so does a `limit`
/// of 0. A `limit` above 100 is 100.
pub fn ask(
    conn: &Connection,
    schema: &Schema,
    config: &SearchConfig,
    max_blocks: u32,
    input: &AskInput,
    reader: &Reader,
) -> Result<AskAnswer> {
    if input.question.trim().is_empty() {
        return Err(Error::invalid("question", "question is empty"));
    }
    let limit = match input.limit {
        Some(0) => return Err(Error::invalid("limit", "limit is 0")),
        Some(limit) => limit.min(MAX_LIMIT),
        None => max_blocks.clamp(1, MAX_LIMIT),
    };
    let kinds = if input.kinds.is_empty() {
        Kind::ALL
            .iter()
            .copied()
            .filter(|kind| schema.kind_schema(*kind).is_some())
            .collect()
    } else {
        input.kinds.clone()
    };
    let results = search(
        conn,
        schema,
        config,
        &SearchInput {
            query: input.question.clone(),
            kinds,
            projects: input.projects.clone(),
            status: StatusFilter::Active,
            tags: None,
            mentions: None,
            related_to: None,
            updated_after: None,
            updated_before: None,
            limit,
        },
        reader,
    )?;
    let relations = relations_of_answer(conn, &results.items)?;
    Ok(AskAnswer {
        items: results.items,
        blocks: results.blocks,
        truncated: results.truncated,
        relations,
        fallback: true,
        fallback_reason: Some(NO_LLM.to_string()),
    })
}

/// The relations of the items of `items`: each relation of the two tables where at least one
/// of the two items is in `items`, one time. The list follows the order of `items`, then the
/// order of the repository.
///
/// A dangling relation has no end item. It is in the list only when its start item is in the
/// answer, with `outside: None`.
fn relations_of_answer(conn: &Connection, items: &[ItemHits]) -> Result<Vec<AskRelation>> {
    let ids: HashSet<i64> = items.iter().map(|item| item.id.0).collect();
    let inside = |id: ItemId| ids.contains(&id.0);
    let mut seen: HashSet<(ItemId, RelationType, ItemId, bool)> = HashSet::new();
    let mut answer = Vec::new();
    for item in items {
        for row in relations::both(conn, item.id)? {
            if !seen.insert((row.from, row.type_.clone(), row.to, row.dangling)) {
                continue;
            }
            let (other, dangling) = if row.dangling {
                // Only the start item of a dangling relation is in the answer.
                if !inside(row.from) {
                    continue;
                }
                (None, true)
            } else if inside(row.from) {
                (Some(row.to), false)
            } else {
                (Some(row.from), false)
            };
            let outside = match (other, dangling) {
                (None, true) => None,
                (Some(other), false) if !inside(other) => {
                    let item = items::get(conn, other)?
                        .ok_or_else(|| Error::internal(format!("item {other:?} is not here")))?;
                    Some(Box::new(ItemRef {
                        id: item.id.0,
                        kind: item.kind,
                        title: item.title,
                        status: item.status,
                    }))
                }
                (Some(_), false) => None,
                (Some(_), true) | (None, false) => continue,
            };
            answer.push(AskRelation {
                type_: row.type_,
                from: row.from.0,
                to: row.to.0,
                outside,
            });
        }
    }
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nazarick_core::error::ErrorCode;
    use rusqlite::params;

    /// The in-memory database with the current schema.
    fn open_db() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        nazarick_store::migrate::apply(&mut conn, None).unwrap();
        conn
    }

    /// The schema built from the default config.
    fn schema() -> Schema {
        Schema::build(&nazarick_core::config::Config::default()).unwrap()
    }

    /// The status of the kind `kind` at the position `index`.
    fn status(kind: Kind, index: usize) -> String {
        schema().statuses(kind)[index].as_str().to_string()
    }

    /// The first terminal status of the kind.
    fn terminal(kind: Kind) -> String {
        schema().kind_schema(kind).unwrap().terminal[0]
            .as_str()
            .to_string()
    }

    /// Inserts an item with one paragraph, and gives its id. The title is `Title <id>`.
    fn item(conn: &Connection, kind: Kind, status: &str, word: &str) -> i64 {
        conn.execute(
            "INSERT INTO items (kind, slug, title, status, created_at, updated_at) \
             VALUES (?1, lower(hex(randomblob(8))), 'A title', ?2, '2026-01-10T00:00:00Z', \
             '2026-01-10T00:00:00Z')",
            params![kind.as_str(), status],
        )
        .unwrap();
        let id = conn.last_insert_rowid();
        conn.execute(
            "UPDATE items SET title = ?2 WHERE id = ?1",
            params![id, format!("Title {id}")],
        )
        .unwrap();
        let markdown = format!("The {word} is here.");
        let block_id = format!("block-{id}");
        conn.execute(
            "INSERT INTO blocks (id, item_id, position, kind, gap_before, markdown, origin, \
             created_at, updated_at) VALUES (?1, ?2, 0, 'paragraph', 'newline', ?3, \
             '{\"human\":true}', '2026-01-10T00:00:00Z', '2026-01-10T00:00:00Z')",
            params![block_id, id, markdown],
        )
        .unwrap();
        let rowid = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO fts_words (rowid, title, meta_high, meta_low, body, stems, identifiers, block_id) \
             VALUES (?1, '', '', '', ?2, '', '', ?3)",
            params![rowid, word, block_id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO fts_trigram (rowid, title, meta_high, meta_low, body, block_id) \
             VALUES (?1, '', '', '', ?2, ?3)",
            params![rowid, markdown.to_lowercase(), block_id],
        )
        .unwrap();
        id
    }

    /// The corpus: the tasks `a`, `b` and `c` have the word `logscanner`, the task `old`
    /// has it too with a terminal status, and the task `d` has the word `widget`. `a` blocks
    /// `b` and `d`, `c` blocks `a`, and `a` has a dangling relation to the item 9999.
    struct Corpus {
        a: i64,
        b: i64,
        c: i64,
        d: i64,
    }

    fn corpus() -> (Connection, Corpus) {
        let conn = open_db();
        let live = status(Kind::Task, 0);
        let a = item(&conn, Kind::Task, &live, "logscanner");
        let b = item(&conn, Kind::Task, &live, "logscanner");
        let c = item(&conn, Kind::Task, &live, "logscanner");
        let d = item(&conn, Kind::Task, &live, "widget");
        let _old = item(&conn, Kind::Task, &terminal(Kind::Task), "logscanner");
        for (from, to) in [(a, b), (c, a), (a, d)] {
            conn.execute(
                "INSERT INTO relations (from_item, type, to_item, created_at) \
                 VALUES (?1, 'blocked-by', ?2, 'x')",
                params![from, to],
            )
            .unwrap();
        }
        conn.execute(
            "INSERT INTO dangling_relations (from_item, type, to_item) \
             VALUES (?1, 'blocked-by', 9999)",
            params![a],
        )
        .unwrap();
        let corpus = Corpus { a, b, c, d };
        (conn, corpus)
    }

    fn input(question: &str) -> AskInput {
        AskInput {
            question: question.to_string(),
            kinds: Vec::new(),
            projects: None,
            limit: None,
        }
    }

    fn run(conn: &Connection, max_blocks: u32, input: &AskInput) -> Result<AskAnswer> {
        ask(
            conn,
            &schema(),
            &SearchConfig::default(),
            max_blocks,
            input,
            &Reader::HUMAN,
        )
    }

    fn ids(answer: &AskAnswer) -> Vec<i64> {
        answer.items.iter().map(|item| item.id.0).collect()
    }

    fn relations(answer: &AskAnswer) -> Vec<(String, i64, i64, Option<i64>)> {
        answer
            .relations
            .iter()
            .map(|relation| {
                (
                    relation.type_.0.clone(),
                    relation.from,
                    relation.to,
                    relation.outside.as_ref().map(|item| item.id),
                )
            })
            .collect()
    }

    #[test]
    fn the_answer_is_the_answer_of_the_search_on_the_active_items() {
        let (conn, corpus) = corpus();
        let answer = run(&conn, 40, &input("logscanner")).unwrap();
        assert_eq!(ids(&answer), [corpus.a, corpus.b, corpus.c]);
        assert_eq!(answer.blocks, 3);
        assert!(!answer.truncated);

        // The same answer as one search with the status `active`.
        let expected = search(
            &conn,
            &schema(),
            &SearchConfig::default(),
            &SearchInput {
                query: "logscanner".to_string(),
                kinds: Kind::ALL.to_vec(),
                projects: None,
                status: StatusFilter::Active,
                tags: None,
                mentions: None,
                related_to: None,
                updated_after: None,
                updated_before: None,
                limit: 40,
            },
            &Reader::HUMAN,
        )
        .unwrap();
        assert_eq!(answer.items, expected.items);
    }

    #[test]
    fn the_kinds_and_the_projects_apply() {
        let (conn, corpus) = corpus();
        let only_c = AskInput {
            kinds: vec![Kind::Task],
            limit: Some(1),
            ..input("logscanner")
        };
        assert_eq!(ids(&run(&conn, 40, &only_c).unwrap()), [corpus.a]);
        let mut plan = input("logscanner");
        plan.kinds = vec![Kind::Plan];
        assert!(run(&conn, 40, &plan).unwrap().items.is_empty());
        let mut project = input("logscanner");
        project.projects = Some(vec!["nope".to_string()]);
        assert!(run(&conn, 40, &project).unwrap().items.is_empty());
    }

    #[test]
    fn limit_none_is_max_blocks_and_a_big_limit_is_100() {
        let (conn, _) = corpus();
        let answer = run(&conn, 2, &input("logscanner")).unwrap();
        assert_eq!(answer.blocks, 2);
        assert!(answer.truncated);
        let mut big = input("logscanner");
        big.limit = Some(5000);
        let answer = run(&conn, 40, &big).unwrap();
        assert_eq!(answer.blocks, 3);
    }

    #[test]
    fn the_two_errors() {
        let (conn, _) = corpus();
        for question in ["", "   "] {
            let error = run(&conn, 40, &input(question)).unwrap_err();
            assert_eq!(error.code, ErrorCode::InvalidArgument);
            assert_eq!(error.details["field"], "question");
        }
        let mut zero = input("logscanner");
        zero.limit = Some(0);
        let error = run(&conn, 40, &zero).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert_eq!(error.details["field"], "limit");
    }

    #[test]
    fn the_relations_are_between_inside_outside_and_dangling() {
        let (conn, corpus) = corpus();
        // `a` and `b` are in the answer; `c` and `d` are outside.
        let mut input = input("logscanner");
        input.limit = Some(2);
        let answer = run(&conn, 40, &input).unwrap();
        assert_eq!(
            relations(&answer),
            [
                // Between two items of the answer, one time, as stored.
                ("blocked-by".to_string(), corpus.a, corpus.b, None),
                // To an item outside.
                ("blocked-by".to_string(), corpus.a, corpus.d, Some(corpus.d)),
                // Dangling: no item at the end.
                ("blocked-by".to_string(), corpus.a, 9999, None),
                // From an item outside, after the relations that start at `a`.
                ("blocked-by".to_string(), corpus.c, corpus.a, Some(corpus.c)),
            ]
        );
        let outside = answer.relations[1].outside.as_ref().unwrap();
        assert_eq!(outside.kind, Kind::Task);
        assert_eq!(outside.title, format!("Title {}", corpus.d));
        assert_eq!(outside.status.as_str(), status(Kind::Task, 0));
    }

    #[test]
    fn the_answer_is_a_fallback_with_its_reason() {
        let (conn, _) = corpus();
        let answer = run(&conn, 40, &input("nothing-here")).unwrap();
        assert!(answer.items.is_empty() && answer.relations.is_empty());
        assert!(answer.fallback);
        assert_eq!(answer.fallback_reason.as_deref(), Some("no_llm"));
    }

    #[test]
    fn the_json_forms() {
        let (conn, _) = corpus();
        let input: AskInput = serde_json::from_str(r#"{"question":"the cache"}"#).unwrap();
        assert_eq!(
            input,
            AskInput {
                question: "the cache".to_string(),
                kinds: Vec::new(),
                projects: None,
                limit: None,
            }
        );
        assert_eq!(
            serde_json::to_value(&input).unwrap(),
            serde_json::json!({ "question": "the cache", "kinds": [] })
        );
        let full: AskInput =
            serde_json::from_str(r#"{"question":"q","kinds":["task"],"projects":["a"],"limit":5}"#)
                .unwrap();
        assert_eq!(
            (full.limit, full.kinds.clone()),
            (Some(5), vec![Kind::Task])
        );
        assert!(serde_json::from_str::<AskInput>(r#"{"question":"q","other":1}"#).is_err());
        assert!(serde_json::from_str::<AskInput>(r#"{"kinds":["task"]}"#).is_err());

        let answer = run(&conn, 40, &full).unwrap();
        let value = serde_json::to_value(&answer).unwrap();
        let mut keys: Vec<&str> = value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "blocks",
                "fallback",
                "fallback_reason",
                "items",
                "relations",
                "truncated"
            ]
        );
        assert_eq!(value["fallback"], true);
        assert_eq!(value["fallback_reason"], "no_llm");
        assert_eq!(value["relations"], serde_json::json!([]));
        let back: AskAnswer = serde_json::from_value(value).unwrap();
        assert_eq!(back, answer);

        let relation = AskRelation {
            type_: RelationType("blocked-by".to_string()),
            from: 1,
            to: 2,
            outside: Some(Box::new(ItemRef {
                id: 2,
                kind: Kind::Task,
                title: "Two".to_string(),
                status: Status("Initial".to_string()),
            })),
        };
        let value = serde_json::to_value(&relation).unwrap();
        assert_eq!(value["type"], "blocked-by");
        assert_eq!(value["outside"]["title"], "Two");
        assert_eq!(
            serde_json::from_value::<AskRelation>(value).unwrap(),
            relation
        );
        assert!(
            serde_json::from_value::<AskRelation>(
                serde_json::json!({ "type": "x", "from": 1, "to": 2, "outside": null, "n": 1 })
            )
            .is_err()
        );
    }
}
