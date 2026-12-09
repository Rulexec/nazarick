//! The recovery from the history: the state of an item at a time, and the differences with
//! the current state (FR-62).
//!
//! - [`read_state`] reads the current state of an item: the item, its page and its outgoing
//!   relations.
//! - [`compute_state_at`] rebuilds the state of an item at a time from the `before` of the
//!   history entries after that time (decision 24 of the grand plan).
//! - [`diff_states`] compares two states of one item.

use std::collections::HashMap;

use nazarick_core::error::{Error, Result};
use nazarick_core::model::{Block, BlockId, Item, ItemId, Relation};
use nazarick_store::ops;
use nazarick_store::repo::{blocks, history, items, relations};
use nazarick_store::rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::use_cases::state;

pub mod purge;
pub mod restore;
pub mod snapshot_file;
pub mod undo;

pub use purge::{PurgeItem, PurgePlan, PurgeResult, apply_purge, count_history_rows, plan_purge};
pub use restore::{RestoreItem, RestorePlan, RestoreResult, apply_restore, plan_restore};
pub use snapshot_file::{SnapshotRestoreResult, restore_from_snapshot};
pub use undo::{UndoAction, UndoPlan, UndoResult, UndoStep, apply_undo, plan_undo};

/// The state of an item: the item, the blocks of its page in the order of the page, and the
/// relations that start at the item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemState {
    /// The item.
    pub item: Item,
    /// The blocks of the page, in the order of the positions.
    pub blocks: Vec<Block>,
    /// The relations from the item to other items.
    pub relations: Vec<Relation>,
}

/// Reads the current state of the item `item_id`. The result is `None` when the database
/// does not have the item.
pub fn read_state(conn: &Connection, item_id: ItemId) -> Result<Option<ItemState>> {
    let Some(item) = items::get(conn, item_id)? else {
        return Ok(None);
    };
    let mut blocks = blocks::list(conn, item_id)?;
    normalize_positions(&mut blocks);
    let mut relation_list = relations::outgoing(conn, item_id)?;
    relation_list.retain(|row| !row.dangling);
    let mut relations: Vec<Relation> = relation_list
        .into_iter()
        .map(|row| Relation {
            from: row.from,
            type_: row.type_,
            to: row.to,
        })
        .collect();
    relations.sort_by(|a, b| (a.to.0, a.type_.as_str()).cmp(&(b.to.0, b.type_.as_str())));
    Ok(Some(ItemState {
        item,
        blocks,
        relations,
    }))
}

/// Rebuilds the state of the item `item_id` at its version `version`, from the history
/// (the base of the diff of `edit --from`, FR-60).
///
/// Each update of an item (`update_item` with operations) is one transaction and adds 1
/// to its version. The state at `version` is the current state with the updates after it
/// reverted: the function walks the transactions of the history of the item, the newest
/// first, and reverts one transaction per version above `version`. The entries of the
/// item in a transaction have the version after the update in their `before`; a
/// difference with the count is a history that does not follow the rule.
///
/// The result is `None` when the item does not exist, when `version` is not a version of
/// the item, and when the history does not permit an exact base: a transaction to revert
/// is not an update (a restore, an undo, a gate, the creation), or the versions in its
/// entries do not match the count (the history was purged, or the item comes from a
/// snapshot).
pub fn state_at_version(
    conn: &Connection,
    item_id: ItemId,
    version: i64,
) -> Result<Option<ItemState>> {
    let Some(current) = items::get(conn, item_id)? else {
        return Ok(None);
    };
    if version < 1 || version > current.version {
        return Ok(None);
    }
    let entries = history::for_item(conn, item_id)?;
    // The entries to revert, the newest first: one transaction per version above `version`.
    let mut to_revert = Vec::new();
    let mut version_now = current.version;
    let mut rest = entries.as_slice();
    while version_now > version {
        let Some(seq) = rest.first().map(|entry| entry.seq) else {
            return Ok(None);
        };
        let count = rest.iter().take_while(|entry| entry.seq == seq).count();
        let (transaction, after) = rest.split_at(count);
        if !transaction
            .iter()
            .all(|entry| UPDATE_OPERATIONS.contains(&entry.operation.as_str()))
        {
            return Ok(None);
        }
        // The entries of the item name the version after the update.
        if transaction
            .iter()
            .filter_map(|entry| item_version(entry.before.as_ref()))
            .any(|recorded| recorded != version_now)
        {
            return Ok(None);
        }
        to_revert.extend_from_slice(transaction);
        rest = after;
        version_now -= 1;
    }
    compute_state(conn, item_id, to_revert)
}

