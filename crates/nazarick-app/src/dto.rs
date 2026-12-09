//! The request and response types of the methods.
//!
//! The types are the same for REST, `DirectApi`, `RemoteApi` and the CLI. The JSON names are
//! the names of the plan: the statuses keep the names of the specification, and each other
//! name is in snake_case (decision 13 of the grand plan). Each type refuses a key that it
//! does not know (`deny_unknown_fields`).

use std::fmt;
use std::path::PathBuf;

use serde::de::Visitor;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use nazarick_core::config::ConfigChange;
use nazarick_core::error::{Error, ErrorCode};
pub use nazarick_core::model::{BlockId, BlockKind, Gap, GateState, Kind, Origin};
use nazarick_core::model::{Identity, ItemId, RelationType, Status};
use nazarick_store::repo::gates::GateRow;
use nazarick_store::repo::history::HistoryRow;
use nazarick_store::repo::relations::Direction as RowDirection;
use nazarick_store::snapshot::SnapshotInfo;

use crate::block_view::BlockView;
pub use crate::recovery::{PurgeItem, RestoreItem, UndoStep};

/// The side of an item in a relation, for a read of the relations of that item. The JSON forms
/// are `"out"` and `"in"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// The item is the from item of the relation.
    Out,
    /// The item is the to item of the relation.
    In,
}

impl From<RowDirection> for Direction {
    fn from(direction: RowDirection) -> Direction {
        match direction {
            RowDirection::Out => Direction::Out,
            RowDirection::In => Direction::In,
        }
    }
}

/// The identity of a caller, without its id: the response of `whoami`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IdentityView {
    /// The name of the agent, or of the human identity.
    pub name: String,
    /// The workspace. The human identity has the workspace `host`.
    pub workspace: String,
    /// The name of the project, or `None`.
    pub project: Option<String>,
    /// The branch. The human identity has no branch.
    pub branch: Option<String>,
    /// The label of the gate that the identity picked, or `None`.
    pub gate: Option<String>,
}

impl From<&Identity> for IdentityView {
    fn from(identity: &Identity) -> IdentityView {
        IdentityView {
            name: identity.name.clone(),
            workspace: identity.workspace.clone(),
            project: identity.project.clone(),
            branch: identity.branch.clone(),
            gate: identity.gate.clone(),
        }
    }
}

impl From<Identity> for IdentityView {
    fn from(identity: Identity) -> IdentityView {
        IdentityView::from(&identity)
    }
}

/// The request of `identity`: `{name, workspace, branch, project?, gate?}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IdentityRequest {
    /// The name of the agent.
    pub name: String,
    /// The workspace.
    pub workspace: String,
    /// The branch.
    pub branch: String,
    /// The name of the project. When it is omitted, Nazarick uses the project whose
    /// `workspaces` has the workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// The label of the gate. It is mandatory on a branch that is not a trunk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gate: Option<String>,
}

/// The response of `identity`: `{token, identity}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IdentityResponse {
    /// The token of the identity. Nazarick shows it one time only.
    pub token: String,
    /// The identity.
    pub identity: IdentityView,
}

/// The request of the admin operation `identity_release`: `{target}`. The target is a name
/// (each identity with that name) or a token (one identity).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IdentityReleaseRequest {
    /// The name of the identities, or the token of one identity.
    pub target: String,
}

/// The response of the admin operation `identity_release`: `{released, identities}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IdentityReleaseResponse {
    /// The number of the identities that the call released.
    pub released: i64,
    /// The identities that the call released, in the order of their ids.
    pub identities: Vec<IdentityView>,
}

/// The request of `gates`: `{state?, branch?}`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GatesRequest {
    /// The state of the gates. When it is omitted, the result has each gate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<GateState>,
    /// A branch. The result keeps the gates that an identity of that branch picked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
}

/// The response of `gates`: `{gates: [GateView]}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GatesResponse {
    /// The gates, by label.
    pub gates: Vec<GateView>,
}

/// The request of `release_gate`: `{gates: [labels]}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseGateRequest {
    /// The labels of the gates. Each one must exist and be `open`.
    pub gates: Vec<String>,
}

/// The response of `release_gate`: `{gates, blocks_changed}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseGateResponse {
    /// The gates after the release, in the order of the request.
    pub gates: Vec<GateView>,
    /// The number of the blocks that lost their gate.
    pub blocks_changed: i64,
}

/// The request of `discard_gate`: `{gates: [labels], dry_run?}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiscardGateRequest {
    /// The labels of the gates. Each one must exist and be `open`.
    pub gates: Vec<String>,
    /// `true` (the default) lists the blocks and changes nothing. `false` deletes them.
    #[serde(default = "dry_run_by_default")]
    pub dry_run: bool,
}

/// The default of `dry_run`.
fn dry_run_by_default() -> bool {
    true
}

/// The response of `discard_gate`: `{dry_run, gates, blocks, deleted}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiscardGateResponse {
    /// `true` when the call changed nothing.
    pub dry_run: bool,
    /// The gates: unchanged after a dry run, `discarded` after a real run. They are in the
    /// order of the request.
    pub gates: Vec<GateView>,
    /// The blocks that the gate had: the blocks that a real run deleted.
    pub blocks: Vec<BlockView>,
    /// The number of the deleted blocks. It is 0 after a dry run.
    pub deleted: i64,
}

/// The request of `rename_gate`: `{from, to}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenameGateRequest {
    /// The label of the gate. It must exist and be `open`.
    pub from: String,
    /// The new label. It must be `open` or new.
    pub to: String,
}

/// The response of `rename_gate`: `{gate}`. The gate is the gate `to` after the change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenameGateResponse {
    /// The gate after the change.
    pub gate: GateView,
}

/// One gate of the list of the gates (FR-20).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GateView {
    /// The label of the gate.
    pub label: String,
    /// The state of the gate.
    pub state: GateState,
    /// The number of the blocks that have the gate.
    pub block_count: i64,
    /// The number of the items that have a block with the gate.
    pub item_count: i64,
    /// The identities that picked the gate, in the order of their ids.
    pub identities: Vec<IdentityView>,
    /// The earliest creation time of the blocks with the gate, or `None` when the gate has
    /// no block.
    pub first_write: Option<String>,
    /// The latest change time of the blocks with the gate, or `None` when the gate has no
    /// block.
    pub last_write: Option<String>,
    /// The time of the creation of the gate.
    pub created_at: String,
}

impl From<GateRow> for GateView {
    fn from(row: GateRow) -> GateView {
        GateView {
            label: row.gate.label,
            state: row.gate.state,
            block_count: row.block_count,
            item_count: row.item_count,
            identities: row.identities.iter().map(IdentityView::from).collect(),
            // The store gives an empty string for a gate that has no block.
            first_write: Some(row.first_write).filter(|time| !time.is_empty()),
            last_write: Some(row.last_write).filter(|time| !time.is_empty()),
            created_at: row.gate.created_at,
        }
    }
}

