//! The lexical search (FR-30 to FR-32): the 9 steps of the plan.

use std::collections::{HashMap, HashSet};

use nazarick_core::blocks::heading_text;
use nazarick_core::config::SearchConfig;
use nazarick_core::error::{Error, Result};
use nazarick_core::model::{BlockId, ItemId, Kind, Origin, Status};
use nazarick_core::schema::Schema;
use nazarick_store::error_map::SqlResultExt;
use nazarick_store::repo::blocks::headings_before;
use nazarick_text::Analyzer;
use rusqlite::Connection;
use serde_json::to_string;

use crate::candidates::{Column, candidates, filter_blocks, intersect, validate};
use crate::query::{parse_query, resolve_typos};
use crate::rank::block_score;
use crate::snippet::make_snippet;
use crate::types::{Hit, How, ItemHits, MAX_LIMIT, Matched, Reader, SearchInput, SearchResults};
use crate::verify::{Verified, read_index_rows, verify_term};

/// A candidate that has a verified match for each term.
struct VerifiedBlock {
    /// The rowid of the block.
    rowid: i64,
    /// The match of each term, in the order of the terms.
    matches: Vec<Verified>,
    /// The `bm25` of its best candidate among the terms.
    bm25: f64,
}

/// The data of an item, as the database has them.
#[derive(Clone)]
struct ItemData {
    /// The kind of the item.
    kind: String,
    /// The slug of the item.
    slug: String,
    /// The title of the item.
    title: String,
    /// The status of the item.
    status: String,
    /// The name of the project of the item, or `None`.
    project: Option<String>,
    /// The time of the last change of the item.
    updated_at: String,
}

/// The data of a verified block, as the database has it.
#[derive(Clone)]
struct BlockData {
    /// The id of the block.
    id: String,
    /// The id of the item.
    item_id: i64,
    /// The position of the block in its page.
    position: i64,
    /// The Markdown of the block.
    markdown: String,
    /// Who wrote the block.
    origin: Origin,
    /// The label of the gate of the block, or `None`.
    gate: Option<String>,
    /// `true` when the gate of the block is open.
    gate_open: bool,
}

/// A verified block with its score.
struct ScoredBlock {
    /// The data of the block.
    data: BlockData,
    /// The match of each term, in the order of the terms.
    matches: Vec<Verified>,
    /// The score of the block.
    score: f64,
}

/// The verified blocks of one item, the best first.
struct ItemBlocks {
    /// The id of the item.
    id: i64,
    /// The data of the item.
    item: ItemData,
    /// The blocks of the item, the best first.
    blocks: Vec<ScoredBlock>,
}

impl ItemBlocks {
    /// The score of the item: the score of its best block.
    fn score(&self) -> f64 {
        self.blocks[0].score
    }
}

/// `phantom_for_you` (FR-19): the block is phantom, and the reader has neither the branch
/// of the origin of the block nor the gate of the block.
fn is_phantom_for_you(origin: &Origin, gate: Option<&str>, reader: &Reader) -> bool {
    let same_branch = match origin {
        Origin::Agent { branch, .. } => reader.has_branch(branch),
        Origin::Human | Origin::Import { .. } => false,
    };
    !(same_branch || reader.has_gate(gate))
}