/// The operations of the history that an update of an item records. Each update is one
/// transaction and adds 1 to the version.
const UPDATE_OPERATIONS: [&str; 11] = [
    ops::SET_TITLE,
    ops::SET_SLUG,
    ops::SET_PROJECT,
    ops::SET_STATUS,
    ops::SET_TAGS,
    ops::SET_FIELDS,
    ops::BLOCK_INSERT,
    ops::BLOCK_REPLACE,
    ops::BLOCK_DELETE,
    ops::RELATION_ADD,
    ops::RELATION_REMOVE,
];

/// The version of the item in a snapshot `{"entity": "item", "state": {..}}`.
fn item_version(snapshot: Option<&Value>) -> Option<i64> {
    let (entity, state) = parts(snapshot?).ok()?;
    (entity == state::ITEM)
        .then(|| {
            state
                .and_then(|state| state.get("version"))
                .and_then(Value::as_i64)
        })
        .flatten()
}

/// Rebuilds the state of the item `item_id` at the time `time`, from the history.
///
/// The time is RFC 3339 text in UTC with milliseconds, the form of `at` in the history. The
/// function starts with the current state, then applies the `before` of each history entry
/// of the item after `time`, the newest first: the `before` of an entry is the full state of
/// its entity before the change. Gates do not revert. The result is `None` when the item did
/// not exist at `time`, and when the database does not have the item now.
pub fn compute_state_at(
    conn: &Connection,
    item_id: ItemId,
    time: &str,
) -> Result<Option<ItemState>> {
    compute_state(conn, item_id, history::for_item_since(conn, item_id, time)?)
}

/// Rebuilds the state of the item `item_id` from its current state and the history entries
/// `entries` after the wanted state, the newest first: each entry gives its `before`.
fn compute_state(
    conn: &Connection,
    item_id: ItemId,
    entries: Vec<history::HistoryRow>,
) -> Result<Option<ItemState>> {
    let Some(mut state_at) = read_state(conn, item_id)? else {
        return Ok(None);
    };
    // The order of the application of the entries, for the blocks with one position: the
    // entries apply the newest first, and the deletes of one call move the page up, thus
    // the `before` of each of them can have the position of the first deleted block.
    let mut applied: Vec<BlockId> = Vec::new();
    for entry in entries {
        if let Some(block_id) = &entry.block_id {
            applied.push(block_id.clone());
        }
        let Some(before) = entry.before else {
            // No `before` (`null`): the entity did not exist before the change.
            match entry.operation.as_str() {
                ops::ITEM_CREATE => return Ok(None),
                ops::BLOCK_INSERT => {
                    state_at
                        .blocks
                        .retain(|block| Some(&block.id) != entry.block_id.as_ref());
                }
                ops::RELATION_ADD => {
                    let after = entry.after.clone().ok_or_else(|| {
                        bad_snapshot("the entry of a relation has neither `before` nor `after`")
                    })?;
                    let (_, snapshot) = parts(&after)?;
                    let relation: Relation = decode(snapshot.ok_or_else(|| {
                        bad_snapshot("the `after` of the entry of a relation is `null`")
                    })?)?;
                    state_at.relations.retain(|other| other != &relation);
                }
                _ => {}
            }
            continue;
        };
        let (entity, snapshot) = parts(&before)?;
        match entity {
            state::ITEM => match snapshot {
                None => return Ok(None),
                Some(snapshot) => state_at.item = decode(snapshot)?,
            },
            state::BLOCK => match snapshot {
                None => state_at
                    .blocks
                    .retain(|block| Some(&block.id) != entry.block_id.as_ref()),
                Some(snapshot) => {
                    let block: Block = decode(snapshot)?;
                    match state_at
                        .blocks
                        .iter_mut()
                        .find(|other| other.id == block.id)
                    {
                        Some(other) => *other = block,
                        None => state_at.blocks.push(block),
                    }
                }
            },
            state::RELATION => {
                // The relation was there before the entry (the entry removes it): it is
                // in the state at `time`.
                let relation: Relation = decode(snapshot.ok_or_else(|| {
                    bad_snapshot("the entry of a relation has a `before` that is `null`")
                })?)?;
                if !state_at.relations.contains(&relation) {
                    state_at.relations.push(relation);
                }
            }
            // A gate does not revert (FR-62). The entry `restore` is a summary: the
            // entries of its changes are before it in the history.
            state::GATE | restore::RESTORE_ENTITY => {}
            other => {
                return Err(Error::internal(format!(
                    "The history has an entry with the entity `{other}`."
                )));
            }
        }
    }
    // The order of the entries of one position. The entries apply the newest first. The
    // delete of a block moves the blocks after it down by one position, so the `before` of
    // each block that a delete removes can have the position of the first block that the
    // call removed. On one position, the block of the entry that applied last (the oldest
    // entry) was the first on the page, then the other entries from the oldest to the
    // newest, then the blocks that no entry names.
    let rank = |block: &Block| {
        applied
            .iter()
            .position(|id| *id == block.id)
            .map_or(usize::MAX, |index| usize::MAX - 1 - index)
    };
    state_at
        .blocks
        .sort_by_key(|block| (block.position, rank(block)));
    normalize_positions(&mut state_at.blocks);
    state_at
        .relations
        .sort_by(|a, b| (a.to.0, a.type_.as_str()).cmp(&(b.to.0, b.type_.as_str())));
    Ok(Some(state_at))
}