/// One relation, seen from one item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelationView {
    /// The type of the relation. The JSON name is `type`.
    #[serde(rename = "type")]
    pub type_: RelationType,
    /// The side of the item of the read.
    pub direction: Direction,
    /// The item at the other end of the relation.
    pub other: ItemRow,
    /// `true` when the database does not have the item at the other end.
    pub dangling: bool,
}

/// The request of the use case `children`, for the tree of the web page: `{item}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChildrenRequest {
    /// The id of the item as digits, or its slug.
    pub item: String,
}

/// The request of the use case `item_rows`, for the page `/comments` of the web page:
/// `{ids}`. The answer is a [`ListItemsResponse`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemRowsRequest {
    /// The ids of the items: 1000 at most.
    pub ids: Vec<ItemId>,
}

/// One child of an item, for the tree of the web page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChildView {
    /// The child.
    pub item: ItemRow,
    /// The types of the relations that start from the item and that point to the child.
    pub relations: Vec<RelationType>,
    /// `true` when a code span of the page of the item is the slug of the child.
    pub named: bool,
}

/// The answer of the use case `children`: the item and its children, in the order of
/// `updated_at` from the newest to the oldest, then in the order of the titles, then of the ids.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChildrenResponse {
    /// The item of the request.
    pub item: ItemRow,
    /// The children of the item. A deleted item and the item itself are not children.
    pub children: Vec<ChildView>,
}

/// One value of `root_items` that names no item, for the tree of the web page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MissingRoot {
    /// The name of the project in the config.
    pub project: String,
    /// The value of the config.
    pub value: String,
}

/// The answer of the use case `tree_roots`: `{roots, missing}`. The roots are the items of
/// `root_items` of each project of the config, in the order of `updated_at` from the newest to
/// the oldest, then in the order of the titles, then of the ids. `missing` has the values that
/// name no item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TreeRootsResponse {
    /// The roots of the tree. One item is one root.
    pub roots: Vec<ItemRow>,
    /// The values that name no item, in the order of the projects, then of the values.
    pub missing: Vec<MissingRoot>,
}

/// The request of the use case `graph_all`, for the page of the graph of the web page:
/// `{kinds?, status, project?, types?}`.
///
/// It is not a method of the API: only a handler of the web port reads the query string and
/// makes this request. The rules are in the doc comment of `UseCases::graph_all`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphAllRequest {
    /// The kinds of the items, or `None` for the eight kinds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kinds: Option<Vec<Kind>>,
    /// The filter of the status of the items.
    pub status: StatusFilter,
    /// The project of the items, or `None` for each project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// The types of the relations, or `None` for each type. With a filter, a node stays only
    /// when an arrow of the answer touches it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub types: Option<Vec<RelationType>>,
}

/// One arrow of the graph of the web page: a relation from the item `from` to the item `to`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphEdge {
    /// The item that starts the relation.
    pub from: ItemId,
    /// The type of the relation. The JSON name is `type`.
    #[serde(rename = "type")]
    pub type_: RelationType,
    /// The item that the relation points to.
    pub to: ItemId,
}

/// The answer of the use case `graph_all`: `{nodes: [ItemRow], edges: [GraphEdge]}`. The nodes
/// are in the order of the ids. The arrows are in the order of the from item, the type and the
/// to item, and the two items of each arrow are nodes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphAllResponse {
    /// The items of the graph.
    pub nodes: Vec<ItemRow>,
    /// The relations between them.
    pub edges: Vec<GraphEdge>,
}

/// An item with its page, for `get_item` and for the writes of an item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemFull {
    /// The id of the item.
    pub id: ItemId,
    /// The kind of the item.
    pub kind: Kind,
    /// The slug.
    pub slug: String,
    /// The title.
    pub title: String,
    /// The name of the project, or `None`.
    pub project: Option<String>,
    /// The status.
    pub status: Status,
    /// The tags.
    pub tags: Vec<String>,
    /// The values of the fields of the kind.
    pub fields: Map<String, Value>,
    /// The name of the import source, `stub`, or `None`.
    pub source: Option<String>,
    /// The version. It starts at 1, and it has one more on each change.
    pub version: i64,
    /// The time of the creation, in RFC 3339 in UTC.
    pub created_at: String,
    /// The time of the last change, in RFC 3339 in UTC.
    pub updated_at: String,
    /// The time of the deletion, in RFC 3339 in UTC, or `None`.
    pub deleted_at: Option<String>,
    /// The estimate of the tokens of the page of the item, in the format `markdown` of
    /// `get_item`.
    pub token_count: i64,
    /// The relations of the item.
    pub relations: Vec<RelationView>,
    /// The blocks of the page, in the order of the positions.
    pub blocks: Vec<BlockView>,
    /// The history of the item, newest first, when the caller asked for it.
    pub history: Option<Vec<HistoryView>>,
}

/// One item of a list, without its page: `list_items` and `graph`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemRow {
    /// The id of the item.
    pub id: ItemId,
    /// The kind of the item.
    pub kind: Kind,
    /// The slug.
    pub slug: String,
    /// The title.
    pub title: String,
    /// The status.
    pub status: Status,
    /// The name of the project, or `None`.
    pub project: Option<String>,
    /// The value of the field `priority`, or `None`.
    pub priority: Option<String>,
    /// The time of the last change, in RFC 3339 in UTC.
    pub updated_at: String,
    /// The estimate of the tokens of the page of the item, in the format `markdown` of
    /// `get_item`. The row of an item that the database does not have has 0.
    pub token_count: i64,
    /// `true` when the item is deleted.
    pub deleted: bool,
}

/// One relation of the graph of an item (FR-35).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edge {
    /// The item that starts the relation.
    pub from: ItemId,
    /// The type of the relation. The JSON name is `type`.
    #[serde(rename = "type")]
    pub type_: RelationType,
    /// The item that the relation points to.
    pub to: ItemId,
    /// `true` when the database does not have the item `to`.
    pub dangling: bool,
}

/// One entry of the history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryView {
    /// The `seq` of the transaction of the change.
    pub seq: i64,
    /// The id of the row of the entry. It grows with each entry.
    pub entry: i64,
    /// The time of the transaction, in RFC 3339 in UTC.
    pub at: String,
    /// The identity of the transaction.
    pub identity: IdentityView,
    /// The item of the change, or `None`.
    pub item_id: Option<ItemId>,
    /// The block of the change, or `None`.
    pub block_id: Option<BlockId>,
    /// The name of the operation, for example `item_create` or `gate_release`.
    pub operation: String,
    /// The kind of the entity of the change (`item`, `block`, `relation` or `gate`), or
    /// `None` when the entry has no state.
    pub entity: Option<String>,
    /// The full state of the entity before the change, or `None`.
    pub before: Option<Value>,
    /// The full state of the entity after the change, or `None`.
    pub after: Option<Value>,
    /// For an undo entry: the `seq` of the entry that it reverses.
    pub ref_seq: Option<i64>,
}