/// Reads the data of the blocks with the rowids `rowids` in one query. The result has one
/// entry for each block that the database has.
fn read_block_data(
    conn: &Connection,
    rowids: &[i64],
) -> Result<HashMap<i64, (BlockData, ItemData)>> {
    let json = to_string(rowids)
        .map_err(|error| Error::internal(format!("the rowids of the blocks: {error}")))?;
    let mut statement = conn
        .prepare(
            "SELECT b.rowid, b.id, b.item_id, b.position, b.markdown, b.origin, \
                    g.label, g.state, \
                    i.kind, i.slug, i.title, i.status, i.project, i.updated_at \
             FROM blocks b \
             JOIN items i ON i.id = b.item_id \
             LEFT JOIN gates g ON g.id = b.gate_id \
             WHERE b.rowid IN (SELECT value FROM json_each(?1))",
        )
        .internal()?;
    let rows = statement
        .query_map([&json], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, Option<String>>(7)?,
                row.get::<_, String>(8)?,
                row.get::<_, String>(9)?,
                row.get::<_, String>(10)?,
                row.get::<_, String>(11)?,
                row.get::<_, Option<String>>(12)?,
                row.get::<_, String>(13)?,
            ))
        })
        .internal()?;
    let mut data = HashMap::new();
    for row in rows {
        let (
            rowid,
            id,
            item_id,
            position,
            markdown,
            origin,
            gate,
            gate_state,
            kind,
            slug,
            title,
            status,
            project,
            updated_at,
        ) = row.internal()?;
        let origin: Origin = serde_json::from_str(&origin)
            .map_err(|error| Error::internal(format!("the origin of the block {id}: {error}")))?;
        data.insert(
            rowid,
            (
                BlockData {
                    id,
                    item_id,
                    position,
                    markdown,
                    origin,
                    gate_open: gate.is_some() && gate_state.as_deref() == Some("open"),
                    gate,
                },
                ItemData {
                    kind,
                    slug,
                    title,
                    status,
                    project,
                    updated_at,
                },
            ),
        );
    }
    Ok(data)
}