/// The differences between the current state `current` and the state `target` of the same
/// item.
///
/// A block is different when `markdown`, `kind`, `gap_before`, `gate` or `origin` is
/// different. The item is different when a system field is different.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemDiff {
    /// The id of the item.
    pub item_id: ItemId,
    /// The blocks of the target that the current page does not have.
    pub blocks_to_insert: Vec<Block>,
    /// The blocks of the target that the current page has with another content.
    pub blocks_to_replace: Vec<Block>,
    /// The blocks of the current page that the target does not have.
    pub blocks_to_delete: Vec<BlockId>,
    /// The ids of the blocks of the target page, in the order of the target page.
    pub block_order: Vec<BlockId>,
    /// The relations of the target that the current state does not have.
    pub relations_to_add: Vec<Relation>,
    /// The item of the target when a system field is different, or `None`.
    pub item_changed: Option<Item>,
    /// `true` when the item is deleted now and was not deleted in the target.
    pub undelete: bool,
}

/// The differences of an item that has none.
pub(crate) fn empty_diff(item_id: ItemId) -> ItemDiff {
    ItemDiff {
        item_id,
        blocks_to_insert: Vec::new(),
        blocks_to_replace: Vec::new(),
        blocks_to_delete: Vec::new(),
        block_order: Vec::new(),
        relations_to_add: Vec::new(),
        item_changed: None,
        undelete: false,
    }
}

impl ItemDiff {
    /// `true` when the apply changes something.
    pub fn has_changes(&self) -> bool {
        !self.blocks_to_insert.is_empty()
            || !self.blocks_to_replace.is_empty()
            || !self.blocks_to_delete.is_empty()
            || !self.relations_to_add.is_empty()
            || self.item_changed.is_some()
    }
}