impl HistoryView {
    /// The view of one row of the history of the store. The entity is the entity of the
    /// snapshot `after`, or of the snapshot `before` when the entity no longer exists.
    pub fn from_row(row: HistoryRow) -> HistoryView {
        let entity = row
            .after
            .as_ref()
            .or(row.before.as_ref())
            .and_then(|state| state.get("entity"))
            .and_then(Value::as_str)
            .map(str::to_string);
        HistoryView {
            seq: row.seq,
            entry: row.id,
            at: row.at,
            identity: IdentityView::from(&row.identity),
            item_id: row.item_id,
            block_id: row.block_id,
            operation: row.operation,
            entity,
            before: row.before,
            after: row.after,
            ref_seq: row.ref_seq,
        }
    }
}

/// The request of `create_item`:
/// `{kind, title, project?, status?, slug?, tags?, fields?, markdown?, relations?, gate?}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateItemRequest {
    /// The kind of the item.
    pub kind: Kind,
    /// The title.
    pub title: String,
    /// The name of a configured project, or `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// The status. When it is omitted, the item gets the first status of the kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<Status>,
    /// The slug. When it is omitted, Nazarick makes the slug from the title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
    /// The tags.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    /// The values of the fields of the kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<Map<String, Value>>,
    /// The Markdown of the page. Nazarick parses it into blocks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub markdown: Option<String>,
    /// The relations that start from the item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relations: Option<Vec<RelationInput>>,
    /// The label of the gate of the new blocks. It replaces the gate of the caller, and it
    /// must be a gate that exists and is `open`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gate: Option<String>,
}

/// One relation of the argument `relations` of `create_item`: `{type, to}`. The target `to`
/// is the id of an item, the key of an item, or the slug of an item (FR-25).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelationInput {
    /// The type of the relation. The JSON name is `type`.
    #[serde(rename = "type")]
    pub type_: RelationType,
    /// The target: an item id, a key or a slug.
    pub to: String,
}

/// The request of `update_item`: `{id, expected_version, ops: [Operation]}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateItemRequest {
    /// The id of the item.
    pub id: ItemId,
    /// The version of the item that the caller expects. A difference gives `conflict`
    /// (FR-26).
    pub expected_version: i64,
    /// The operations, in the order of their application.
    pub ops: Vec<Operation>,
}

/// The request of `delete_item`: `{id, expected_version}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeleteItemRequest {
    /// The id of the item.
    pub id: ItemId,
    /// The version of the item that the caller expects. A difference gives `conflict`
    /// (FR-26).
    pub expected_version: i64,
}

/// The request of `undelete_item`: `{id}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UndeleteItemRequest {
    /// The id of the item.
    pub id: ItemId,
}

/// The id of a block in the text of an argument of the API. The format `markdown` writes the
/// prefix `nz:` before the id in its marker line `<!-- nz:<id> -->`, and an argument accepts
/// that form. Only the prefix at the start of the text is removed. A text with no prefix is
/// returned as it is. The use case validates the id.
fn block_id_text(value: &str) -> &str {
    value.strip_prefix("nz:").unwrap_or(value)
}

/// The deserializer of a field that is the id of a block: a string that can have the prefix
/// `nz:` (`block_id_text`).
fn block_id_arg<'de, D: Deserializer<'de>>(deserializer: D) -> Result<BlockId, D::Error> {
    let value = String::deserialize(deserializer)?;
    Ok(BlockId(block_id_text(&value).to_string()))
}

/// The insertion point of `insert_blocks`. The JSON forms are `"start"`, `"end"` and the
/// id of a block of the item (a string of 8 characters). The prefix `nz:` is accepted and
/// removed.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum InsertPoint {
    /// Before the first block of the page.
    Start,
    /// After the block that has the id.
    After(BlockId),
    /// After the last block of the page.
    End,
}

impl Serialize for InsertPoint {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            InsertPoint::Start => serializer.serialize_str("start"),
            InsertPoint::After(block_id) => serializer.serialize_str(block_id.as_str()),
            InsertPoint::End => serializer.serialize_str("end"),
        }
    }
}

impl<'de> Deserialize<'de> for InsertPoint {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<InsertPoint, D::Error> {
        struct InsertPointVisitor;

        impl<'de> Visitor<'de> for InsertPointVisitor {
            type Value = InsertPoint;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("`start`, `end` or the id of a block")
            }

            fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<InsertPoint, E> {
                match value {
                    "start" => Ok(InsertPoint::Start),
                    "end" => Ok(InsertPoint::End),
                    // The use case validates the id of the block.
                    other => Ok(InsertPoint::After(BlockId(
                        block_id_text(other).to_string(),
                    ))),
                }
            }
        }

        deserializer.deserialize_str(InsertPointVisitor)
    }
}

/// One operation of `update_item` (FR-23). Each operation is one object with the key `op`
/// and the other keys of the operation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    /// `replace_block`: new text for the block `block_id`.
    ReplaceBlock {
        /// The id of the block. The prefix `nz:` is accepted and removed.
        #[serde(deserialize_with = "block_id_arg")]
        block_id: BlockId,
        /// The new Markdown.
        markdown: String,
    },
    /// `insert_blocks`: new blocks after `after`.
    InsertBlocks {
        /// The insertion point: a block id, `start` or `end`.
        after: InsertPoint,
        /// The Markdown of the new blocks.
        markdown: String,
    },
    /// `delete_block`: the block `block_id` leaves the page.
    DeleteBlock {
        /// The id of the block. The prefix `nz:` is accepted and removed.
        #[serde(deserialize_with = "block_id_arg")]
        block_id: BlockId,
    },
    /// `set_block_gate`: the gate of the block `block_id`. An empty `gate` clears the gate.
    SetBlockGate {
        /// The id of the block. The prefix `nz:` is accepted and removed.
        #[serde(deserialize_with = "block_id_arg")]
        block_id: BlockId,
        /// The label of an open gate, or an empty text.
        gate: String,
    },
    /// `set_title`: the new title.
    SetTitle {
        /// The new title.
        title: String,
    },
    /// `set_slug`: the new slug.
    SetSlug {
        /// The new slug.
        slug: String,
    },
    /// `set_project`: the new project. An empty text removes the project.
    SetProject {
        /// The name of a configured project, or an empty text.
        project: String,
    },
    /// `set_status`: the new status.
    SetStatus {
        /// The new status.
        status: Status,
    },
    /// `set_fields`: the values that merge into the fields. A value `null` removes the
    /// field.
    SetFields {
        /// The values of the fields.
        fields: Map<String, Value>,
    },
    /// `set_tags`: the new tags.
    SetTags {
        /// The new tags.
        tags: Vec<String>,
    },
    /// `add_relation`: a relation that starts from the item.
    AddRelation {
        /// The type of the relation. The JSON name is `type`.
        #[serde(rename = "type")]
        type_: RelationType,
        /// The target: an item id, a key or a slug.
        to: String,
    },
    /// `remove_relation`: a relation of the item leaves.
    RemoveRelation {
        /// The type of the relation. The JSON name is `type`.
        #[serde(rename = "type")]
        type_: RelationType,
        /// The target: an item id, a key or a slug.
        to: String,
    },
}

