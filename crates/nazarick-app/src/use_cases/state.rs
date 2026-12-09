//! The snapshots of the history (decision 24 of the grand plan).
//!
//! `before` and `after` of an entry of the history are each `null` or one object
//! `{"entity": <kind>, "state": <snapshot>}` with the full state of one entity. Thus `restore`
//! and `undo` reverse an entry with its `before` only. The kinds are `item`, `block`,
//! `relation` and `gate`.
//!
//! Each helper of this module makes the snapshot of one entity.

use nazarick_core::error::{Error, Result};
use nazarick_core::model::{Block, BlockId, GateState, Item, ItemId, RelationType};
use nazarick_store::repo::items;
use nazarick_store::rusqlite::Connection;
use serde_json::{Value, json};

/// The kind of the entity of an item.
pub const ITEM: &str = "item";

/// The kind of the entity of a block.
pub const BLOCK: &str = "block";

/// The kind of the entity of a relation.
pub const RELATION: &str = "relation";

/// The kind of the entity of a gate.
pub const GATE: &str = "gate";

/// The snapshot of the entity of the kind `kind` with the state `state`.
pub fn entity(kind: &str, state: Value) -> Value {
    json!({ "entity": kind, "state": state })
}

/// The full state of the item `id`: `id`, `kind`, `slug`, `title`, `project`, `status`,
/// `tags`, `fields`, `source`, `version`, `created_at`, `updated_at` and `deleted_at`. The
/// function gives `not_found` when the database does not have the item.
pub fn item_state(conn: &Connection, id: ItemId) -> Result<Value> {
    let item = items::get(conn, id)?.ok_or_else(|| Error::not_found("item", id))?;
    serde_json::to_value(item).map_err(|error| {
        Error::internal(format!(
            "The store cannot make the snapshot of the item {id}: {error}"
        ))
    })
}

/// The full state of the item `item` with the tags `tags`: the same keys as [`item_state`].
/// The item comes from the caller and not from the database: the writes of an item use it
/// for the working copy of the item while its operations apply. The serialization of an
/// item cannot fail; on an error the snapshot is `null`.
pub fn item_snapshot(item: &Item, tags: &[String]) -> Value {
    let mut item = item.clone();
    item.tags = tags.to_vec();
    serde_json::to_value(item).unwrap_or(Value::Null)
}

/// The full state of the block `block`: `id`, `item_id`, `position`, `kind`, `gap_before`,
/// `markdown`, `gate` (the label of the gate, or `null`), `origin`, `created_at` and
/// `updated_at`.
///
/// The block has each column of its state, because the reads of the store give the label of
/// its gate. The connection is there for the callers that read more.
pub fn block_state(_conn: &Connection, block: &Block) -> Result<Value> {
    serde_json::to_value(block).map_err(|error| {
        Error::internal(format!(
            "The store cannot make the snapshot of the block {}: {error}",
            block.id
        ))
    })
}

/// The full state of the relation from the item `from` to the item `to`, with its type:
/// `{"from": …, "type": …, "to": …}`.
pub fn relation_state(from: ItemId, type_: &RelationType, to: ItemId) -> Value {
    json!({ "from": from, "type": type_, "to": to })
}

/// The state of the gate `label` in the state `state`, with the ids of the blocks that have
/// the gate.
pub fn gate_state(label: &str, state: GateState, block_ids: &[BlockId]) -> Value {
    json!({ "label": label, "state": state, "block_ids": block_ids })
}

#[cfg(test)]
mod tests {
    use super::*;
    use nazarick_core::model::{BlockKind, Gap, Origin, Status};
    use serde_json::Map;

    #[test]
    fn entity_has_the_two_keys() {
        assert_eq!(
            entity(GATE, json!({ "label": "g1" })),
            json!({ "entity": "gate", "state": { "label": "g1" } })
        );
    }

    #[test]
    fn the_state_of_a_block_has_each_column_and_the_label_of_the_gate() {
        let block = Block {
            id: BlockId("abcd1234".to_string()),
            item_id: ItemId(7),
            position: 2,
            kind: BlockKind::Heading,
            gap_before: Gap::Blank,
            markdown: "# Title".to_string(),
            gate: Some("g1".to_string()),
            origin: Origin::Human,
            created_at: "2026-11-26T10:00:00.000Z".to_string(),
            updated_at: "2026-11-26T10:00:01.000Z".to_string(),
        };
        let conn = nazarick_store::rusqlite::Connection::open_in_memory().unwrap();
        assert_eq!(
            block_state(&conn, &block).unwrap(),
            json!({
                "id": "abcd1234",
                "item_id": 7,
                "position": 2,
                "kind": "heading",
                "gap_before": "blank",
                "markdown": "# Title",
                "gate": "g1",
                "origin": { "human": true },
                "created_at": "2026-11-26T10:00:00.000Z",
                "updated_at": "2026-11-26T10:00:01.000Z"
            })
        );
        let mut other = block.clone();
        other.gate = None;
        assert_eq!(block_state(&conn, &other).unwrap()["gate"], Value::Null);
    }

    #[test]
    fn the_state_of_a_relation_and_of_a_gate() {
        let type_ = RelationType("see-also".to_string());
        assert_eq!(
            relation_state(ItemId(1), &type_, ItemId(2)),
            json!({ "from": 1, "type": "see-also", "to": 2 })
        );
        let ids = [BlockId("abcd1234".to_string())];
        assert_eq!(
            gate_state("g1", GateState::Released, &ids),
            json!({ "label": "g1", "state": "released", "block_ids": ["abcd1234"] })
        );
    }

    #[test]
    fn the_state_of_an_item_has_each_column_and_an_unknown_item_is_not_found() {
        let mut conn = nazarick_store::rusqlite::Connection::open_in_memory().unwrap();
        nazarick_store::migrate::apply(&mut conn, None).unwrap();
        let item = {
            let tx = conn.transaction().unwrap();
            let item = items::insert(
                &tx,
                items::NewItem {
                    kind: nazarick_core::model::Kind::Memory,
                    slug: "notes".to_string(),
                    title: "Notes".to_string(),
                    project: None,
                    status: Status("Active".to_string()),
                    fields: Map::new(),
                    source: None,
                    now: "2026-11-26T10:00:00.000Z".to_string(),
                },
            )
            .unwrap();
            tx.commit().unwrap();
            item
        };
        assert_eq!(
            item_state(&conn, item.id).unwrap(),
            serde_json::to_value(&item).unwrap()
        );
        let mut keys: Vec<String> = item_state(&conn, item.id)
            .unwrap()
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        keys.sort();
        let mut expected: Vec<String> = [
            "id",
            "kind",
            "slug",
            "title",
            "project",
            "status",
            "tags",
            "fields",
            "source",
            "version",
            "created_at",
            "updated_at",
            "deleted_at",
        ]
        .iter()
        .map(|key| key.to_string())
        .collect();
        expected.sort();
        assert_eq!(keys, expected);
        let error = item_state(&conn, ItemId(99)).unwrap_err();
        assert_eq!(error.code, nazarick_core::error::ErrorCode::NotFound);
    }
}
