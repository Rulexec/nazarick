//! The repository of the relations: `relations` and `dangling_relations`.

mod common;

use common::{NOW, insert_item, read, rows, write};
use nazarick_core::error::{Error, ErrorCode};
use nazarick_core::model::{ItemId, RelationType};
use nazarick_store::repo::relations::{self, Direction, RelationRow};
use nazarick_store::store::Store;

/// The type `see-also`.
fn see_also() -> RelationType {
    RelationType("see-also".to_string())
}

/// The row of a relation that is in `relations`.
fn row(from: ItemId, type_: &str, to: ItemId, direction: Direction) -> RelationRow {
    RelationRow {
        from,
        type_: RelationType(type_.to_string()),
        to,
        direction,
        dangling: false,
    }
}

/// The row of a relation that is in `dangling_relations`.
fn dangling_row(from: ItemId, type_: &str, to: ItemId, direction: Direction) -> RelationRow {
    RelationRow {
        dangling: true,
        ..row(from, type_, to, direction)
    }
}

fn both(store: &Store, id: ItemId) -> Vec<RelationRow> {
    read(store, |conn| relations::both(conn, id))
}

fn reachable(store: &Store, id: ItemId, depth: u8) -> Vec<RelationRow> {
    read(store, |conn| relations::reachable(conn, id, depth))
}

fn dangling(store: &Store, id: ItemId) -> Vec<RelationRow> {
    read(store, |conn| relations::dangling(conn, id))
}

/// Each relation of the table `relations`.
fn all(store: &Store) -> Vec<RelationRow> {
    read(store, relations::all)
}

/// Adds a relation in one write.
fn add(store: &Store, from: ItemId, type_: &str, to: ItemId) {
    write(store, |tx| {
        relations::add(tx, from, &RelationType(type_.to_string()), to, NOW)
    })
}

/// Adds a dangling relation in one write.
fn add_dangling(store: &Store, from: ItemId, type_: &str, to: ItemId) {
    write(store, |tx| {
        relations::add_dangling(tx, from, &RelationType(type_.to_string()), to)
    })
}

/// Moves the dangling relations to the item `to` in one write.
fn take_dangling(store: &Store, to: ItemId) -> Vec<(ItemId, RelationType)> {
    write(store, |tx| relations::take_dangling(tx, to, NOW))
}

#[test]
fn both_gives_each_direction_one_time_and_remove_takes_the_relation_out() {
    let db = common::open();
    let store = &db.store;
    let a = insert_item(store, "a", "A", serde_json::json!({})).id;
    let b = insert_item(store, "b", "B", serde_json::json!({})).id;
    let c = insert_item(store, "c", "C", serde_json::json!({})).id;

    add(store, a, "see-also", b);
    add(store, a, "blocked-by", c);
    add(store, c, "see-also", a);

    // The relations that have `a` as the from item come first, in the order of the type
    // and of the to item, then the relations that have `a` as the to item.
    assert_eq!(
        both(store, a),
        vec![
            row(a, "blocked-by", c, Direction::Out),
            row(a, "see-also", b, Direction::Out),
            row(c, "see-also", a, Direction::In),
        ]
    );
    assert_eq!(
        read(store, |conn| relations::outgoing(conn, a)),
        vec![
            row(a, "blocked-by", c, Direction::Out),
            row(a, "see-also", b, Direction::Out)
        ]
    );
    assert_eq!(
        read(store, |conn| relations::incoming(conn, a)),
        vec![row(c, "see-also", a, Direction::In)]
    );
    assert_eq!(both(store, b), vec![row(a, "see-also", b, Direction::In)]);
    assert!(both(store, ItemId(9999)).is_empty());

    // A relation of an item with itself is on the two sides: it comes one time.
    add(store, b, "see-also", b);
    assert_eq!(
        both(store, b),
        vec![
            row(b, "see-also", b, Direction::Out),
            row(a, "see-also", b, Direction::In),
        ]
    );

    // A relation that exists is not an error, and it does not add a row.
    add(store, a, "see-also", b);
    assert_eq!(rows(store, "relations"), 4);

    // The remove takes the relation out.
    write(store, |tx| {
        relations::remove(tx, a, &RelationType("blocked-by".to_string()), c)
    });
    assert_eq!(
        both(store, a),
        vec![
            row(a, "see-also", b, Direction::Out),
            row(c, "see-also", a, Direction::In)
        ]
    );

    // The remove of a relation that does not exist changes nothing.
    write(store, |tx| {
        relations::remove(tx, a, &RelationType("blocked-by".to_string()), c)
    });
    write(store, |tx| {
        relations::remove(tx, a, &RelationType("see-also".to_string()), c)
    });
    assert_eq!(rows(store, "relations"), 3);
}