impl Operation {
    /// The name of the operation: the value of the key `op`.
    pub fn name(&self) -> &'static str {
        match self {
            Operation::ReplaceBlock { .. } => "replace_block",
            Operation::InsertBlocks { .. } => "insert_blocks",
            Operation::DeleteBlock { .. } => "delete_block",
            Operation::SetBlockGate { .. } => "set_block_gate",
            Operation::SetTitle { .. } => "set_title",
            Operation::SetSlug { .. } => "set_slug",
            Operation::SetProject { .. } => "set_project",
            Operation::SetStatus { .. } => "set_status",
            Operation::SetFields { .. } => "set_fields",
            Operation::SetTags { .. } => "set_tags",
            Operation::AddRelation { .. } => "add_relation",
            Operation::RemoveRelation { .. } => "remove_relation",
        }
    }
}

/// The error of a body that is not valid: `invalid_argument` with `details.field = "body"`
/// and the reason of the error in the message.
///
/// When the body is an `UpdateItemRequest` and one operation of `ops` is not valid, the
/// details have `index` (the index of the operation in `ops`) and `op` (its name, when the
/// body has it).
pub fn body_error(body: &str, error: serde_json::Error) -> Error {
    let mut details = match failed_operation(body) {
        Some((index, op)) => {
            let mut details = Map::new();
            details.insert("index".to_string(), Value::from(index));
            if let Some(op) = op {
                details.insert("op".to_string(), Value::String(op));
            }
            details
        }
        None => Map::new(),
    };
    details.insert("field".to_string(), Value::String("body".to_string()));
    Error::new(
        ErrorCode::InvalidArgument,
        format!("The body of the request is not valid: {error}"),
        Value::Object(details),
    )
}

/// The index and the name of the first operation of `ops` in the JSON text `body` that is
/// not valid, when `body` is a JSON object with a list `ops`. The name is `None` when the
/// operation has no key `op` with a string.
fn failed_operation(body: &str) -> Option<(usize, Option<String>)> {
    let value: Value = serde_json::from_str(body).ok()?;
    let operations = value.get("ops")?.as_array()?;
    operations
        .iter()
        .enumerate()
        .find_map(|(index, operation)| {
            let op = operation
                .get("op")
                .and_then(Value::as_str)
                .map(str::to_string);
            serde_json::from_value::<Operation>(operation.clone())
                .err()
                .map(|_| (index, op))
        })
}

pub use nazarick_ask::{AskAnswer, AskInput, AskRelation, ItemRef};
/// The filter of the status of `list_items` and of `search`. The definition is in
/// `nazarick-core`.
pub use nazarick_core::model::{RelatedTo, StatusFilter};
pub use nazarick_search::{Hit, How, ItemHits, Matched, SearchInput, SearchResults};
pub use nazarick_transfer::export::ExportOptions;
pub use nazarick_transfer::import_full::ImportOptions;
pub use nazarick_transfer::report::{
    ExportReport, FileEntry, FileResult, ImportCounts, ImportReport, ReportFile, SkippedItem,
};

/// The request of the admin operation `export`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportInput {
    /// The name of the profile in `exports` of the config.
    pub profile: String,
    /// `--include-phantom`: the blocks with a gate stay.
    #[serde(default)]
    pub include_phantom: bool,
    /// `--prune`: the files of the previous manifest that this run does not keep go.
    #[serde(default)]
    pub prune: bool,
    /// `true` when the run writes nothing.
    #[serde(default)]
    pub dry_run: bool,
}

impl ExportInput {
    /// The options of [`nazarick_transfer::export::run_export`].
    pub fn options(&self) -> ExportOptions {
        ExportOptions {
            include_phantom: self.include_phantom,
            prune: self.prune,
            dry_run: self.dry_run,
        }
    }
}

/// The request of the admin operation `import`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportInput {
    /// The name of the source in `sources` of the config.
    pub source: String,
    /// `true` when the run changes nothing.
    #[serde(default)]
    pub dry_run: bool,
    /// `true` when an item that exists is replaced whole by its file.
    #[serde(default)]
    pub replace: bool,
}

impl ImportInput {
    /// The options of [`nazarick_transfer::import_full::import_full`].
    pub fn options(&self) -> ImportOptions {
        ImportOptions {
            dry_run: self.dry_run,
            replace: self.replace,
        }
    }
}

/// The request of the admin operation `restore`: `{to, item?, apply}` or `{snapshot}`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestoreInput {
    /// The time of the target state: RFC 3339, or a date.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// The item of the restore. Without it, the plan covers each item that changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<ItemId>,
    /// The path of a snapshot file. The daemon refuses it: the CLI runs it with the daemon
    /// stopped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<String>,
    /// `true` applies the plan.
    #[serde(default)]
    pub apply: bool,
}

impl RestoreInput {
    /// The error of a request that has neither `to` nor `snapshot`, or both.
    pub fn validate(&self) -> nazarick_core::error::Result<()> {
        let one = self.to.is_some() as u8 + self.snapshot.is_some() as u8;
        if one != 1 {
            return Err(Error::invalid(
                "to",
                "The request has exactly one of `to` and `snapshot`.",
            ));
        }
        Ok(())
    }
}

/// The answer of the admin operation `restore` (FR-62): the plan of the differences with
/// the state at the time `to`, with `applied`, and with the counts of the apply when the
/// plan was applied.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestoreAnswer {
    /// The time of the target state, as RFC 3339 text in UTC with milliseconds.
    pub to: String,
    /// The items of the plan, the smallest id first.
    pub items: Vec<RestoreItem>,
    /// `true` when the plan was applied.
    pub applied: bool,
    /// The counts of the apply, or `None` when the plan was not applied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<RestoreCounts>,
}

/// The counts of the apply of a plan of `restore`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestoreCounts {
    /// The number of the items that changed.
    pub restored: usize,
    /// The number of the items that had no difference.
    pub unchanged: usize,
    /// The number of the items that do not exist now.
    pub unavailable: usize,
}

/// The request of the admin operation `undo`: `{identity, since, apply}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UndoInput {
    /// The name of the identity.
    pub identity: String,
    /// The time of the first entry of the plan: RFC 3339, or a date.
    pub since: String,
    /// `true` applies the plan.
    #[serde(default)]
    pub apply: bool,
}

/// The answer of the admin operation `undo` (FR-63): the plan, with `applied`, and with the
/// counts of the apply when the plan was applied.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UndoAnswer {
    /// The name of the identity.
    pub identity: String,
    /// The time of the first entry of the plan, as RFC 3339 text in UTC with milliseconds.
    pub since: String,
    /// The steps, the newest first.
    pub steps: Vec<UndoStep>,
    /// `true` when the plan was applied.
    pub applied: bool,
    /// The counts of the apply, or `None` when the plan was not applied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<UndoCounts>,
}

/// The counts of the apply of a plan of `undo`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UndoCounts {
    /// The number of the steps that changed something.
    pub reversed: usize,
    /// The number of the steps that changed nothing.
    pub skipped: usize,
}

/// The request of the admin operation `snapshot`, and of `snapshots`: `{}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmptyInput {}

