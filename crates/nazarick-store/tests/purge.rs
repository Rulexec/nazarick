//! The tests of the purge of the items: the row `purge` of the table of tests of the plan
//! of phase 2.
//!
//! Each test uses a database file in a directory of `tempfile::tempdir`. The rows of the
//! relations, of the dangling relations and of the history are inserted by hand: another
//! module of the repository reads them.

mod common;

use common::{NOW, count, insert_block, insert_item, read, rows, write};
use nazarick_core::model::{BlockId, BlockKind, ItemId};
use nazarick_store::error_map::SqlResultExt;
use nazarick_store::repo::{blocks, items, purge, tags};
use nazarick_store::store::Store;
use rusqlite::{OptionalExtension, params};
use serde_json::json;

/// Three items. Each one has blocks with their index rows and their mentions, tags, an
/// import key, an item mention, relations and history rows.
struct Fixture {
    one: ItemId,
    two: ItemId,
    three: ItemId,
    block_of_three: BlockId,
}

/// Makes the three items of the tests of the purge.
fn fixture(store: &Store) -> Fixture {
    let one = insert_item(store, "one", "One", json!({"code_paths": ["src/one.rs"]})).id;
    let two = insert_item(store, "two", "Two", json!({"code_paths": ["src/two.rs"]})).id;
    let three = insert_item(
        store,
        "three",
        "Three",
        json!({"code_paths": ["src/three.rs"]}),
    )
    .id;
    insert_block(
        store,
        one,
        0,
        BlockKind::Paragraph,
        "The alpha block of one.",
    );
    let second_of_one = insert_block(
        store,
        one,
        1,
        BlockKind::Paragraph,
        "See `src/one.rs`, a shared path.",
    )
    .id;
    let block_of_two = insert_block(
        store,
        two,
        0,
        BlockKind::Paragraph,
        "The beta block of two, shared.",
    )
    .id;
    let block_of_three = insert_block(
        store,
        three,
        0,
        BlockKind::Paragraph,
        "The gamma block of three, shared. See `src/three.rs`.",
    )
    .id;

    write(store, |tx| {
        items::set_tags(tx, one, &["rust".to_string(), "shared".to_string()])?;
        items::set_tags(tx, two, &["rust".to_string()])?;
        items::set_tags(tx, three, &["sqlite".to_string()])?;
        for (key, item) in [("one.md", one), ("two.md", two), ("three.md", three)] {
            tx.execute(
                "INSERT INTO import_keys (source, key, item_id, hash) VALUES ('md', ?1, ?2, NULL)",
                params![key, item.0],
            )
            .internal()?;
        }
        // A relation from each item to another item.
        for (from, to) in [(one, two), (two, three), (three, one)] {
            tx.execute(
                "INSERT INTO relations (from_item, type, to_item, created_at)
                 VALUES (?1, 'relates_to', ?2, ?3)",
                params![from.0, to.0, NOW],
            )
            .internal()?;
        }
        // A dangling relation from a purged item, and two from the third item: one to an
        // item that the database does not have, and one to a purged item.
        for (from, to) in [(one.0, 98), (three.0, 99), (three.0, one.0)] {
            tx.execute(
                "INSERT INTO dangling_relations (from_item, type, to_item)
                 VALUES (?1, 'relates_to', ?2)",
                params![from, to],
            )
            .internal()?;
        }
        // An item entry for each item, a block entry for a block of two and of three, and
        // an entry that has a block of one and no item.
        tx.execute(
            "INSERT INTO history (seq, item_id, block_id, operation)
             VALUES (1, ?1, NULL, 'item_create'),
                    (1, ?2, NULL, 'item_create'),
                    (1, ?3, NULL, 'item_create')",
            params![one.0, two.0, three.0],
        )
        .internal()?;
        tx.execute(
            "INSERT INTO history (seq, item_id, block_id, operation)
             VALUES (1, ?1, ?2, 'block_insert'),
                    (1, ?3, ?4, 'block_insert'),
                    (1, NULL, ?5, 'block_insert')",
            params![
                two.0,
                block_of_two.0,
                three.0,
                block_of_three.0,
                second_of_one.0
            ],
        )
        .internal()?;
        Ok(())
    });

    Fixture {
        one,
        two,
        three,
        block_of_three,
    }
}

/// The relations of the table `table`: (from, type, to), in the order of the keys.
fn relations(store: &Store, table: &str) -> Vec<(i64, String, i64)> {
    read(store, |conn| {
        let mut stmt = conn
            .prepare(&format!(
                "SELECT from_item, type, to_item FROM {table}
                 ORDER BY from_item, type, to_item"
            ))
            .unwrap();
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        Ok(rows)
    })
}

/// The history rows: (item, block, operation), in the order of the ids.
fn history(store: &Store) -> Vec<(Option<i64>, Option<String>, String)> {
    read(store, |conn| {
        let mut stmt = conn
            .prepare("SELECT item_id, block_id, operation FROM history ORDER BY id")
            .unwrap();
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        Ok(rows)
    })
}