#[test]
fn a_relation_to_an_item_that_the_database_does_not_have_is_an_error() {
    let db = common::open();
    let store = &db.store;
    let a = insert_item(store, "a", "A", serde_json::json!({})).id;

    let error = store
        .write(1, |tx, _| {
            relations::add(tx, a, &see_also(), ItemId(9999), NOW)
        })
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Internal);
    assert_eq!(rows(store, "relations"), 0);
}

#[test]
fn reachable_where_stops_at_the_item_that_the_condition_refuses() {
    let db = common::open();
    let store = &db.store;
    let a = insert_item(store, "a", "A", serde_json::json!({})).id;
    let b = insert_item(store, "b", "B", serde_json::json!({})).id;
    let c = insert_item(store, "c", "C", serde_json::json!({})).id;

    // a -> b, b -> c, c -> a.
    add(store, a, "see-also", b);
    add(store, b, "see-also", c);
    add(store, c, "see-also", a);
    // A dangling relation from `a`: its target is not in the database, thus the condition
    // does not read it.
    let missing = ItemId(9999);
    add_dangling(store, a, "see-also", missing);

    // The condition refuses nothing: the result is the result of `reachable`.
    let all = read(store, |conn| {
        relations::reachable_where(conn, a, 2, &mut |_| Ok(true))
    });
    assert_eq!(
        all,
        vec![
            row(a, "see-also", b, Direction::Out),
            dangling_row(a, "see-also", missing, Direction::Out),
            row(c, "see-also", a, Direction::In),
            row(b, "see-also", c, Direction::Out),
        ]
    );
    assert_eq!(reachable(store, a, 2), all);

    // The condition refuses `b`: the traversal does not go through it, and the relations that
    // touch it (`a -> b` and `b -> c`) are not in the result. The condition reads `b` (the
    // relation `a -> b`) and `c` (the relation `c -> a`); then, from `c`, it reads `a` again
    // (the relation `c -> a` comes back to the start) and `b` again (the relation `b -> c`):
    // the caller of `reachable_where` checks the start item before the traversal.
    let mut asked = Vec::new();
    let kept = read(store, |conn| {
        relations::reachable_where(conn, a, 2, &mut |id| {
            asked.push(id);
            Ok(id != b)
        })
    });
    assert_eq!(
        kept,
        vec![
            dangling_row(a, "see-also", missing, Direction::Out),
            row(c, "see-also", a, Direction::In),
        ]
    );
    assert_eq!(asked, vec![b, c, a, b]);
}

#[test]
fn reachable_gives_the_relations_of_the_items_at_depth_1_and_at_depth_2() {
    let db = common::open();
    let store = &db.store;
    let a = insert_item(store, "a", "A", serde_json::json!({})).id;
    let b = insert_item(store, "b", "B", serde_json::json!({})).id;
    let c = insert_item(store, "c", "C", serde_json::json!({})).id;
    let d = insert_item(store, "d", "D", serde_json::json!({})).id;

    // a -> b, c -> b, c -> d, d -> a.
    add(store, a, "see-also", b);
    add(store, c, "parent-plan", b);
    add(store, c, "blocked-by", d);
    add(store, d, "see-also", a);

    // Depth 0: no step, thus no relation.
    assert!(reachable(store, a, 0).is_empty());

    // Depth 1: the relations of `a` only.
    assert_eq!(
        reachable(store, a, 1),
        vec![
            row(a, "see-also", b, Direction::Out),
            row(d, "see-also", a, Direction::In)
        ]
    );

    // Depth 2: the relations of `b` and of `d` join the result. Each relation is one time:
    // `a -> b` and `d -> a` do not come again from the other side.
    assert_eq!(
        reachable(store, a, 2),
        vec![
            row(a, "see-also", b, Direction::Out),
            row(d, "see-also", a, Direction::In),
            row(c, "parent-plan", b, Direction::In),
            row(c, "blocked-by", d, Direction::In),
        ]
    );

    // Depth 3 reaches `c`, whose relations are all in the result.
    assert_eq!(reachable(store, a, 3), reachable(store, a, 2));

    // From `c`, depth 1 gives the relations that touch `c`.
    assert_eq!(
        reachable(store, c, 1),
        vec![
            row(c, "blocked-by", d, Direction::Out),
            row(c, "parent-plan", b, Direction::Out),
        ]
    );
}