/// The request of the admin operation `purge`: `{apply}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PurgeInput {
    /// `true` removes the items of the plan.
    #[serde(default)]
    pub apply: bool,
}

/// The answer of the admin operation `purge` (FR-66): the plan of the deleted items with the
/// counts, with `applied`, and with the counts of the purge when the plan was applied.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PurgeAnswer {
    /// The deleted items, in the order of the ids.
    pub items: Vec<PurgeItem>,
    /// The number of the blocks of these items.
    pub blocks: usize,
    /// The number of the history rows of these items.
    pub history_rows: usize,
    /// `true` when the plan was applied.
    pub applied: bool,
    /// The counts of the purge, or `None` when the plan was not applied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<PurgeCounts>,
}

/// The counts of the apply of a plan of `purge`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PurgeCounts {
    /// The number of the items that the purge removed.
    pub purged: usize,
    /// The snapshot that the purge made before its transaction, or `None` when the plan had
    /// no item.
    pub snapshot: Option<SnapshotView>,
}

/// The answer of the admin operation `reload`: `{path, changed, restart}`.
///
/// `path` is the config file that the daemon read again. `changed` has each key that the
/// reload applied. `restart` has each key of the start that changed in the file: a restart of
/// the daemon is necessary for these keys.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReloadReport {
    /// The path of the config file, as text.
    pub path: String,
    /// The keys that the reload applied.
    pub changed: Vec<ConfigChange>,
    /// The keys that need a restart of the daemon.
    pub restart: Vec<ConfigChange>,
}

/// One snapshot of the list of `snapshot` and `snapshots`: the path, the time, the size and
/// the reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotView {
    /// The path of the copy of the database.
    pub path: PathBuf,
    /// The time of the snapshot, as RFC 3339 text in UTC.
    pub at: String,
    /// The size of the copy of the database, in bytes.
    pub size: u64,
    /// The name of the reason.
    pub reason: String,
}

impl From<&SnapshotInfo> for SnapshotView {
    fn from(info: &SnapshotInfo) -> SnapshotView {
        SnapshotView {
            path: info.path.clone(),
            at: info.at.clone(),
            size: info.size,
            reason: info.reason.clone(),
        }
    }
}

/// The answer of the admin operation `snapshots`: `{snapshots: [SnapshotView]}`, the newest
/// first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotsResponse {
    /// The snapshots, the newest first.
    pub snapshots: Vec<SnapshotView>,
}

/// The answer of the admin operation `restart`: `{old_pid, new_pid}`. The new process of the
/// daemon has read its config and has its two listeners. The old process stops when the route
/// gives this answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestartAnswer {
    /// The pid of the process that answers the route.
    pub old_pid: u32,
    /// The pid of the new process of the daemon.
    pub new_pid: u32,
}

/// The answer of the admin operation `status`: `{pid, restart: {state, error?}}`. The caller
/// of `restart` calls `status` until the pid is the new one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatusAnswer {
    /// The pid of the process that answers the route.
    pub pid: u32,
    /// The state of the last restart of this process.
    pub restart: RestartView,
}

/// The state of the last restart of a process of the daemon. The JSON forms are `"idle"`,
/// `"in_progress"` and `"failed"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RestartState {
    /// No restart is in progress, and the last one succeeded or there was none.
    Idle,
    /// A restart is in progress: the process stops when the route `restart` has answered.
    InProgress,
    /// The last restart failed before this process stopped. This process still serves.
    Failed,
}

/// The view of the last restart in the answer of `status`: `{state, error?}`. `error` is there
/// when the state is `failed`: the message of the failure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestartView {
    /// The state.
    pub state: RestartState,
    /// The message of the failure of the last restart, when the state is `failed`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The order of the result of `list_items`. The JSON forms are `"updated_desc"`,
/// `"updated_asc"`, `"title_asc"`, `"title_desc"`, `"status"`, `"tokens_desc"` and
/// `"tokens_asc"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    /// The last change first (the default).
    #[default]
    UpdatedDesc,
    /// The last change last.
    UpdatedAsc,
    /// The title, from A to Z.
    TitleAsc,
    /// The title, from Z to A.
    TitleDesc,
    /// The order of the statuses of the kind.
    Status,
    /// The count of the tokens of the page, from the largest to the smallest.
    TokensDesc,
    /// The count of the tokens of the page, from the smallest to the largest.
    TokensAsc,
}

/// The format of the page in the answer of `get_item`. The JSON forms are `"blocks"`,
/// `"markdown"` and `"clean"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ItemFormat {
    /// The list of the blocks with their flags (the default).
    #[default]
    Blocks,
    /// One Markdown text, with the id of each block.
    Markdown,
    /// One Markdown text, with no marker line, and without the blocks that are phantom for
    /// the caller.
    Clean,
}

/// The request of `get_item`: `{item, format?, history?, project?}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GetItemRequest {
    /// The id of the item as digits, or its slug.
    pub item: String,
    /// The format of the page.
    #[serde(default)]
    pub format: ItemFormat,
    /// `true` adds the history of the item, the newest entry first.
    #[serde(default)]
    pub history: bool,
    /// The name of a project. When `item` is a slug, the answer is the item of that
    /// project. Without it, a slug that is in more than one project gives `invalid_argument`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
}

/// The request of `load_skill`: `{skill, project?}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoadSkillRequest {
    /// The slug of an item of the kind `skill`.
    pub skill: String,
    /// The name of the project of the skill.
    #[serde(default)]
    pub project: Option<String>,
}

/// The answer of `load_skill`: the row of the item and the Markdown of its page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoadSkillResponse {
    /// The row of the item.
    pub item: ItemRow,
    /// The page, with no marker line and without the blocks that are phantom for the caller.
    pub markdown: String,
}

/// The request of `item_at_version`: `{item, version, project?}`. The answer is the item at
/// its version `version`, in the form of the format `blocks` of `get_item`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemAtVersionRequest {
    /// The id of the item as digits, or its slug.
    pub item: String,
    /// The version of the item.
    pub version: i64,
    /// The name of a project. When `item` is a slug, the answer is the item of that
    /// project. Without it, a slug that is in more than one project gives `invalid_argument`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
}

/// The answer of `get_item`: the item with its blocks, or (for the formats `markdown` and
/// `clean`) the row of the item and the Markdown of its page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum GetItemResponse {
    /// The format `blocks`.
    Full(ItemFull),
    /// The formats `markdown` and `clean`. The two give the same JSON form: the caller knows
    /// the format that it asked for.
    Markdown {
        /// The row of the item.
        item: ItemRow,
        /// The Markdown of the page. The format `markdown` writes the id of each block in a
        /// marker line. The format `clean` writes no marker line, and no block that is
        /// phantom for the caller.
        markdown: String,
        /// The history of the item, the newest entry first, when the caller asked for it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        history: Option<Vec<HistoryView>>,
    },
}