/// The `df` of a word of the vocabulary, or `None` when the table has no row for it.
fn df(store: &Store, term: &str) -> Option<i64> {
    read(store, |conn| {
        Ok(conn
            .query_row("SELECT df FROM vocab WHERE term = ?1", [term], |row| {
                row.get(0)
            })
            .optional()
            .unwrap())
    })
}

/// The number of index rows that match `query`.
fn words(store: &Store, query: &str) -> i64 {
    count(
        store,
        "SELECT COUNT(*) FROM fts_words WHERE fts_words MATCH ?1",
        query,
    )
}

#[test]
fn delete_items_removes_each_row_of_the_two_items_and_keeps_the_rows_of_the_third() {
    let db = common::open();
    let store = &db.store;
    let f = fixture(store);
    assert_eq!(rows(store, "fts_words"), 4);
    // `block` is in three bodies. `shared` is in three bodies and in a tag of the first
    // item.
    assert_eq!(df(store, "block"), Some(3));
    assert_eq!(df(store, "shared"), Some(4));

    write(store, |tx| purge::delete_items(tx, &[f.one, f.two]));

    // The items.
    assert_eq!(read(store, items::all_ids), [f.three]);

    // The blocks, with their index rows and the counts of the vocabulary.
    assert_eq!(rows(store, "blocks"), 1);
    assert_eq!(
        read(store, |conn| blocks::list_ids(conn, f.three)),
        std::slice::from_ref(&f.block_of_three)
    );
    assert_eq!(rows(store, "fts_words"), 1);
    assert_eq!(rows(store, "fts_trigram"), 1);
    assert_eq!(words(store, "gamma"), 1);
    assert_eq!(words(store, "alpha"), 0);
    assert_eq!(words(store, "beta"), 0);
    assert_eq!(df(store, "block"), Some(1));
    assert_eq!(df(store, "shared"), Some(1));
    assert_eq!(df(store, "alpha"), None);

    // The mentions of the blocks and of the items.
    assert_eq!(rows(store, "block_mentions"), 1);
    assert_eq!(
        count(
            store,
            "SELECT COUNT(*) FROM block_mentions WHERE block_id = ?1",
            &f.block_of_three.0
        ),
        1
    );
    assert_eq!(rows(store, "item_mentions"), 1);
    assert_eq!(
        count(
            store,
            "SELECT COUNT(*) FROM item_mentions WHERE item_id = ?1",
            f.three.0
        ),
        1
    );

    // The tags.
    assert_eq!(rows(store, "item_tags"), 1);
    assert_eq!(read(store, |conn| tags::of_item(conn, f.three)), ["sqlite"]);
    assert_eq!(
        read(store, |conn| tags::item_ids_with_tags(
            conn,
            &["rust".to_string()]
        )),
        Vec::<ItemId>::new()
    );

    // The import keys.
    assert_eq!(
        count(
            store,
            "SELECT COUNT(*) FROM import_keys WHERE item_id = ?1",
            f.three.0
        ),
        1
    );
    assert_eq!(rows(store, "import_keys"), 1);

    // The relations. A relation to a purged item leaves too. The dangling relation of the
    // third item to an unknown item stays.
    assert_eq!(relations(store, "relations"), []);
    assert_eq!(
        relations(store, "dangling_relations"),
        [(f.three.0, "relates_to".to_string(), 99)]
    );

    // The history rows: the rows of the items, and the rows of their blocks.
    assert_eq!(
        history(store),
        [
            (Some(f.three.0), None, "item_create".to_string()),
            (
                Some(f.three.0),
                Some(f.block_of_three.0.clone()),
                "block_insert".to_string()
            ),
        ]
    );
    // The transactions stay.
    assert_eq!(rows(store, "transactions"), 9);
}

#[test]
fn after_a_purge_a_new_item_gets_an_id_higher_than_each_old_id() {
    let db = common::open();
    let store = &db.store;
    let one = insert_item(store, "one", "One", json!({})).id;
    let two = insert_item(store, "two", "Two", json!({})).id;
    let three = insert_item(store, "three", "Three", json!({})).id;
    assert_eq!((one.0, two.0, three.0), (1, 2, 3));

    write(store, |tx| purge::delete_items(tx, &[one, two]));

    let four = insert_item(store, "four", "Four", json!({}));
    assert!(four.id.0 > three.0 && four.id.0 > two.0 && four.id.0 > one.0);
    assert_eq!(four.id.0, 4);

    // The purge of an item without blocks and of an empty list changes nothing else.
    write(store, |tx| purge::delete_items(tx, &[three]));
    write(store, |tx| purge::delete_items(tx, &[]));
    assert_eq!(rows(store, "items"), 1);
    assert_eq!(rows(store, "fts_words"), 0);
    assert_eq!(rows(store, "vocab"), 0);
    assert_eq!(rows(store, "vocab_stems"), 0);

    let five = insert_item(store, "five", "Five", json!({}));
    assert_eq!(five.id.0, 5);
    assert_eq!(read(store, items::all_ids), [four.id, five.id]);
}