/// The lexical search (FR-30 to FR-32): the 9 steps of the plan.
pub fn search(
    conn: &Connection,
    schema: &Schema,
    config: &SearchConfig,
    input: &SearchInput,
    reader: &Reader,
) -> Result<SearchResults> {
    // 1. Validate.
    validate(schema, input)?;
    let limit = (input.limit.min(MAX_LIMIT) as usize).max(1);

    // 2. Parse and resolve.
    let analyzer = Analyzer::new();
    let raw_terms = parse_query(&analyzer, &input.query);
    let terms = resolve_typos(&analyzer, conn, &raw_terms)?;
    if terms.is_empty() {
        return Err(Error::invalid("query", "query has no word"));
    }

    // 3. Candidate sets.
    let sets = candidates(conn, schema, config, input, reader, &terms)?;
    let best = sets
        .iter()
        .flatten()
        .map(|candidate| candidate.bm25)
        .fold(0.0_f64, |best, bm25| best.min(bm25));

    // 4. Filter sets.
    let allowed = filter_blocks(conn, input)?;

    // 5. Intersect.
    let mut rowids = intersect(&sets);
    if let Some(allowed) = &allowed {
        let allowed: HashSet<i64> = allowed.iter().copied().collect();
        rowids.retain(|rowid| allowed.contains(rowid));
    }

    // 6. Verify.
    let rows = read_index_rows(conn, &rowids)?;
    let mut verified_blocks = Vec::new();
    for (rowid, row) in rowids.iter().zip(&rows) {
        let matches: Option<Vec<Verified>> = terms
            .iter()
            .map(|term| verify_term(term, row))
            .collect::<Option<Vec<_>>>();
        let Some(matches) = matches else {
            continue;
        };
        let bm25 = sets
            .iter()
            .flatten()
            .filter(|candidate| candidate.rowid == *rowid)
            .map(|candidate| candidate.bm25)
            .fold(f64::INFINITY, |value, bm25| value.min(bm25));
        verified_blocks.push(VerifiedBlock {
            rowid: *rowid,
            matches,
            bm25,
        });
    }

    // 7. Read the data of the verified blocks in one query.
    let verified_rowids: Vec<i64> = verified_blocks.iter().map(|block| block.rowid).collect();
    let data = read_block_data(conn, &verified_rowids)?;

    // 8. Score, 9. the flags.
    let mut groups: Vec<ItemBlocks> = Vec::new();
    let mut group_of: HashMap<i64, usize> = HashMap::new();
    for verified in &verified_blocks {
        let Some((block_data, item_data)) = data.get(&verified.rowid) else {
            continue;
        };
        let kind = Kind::parse(&item_data.kind).ok_or_else(|| {
            Error::internal(format!(
                "the kind `{}` of the item {} is not a kind",
                item_data.kind, block_data.item_id
            ))
        })?;
        let status = Status(item_data.status.clone());
        let terminal = schema.is_terminal(kind, &status);
        let columns: Vec<(Column, How)> = verified
            .matches
            .iter()
            .map(|found| (found.column, found.how.clone()))
            .collect();
        let score = block_score(&columns, verified.bm25, best, terminal, &config.weights);
        let group = match group_of.get(&block_data.item_id) {
            Some(index) => *index,
            None => {
                groups.push(ItemBlocks {
                    id: block_data.item_id,
                    item: item_data.clone(),
                    blocks: Vec::new(),
                });
                let index = groups.len() - 1;
                group_of.insert(block_data.item_id, index);
                index
            }
        };
        groups[group].blocks.push(ScoredBlock {
            data: block_data.clone(),
            matches: verified.matches.clone(),
            score,
        });
    }

    // 10. Group and cut.
    for group in &mut groups {
        group.blocks.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then(a.data.position.cmp(&b.data.position))
        });
    }
    groups.sort_by(|a, b| {
        b.score()
            .total_cmp(&a.score())
            .then_with(|| b.item.updated_at.cmp(&a.item.updated_at))
            .then(a.id.cmp(&b.id))
    });
    let truncated = groups.iter().map(|group| group.blocks.len()).sum::<usize>() > limit;
    let mut items: Vec<ItemHits> = Vec::new();
    let mut kept = 0usize;
    'outer: for group in &groups {
        let mut hits = Vec::new();
        for block in &group.blocks {
            if kept == limit {
                if hits.is_empty() {
                    break 'outer;
                }
                break;
            }
            // 11. Flags, path and snippet.
            let data = &block.data;
            // The heading path has the text of each heading, not its Markdown.
            let heading_path = headings_before(conn, ItemId(data.item_id), data.position)?
                .into_iter()
                .map(|heading| heading_text(&heading))
                .collect::<Vec<_>>();
            let matched: Vec<Matched> = terms
                .iter()
                .zip(&block.matches)
                .map(|(term, match_)| Matched {
                    term: term.text.clone(),
                    how: match_.how.clone(),
                })
                .collect();
            let (snippet, snippet_truncated) = make_snippet(&analyzer, &data.markdown, &matched);
            hits.push(Hit {
                id: BlockId(data.id.clone()),
                heading_path,
                snippet,
                truncated: snippet_truncated,
                score: block.score,
                matched,
                gate: data.gate.clone(),
                origin: data.origin.clone(),
                phantom: data.gate_open,
                phantom_for_you: data.gate_open
                    && is_phantom_for_you(&data.origin, data.gate.as_deref(), reader),
            });
            kept += 1;
        }
        if !hits.is_empty() {
            let item = &group.item;
            let kind = Kind::parse(&item.kind).ok_or_else(|| {
                Error::internal(format!("the kind `{}` is not a kind", item.kind))
            })?;
            items.push(ItemHits {
                id: ItemId(group.id),
                kind,
                slug: item.slug.clone(),
                title: item.title.clone(),
                status: Status(item.status.clone()),
                project: item.project.clone(),
                score: group.score(),
                blocks: hits,
            });
        }
    }

    Ok(SearchResults {
        items,
        blocks: kept,
        truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use nazarick_core::error::ErrorCode;
    use nazarick_core::model::StatusFilter;
    use rusqlite::params;

    use crate::candidates::tests::{insert_index, insert_item, open_db, schema, status, terminal};

    /// Puts a block with its index row, and gives the id of the block. `title` and `body`
    /// are the words of the index, `stems` its stems. The Markdown of the block is `body`
    /// with its real case: `markdown`.
    fn block(
        conn: &Connection,
        item_id: i64,
        position: i64,
        markdown: &str,
        title: &str,
        body: &str,
        stems: &str,
    ) -> String {
        insert_index(
            conn,
            item_id,
            position,
            [title, "", "", body, stems, ""],
            [
                title.to_lowercase(),
                String::new(),
                String::new(),
                markdown.to_lowercase(),
            ],
        );
        conn.execute(
            "UPDATE blocks SET markdown = ?2 WHERE id = ?1",
            params![format!("block-{item_id}-{position}"), markdown],
        )
        .unwrap();
        format!("block-{item_id}-{position}")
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

    /// The results of the search of `input` by the human.
    fn run(conn: &Connection, input: &SearchInput) -> SearchResults {
        search(
            conn,
            &schema(),
            &SearchConfig::default(),
            input,
            &Reader::HUMAN,
        )
        .unwrap()
    }

    /// The ids of the blocks of the results.
    fn ids(results: &SearchResults) -> Vec<String> {
        results
            .items
            .iter()
            .flat_map(|item| item.blocks.iter().map(|hit| hit.id.0.clone()))
            .collect()
    }

    /// Puts a task with one block that has the word `word`, and gives the id of the item.
    fn task_with_word(conn: &Connection, word: &str, item_status: &str) -> i64 {
        let item = insert_item(conn, "task", item_status, None);
        block(conn, item, 0, word, "", word, word);
        item
    }

    #[test]
    fn two_terms_give_only_the_blocks_that_have_both() {
        let conn = open_db();
        let task = insert_item(&conn, "task", &status("task", 0), None);
        let both = block(
            &conn,
            task,
            0,
            "The widget opens the Logscanner.",
            "",
            "the widget opens the logscanner",
            "the widget open the logscann",
        );
        block(&conn, task, 1, "A widget.", "", "a widget", "a widget");

        let results = run(&conn, &input("widget logscanner"));
        assert_eq!(results.blocks, 1);
        assert_eq!(ids(&results), vec![both]);
        let hit = &results.items[0].blocks[0];
        assert_eq!(hit.matched.len(), 2);
        assert_eq!(hit.matched[0].term, "widget");
        assert_eq!(hit.matched[0].how, How::Exact);
        assert_eq!(hit.matched[1].term, "logscanner");
        assert_eq!(hit.matched[1].how, How::Exact);
        assert_eq!(hit.snippet, "The ==widget== opens the ==Logscanner==.");
    }

    #[test]
    fn a_substring_finds_a_part_of_a_word() {
        let conn = open_db();
        let task = insert_item(&conn, "task", &status("task", 0), None);
        let logscanner = block(
            &conn,
            task,
            0,
            "See the Logscanner here.",
            "",
            "see the logscanner here",
            "see the logscann here",
        );
        block(
            &conn,
            task,
            1,
            "See the widget here.",
            "",
            "see the widget here",
            "",
        );

        let results = run(&conn, &input("logsc"));
        assert_eq!(ids(&results), vec![logscanner]);
        assert_eq!(results.items[0].blocks[0].matched[0].how, How::Substring);
        assert_eq!(
            results.items[0].blocks[0].snippet,
            "See the ==Logsc==anner here."
        );
    }

    #[test]
    fn a_typo_gives_the_word_of_the_vocabulary() {
        let conn = open_db();
        conn.execute("INSERT INTO vocab (term, df) VALUES ('logscanner', 3)", [])
            .unwrap();
        let task = insert_item(&conn, "task", &status("task", 0), None);
        block(
            &conn,
            task,
            0,
            "Open the Logscanner here.",
            "",
            "open the logscanner here",
            "open the logscann here",
        );
        let results = run(&conn, &input("logscanr"));
        assert_eq!(results.blocks, 1);
        assert_eq!(
            results.items[0].blocks[0].matched,
            vec![Matched {
                term: "logscanr".to_string(),
                how: How::Typo("logscanner".to_string()),
            }]
        );
    }

    #[test]
    fn the_block_with_the_word_in_the_title_is_first() {
        let conn = open_db();
        let task = insert_item(&conn, "task", &status("task", 0), None);
        let title = block(&conn, task, 0, "A guide.", "Logscanner guide", "", "");
        block(
            &conn,
            task,
            1,
            "Open the logscanner here.",
            "",
            "open the logscanner here",
            "open the logscann here",
        );
        let results = run(&conn, &input("logscanner"));
        assert_eq!(results.items.len(), 1);
        assert_eq!(ids(&results)[0], title);
        let blocks = &results.items[0].blocks;
        assert!(blocks[0].score > blocks[1].score);
    }

    #[test]
    fn an_archived_item_is_below_a_live_item() {
        let conn = open_db();
        let live = task_with_word(&conn, "logscanner", &status("task", 0));
        let old = task_with_word(&conn, "logscanner", &terminal("task"));
        let input = SearchInput {
            status: StatusFilter::All,
            ..input("logscanner")
        };
        let results = run(&conn, &input);
        assert_eq!(results.items.len(), 2);
        assert_eq!(results.items[0].id, ItemId(live));
        assert_eq!(results.items[1].id, ItemId(old));
        assert!(results.items[1].score < results.items[0].score);
    }

    #[test]
    fn the_limit_cuts_the_blocks() {
        let conn = open_db();
        let task = insert_item(&conn, "task", &status("task", 0), None);
        for position in 0..120 {
            block(
                &conn,
                task,
                position,
                "open the logscanner here",
                "",
                "open the logscanner here",
                "open the logscann here",
            );
        }
        let few = SearchInput {
            limit: 20,
            ..input("logscanner")
        };
        let results = run(&conn, &few);
        assert_eq!(results.blocks, 20);
        assert_eq!(ids(&results).len(), 20);
        assert!(results.truncated);

        let many = SearchInput {
            limit: 1000,
            ..input("logscanner")
        };
        let results = run(&conn, &many);
        assert_eq!(results.blocks, 100);
        assert_eq!(ids(&results).len(), 100);
        assert!(results.truncated);
    }

    #[test]
    fn a_block_with_an_open_gate_is_phantom() {
        let conn = open_db();
        conn.execute(
            "INSERT INTO gates (label, state, created_at) VALUES ('gated', 'open', 'x'), \
             ('done', 'released', 'x')",
            [],
        )
        .unwrap();
        let task = insert_item(&conn, "task", &status("task", 0), None);
        let open = block(
            &conn,
            task,
            0,
            "Open the logscanner here.",
            "",
            "open the logscanner here",
            "open the logscann here",
        );
        let released = block(
            &conn,
            task,
            1,
            "The logscanner is here.",
            "",
            "the logscanner is here",
            "the logscann is here",
        );
        let origin = r#"{"agent":"printer","workspace":"ws","branch":"feat/search"}"#;
        conn.execute(
            "UPDATE blocks SET gate_id = (SELECT id FROM gates WHERE label = 'gated'), \
             origin = ?1 WHERE id = ?2",
            params![origin, open],
        )
        .unwrap();
        conn.execute(
            "UPDATE blocks SET gate_id = (SELECT id FROM gates WHERE label = 'done') \
             WHERE id = ?1",
            [&released],
        )
        .unwrap();

        let results = run(&conn, &input("logscanner"));
        assert_eq!(results.items.len(), 1);
        let hits = &results.items[0].blocks;
        let gated = hits
            .iter()
            .find(|hit| hit.id.0 == open)
            .expect("the gated block is in the results");
        let done = hits
            .iter()
            .find(|hit| hit.id.0 == released)
            .expect("the released block is in the results");
        assert!(gated.phantom);
        assert!(gated.phantom_for_you);
        assert_eq!(gated.gate.as_deref(), Some("gated"));
        assert!(matches!(gated.origin, Origin::Agent { .. }));
        assert!(!done.phantom);
        assert!(!done.phantom_for_you);

        let on_branch = Reader {
            branch: Some("feat/search".to_string()),
            ..Reader::HUMAN
        };
        let results = search(
            &conn,
            &schema(),
            &SearchConfig::default(),
            &input("logscanner"),
            &on_branch,
        )
        .unwrap();
        let gated = &results.items[0].blocks[0];
        assert!(gated.phantom);
        assert!(!gated.phantom_for_you);

        let with_gate = Reader {
            gate: Some("gated".to_string()),
            ..Reader::HUMAN
        };
        let results = search(
            &conn,
            &schema(),
            &SearchConfig::default(),
            &input("logscanner"),
            &with_gate,
        )
        .unwrap();
        let gated = &results.items[0].blocks[0];
        assert!(gated.phantom);
        assert!(!gated.phantom_for_you);
    }

    #[test]
    fn the_heading_path_has_the_headings_above() {
        let conn = open_db();
        let task = insert_item(&conn, "task", &status("task", 0), None);
        block(&conn, task, 0, "## Setup", "Logscanner", "", "");
        conn.execute(
            "UPDATE blocks SET kind = 'heading' WHERE id = ?1",
            [format!("block-{task}-0")],
        )
        .unwrap();
        let paragraph = block(
            &conn,
            task,
            1,
            "Open the logscanner here.",
            "",
            "open the logscanner here",
            "open the logscann here",
        );
        let results = run(&conn, &input("logscanner"));
        let hits = &results.items[0].blocks;
        assert_eq!(hits.len(), 2);
        let hit = hits.iter().find(|hit| hit.id.0 == paragraph).unwrap();
        assert_eq!(hit.heading_path, vec!["Setup"]);
        let heading = hits.iter().find(|hit| hit.id.0 != paragraph).unwrap();
        assert!(heading.heading_path.is_empty());
        assert_eq!(results.items[0].id, ItemId(task));
    }

    #[test]
    fn the_filters_of_the_items_and_of_the_blocks_apply() {
        let conn = open_db();
        let tagged = insert_item(&conn, "task", &status("task", 0), Some("nazarick"));
        let other = insert_item(&conn, "task", &status("task", 0), None);
        let first = block(
            &conn,
            tagged,
            0,
            "The logscanner is here.",
            "",
            "the logscanner is here",
            "the logscann is here",
        );
        let second = block(
            &conn,
            tagged,
            1,
            "The logscanner is open.",
            "",
            "the logscanner is open",
            "the logscann is open",
        );
        block(
            &conn,
            other,
            0,
            "The logscanner is far.",
            "",
            "the logscanner is far",
            "the logscann is far",
        );
        conn.execute(
            "INSERT INTO item_tags (item_id, tag) VALUES (?1, 'search')",
            [tagged],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO block_mentions (mention, block_id) VALUES ('#a', ?1)",
            [&first],
        )
        .unwrap();

        let unknown = SearchInput {
            projects: Some(vec!["no-such-project".to_string()]),
            ..input("logscanner")
        };
        let results = run(&conn, &unknown);
        assert!(results.items.is_empty());
        assert_eq!(results.blocks, 0);
        assert!(!results.truncated);

        let tags = SearchInput {
            tags: Some(vec!["search".to_string()]),
            ..input("logscanner")
        };
        assert_eq!(ids(&run(&conn, &tags)), vec![first.clone(), second]);
        let tags = SearchInput {
            tags: Some(vec!["other".to_string()]),
            ..input("logscanner")
        };
        assert!(run(&conn, &tags).items.is_empty());

        let mentions = SearchInput {
            mentions: Some(vec!["#a".to_string()]),
            ..input("logscanner")
        };
        assert_eq!(ids(&run(&conn, &mentions)), vec![first]);
    }

    #[test]
    fn a_long_block_gives_a_snippet() {
        let conn = open_db();
        let task = insert_item(&conn, "task", &status("task", 0), None);
        let mut markdown = String::new();
        while markdown.len() < 900 {
            markdown.push_str("open the panel here and read the text ");
        }
        markdown.push_str("then the logscanner opens.");
        let body = markdown.to_lowercase();
        let long = block(&conn, task, 0, &markdown, "", &body, "");
        let results = run(&conn, &input("logscanner"));
        let hit = &results.items[0].blocks[0];
        assert_eq!(hit.id.0, long);
        assert!(hit.truncated);
        assert!(hit.snippet.replace("==", "").chars().count() <= 400);
        assert!(hit.snippet.contains("==logscanner=="));
    }

    #[test]
    fn the_errors_of_validate_come_through() {
        let conn = open_db();
        let bad = SearchInput {
            kinds: Vec::new(),
            ..input("logscanner")
        };
        let error = search(
            &conn,
            &schema(),
            &SearchConfig::default(),
            &bad,
            &Reader::HUMAN,
        )
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert_eq!(error.details["field"], "query");

        let bad = SearchInput {
            limit: 0,
            ..input("logscanner")
        };
        let error = search(
            &conn,
            &schema(),
            &SearchConfig::default(),
            &bad,
            &Reader::HUMAN,
        )
        .unwrap_err();
        assert_eq!(error.details["field"], "limit");

        for query in ["   ", "... ---"] {
            let error = search(
                &conn,
                &schema(),
                &SearchConfig::default(),
                &input(query),
                &Reader::HUMAN,
            )
            .unwrap_err();
            assert_eq!(error.code, ErrorCode::InvalidArgument);
            assert_eq!(error.details["field"], "query", "{query:?}");
        }
    }
}