/// Compares the current state `current` with the state `target` of the same item.
pub fn diff_states(current: &ItemState, target: &ItemState) -> ItemDiff {
    let mut diff = empty_diff(current.item.id);
    let by_id: HashMap<&BlockId, &Block> = current.blocks.iter().map(|b| (&b.id, b)).collect();
    for block in &target.blocks {
        match by_id.get(&block.id) {
            None => diff.blocks_to_insert.push(block.clone()),
            Some(other) => {
                if !same_block(other, block) {
                    diff.blocks_to_replace.push(block.clone());
                }
            }
        }
    }
    for block in &current.blocks {
        if !target.blocks.iter().any(|other| other.id == block.id) {
            diff.blocks_to_delete.push(block.id.clone());
        }
    }
    diff.block_order = target.blocks.iter().map(|block| block.id.clone()).collect();
    for relation in &target.relations {
        if !current.relations.contains(relation) {
            diff.relations_to_add.push(relation.clone());
        }
    }
    diff.undelete = current.item.deleted_at.is_some() && target.item.deleted_at.is_none();
    if !same_item(&current.item, &target.item) {
        diff.item_changed = Some(target.item.clone());
    }
    diff
}

/// `true` when `current` and `target` are the same item: the same system fields.
pub(crate) fn same_item(current: &Item, target: &Item) -> bool {
    current.slug == target.slug
        && current.title == target.title
        && current.project == target.project
        && current.status == target.status
        && current.tags == target.tags
        && current.fields == target.fields
        && current.source == target.source
        && current.deleted_at == target.deleted_at
}

/// The slug and the project that the item `id` gets when its state becomes the state of
/// `target`, with the notes of the values that stay.
///
/// A slug is unique in one scope, in each kind. The item gets the slug and the project of
/// `target` when no other item has that pair. When another item has the pair, the item keeps
/// the slug of `current` and gets the project of `target`: the note says `slug taken by
/// #<id>`. When another item has the slug of `current` in the project of `target` too, the
/// item keeps the project of `current`: a second note gives the reason.
pub(crate) fn slug_and_project(
    conn: &Connection,
    id: ItemId,
    current: &Item,
    target: &Item,
) -> Result<(String, Option<String>, Vec<String>)> {
    let taken = |slug: &str, project: Option<&str>| -> Result<Option<ItemId>> {
        Ok(items::get_by_slug(conn, slug, project)?
            .filter(|other| other.id != id)
            .map(|other| other.id))
    };
    let mut notes = Vec::new();
    if let Some(other) = taken(&target.slug, target.project.as_deref())? {
        notes.push(format!("slug taken by #{other}"));
        if let Some(other) = taken(&current.slug, target.project.as_deref())? {
            notes.push(format!(
                "project kept: the slug {} is taken by #{other}",
                current.slug
            ));
            return Ok((current.slug.clone(), current.project.clone(), notes));
        }
        return Ok((current.slug.clone(), target.project.clone(), notes));
    }
    Ok((target.slug.clone(), target.project.clone(), notes))
}

/// `true` when `current` and `target` are the same block: the same content, kind, gap, gate
/// and origin.
pub(crate) fn same_block(current: &Block, target: &Block) -> bool {
    current.markdown == target.markdown
        && current.kind == target.kind
        && current.gap_before == target.gap_before
        && current.gate == target.gate
        && current.origin == target.origin
}

/// Puts the positions of the blocks at `0` to `n - 1`, in their order.
fn normalize_positions(blocks: &mut [Block]) {
    for (index, block) in blocks.iter_mut().enumerate() {
        block.position = index as i64;
    }
}

/// The kind and the state of a snapshot `{"entity": <kind>, "state": <snapshot>}`.
pub(super) fn parts(snapshot: &Value) -> Result<(&str, Option<&Value>)> {
    let entity = snapshot
        .get("entity")
        .and_then(Value::as_str)
        .ok_or_else(|| bad_snapshot("it has no `entity`"))?;
    let state = snapshot.get("state");
    Ok((entity, state.filter(|state| !state.is_null())))
}

/// Decodes the snapshot `value` to a value of the type `T`.
pub(super) fn decode<T: serde::de::DeserializeOwned>(value: &Value) -> Result<T> {
    serde_json::from_value(value.clone())
        .map_err(|error| bad_snapshot(&format!("its state is not of the model: {error}")))
}

/// The error of a snapshot of the history that is not in the form of decision 24.
fn bad_snapshot(why: &str) -> Error {
    Error::internal(format!(
        "The history has a snapshot that is not `{{entity, state}}`: {why}."
    ))
}