#[test]
fn a_dangling_relation_is_shown_with_its_flag() {
    let db = common::open();
    let store = &db.store;
    let a = insert_item(store, "a", "A", serde_json::json!({})).id;
    let b = insert_item(store, "b", "B", serde_json::json!({})).id;
    add(store, a, "see-also", b);

    let missing = ItemId(9999);
    add_dangling(store, a, "has-plan", missing);

    assert_eq!(
        both(store, a),
        vec![
            dangling_row(a, "has-plan", missing, Direction::Out),
            row(a, "see-also", b, Direction::Out),
        ]
    );
    assert_eq!(
        dangling(store, a),
        vec![dangling_row(a, "has-plan", missing, Direction::Out)]
    );
    assert!(dangling(store, b).is_empty());

    // The dangling relation is from the item, and to the item that the database does not
    // have.
    assert_eq!(
        dangling(store, missing),
        vec![dangling_row(a, "has-plan", missing, Direction::In)]
    );
    assert_eq!(rows(store, "dangling_relations"), 1);

    // A dangling row that exists does not change.
    add_dangling(store, a, "has-plan", missing);
    assert_eq!(rows(store, "dangling_relations"), 1);

    // The search does not follow a dangling relation.
    assert_eq!(reachable(store, a, 2), reachable(store, a, 1));
}

#[test]
fn all_gives_each_relation_one_time_in_order_and_no_dangling_relation() {
    let db = common::open();
    let store = &db.store;
    let a = insert_item(store, "a", "A", serde_json::json!({})).id;
    let b = insert_item(store, "b", "B", serde_json::json!({})).id;
    let c = insert_item(store, "c", "C", serde_json::json!({})).id;

    assert!(all(store).is_empty());

    // The order is that of the from item, then of the type, then of the to item.
    add(store, c, "see-also", a);
    add(store, a, "see-also", b);
    add(store, a, "blocked-by", c);
    assert_eq!(
        all(store),
        vec![
            row(a, "blocked-by", c, Direction::Out),
            row(a, "see-also", b, Direction::Out),
            row(c, "see-also", a, Direction::Out),
        ]
    );

    // A dangling relation is not in the result.
    let missing = ItemId(9999);
    add_dangling(store, a, "has-plan", missing);
    assert_eq!(all(store).len(), 3);

    // A relation of an item with itself is one row.
    add(store, b, "see-also", b);
    assert_eq!(all(store).len(), 4);
}

#[test]
fn take_dangling_moves_the_rows_to_relations_when_the_item_exists() {
    let db = common::open();
    let store = &db.store;
    let a = insert_item(store, "a", "A", serde_json::json!({})).id;
    let b = insert_item(store, "b", "B", serde_json::json!({})).id;

    // The item does not exist: nothing moves.
    let coming = ItemId(b.0 + 1);
    add_dangling(store, a, "has-plan", coming);
    assert!(take_dangling(store, coming).is_empty());
    assert_eq!(rows(store, "dangling_relations"), 1);
    assert_eq!(rows(store, "relations"), 0);

    // The item exists: a relation to it that is already in `relations`, and a dangling
    // copy of it.
    let c = insert_item(store, "c", "C", serde_json::json!({})).id;
    assert_eq!(c, coming);
    add(store, b, "see-also", c);
    add_dangling(store, b, "see-also", c);
    add_dangling(store, b, "parent-task", c);

    // The rows move. The dangling copy does not come in the result.
    assert_eq!(
        take_dangling(store, coming),
        vec![
            (a, RelationType("has-plan".to_string())),
            (b, RelationType("parent-task".to_string())),
        ]
    );
    assert_eq!(rows(store, "dangling_relations"), 0);
    assert_eq!(rows(store, "relations"), 3);
    assert_eq!(
        both(store, c),
        vec![
            row(a, "has-plan", c, Direction::In),
            row(b, "parent-task", c, Direction::In),
            row(b, "see-also", c, Direction::In),
        ]
    );
    assert!(dangling(store, a).is_empty());

    // A second call has nothing to move.
    assert!(take_dangling(store, coming).is_empty());
}

#[test]
fn take_dangling_runs_in_the_transaction_of_the_caller() {
    let db = common::open();
    let store = &db.store;
    let a = insert_item(store, "a", "A", serde_json::json!({})).id;
    let b = insert_item(store, "b", "B", serde_json::json!({})).id;
    add_dangling(store, a, "has-plan", b);

    // The write fails after the move: the move rolls back with it.
    let error = store
        .write(1, |tx, _| {
            relations::take_dangling(tx, b, NOW)?;
            Err::<(), _>(Error::internal("the write fails"))
        })
        .unwrap_err();
    assert_eq!(error.message, "the write fails");
    assert_eq!(rows(store, "dangling_relations"), 1);
    assert_eq!(rows(store, "relations"), 0);
}
