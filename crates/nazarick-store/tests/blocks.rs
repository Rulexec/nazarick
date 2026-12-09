//! The tests of the repository of the blocks and of the maintenance of the full-text index:
//! the rows `blocks` and `index` of the table of tests of the plan of phase 2.
//!
//! Each test uses a database file in a directory of `tempfile::tempdir`.

mod common;

use common::{
    LATER, NOW, count, insert_block, insert_block_row, insert_gate, insert_item, insert_with, list,
    markdowns, read, rowid, rows, write,
};
use nazarick_core::error::{Error, ErrorCode};
use nazarick_core::model::{Block, BlockId, BlockKind, Gap, ItemId, Origin};
use nazarick_store::repo::{blocks, index, items};
use nazarick_store::store::Store;
use rusqlite::OptionalExtension;
use serde_json::json;

/// The agent that wrote some of the blocks of the tests.
fn agent() -> Origin {
    Origin::Agent {
        name: "ada".to_string(),
        workspace: "ws".to_string(),
        branch: "main".to_string(),
    }
}

/// The changes of a block: each part is `None`, apart from the parts of `change`.
fn changes(change: impl FnOnce(&mut blocks::BlockChanges)) -> blocks::BlockChanges {
    let mut changes = blocks::BlockChanges {
        markdown: None,
        kind: None,
        gap_before: None,
        gate_id: None,
        origin: None,
        now: LATER.to_string(),
    };
    change(&mut changes);
    changes
}

/// The changes of an item: each part is `None`, apart from the parts of `change`.
fn item_changes(change: impl FnOnce(&mut items::ItemChanges)) -> items::ItemChanges {
    let mut changes = items::ItemChanges {
        slug: None,
        title: None,
        project: None,
        status: None,
        fields: None,
        source: None,
        now: LATER.to_string(),
    };
    change(&mut changes);
    changes
}

/// The changes that set the fields to `fields`.
fn fields(fields: serde_json::Value) -> items::ItemChanges {
    item_changes(|changes| {
        changes.fields = Some(serde_json::from_value(fields).unwrap());
    })
}

/// The number of index rows of `fts_words` that match `query`.
fn words(store: &Store, query: &str) -> i64 {
    count(
        store,
        "SELECT COUNT(*) FROM fts_words WHERE fts_words MATCH ?1",
        query,
    )
}

/// The number of index rows of `fts_trigram` that match `query`.
fn trigrams(store: &Store, query: &str) -> i64 {
    count(
        store,
        "SELECT COUNT(*) FROM fts_trigram WHERE fts_trigram MATCH ?1",
        query,
    )
}

/// The `df` of the term `term` of a table of the vocabulary, or `None` when the table has
/// no row for the term.
fn df(store: &Store, table: &str, column: &str, term: &str) -> Option<i64> {
    let sql = format!("SELECT df FROM {table} WHERE {column} = ?1");
    read(store, |conn| {
        Ok(conn
            .query_row(&sql, [term], |row| row.get(0))
            .optional()
            .unwrap())
    })
}