/// The request of `list_items`:
/// `{kind, project?, status?, tags?, related_to?, min_tokens?, limit?, sort?}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListItemsRequest {
    /// The kind of the items.
    pub kind: Kind,
    /// The name of a configured project, or `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// The filter of the status.
    #[serde(default)]
    pub status: StatusFilter,
    /// The tags that the items have, or `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    /// The item of the relations, or `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub related_to: Option<RelatedTo>,
    /// The items with a count of tokens at or above this number. `None` filters nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_tokens: Option<u32>,
    /// The maximum number of items: 100 by default, 1000 at most.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    /// The order of the items.
    #[serde(default)]
    pub sort: Sort,
}

/// The answer of `list_items`: `{items: [ItemRow]}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListItemsResponse {
    /// The rows of the items.
    pub items: Vec<ItemRow>,
}

/// The request of `graph`: `{item, depth?, project?}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphRequest {
    /// The id of the item as digits, or its slug.
    pub item: String,
    /// The number of steps: 1 by default, 3 at most.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<u8>,
    /// The name of a project. When `item` is a slug, the answer is the item of that
    /// project. Without it, a slug that is in more than one project gives `invalid_argument`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
}

/// The answer of `graph`: `{items: [ItemRow], edges: [Edge]}`. The start item is the first
/// of `items`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphResponse {
    /// The start item and the items that are reachable.
    pub items: Vec<ItemRow>,
    /// The relations between them. The target of a dangling edge is not in `items`.
    pub edges: Vec<Edge>,
}

/// The request of the admin `history`: `{item?, identity?, since?, limit?}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryRequest {
    /// The item of the entries, or `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<ItemId>,
    /// The name of the identity of the entries, or `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<String>,
    /// The time of the first entry (RFC 3339), or `None` for the start of the history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    /// The maximum number of entries: 100 by default, 1000 at most.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// The answer of the admin `history`: `{entries: [HistoryView]}`, the newest entry first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryResponse {
    /// The entries of the history.
    pub entries: Vec<HistoryView>,
}

/// The answer of `describe` (FR-57): what this Nazarick knows and what it does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DescribeOutput {
    /// The version of Nazarick.
    pub version: String,
    /// The kinds, in the order of FR-2.
    pub kinds: Vec<DescribeKind>,
    /// The relation types: the built-in types, then the types of the config.
    pub relation_types: Vec<DescribeRelationType>,
    /// The projects, by name.
    pub projects: Vec<DescribeProject>,
    /// The defaults for the values that a project does not set.
    pub defaults: DescribeDefaults,
    /// The names of the tools of MCP, in the order of FR-55.
    pub tools: Vec<String>,
    /// The groups of the commands of the CLI, in the order of FR-59.
    pub cli: Vec<DescribeCli>,
}

/// A kind in the answer of `describe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DescribeKind {
    /// The kind.
    pub name: Kind,
    /// The statuses, in order.
    pub statuses: Vec<Status>,
    /// The terminal statuses. An item with a terminal status is archived (FR-30).
    pub terminal: Vec<Status>,
    /// The fields: the built-in fields, then the fields of the config.
    pub fields: Vec<DescribeField>,
}

/// A field of a kind in the answer of `describe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DescribeField {
    /// The name of the field.
    pub name: String,
    /// The JSON name of the type of the field, for example `text`, `enum` or `list`. The
    /// JSON name of this member is `type`.
    #[serde(rename = "type")]
    pub type_: String,
    /// `true` when an item of the kind must have a value for the field.
    pub required: bool,
    /// The values of an enumeration, or `None` for the other types.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values: Option<Vec<String>>,
}

/// A relation type in the answer of `describe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DescribeRelationType {
    /// The name of the type.
    pub name: String,
    /// The kinds that the relation starts from.
    pub from: Vec<Kind>,
    /// The kinds that the relation points to.
    pub to: Vec<Kind>,
}

/// A project in the answer of `describe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DescribeProject {
    /// The name of the project.
    pub name: String,
    /// The trunk branch of the project.
    pub trunk: String,
    /// The ids of the workspaces of the project.
    pub workspaces: Vec<String>,
    /// `true` when a read without an identity and a token sees the items of the project.
    pub anonymous_reads: bool,
}

/// The defaults in the answer of `describe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DescribeDefaults {
    /// The trunk names for a project that is not configured (FR-9).
    pub trunks: Vec<String>,
}

