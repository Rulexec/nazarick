//! The helpers of the tests of the writes of an item: `update_item`, `delete_item` and
//! `undelete_item`.
//!
//! Each test file includes this module with `#[path = "common/item_writes.rs"]`. Thus the
//! files do not change `common/mod.rs`, which the tests of each use case share.

#![allow(dead_code)]

use crate::common::{App, blocks_of, config, identity_request, open, with_gate};
use nazarick_app::caller::Caller;
use nazarick_app::dto::{
    CreateItemRequest, DeleteItemRequest, InsertPoint, ItemFull, Operation, UndeleteItemRequest,
    UpdateItemRequest,
};
use nazarick_app::use_cases::auth::authenticate;
use nazarick_core::error::{Error, ErrorCode, Result};
use nazarick_core::model::{Block, BlockId, Item, ItemId, Kind, RelationType, Status};
use nazarick_store::repo::history::HistoryRow;
use nazarick_store::repo::{history, items, relations, tags};
use serde_json::{Value, json};

/// A Markdown text with three blocks: a heading and two paragraphs.
pub const THREE_BLOCKS: &str = "# Title\n\nFirst paragraph.\n\nSecond paragraph.\n";

/// An agent with a token. The use case `identity` makes its identity, and its gate when it
/// has one.
pub fn agent(app: &App, name: &str, branch: &str, gate: Option<&str>) -> Caller {
    let request = identity_request(name, "ws-naz", branch);
    let request = match gate {
        Some(gate) => with_gate(request, gate),
        None => request,
    };
    let response = app.use_cases.identity(request).unwrap();
    authenticate(&app.use_cases, &response.token).unwrap()
}

/// Creates an item of the kind `kind` with the slug `slug`, the title `slug`, the status
/// `status` (or the first status of the kind) and the page `markdown`. The human writes it.
pub fn create_item(
    app: &App,
    kind: Kind,
    slug: &str,
    status: Option<&str>,
    markdown: &str,
) -> ItemFull {
    app.use_cases
        .create_item(
            &Caller::HUMAN,
            CreateItemRequest {
                kind,
                title: slug.to_string(),
                project: None,
                status: status.map(|status| Status(status.to_string())),
                slug: Some(slug.to_string()),
                tags: None,
                fields: None,
                markdown: Some(markdown.to_string()),
                relations: None,
                gate: None,
            },
        )
        .unwrap()
}

/// Creates an item `notes` of the kind `memory` with the page `markdown`.
pub fn create_page(app: &App, markdown: &str) -> ItemFull {
    create_item(app, Kind::Memory, "notes", None, markdown)
}

/// Opens an app with an item `notes` of the kind `memory` that has the page `markdown`. The
/// human wrote it at the start time of the clock.
pub fn open_with_page(markdown: &str) -> (App, ItemFull) {
    let app = open(config());
    let item = create_page(&app, markdown);
    (app, item)
}

/// The item `id` of the database.
pub fn item(app: &App, id: ItemId) -> Item {
    app.use_cases
        .store
        .read(|conn| items::get(conn, id))
        .unwrap()
        .unwrap()
}

/// The tags of the item `id` in the database.
pub fn tags_of(app: &App, id: ItemId) -> Vec<String> {
    app.use_cases
        .store
        .read(|conn| tags::of_item(conn, id))
        .unwrap()
}

/// The page of the item `id`: its blocks in the order of the page. The positions of the
/// blocks must be `0` to `n - 1`.
pub fn page(app: &App, id: ItemId) -> Vec<Block> {
    let blocks = blocks_of(app, id);
    for (index, block) in blocks.iter().enumerate() {
        assert_eq!(
            block.position, index as i64,
            "the position of the block {}",
            block.id
        );
    }
    blocks
}

/// The Markdown of the blocks `blocks`, in the order of the blocks.
pub fn texts(blocks: &[Block]) -> Vec<&str> {
    blocks.iter().map(|block| block.markdown.as_str()).collect()
}

/// The relations of the item `id` on its two sides. Each relation is one time.
pub fn relations_of(app: &App, id: ItemId) -> Vec<relations::RelationRow> {
    app.use_cases
        .store
        .read(|conn| relations::both(conn, id))
        .unwrap()
}

/// The history of the item `id`: the entries of the history with the item, the oldest
/// entry first.
pub fn history_of(app: &App, id: ItemId) -> Vec<HistoryRow> {
    let mut rows = app
        .use_cases
        .store
        .read(|conn| history::for_item(conn, id))
        .unwrap();
    rows.sort_by_key(|row| row.id);
    rows
}

/// The names of the operations of the entries `rows`, in the order of the entries.
pub fn operations(rows: &[HistoryRow]) -> Vec<&str> {
    rows.iter().map(|row| row.operation.as_str()).collect()
}