/// The title and the two meta columns of the index row of the block `block_id` in
/// `fts_words`.
fn head(store: &Store, block_id: &BlockId) -> (String, String, String) {
    read(store, |conn| {
        Ok(conn
            .query_row(
                "SELECT title, meta_high, meta_low FROM fts_words WHERE block_id = ?1",
                [&block_id.0],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap())
    })
}

/// The body and the stems of the index row of the block `block_id` in `fts_words`.
fn body(store: &Store, block_id: &BlockId) -> (String, String) {
    read(store, |conn| {
        Ok(conn
            .query_row(
                "SELECT body, stems FROM fts_words WHERE block_id = ?1",
                [&block_id.0],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap())
    })
}

/// The mentions of the block `block_id` in the order of the text.
fn mentions(store: &Store, block_id: &BlockId) -> Vec<String> {
    read(store, |conn| {
        let mut stmt = conn
            .prepare("SELECT mention FROM block_mentions WHERE block_id = ?1 ORDER BY mention")
            .unwrap();
        let mentions = stmt
            .query_map([&block_id.0], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<String>>>()
            .unwrap();
        Ok(mentions)
    })
}

/// The positions of the blocks of the page of the item, in the order of the positions.
fn positions(store: &Store, item: ItemId) -> Vec<i64> {
    list(store, item)
        .into_iter()
        .map(|block| block.position)
        .collect()
}

/// The error of the deletion of the block `block_id`.
fn error_of_delete(store: &Store, block_id: &BlockId) -> Error {
    store
        .write(1, |tx, _| blocks::delete(tx, block_id))
        .unwrap_err()
}

#[test]
fn insert_reads_each_column_and_the_page_is_in_the_order_of_the_positions() {
    let db = common::open();
    let store = &db.store;
    let item = insert_item(store, "store", "The Store", json!({}));
    let gate = insert_gate(store, "login");

    let heading = insert_block(store, item.id, 0, BlockKind::Heading, "## Store");
    let paragraph = insert_with(
        store,
        item.id,
        1,
        BlockKind::Paragraph,
        "The text.",
        |new| {
            new.gap_before = Gap::Blank;
            new.gate_id = Some(gate);
            new.origin = agent();
        },
    );
    let list_item = insert_block(store, item.id, 2, BlockKind::ListItem, "- one");

    // The function returns the block with each column.
    assert_eq!(paragraph.item_id, item.id);
    assert_eq!(paragraph.position, 1);
    assert_eq!(paragraph.kind, BlockKind::Paragraph);
    assert_eq!(paragraph.gap_before, Gap::Blank);
    assert_eq!(paragraph.gate.as_deref(), Some("login"));
    assert_eq!(paragraph.origin, agent());
    assert_eq!(paragraph.created_at, NOW);
    assert_eq!(paragraph.updated_at, NOW);
    assert_eq!(heading.gate, None);
    assert_eq!(heading.origin, Origin::Human);

    // The reads.
    let page = vec![heading.clone(), paragraph.clone(), list_item.clone()];
    assert_eq!(list(store, item.id), page);
    assert_eq!(
        read(store, |conn| blocks::list_ids(conn, item.id)),
        [
            heading.id.clone(),
            paragraph.id.clone(),
            list_item.id.clone()
        ]
    );
    assert_eq!(
        read(store, |conn| blocks::get(conn, &paragraph.id)),
        Some(paragraph.clone())
    );
    // `get_many` gives the blocks in the order of the ids and leaves out an unknown id.
    let unknown = BlockId("zzzz9999".to_string());
    assert_eq!(
        read(store, |conn| {
            blocks::get_many(
                conn,
                &[list_item.id.clone(), unknown.clone(), heading.id.clone()],
            )
        }),
        [list_item.clone(), heading.clone()]
    );
    assert_eq!(
        read(store, |conn| blocks::first(conn, item.id)),
        Some(heading.clone())
    );
    assert_eq!(read(store, |conn| blocks::first(conn, ItemId(99))), None);
    assert!(read(store, |conn| blocks::id_exists(conn, &heading.id)));
    assert!(!read(store, |conn| blocks::id_exists(conn, &unknown)));
}

#[test]
fn a_block_in_the_middle_moves_the_positions_up() {
    let db = common::open();
    let store = &db.store;
    let item = insert_item(store, "store", "The Store", json!({}));
    insert_block(store, item.id, 0, BlockKind::Heading, "# Top");
    insert_block(store, item.id, 1, BlockKind::Paragraph, "Intro");
    insert_block(store, item.id, 2, BlockKind::Paragraph, "Details");
    assert_eq!(positions(store, item.id), [0, 1, 2]);

    let middle = insert_block(store, item.id, 1, BlockKind::Heading, "## Middle");

    assert_eq!(middle.position, 1);
    assert_eq!(positions(store, item.id), [0, 1, 2, 3]);
    assert_eq!(
        markdowns(store, item.id),
        ["# Top", "## Middle", "Intro", "Details"]
    );

    // `headings_before` gives the headings below the position, in order.
    for (position, expected) in [
        (0, vec![]),
        (1, vec!["# Top"]),
        (2, vec!["# Top", "## Middle"]),
        (4, vec!["# Top", "## Middle"]),
    ] {
        assert_eq!(
            read(store, |conn| blocks::headings_before(
                conn, item.id, position
            )),
            expected
        );
    }

    // A position above the number of the blocks puts the block at the end of the page.
    let last = insert_block(store, item.id, 99, BlockKind::Paragraph, "Last");
    assert_eq!(last.position, 4);
    assert_eq!(positions(store, item.id), [0, 1, 2, 3, 4]);

    // A position below 0 puts the block at the start of the page.
    let first = insert_block(store, item.id, -5, BlockKind::Paragraph, "Start");
    assert_eq!(first.position, 0);
    assert_eq!(markdowns(store, item.id)[..2], ["Start", "# Top"]);
    assert_eq!(positions(store, item.id), [0, 1, 2, 3, 4, 5]);
}

#[test]
fn replace_changes_each_column_of_the_block() {
    let db = common::open();
    let store = &db.store;
    let item = insert_item(store, "store", "The Store", json!({}));
    let gate = insert_gate(store, "login");
    let block = insert_block(store, item.id, 0, BlockKind::Paragraph, "Old text.");

    write(store, |tx| {
        blocks::replace(
            tx,
            &block.id,
            changes(|changes| {
                changes.markdown = Some("New text.".to_string());
                changes.kind = Some(BlockKind::ListItem);
                changes.gap_before = Some(Gap::Quote);
                changes.gate_id = Some(Some(gate));
                changes.origin = Some(Origin::Import {
                    source: "md".to_string(),
                });
            }),
        )
    });

    let changed = Block {
        markdown: "New text.".to_string(),
        kind: BlockKind::ListItem,
        gap_before: Gap::Quote,
        gate: Some("login".to_string()),
        origin: Origin::Import {
            source: "md".to_string(),
        },
        updated_at: LATER.to_string(),
        ..block.clone()
    };
    assert_eq!(
        read(store, |conn| blocks::get(conn, &block.id)),
        Some(changed)
    );

    // A part that is `None` does not change. `gate_id` `Some(None)` removes the gate.
    write(store, |tx| {
        blocks::replace(
            tx,
            &block.id,
            changes(|changes| changes.gate_id = Some(None)),
        )
    });
    let changed = read(store, |conn| blocks::get(conn, &block.id)).unwrap();
    assert_eq!(changed.gate, None);
    assert_eq!(changed.markdown, "New text.");
    assert_eq!(changed.created_at, NOW);
    assert_eq!(changed.updated_at, LATER);
}

#[test]
fn delete_moves_the_positions_down() {
    let db = common::open();
    let store = &db.store;
    let item = insert_item(store, "store", "The Store", json!({}));
    let top = insert_block(store, item.id, 0, BlockKind::Heading, "# Top");
    let intro = insert_block(store, item.id, 1, BlockKind::Paragraph, "Intro");
    let details = insert_block(store, item.id, 2, BlockKind::Paragraph, "Details");
    let other = insert_item(store, "other", "Other", json!({}));
    let elsewhere = insert_block(store, other.id, 0, BlockKind::Paragraph, "Elsewhere");

    write(store, |tx| blocks::delete(tx, &intro.id));

    // The positions are 0 to 1, and the other page does not change.
    assert_eq!(markdowns(store, item.id), ["# Top", "Details"]);
    assert_eq!(positions(store, item.id), [0, 1]);
    assert_eq!(list(store, item.id)[1].id, details.id);
    assert_eq!(list(store, other.id), [elsewhere]);
    assert_eq!(read(store, |conn| blocks::get(conn, &intro.id)), None);
    assert_eq!(rows(store, "blocks"), 3);

    // The deletion of the first block moves the next block to the position 0.
    write(store, |tx| blocks::delete(tx, &top.id));
    assert_eq!(
        list(store, item.id),
        [Block {
            position: 0,
            ..details
        }]
    );

    // The deletion of the last block of a page leaves no block.
    let last = list(store, item.id).remove(0).id;
    write(store, |tx| blocks::delete(tx, &last));
    assert!(list(store, item.id).is_empty());
    assert_eq!(read(store, |conn| blocks::first(conn, item.id)), None);
}

#[test]
fn the_functions_of_a_gate_give_the_blocks_and_the_count() {
    let db = common::open();
    let store = &db.store;
    let one = insert_item(store, "one", "One", json!({}));
    let two = insert_item(store, "two", "Two", json!({}));
    let login = insert_gate(store, "login");
    let gated = insert_with(store, one.id, 0, BlockKind::Paragraph, "Gated", |new| {
        new.gate_id = Some(login);
    });
    let also_gated = insert_with(
        store,
        two.id,
        0,
        BlockKind::Paragraph,
        "Also gated",
        |new| {
            new.gate_id = Some(login);
        },
    );
    let free = insert_block(store, two.id, 1, BlockKind::Paragraph, "Free");
    assert_eq!(gated.gate.as_deref(), Some("login"));

    assert_eq!(
        read(store, |conn| blocks::list_by_gate(conn, login)),
        [gated.clone(), also_gated.clone()]
    );
    assert_eq!(read(store, |conn| blocks::count_by_gate(conn, login)), 2);

    // `set_gate` sets and removes the gate. The other columns do not change.
    write(store, |tx| blocks::set_gate(tx, &free.id, Some(login)));
    write(store, |tx| blocks::set_gate(tx, &also_gated.id, None));
    assert_eq!(read(store, |conn| blocks::count_by_gate(conn, login)), 2);
    assert_eq!(
        read(store, |conn| blocks::get(conn, &free.id)),
        Some(Block {
            gate: Some("login".to_string()),
            ..free.clone()
        })
    );
    assert_eq!(
        read(store, |conn| blocks::get(conn, &also_gated.id)),
        Some(Block {
            gate: None,
            ..also_gated.clone()
        })
    );
}

#[test]
fn a_block_that_the_database_does_not_have_gives_not_found() {
    let db = common::open();
    let store = &db.store;
    let unknown = BlockId("zzzz9999".to_string());

    for error in [
        error_of_delete(store, &unknown),
        store
            .write(1, |tx, _| blocks::replace(tx, &unknown, changes(|_| {})))
            .unwrap_err(),
        store
            .write(1, |tx, _| blocks::set_gate(tx, &unknown, None))
            .unwrap_err(),
    ] {
        assert_eq!(error.code, ErrorCode::NotFound, "{}", error.message);
    }
}

#[test]
fn after_index_block_match_finds_a_word_a_stem_an_identifier_and_a_substring() {
    let db = common::open();
    let store = &db.store;
    let item = insert_item(store, "store", "The Store", json!({}));
    let markdown = "Running `PRINTER-2256` needs Configuration.";
    let rowid = insert_block_row(store, item.id, 0, "index001", markdown);
    let columns = index::columns(&item, &item.tags, 0, markdown);
    assert_eq!(columns.body, "running printer 2256 needs configuration");
    assert_eq!(columns.stems, "run printer 2256 need configur");
    assert_eq!(columns.identifiers, "printer2256 printer 2256");

    // The block has no index row before `index_block`.
    assert_eq!(words(store, "running"), 0);

    write(store, |tx| index::index_block(tx, rowid, &columns));

    // A word of the surface.
    assert_eq!(words(store, "running"), 1);
    // A stem: only the column `stems` has it.
    assert_eq!(words(store, "stems: configur"), 1);
    assert_eq!(words(store, "body: configur"), 0);
    assert_eq!(words(store, "stems: need"), 1);
    assert_eq!(words(store, "body: need"), 0);
    // An identifier: only the column `identifiers` has the full text.
    assert_eq!(words(store, "identifiers: printer2256"), 1);
    assert_eq!(words(store, "body: printer2256"), 0);
    // A substring of 3 characters or more, with the trigram index.
    assert_eq!(trigrams(store, "nfig"), 1);
    assert_eq!(trigrams(store, "pri"), 1);
    assert_eq!(trigrams(store, "\"needs configuration\""), 1);
    assert_eq!(words(store, "nfig"), 0);

    // The index rows have the rowid of the block, and the column `block_id`.
    assert_eq!(
        count(
            store,
            "SELECT COUNT(*) FROM fts_words WHERE rowid = ?1",
            rowid
        ),
        1
    );
    assert_eq!(
        count(
            store,
            "SELECT COUNT(*) FROM fts_trigram WHERE rowid = ?1",
            rowid
        ),
        1
    );
    assert_eq!(
        count(
            store,
            "SELECT COUNT(*) FROM fts_words WHERE block_id = ?1",
            "index001"
        ),
        1
    );
}

#[test]
fn after_unindex_block_the_same_queries_find_nothing() {
    let db = common::open();
    let store = &db.store;
    let item = insert_item(store, "store", "The Store", json!({}));
    let markdown = "Running `PRINTER-2256` needs Configuration.";
    let rowid = insert_block_row(store, item.id, 0, "index001", markdown);
    write(store, |tx| {
        index::index_block(tx, rowid, &index::columns(&item, &[], 0, markdown))
    });
    assert_eq!(words(store, "running"), 1);

    write(store, |tx| index::unindex_block(tx, rowid));

    assert_eq!(words(store, "running"), 0);
    assert_eq!(words(store, "stems: configur"), 0);
    assert_eq!(words(store, "identifiers: printer2256"), 0);
    assert_eq!(words(store, "store"), 0);
    assert_eq!(trigrams(store, "nfig"), 0);
    assert_eq!(rows(store, "fts_words"), 0);
    assert_eq!(rows(store, "fts_trigram"), 0);
    // The vocabulary has no word of the index row.
    assert_eq!(rows(store, "vocab"), 0);
    assert_eq!(rows(store, "vocab_stems"), 0);
    // A block without an index row gives no error.
    write(store, |tx| index::unindex_block(tx, rowid));
}

#[test]
fn vocab_counts_the_index_rows_that_have_a_word_and_removes_a_row_with_df_0() {
    let db = common::open();
    let store = &db.store;
    let item = insert_item(store, "store", "The Store", json!({}));
    // The word `water` is two times in the first block.
    let first = insert_block_row(store, item.id, 0, "index001", "Running needs water. Water!");
    let second = insert_block_row(store, item.id, 1, "index002", "Sleeping needs water.");
    write(store, |tx| {
        index::index_block(
            tx,
            first,
            &index::columns(&item, &[], 0, "Running needs water. Water!"),
        )
    });

    // An index row counts a word one time.
    assert_eq!(df(store, "vocab", "term", "water"), Some(1));
    assert_eq!(df(store, "vocab", "term", "needs"), Some(1));
    assert_eq!(df(store, "vocab", "term", "running"), Some(1));
    assert_eq!(df(store, "vocab_stems", "stem", "need"), Some(1));
    assert_eq!(df(store, "vocab_stems", "stem", "run"), Some(1));

    write(store, |tx| {
        index::index_block(
            tx,
            second,
            &index::columns(&item, &[], 1, "Sleeping needs water."),
        )
    });
    assert_eq!(df(store, "vocab", "term", "water"), Some(2));
    assert_eq!(df(store, "vocab", "term", "needs"), Some(2));
    assert_eq!(df(store, "vocab", "term", "running"), Some(1));
    assert_eq!(df(store, "vocab", "term", "sleeping"), Some(1));
    assert_eq!(df(store, "vocab_stems", "stem", "need"), Some(2));

    // `df` decreases to 1 for the shared words. A word of one index row is removed.
    write(store, |tx| index::unindex_block(tx, first));
    assert_eq!(df(store, "vocab", "term", "water"), Some(1));
    assert_eq!(df(store, "vocab", "term", "needs"), Some(1));
    assert_eq!(df(store, "vocab", "term", "running"), None);
    assert_eq!(df(store, "vocab_stems", "stem", "need"), Some(1));
    assert_eq!(df(store, "vocab_stems", "stem", "run"), None);

    // The last index row that has a word leaves: `df` decreases to 0 and the row is removed.
    write(store, |tx| index::unindex_block(tx, second));
    assert_eq!(df(store, "vocab", "term", "water"), None);
    assert_eq!(df(store, "vocab", "term", "needs"), None);
    assert_eq!(df(store, "vocab_stems", "stem", "need"), None);
    assert_eq!(rows(store, "vocab"), 0);
    assert_eq!(rows(store, "vocab_stems"), 0);
}

#[test]
fn after_a_replace_the_old_words_are_gone() {
    let db = common::open();
    let store = &db.store;
    let item = insert_item(store, "store", "The Store", json!({}));
    let block = insert_block(
        store,
        item.id,
        0,
        BlockKind::Paragraph,
        "The old words are here.",
    );
    let rowid = read(store, |conn| rowid(conn, &block.id.0));
    assert_eq!(words(store, "old"), 1);
    assert_eq!(df(store, "vocab", "term", "old"), Some(1));

    write(store, |tx| {
        blocks::replace(
            tx,
            &block.id,
            changes(|changes| changes.markdown = Some("The new text is here.".to_string())),
        )
    });

    assert_eq!(words(store, "old"), 0);
    assert_eq!(words(store, "new"), 1);
    assert_eq!(df(store, "vocab", "term", "old"), None);
    assert_eq!(df(store, "vocab", "term", "new"), Some(1));
    // The block still has one index row, with the rowid of the block.
    assert_eq!(rows(store, "fts_words"), 1);
    assert_eq!(
        count(
            store,
            "SELECT COUNT(*) FROM fts_words WHERE rowid = ?1",
            rowid
        ),
        1
    );
    assert_eq!(trigrams(store, "\"new text\""), 1);
    assert_eq!(trigrams(store, "old"), 0);

    // A change of the origin or of the gate does not change the index.
    write(store, |tx| {
        blocks::replace(
            tx,
            &block.id,
            changes(|changes| {
                changes.origin = Some(Origin::Import {
                    source: "md".to_string(),
                });
                changes.gate_id = Some(None);
            }),
        )
    });
    assert_eq!(rows(store, "fts_words"), 1);
    assert_eq!(words(store, "new"), 1);
    assert_eq!(df(store, "vocab", "term", "new"), Some(1));

    // The same Markdown again changes nothing.
    write(store, |tx| {
        blocks::replace(
            tx,
            &block.id,
            changes(|changes| changes.markdown = Some("The new text is here.".to_string())),
        )
    });
    assert_eq!(rows(store, "fts_words"), 1);
    assert_eq!(df(store, "vocab", "term", "new"), Some(1));
}

#[test]
fn the_mentions_rows_follow_the_block() {
    let db = common::open();
    let store = &db.store;
    let item = insert_item(store, "store", "The Store", json!({}));
    let block = insert_block(
        store,
        item.id,
        0,
        BlockKind::Paragraph,
        "See `PRINTER-2256` and `src/app.rs`.",
    );
    assert_eq!(mentions(store, &block.id), ["PRINTER-2256", "src/app.rs"]);

    // A replace with a new Markdown takes the old mentions out and puts the new ones in.
    write(store, |tx| {
        blocks::replace(
            tx,
            &block.id,
            changes(|changes| {
                changes.markdown =
                    Some("See [the pull request](https://example.org/pr/12).".to_string())
            }),
        )
    });
    assert_eq!(mentions(store, &block.id), ["https://example.org/pr/12"]);
    assert_eq!(rows(store, "block_mentions"), 1);

    // A replace without a change of the Markdown keeps the mentions.
    write(store, |tx| {
        blocks::replace(
            tx,
            &block.id,
            changes(|changes| changes.kind = Some(BlockKind::Quote)),
        )
    });
    assert_eq!(mentions(store, &block.id), ["https://example.org/pr/12"]);

    write(store, |tx| blocks::delete(tx, &block.id));
    assert_eq!(rows(store, "block_mentions"), 0);
}

#[test]
fn the_title_and_the_meta_columns_are_in_the_index_row_of_the_first_block_only() {
    let db = common::open();
    let store = &db.store;
    let item = insert_item(
        store,
        "store",
        "The Store",
        json!({"when_to_read": "Before an auth change", "description": "The session expires"}),
    );
    write(store, |tx| {
        items::set_tags(tx, item.id, &["rust".to_string()])
    });
    let first = insert_block(store, item.id, 0, BlockKind::Paragraph, "First.");
    let second = insert_block(store, item.id, 1, BlockKind::Paragraph, "Second.");

    let title = (
        "the store".to_string(),
        "before an auth change".to_string(),
        "the session expires store rust".to_string(),
    );
    assert_eq!(head(store, &first.id), title);
    assert_eq!(
        head(store, &second.id),
        (String::new(), String::new(), String::new())
    );
    assert_eq!(
        body(store, &first.id),
        ("first".to_string(), "first".to_string())
    );
    // The raw text is in the trigram index, in lowercase.
    assert_eq!(trigrams(store, "\"the store\""), 1);
    assert_eq!(trigrams(store, "auth ch"), 1);
    assert_eq!(trigrams(store, "rust"), 1);
    // A word of the title counts one time for the index row.
    assert_eq!(df(store, "vocab", "term", "the"), Some(1));
    assert_eq!(df(store, "vocab", "term", "expires"), Some(1));

    // A new block at the position 0 takes the title and the meta columns. The old first
    // block loses them and keeps the columns of its body.
    let new_first = insert_block(store, item.id, 0, BlockKind::Heading, "# Page");
    assert_eq!(new_first.position, 0);
    assert_eq!(head(store, &new_first.id), title);
    assert_eq!(
        head(store, &first.id),
        (String::new(), String::new(), String::new())
    );
    assert_eq!(
        body(store, &first.id),
        ("first".to_string(), "first".to_string())
    );
    assert_eq!(df(store, "vocab", "term", "the"), Some(1));
    assert_eq!(words(store, "page"), 1);

    // A block at another position has no title.
    insert_block(store, item.id, 2, BlockKind::Paragraph, "Third.");
    assert_eq!(rows(store, "fts_words"), 4);
    assert_eq!(df(store, "vocab", "term", "the"), Some(1));

    // The deletion of the first block gives the title and the meta columns to the new first
    // block.
    write(store, |tx| blocks::delete(tx, &new_first.id));
    assert_eq!(head(store, &first.id), title);
    assert_eq!(df(store, "vocab", "term", "the"), Some(1));
    assert_eq!(words(store, "page"), 0);
}

#[test]
fn a_change_of_the_item_changes_the_index_row_of_its_first_block() {
    let db = common::open();
    let store = &db.store;
    let item = insert_item(
        store,
        "store",
        "The Store",
        json!({"when_to_read": "Before auth", "description": "The session expires"}),
    );
    write(store, |tx| {
        items::set_tags(tx, item.id, &["rust".to_string()])
    });
    let first = insert_block(store, item.id, 0, BlockKind::Paragraph, "First paragraph.");
    let second = insert_block(store, item.id, 1, BlockKind::Paragraph, "Second paragraph.");
    let head_of = |title: &str, meta_high: &str, meta_low: &str| {
        (
            title.to_string(),
            meta_high.to_string(),
            meta_low.to_string(),
        )
    };
    assert_eq!(
        head(store, &first.id),
        head_of("the store", "before auth", "the session expires store rust")
    );

    // The title.
    write(store, |tx| {
        items::update_versioned(
            tx,
            item.id,
            1,
            item_changes(|changes| changes.title = Some("The New Title".to_string())),
        )
    });
    assert_eq!(head(store, &first.id).0, "the new title");
    assert_eq!(df(store, "vocab", "term", "new"), Some(1));
    assert_eq!(df(store, "vocab", "term", "title"), Some(1));

    // The slug: its words are in `meta_low`.
    write(store, |tx| {
        items::update_versioned(
            tx,
            item.id,
            2,
            item_changes(|changes| changes.slug = Some("other-slug".to_string())),
        )
    });
    assert_eq!(
        head(store, &first.id),
        head_of(
            "the new title",
            "before auth",
            "the session expires other slug rust"
        )
    );
    assert_eq!(df(store, "vocab", "term", "store"), None);

    // A meta field.
    write(store, |tx| {
        items::update_versioned(
            tx,
            item.id,
            3,
            fields(json!({"when_to_read": "Always", "description": "Changed"})),
        )
    });
    assert_eq!(
        head(store, &first.id),
        head_of("the new title", "always", "changed other slug rust")
    );
    assert_eq!(df(store, "vocab", "term", "session"), None);
    assert_eq!(df(store, "vocab", "term", "always"), Some(1));
    // The trigram index has the raw text, with the words of the slug.
    assert_eq!(trigrams(store, "\"changed other slug\""), 1);
    assert_eq!(trigrams(store, "\"session expires\""), 0);

    // The tags.
    write(store, |tx| {
        items::set_tags(tx, item.id, &["sqlite".to_string()])
    });
    assert_eq!(
        head(store, &first.id),
        head_of("the new title", "always", "changed other slug sqlite")
    );
    assert_eq!(df(store, "vocab", "term", "rust"), None);
    assert_eq!(df(store, "vocab", "term", "sqlite"), Some(1));

    // The columns of the body do not change, the other block has no title, and the counts
    // of the stems do not change.
    assert_eq!(
        body(store, &first.id),
        ("first paragraph".to_string(), "first paragraph".to_string())
    );
    assert_eq!(
        head(store, &second.id),
        (String::new(), String::new(), String::new())
    );
    assert_eq!(df(store, "vocab_stems", "stem", "paragraph"), Some(2));
    assert_eq!(words(store, "paragraph"), 2);
    assert_eq!(rows(store, "fts_words"), 2);
}

#[test]
fn item_mentions_follow_code_paths() {
    let db = common::open();
    let store = &db.store;
    let item = insert_item(
        store,
        "store",
        "The Store",
        json!({"code_paths": ["src/a.rs", "src/b.rs"]}),
    );
    let other = insert_item(
        store,
        "other",
        "Other",
        json!({"code_paths": ["src/other.rs"]}),
    );
    let mentions_of = |item: ItemId| -> Vec<String> {
        read(store, |conn| {
            let mut stmt = conn
                .prepare("SELECT mention FROM item_mentions WHERE item_id = ?1 ORDER BY mention")
                .unwrap();
            let mentions = stmt
                .query_map([item.0], |row| row.get(0))
                .unwrap()
                .collect::<rusqlite::Result<Vec<String>>>()
                .unwrap();
            Ok(mentions)
        })
    };

    // The insert of an item puts the mentions.
    assert_eq!(mentions_of(item.id), ["src/a.rs", "src/b.rs"]);

    // A change of the fields puts the mentions of the new `code_paths`.
    write(store, |tx| {
        items::update_versioned(tx, item.id, 1, fields(json!({"code_paths": ["src/c.rs"]})))
    });
    assert_eq!(mentions_of(item.id), ["src/c.rs"]);

    // A value that is not a text is not a mention.
    write(store, |tx| {
        items::update_versioned(
            tx,
            item.id,
            2,
            fields(json!({"code_paths": ["src/d.rs", 7, "src/e.rs"]})),
        )
    });
    assert_eq!(mentions_of(item.id), ["src/d.rs", "src/e.rs"]);

    // The mentions of the other item do not change.
    assert_eq!(mentions_of(other.id), ["src/other.rs"]);
    assert_eq!(rows(store, "item_mentions"), 3);
}

#[test]
fn an_item_without_a_block_has_no_index_row_after_a_change() {
    let db = common::open();
    let store = &db.store;
    let item = insert_item(store, "store", "The Store", json!({}));
    write(store, |tx| {
        items::set_tags(tx, item.id, &["rust".to_string()])
    });
    write(store, |tx| {
        items::update_versioned(
            tx,
            item.id,
            1,
            item_changes(|changes| changes.title = Some("New".to_string())),
        )
    });
    assert_eq!(rows(store, "fts_words"), 0);
    assert_eq!(rows(store, "vocab"), 0);

    // The first block of the item gets the current title and the current tags.
    let block = insert_block(store, item.id, 0, BlockKind::Paragraph, "Text.");
    assert_eq!(
        head(store, &block.id),
        ("new".to_string(), String::new(), "store rust".to_string())
    );
}