/// A group of the commands of the CLI in the answer of `describe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DescribeCli {
    /// The name of the group.
    pub group: String,
    /// The commands of the group. A command that has a word after it (for example
    /// `identity issue`) is one command.
    pub commands: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The eleven operations, with their names.
    fn operations() -> Vec<(Operation, &'static str)> {
        let block = BlockId("abcd1234".to_string());
        let see_also = || RelationType("see-also".to_string());
        vec![
            (
                Operation::ReplaceBlock {
                    block_id: block.clone(),
                    markdown: "Text.".to_string(),
                },
                "replace_block",
            ),
            (
                Operation::InsertBlocks {
                    after: InsertPoint::End,
                    markdown: "Text.".to_string(),
                },
                "insert_blocks",
            ),
            (
                Operation::DeleteBlock {
                    block_id: block.clone(),
                },
                "delete_block",
            ),
            (
                Operation::SetBlockGate {
                    block_id: block.clone(),
                    gate: String::new(),
                },
                "set_block_gate",
            ),
            (
                Operation::SetTitle {
                    title: "Title".to_string(),
                },
                "set_title",
            ),
            (
                Operation::SetSlug {
                    slug: "slug".to_string(),
                },
                "set_slug",
            ),
            (
                Operation::SetProject {
                    project: String::new(),
                },
                "set_project",
            ),
            (
                Operation::SetStatus {
                    status: Status("Draft".to_string()),
                },
                "set_status",
            ),
            (Operation::SetFields { fields: Map::new() }, "set_fields"),
            (
                Operation::SetTags {
                    tags: vec!["a".to_string()],
                },
                "set_tags",
            ),
            (
                Operation::AddRelation {
                    type_: see_also(),
                    to: "1".to_string(),
                },
                "add_relation",
            ),
            (
                Operation::RemoveRelation {
                    type_: see_also(),
                    to: "1".to_string(),
                },
                "remove_relation",
            ),
        ]
    }

    #[test]
    fn an_operation_has_the_name_of_its_key_op() {
        let operations = operations();
        assert_eq!(operations.len(), 12);
        for (operation, name) in &operations {
            assert_eq!(operation.name(), *name);
            let value = serde_json::to_value(operation).unwrap();
            assert_eq!(value["op"], json!(name));
            let back: Operation = serde_json::from_value(value).unwrap();
            assert_eq!(&back, operation);
        }
    }

    #[test]
    fn an_operation_refuses_an_unknown_op_an_unknown_key_and_a_missing_key() {
        let error = serde_json::from_str::<Operation>(r#"{"op": "explode"}"#).unwrap_err();
        assert!(error.to_string().contains("unknown variant `explode`"));
        assert!(
            serde_json::from_value::<Operation>(json!({ "op": "set_title", "titel": "x" }))
                .is_err()
        );
        assert!(serde_json::from_value::<Operation>(json!({ "op": "set_title" })).is_err());
        assert!(
            serde_json::from_value::<Operation>(json!({ "op": "set_title", "title": 1 })).is_err()
        );
        assert!(
            serde_json::from_value::<Operation>(json!({ "op": "add_relation", "to": "1" }))
                .is_err()
        );
    }

    #[test]
    fn an_insert_point_is_start_end_or_the_id_of_a_block() {
        for (point, form) in [
            (InsertPoint::Start, json!("start")),
            (InsertPoint::End, json!("end")),
            (
                InsertPoint::After(BlockId("abcd1234".to_string())),
                json!("abcd1234"),
            ),
        ] {
            assert_eq!(serde_json::to_value(&point).unwrap(), form);
            let back: InsertPoint = serde_json::from_value(form).unwrap();
            assert_eq!(back, point);
        }
        assert!(serde_json::from_value::<InsertPoint>(json!(7)).is_err());
        let operation: Operation = serde_json::from_value(json!({
            "op": "insert_blocks", "after": "start", "markdown": "# Title"
        }))
        .unwrap();
        assert_eq!(
            operation,
            Operation::InsertBlocks {
                after: InsertPoint::Start,
                markdown: "# Title".to_string()
            }
        );
    }

    #[test]
    fn a_block_id_with_the_prefix_nz_gives_the_id_without_the_prefix() {
        let block = BlockId("abcd1234".to_string());
        for (value, operation) in [
            (
                json!({ "op": "replace_block", "block_id": "nz:abcd1234", "markdown": "T" }),
                Operation::ReplaceBlock {
                    block_id: block.clone(),
                    markdown: "T".to_string(),
                },
            ),
            (
                json!({ "op": "delete_block", "block_id": "nz:abcd1234" }),
                Operation::DeleteBlock {
                    block_id: block.clone(),
                },
            ),
            (
                json!({ "op": "set_block_gate", "block_id": "nz:abcd1234", "gate": "g" }),
                Operation::SetBlockGate {
                    block_id: block.clone(),
                    gate: "g".to_string(),
                },
            ),
        ] {
            let back: Operation = serde_json::from_value(value).unwrap();
            assert_eq!(back, operation);
        }
        let point: InsertPoint = serde_json::from_value(json!("nz:abcd1234")).unwrap();
        assert_eq!(point, InsertPoint::After(block.clone()));
        // The JSON form of an operation has the id with no prefix.
        assert_eq!(serde_json::to_value(&point).unwrap(), json!("abcd1234"));
        let operation = Operation::InsertBlocks {
            after: InsertPoint::After(block),
            markdown: "T".to_string(),
        };
        assert_eq!(
            serde_json::to_value(&operation).unwrap(),
            json!({ "op": "insert_blocks", "after": "abcd1234", "markdown": "T" })
        );
    }

    #[test]
    fn only_the_prefix_at_the_start_is_removed() {
        for value in [
            "abcd1234",
            "xnz:abcd1234",
            " nz:abcd1234",
            "<!-- nz:abcd1234 -->",
        ] {
            let point: InsertPoint = serde_json::from_value(json!(value)).unwrap();
            assert_eq!(point, InsertPoint::After(BlockId(value.to_string())));
        }
        let start: InsertPoint = serde_json::from_value(json!("start")).unwrap();
        let end: InsertPoint = serde_json::from_value(json!("end")).unwrap();
        assert_eq!(start, InsertPoint::Start);
        assert_eq!(end, InsertPoint::End);
    }

    #[test]
    fn the_requests_of_the_writes_of_an_item_have_the_names_of_the_plan() {
        let request: CreateItemRequest = serde_json::from_value(json!({
            "kind": "task",
            "title": "Title",
            "project": "nazarick",
            "status": "Draft",
            "slug": "title",
            "tags": ["a"],
            "fields": { "priority": "High" },
            "markdown": "# Title",
            "relations": [{ "type": "has-plan", "to": "plan-1" }],
            "gate": "g1"
        }))
        .unwrap();
        assert_eq!(request.kind, Kind::Task);
        assert_eq!(request.project.as_deref(), Some("nazarick"));
        assert_eq!(
            request.relations,
            Some(vec![RelationInput {
                type_: RelationType("has-plan".to_string()),
                to: "plan-1".to_string()
            }])
        );
        let minimal: CreateItemRequest =
            serde_json::from_value(json!({ "kind": "task", "title": "Title" })).unwrap();
        assert_eq!(minimal.markdown, None);
        assert_eq!(
            serde_json::to_value(&minimal).unwrap(),
            json!({ "kind": "task", "title": "Title" })
        );
        assert!(serde_json::from_value::<CreateItemRequest>(json!({ "kind": "task" })).is_err());
        assert!(
            serde_json::from_value::<CreateItemRequest>(
                json!({ "kind": "task", "title": "Title", "gat": "g1" })
            )
            .is_err()
        );

        let request: UpdateItemRequest = serde_json::from_value(json!({
            "id": 4, "expected_version": 2,
            "ops": [{ "op": "replace_block", "block_id": "abcd1234", "markdown": "A" }]
        }))
        .unwrap();
        assert_eq!(request.id, ItemId(4));
        assert_eq!(request.expected_version, 2);
        assert_eq!(request.ops.len(), 1);
        assert_eq!(request.ops[0].name(), "replace_block");
    }

    #[test]
    fn the_error_of_a_body_names_the_field_body() {
        for body in [
            "{",
            "[]",
            r#"{ "id": "x", "expected_version": 1, "ops": [] }"#,
            r#"{ "id": 1, "expected_version": 1, "ops": "none" }"#,
        ] {
            let error = body_error(
                body,
                serde_json::from_str::<UpdateItemRequest>(body).unwrap_err(),
            );
            assert_eq!(error.code, ErrorCode::InvalidArgument, "{body}");
            assert_eq!(error.details, json!({ "field": "body" }), "{body}");
            assert!(!error.message.is_empty());
        }
    }

    #[test]
    fn the_error_of_a_body_names_the_operation_that_is_not_valid() {
        let body = r#"{ "id": 1, "expected_version": 1, "ops": [
            { "op": "set_title", "title": "A" }, { "op": "explode" } ] }"#;
        let error = body_error(
            body,
            serde_json::from_str::<UpdateItemRequest>(body).unwrap_err(),
        );
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert_eq!(
            error.details,
            json!({ "field": "body", "index": 1, "op": "explode" })
        );

        // A missing key of the operation.
        let body = r#"{ "id": 1, "expected_version": 1, "ops": [
            { "op": "replace_block", "block_id": "abcd1234" } ] }"#;
        let error = body_error(
            body,
            serde_json::from_str::<UpdateItemRequest>(body).unwrap_err(),
        );
        assert_eq!(
            error.details,
            json!({ "field": "body", "index": 0, "op": "replace_block" })
        );

        // An operation without a key `op` has the index only.
        let body = r#"{ "id": 1, "expected_version": 1, "ops": [ { "title": "A" } ] }"#;
        let error = body_error(
            body,
            serde_json::from_str::<UpdateItemRequest>(body).unwrap_err(),
        );
        assert_eq!(error.details, json!({ "field": "body", "index": 0 }));
    }

    #[test]
    fn the_sort_has_the_names_in_snake_case() {
        for (sort, name) in [
            (Sort::UpdatedDesc, "updated_desc"),
            (Sort::UpdatedAsc, "updated_asc"),
            (Sort::TitleAsc, "title_asc"),
            (Sort::TitleDesc, "title_desc"),
            (Sort::Status, "status"),
            (Sort::TokensDesc, "tokens_desc"),
            (Sort::TokensAsc, "tokens_asc"),
        ] {
            assert_eq!(serde_json::to_value(sort).unwrap(), json!(name));
            let back: Sort = serde_json::from_value(json!(name)).unwrap();
            assert_eq!(back, sort);
        }
        assert_eq!(Sort::default(), Sort::UpdatedDesc);
    }

    #[test]
    fn the_gate_state_and_the_direction_keep_the_names_of_the_plan() {
        for (state, name) in [
            (GateState::Open, "open"),
            (GateState::Released, "released"),
            (GateState::Discarded, "discarded"),
            (GateState::Merged, "merged"),
        ] {
            assert_eq!(serde_json::to_value(state).unwrap(), json!(name));
        }
        assert_eq!(serde_json::to_value(Direction::Out).unwrap(), json!("out"));
        assert_eq!(serde_json::to_value(Direction::In).unwrap(), json!("in"));
        assert_eq!(Direction::from(RowDirection::In), Direction::In);
    }

    #[test]
    fn type_is_the_json_name_of_type_() {
        let edge: Edge = serde_json::from_value(json!({
            "from": 1, "type": "see-also", "to": 2, "dangling": false
        }))
        .unwrap();
        assert_eq!(edge.type_.as_str(), "see-also");
        assert_eq!(
            serde_json::to_value(&edge).unwrap(),
            json!({ "from": 1, "type": "see-also", "to": 2, "dangling": false })
        );

        let relation: RelationView = serde_json::from_value(json!({
            "type": "see-also",
            "direction": "in",
            "other": {
                "id": 3, "kind": "task", "slug": "a", "title": "A", "status": "Initial",
                "project": null, "priority": null, "updated_at": "2026-11-26T10:00:00.000Z",
                "token_count": 57, "deleted": false
            },
            "dangling": false
        }))
        .unwrap();
        assert_eq!(relation.direction, Direction::In);
        assert_eq!(relation.other.id, ItemId(3));
        assert_eq!(relation.other.token_count, 57);
    }

    #[test]
    fn a_request_refuses_an_unknown_key() {
        assert!(
            serde_json::from_value::<IdentityRequest>(json!({
                "name": "nova", "workspace": "ws", "branch": "main", "gate": null, "tokn": "x"
            }))
            .is_err()
        );
        let request: IdentityRequest = serde_json::from_value(json!({
            "name": "nova", "workspace": "ws", "branch": "main"
        }))
        .unwrap();
        assert_eq!(request.project, None);
        assert_eq!(request.gate, None);
        // The keys `null` are the same as the keys that are absent.
        let request: IdentityRequest = serde_json::from_value(json!({
            "name": "nova", "workspace": "ws", "branch": "main", "project": null, "gate": null
        }))
        .unwrap();
        assert_eq!(request.project, None);

        assert!(serde_json::from_value::<GatesRequest>(json!({ "states": "open" })).is_err());
        assert!(serde_json::from_value::<ReleaseGateRequest>(json!({ "gate": ["a"] })).is_err());
    }

    #[test]
    fn discard_gate_dry_run_is_true_by_default() {
        let request: DiscardGateRequest =
            serde_json::from_value(json!({ "gates": ["a"] })).unwrap();
        assert!(request.dry_run);
        let request: DiscardGateRequest =
            serde_json::from_value(json!({ "gates": ["a"], "dry_run": false })).unwrap();
        assert!(!request.dry_run);
    }

    #[test]
    fn the_identity_view_keeps_the_fields_of_the_identity_and_drops_the_id() {
        let identity = Identity {
            id: 4,
            name: "nova".to_string(),
            workspace: "ws".to_string(),
            project: Some("nazarick".to_string()),
            branch: Some("feature/x".to_string()),
            gate: Some("g1".to_string()),
        };
        let view = IdentityView::from(&identity);
        assert_eq!(
            serde_json::to_value(&view).unwrap(),
            json!({
                "name": "nova",
                "workspace": "ws",
                "project": "nazarick",
                "branch": "feature/x",
                "gate": "g1"
            })
        );
        assert_eq!(IdentityView::from(identity.clone()), view);
    }

    #[test]
    fn the_types_of_the_graph_of_the_web_page_read_and_write_their_json() {
        let request: GraphAllRequest = serde_json::from_value(json!({
            "kinds": ["task", "plan"],
            "status": ["Initial", "Draft"],
            "project": "nazarick",
            "types": ["see-also", "has-plan"]
        }))
        .unwrap();
        assert_eq!(request.kinds, Some(vec![Kind::Task, Kind::Plan]));
        assert_eq!(
            request.status,
            StatusFilter::Only(vec![Status("Initial".into()), Status("Draft".into())])
        );
        assert_eq!(request.project, Some("nazarick".to_string()));
        assert_eq!(
            request.types,
            Some(vec![
                RelationType("see-also".to_string()),
                RelationType("has-plan".to_string())
            ])
        );
        assert_eq!(
            serde_json::to_value(&request).unwrap(),
            json!({
                "kinds": ["task", "plan"],
                "status": ["Initial", "Draft"],
                "project": "nazarick",
                "types": ["see-also", "has-plan"]
            })
        );

        // An absent `kinds`, `project` or `types` is `None`, and stays out of the JSON.
        let request: GraphAllRequest = serde_json::from_value(json!({ "status": "all" })).unwrap();
        assert_eq!(request.kinds, None);
        assert_eq!(request.status, StatusFilter::All);
        assert_eq!(request.project, None);
        assert_eq!(request.types, None);
        assert_eq!(
            serde_json::to_value(&request).unwrap(),
            json!({ "status": "all" })
        );

        let edge = GraphEdge {
            from: ItemId(1),
            type_: RelationType("see-also".to_string()),
            to: ItemId(2),
        };
        assert_eq!(
            serde_json::to_value(&edge).unwrap(),
            json!({ "from": 1, "type": "see-also", "to": 2 })
        );
        let response = GraphAllResponse {
            nodes: vec![],
            edges: vec![edge],
        };
        let read: GraphAllResponse =
            serde_json::from_value(serde_json::to_value(&response).unwrap()).unwrap();
        assert_eq!(read, response);

        // A key that the type does not have gives an error.
        assert!(
            serde_json::from_value::<GraphAllRequest>(json!({ "status": "all", "x": 1 })).is_err()
        );
        assert!(
            serde_json::from_value::<GraphEdge>(
                json!({ "from": 1, "type": "see-also", "to": 2, "dangling": false })
            )
            .is_err()
        );
        assert!(
            serde_json::from_value::<GraphAllResponse>(
                json!({ "nodes": [], "edges": [], "items": [] })
            )
            .is_err()
        );
    }
}