/// Asserts that the entries `rows` are of one transaction: each has the same `seq`.
pub fn assert_one_transaction(rows: &[HistoryRow]) {
    assert!(!rows.is_empty(), "the history has one entry or more");
    for row in rows {
        assert_eq!(
            row.seq, rows[0].seq,
            "the seq of the entry {}",
            row.operation
        );
    }
}

/// A request of `update_item` for the item `id` at the version `version`.
pub fn update(id: ItemId, version: i64, ops: Vec<Operation>) -> UpdateItemRequest {
    UpdateItemRequest {
        id,
        expected_version: version,
        ops,
    }
}

/// A request of `delete_item` for the item `id` at the version `version`.
pub fn delete(id: ItemId, version: i64) -> DeleteItemRequest {
    DeleteItemRequest {
        id,
        expected_version: version,
    }
}

/// A request of `undelete_item` for the item `id`.
pub fn undelete(id: ItemId) -> UndeleteItemRequest {
    UndeleteItemRequest { id }
}

/// Runs `update_item` for the human identity, with the version of the item in the database.
pub fn update_item(app: &App, id: ItemId, ops: Vec<Operation>) -> Result<ItemFull> {
    let version = item(app, id).version;
    app.use_cases
        .update_item(&Caller::HUMAN, update(id, version, ops))
}

/// The operation that its JSON form `value` gives. The operation goes through the
/// deserialization, as in the daemon.
pub fn operation(value: Value) -> Operation {
    serde_json::from_value(value).unwrap()
}

/// Asserts that `error` is an error with the code `code` for the operation `op` at the
/// index `index` of `ops` (FR-28). The result is `details` of the error.
pub fn operation_error(error: Error, code: ErrorCode, index: usize, op: &str) -> Value {
    assert_eq!(error.code, code, "{}", error.message);
    assert_eq!(error.details["index"], json!(index), "{}", error.message);
    assert_eq!(error.details["op"], json!(op), "{}", error.message);
    error.details
}

/// Runs `update_item` for the human identity with the one operation `op`, and asserts that
/// it gives `invalid_argument` for the operation `0`. The result is `details` of the error.
pub fn invalid_operation(app: &App, id: ItemId, op: Operation) -> Value {
    let name = op.name();
    let error = update_item(app, id, vec![op]).unwrap_err();
    operation_error(error, ErrorCode::InvalidArgument, 0, name)
}

/// The operation `replace_block` for the block `block_id`.
pub fn replace(block_id: &BlockId, markdown: &str) -> Operation {
    Operation::ReplaceBlock {
        block_id: block_id.clone(),
        markdown: markdown.to_string(),
    }
}

/// The operation `insert_blocks` at the point `after`.
pub fn insert(after: InsertPoint, markdown: &str) -> Operation {
    Operation::InsertBlocks {
        after,
        markdown: markdown.to_string(),
    }
}

/// The operation `delete_block` for the block `block_id`.
pub fn delete_block(block_id: &BlockId) -> Operation {
    Operation::DeleteBlock {
        block_id: block_id.clone(),
    }
}

/// The operation `set_block_gate` for the block `block_id`.
pub fn set_gate(block_id: &BlockId, gate: &str) -> Operation {
    Operation::SetBlockGate {
        block_id: block_id.clone(),
        gate: gate.to_string(),
    }
}

/// The operation `set_title`.
pub fn set_title(title: &str) -> Operation {
    Operation::SetTitle {
        title: title.to_string(),
    }
}

/// The operation `set_slug`.
pub fn set_slug(slug: &str) -> Operation {
    Operation::SetSlug {
        slug: slug.to_string(),
    }
}

/// The operation `set_project`.
pub fn set_project(project: &str) -> Operation {
    Operation::SetProject {
        project: project.to_string(),
    }
}

/// The operation `set_status`.
pub fn set_status(status: &str) -> Operation {
    Operation::SetStatus {
        status: Status(status.to_string()),
    }
}

/// The operation `set_fields` with the fields `fields`.
pub fn set_fields(fields: &[(&str, Value)]) -> Operation {
    let fields = fields
        .iter()
        .map(|(name, value)| (name.to_string(), value.clone()))
        .collect();
    Operation::SetFields { fields }
}

/// The operation `set_tags` with the tags `tags`.
pub fn set_tags(tags: &[&str]) -> Operation {
    Operation::SetTags {
        tags: tags.iter().map(|tag| tag.to_string()).collect(),
    }
}

/// The operation `add_relation` of the type `type_` to the target `to`.
pub fn add_relation(type_: &str, to: &str) -> Operation {
    Operation::AddRelation {
        type_: RelationType(type_.to_string()),
        to: to.to_string(),
    }
}

/// The operation `remove_relation` of the type `type_` to the target `to`.
pub fn remove_relation(type_: &str, to: &str) -> Operation {
    Operation::RemoveRelation {
        type_: RelationType(type_.to_string()),
        to: to.to_string(),
    }
}
