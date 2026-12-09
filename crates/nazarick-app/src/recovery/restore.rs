//! `restore` (FR-62): the plan of the differences with the state at a time, and its apply.
//!
//! - [`plan_restore`] changes nothing: it computes the state of each item at the time and
//!   the differences with the current state.
//! - [`apply_restore`] writes the differences of the plan as new changes by the human
//!   identity, in one transaction for all the items.

use nazarick_core::error::{Error, Result};
use nazarick_core::model::{Block, BlockId, GateState, Item, ItemId};
use nazarick_store::ids;
use nazarick_store::ops;
use nazarick_store::repo::identities::HUMAN_ID;
use nazarick_store::repo::{blocks, gates, history, items, relations};
use nazarick_store::rusqlite::{Connection, Transaction};
use nazarick_store::store::{HistoryEntry, HistoryLog};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{ItemDiff, compute_state_at, diff_states, read_state, same_block};
use crate::time_args::parse_time_field;
use crate::use_cases::UseCases;
use crate::use_cases::state;

/// The kind of the entity of the entry `restore`: the summary of the changes of one restore
/// of one item. The state has the item and the list of the changes.
pub const RESTORE_ENTITY: &str = "restore";

/// The note of an item that the database does not have now.
pub const UNAVAILABLE: &str = "unavailable";

/// The plan of `restore`: the differences with the state at the time `to`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestorePlan {
    /// The time of the target state, as RFC 3339 text in UTC with milliseconds.
    pub to: String,
    /// The items of the plan, the smallest id first.
    pub items: Vec<RestoreItem>,
    /// `true` when the plan was applied.
    pub applied: bool,
}

/// One item of a plan of `restore`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestoreItem {
    /// The id of the item.
    pub item_id: ItemId,
    /// The title of the item now. It is empty when the database does not have the item.
    pub title: String,
    /// The differences, or `None` when the item does not exist now (`unavailable`).
    pub diff: Option<ItemDiff>,
    /// The notes of the item: `unavailable`, a slug that stays, or a block that gets a new
    /// id.
    pub notes: Vec<String>,
}

/// The result of the apply of a plan of `restore`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestoreResult {
    /// The plan, with `applied` = `true` and the notes of the apply.
    pub plan: RestorePlan,
    /// The number of the items that changed.
    pub restored: usize,
    /// The number of the items that had no difference.
    pub unchanged: usize,
    /// The number of the items that do not exist now.
    pub unavailable: usize,
}

/// Makes the plan of `restore` to the time `time` (FR-62). Changes nothing.
///
/// The time is RFC 3339 text in UTC with milliseconds, the form of `at` in the history (a
/// date gives the start of that day in UTC). The items are the item `item`, or each item
/// that has a history entry after `time`. An item that the database does not have now is in
/// the plan as `unavailable`.
pub fn plan_restore(conn: &Connection, time: &str, item: Option<ItemId>) -> Result<RestorePlan> {
    let time = parse_time_field("to", time)?;
    let ids = match item {
        Some(id) => vec![id],
        None => item_ids_after(conn, &time)?,
    };
    let mut plan = RestorePlan {
        to: time,
        items: Vec::new(),
        applied: false,
    };
    for id in ids {
        plan.items.push(plan_item(conn, id, &plan.to)?);
    }
    Ok(plan)
}

/// The items that have a history entry after `time`, each one time, the smallest id first.
fn item_ids_after(conn: &Connection, time: &str) -> Result<Vec<ItemId>> {
    let mut ids: Vec<ItemId> = Vec::new();
    for row in history::since(conn, time)? {
        if let Some(id) = row.item_id
            && !ids.contains(&id)
        {
            ids.push(id);
        }
    }
    ids.sort_by_key(|id| id.0);
    Ok(ids)
}

/// The item `id` of the plan at the time `time`.
fn plan_item(conn: &Connection, id: ItemId, time: &str) -> Result<RestoreItem> {
    let Some(current) = read_state(conn, id)? else {
        return Ok(RestoreItem {
            item_id: id,
            title: String::new(),
            diff: None,
            notes: vec![UNAVAILABLE.to_string()],
        });
    };
    let notes;
    let diff = match compute_state_at(conn, id, time)? {
        // The item did not exist at `time`: there is no state to restore.
        None => {
            notes = Vec::new();
            super::empty_diff(id)
        }
        Some(target) => {
            // A slug is unique in one scope: the slug or the project of the target can
            // stay, and a note gives the reason.
            let (slug, project, slug_notes) =
                super::slug_and_project(conn, id, &current.item, &target.item)?;
            notes = slug_notes;
            let mut diff = diff_states(&current, &target);
            if let Some(target_item) = &mut diff.item_changed {
                target_item.slug = slug;
                target_item.project = project;
                // The slug or the project stays: the item has no difference left when they
                // were the only ones.
                if super::same_item(&current.item, target_item) {
                    diff.item_changed = None;
                }
            }
            // Gates are not reverted (FR-62): the plan shows the gate that each block has
            // after the restore.
            let mut to_replace = Vec::new();
            for mut target in diff.blocks_to_replace {
                let Some(current_block) = current.blocks.iter().find(|block| block.id == target.id)
                else {
                    continue;
                };
                target.gate = gate_after_restore(conn, target.gate.as_deref())?;
                if !same_block(current_block, &target) {
                    to_replace.push(target);
                }
            }
            diff.blocks_to_replace = to_replace;
            for target in &mut diff.blocks_to_insert {
                target.gate = gate_after_restore(conn, target.gate.as_deref())?;
            }
            diff
        }
    };
    Ok(RestoreItem {
        item_id: id,
        title: current.item.title.clone(),
        diff: Some(diff),
        notes,
    })
}

/// Applies the plan `plan` (FR-62): each item with a difference gets its differences as new
/// changes by the human identity, in one transaction for all the items. When one item fails,
/// nothing changes. An item with no difference is not touched, and a plan with no
/// difference makes no transaction.
///
/// The entries of the history are the usual entries of each change, then one entry
/// `restore` for the item.
pub fn apply_restore(use_cases: &UseCases, plan: &RestorePlan) -> Result<RestoreResult> {
    let mut result = RestoreResult {
        plan: RestorePlan {
            applied: true,
            ..plan.clone()
        },
        restored: 0,
        unchanged: 0,
        unavailable: 0,
    };
    for item in &plan.items {
        match &item.diff {
            None => result.unavailable += 1,
            Some(diff) if diff.has_changes() => result.restored += 1,
            Some(_) => result.unchanged += 1,
        }
    }
    let to_apply: Vec<RestoreItem> = plan
        .items
        .iter()
        .filter(|item| item.diff.as_ref().is_some_and(ItemDiff::has_changes))
        .cloned()
        .collect();
    if to_apply.is_empty() {
        return Ok(result);
    }
    use_cases.before_write();
    let notes: Vec<(ItemId, Vec<String>)> = use_cases.store.write(HUMAN_ID, |tx, log| {
        let now = log.now().to_string();
        let mut notes = Vec::new();
        for item in &to_apply {
            let diff = item
                .diff
                .as_ref()
                .ok_or_else(|| Error::internal("The item has no difference"))?;
            notes.push((item.item_id, apply_item(tx, log, item.item_id, diff, &now)?));
        }
        Ok(notes)
    })?;
    for (id, item_notes) in notes {
        if let Some(item) = result.plan.items.iter_mut().find(|item| item.item_id == id) {
            item.notes.extend(item_notes);
        }
    }
    Ok(result)
}

/// Applies the differences `diff` of the item `id`, in the transaction `tx` with the history
/// log `log`. The time of each change is `now`. Returns the notes of the item.
fn apply_item(
    tx: &Transaction<'_>,
    log: &mut HistoryLog<'_>,
    id: ItemId,
    diff: &ItemDiff,
    now: &str,
) -> Result<Vec<String>> {
    let current = read_state(tx, id)?.ok_or_else(|| Error::not_found("item", id))?;
    let item_before = state::item_state(tx, id)?;
    let mut changes: Vec<Value> = Vec::new();
    let mut notes = Vec::new();

    // Step 1: the blocks.
    for block_id in &diff.blocks_to_delete {
        let Some(old) = block_of(tx, id, block_id)? else {
            continue;
        };
        blocks::delete(tx, block_id)?;
        log.record(block_entry(
            ops::BLOCK_DELETE,
            id,
            block_id,
            Some(state::entity(state::BLOCK, state::block_state(tx, &old)?)),
            None,
        ))?;
        changes.push(json!({ "operation": ops::BLOCK_DELETE, "block_id": block_id }));
    }
    for target in &diff.blocks_to_replace {
        let Some(old) = block_of(tx, id, &target.id)? else {
            continue;
        };
        blocks::replace(
            tx,
            &target.id,
            blocks::BlockChanges {
                markdown: Some(target.markdown.clone()),
                kind: Some(target.kind),
                gap_before: Some(target.gap_before),
                gate_id: Some(open_gate_id(tx, target.gate.as_deref())?),
                origin: Some(target.origin.clone()),
                now: now.to_string(),
            },
        )?;
        let new = block_of(tx, id, &target.id)?.ok_or_else(|| missing(&target.id))?;
        log.record(block_entry(
            ops::BLOCK_REPLACE,
            id,
            &new.id,
            Some(state::entity(state::BLOCK, state::block_state(tx, &old)?)),
            Some(state::entity(state::BLOCK, state::block_state(tx, &new)?)),
        ))?;
        changes.push(json!({ "operation": ops::BLOCK_REPLACE, "block_id": new.id }));
    }
    // Each recreated block gets its old id when that id is unused, or a new id.
    // Step 4: a recreated block with a gate that is not `open` now is common.
    for target in &diff.blocks_to_insert {
        let block_id = if blocks::id_exists(tx, &target.id)? {
            let new = ids::next_block_id(tx)?;
            notes.push(format!("block {} has the new id {}", target.id, new));
            new
        } else {
            target.id.clone()
        };
        let block = blocks::insert(
            tx,
            blocks::NewBlock {
                id: block_id,
                item_id: id,
                position: target.position,
                kind: target.kind,
                gap_before: target.gap_before,
                markdown: target.markdown.clone(),
                gate_id: open_gate_id(tx, target.gate.as_deref())?,
                origin: target.origin.clone(),
                now: now.to_string(),
            },
        )?;
        log.record(block_entry(
            ops::BLOCK_INSERT,
            id,
            &block.id,
            None,
            Some(state::entity(state::BLOCK, state::block_state(tx, &block)?)),
        ))?;
        changes.push(json!({ "operation": ops::BLOCK_INSERT, "block_id": block.id }));
    }
    // The order of the page is the order of the target.
    let existing = blocks::list(tx, id)?;
    let order: Vec<BlockId> = diff
        .block_order
        .iter()
        .filter(|block_id| existing.iter().any(|block| &block.id == *block_id))
        .cloned()
        .collect();
    let current_order: Vec<BlockId> = existing.iter().map(|block| block.id.clone()).collect();
    if order.len() == existing.len() && order != current_order {
        blocks::set_positions(tx, id, &order)?;
    }

    // Step 2: the item. The differences of the system fields are the usual entries.
    let source = current.item.clone();
    let target = diff.item_changed.as_ref().unwrap_or(&source);
    let mut working = source.clone();
    working.version = source.version + 1;
    working.updated_at = now.to_string();
    let mut changes_of_item = time_change(now);
    // A slug is unique in one scope: the slug or the project of the target can stay, and
    // a note gives the reason.
    let (slug, project, slug_notes) = super::slug_and_project(tx, id, &source, target)?;
    notes.extend(slug_notes);
    if slug != source.slug {
        let before = item_snapshot(&working);
        working.slug = slug.clone();
        record_item(log, id, ops::SET_SLUG, before, &working)?;
        changes_of_item.slug = Some(slug);
    }
    if target.title != source.title {
        let before = item_snapshot(&working);
        working.title = target.title.clone();
        record_item(log, id, ops::SET_TITLE, before, &working)?;
        changes_of_item.title = Some(target.title.clone());
    }
    if project != source.project {
        let before = item_snapshot(&working);
        working.project = project.clone();
        record_item(log, id, ops::SET_PROJECT, before, &working)?;
        changes_of_item.project = Some(project);
    }
    if target.status != source.status {
        let before = item_snapshot(&working);
        working.status = target.status.clone();
        record_item(log, id, ops::SET_STATUS, before, &working)?;
        changes_of_item.status = Some(target.status.clone());
    }
    if target.fields != source.fields {
        let before = item_snapshot(&working);
        working.fields = target.fields.clone();
        record_item(log, id, ops::SET_FIELDS, before, &working)?;
        changes_of_item.fields = Some(target.fields.clone());
    }
    if target.source != source.source {
        let before = item_snapshot(&working);
        working.source = target.source.clone();
        record_item(log, id, ops::ITEM_REPLACE, before, &working)?;
        changes_of_item.source = Some(target.source.clone());
    }
    if target.tags != source.tags {
        let before = item_snapshot(&working);
        working.tags = target.tags.clone();
        record_item(log, id, ops::SET_TAGS, before, &working)?;
    }
    if target.deleted_at != source.deleted_at {
        let undelete = target.deleted_at.is_none();
        let before = item_snapshot(&working);
        working.deleted_at = target.deleted_at.clone();
        record_item(
            log,
            id,
            if undelete {
                ops::ITEM_UNDELETE
            } else {
                ops::ITEM_DELETE
            },
            before,
            &working,
        )?;
    }
    // Step 5: the version has one more, and `updated_at` is now.
    items::update_versioned(tx, id, source.version, changes_of_item)?;
    if working.tags != source.tags {
        items::set_tags(tx, id, &working.tags)?;
    }
    if working.deleted_at != source.deleted_at {
        items::set_deleted_at(tx, id, working.deleted_at.clone())?;
    }

    // Step 3: the relations of the target that are missing.
    for relation in &diff.relations_to_add {
        if items::get(tx, relation.to)?.is_none() {
            notes.push(format!(
                "the item {} of the relation does not exist",
                relation.to
            ));
            continue;
        }
        relations::add(tx, relation.from, &relation.type_, relation.to, now)?;
        log.record(HistoryEntry {
            item_id: Some(id),
            block_id: None,
            operation: ops::RELATION_ADD,
            before: None,
            after: Some(state::entity(
                state::RELATION,
                state::relation_state(relation.from, &relation.type_, relation.to),
            )),
            ref_seq: None,
        })?;
        changes.push(json!({
            "operation": ops::RELATION_ADD,
            "type": relation.type_.as_str(),
            "to": relation.to,
        }));
    }

    // Step 6: one entry `restore` for the item, with the list of the changes.
    log.record(HistoryEntry {
        item_id: Some(id),
        block_id: None,
        operation: ops::RESTORE,
        before: Some(state::entity(
            RESTORE_ENTITY,
            json!({ "item": item_before, "changes": changes }),
        )),
        after: Some(state::entity(
            RESTORE_ENTITY,
            json!({ "item": state::item_state(tx, id)?, "changes": changes }),
        )),
        ref_seq: None,
    })?;
    Ok(notes)
}

/// The changes of an item that change no column of the item: the version and the time of the
/// change only.
pub(super) fn time_change(now: &str) -> items::ItemChanges {
    items::ItemChanges {
        slug: None,
        title: None,
        project: None,
        status: None,
        fields: None,
        source: None,
        now: now.to_string(),
    }
}

/// The block `block_id` when it is a block of the item `id`, or `None`.
pub(super) fn block_of(
    tx: &Transaction<'_>,
    id: ItemId,
    block_id: &BlockId,
) -> Result<Option<Block>> {
    Ok(blocks::get(tx, block_id)?.filter(|block| block.item_id == id))
}

/// The error of a block that left the database inside the restore.
fn missing(block_id: &BlockId) -> Error {
    Error::internal(format!(
        "The block {block_id} is not in the database after its restore."
    ))
}

/// One entry of the history of a change of the block `block_id` of the item `item_id`.
fn block_entry(
    operation: &'static str,
    item_id: ItemId,
    block_id: &BlockId,
    before: Option<Value>,
    after: Option<Value>,
) -> HistoryEntry {
    HistoryEntry {
        item_id: Some(item_id),
        block_id: Some(block_id.clone()),
        operation,
        before,
        after,
        ref_seq: None,
    }
}

/// The id of the gate with the label `label` when that gate exists and is `open`, or `None`
/// (a common block) for no label, for a gate that does not exist, and for a gate that is
/// not `open` now (FR-62: gates are not reverted).
fn open_gate_id(tx: &Connection, label: Option<&str>) -> Result<Option<i64>> {
    let Some(label) = label else {
        return Ok(None);
    };
    Ok(gates::get_by_label(tx, label)?
        .filter(|gate| gate.state == GateState::Open)
        .map(|gate| gate.id))
}

/// The label of the gate that a block has after the restore: `label` when its gate is `open`
/// now, or `None` (a common block).
fn gate_after_restore(conn: &Connection, label: Option<&str>) -> Result<Option<String>> {
    Ok(open_gate_id(conn, label)?.and_then(|_| label.map(str::to_string)))
}

/// The snapshot of the item `item` for the history: the entity `item` with its state.
fn item_snapshot(item: &Item) -> Value {
    state::entity(state::ITEM, state::item_snapshot(item, &item.tags))
}

/// Records one entry `operation` of a change of the item `id`: the state `before` and the
/// state of `after` after the change.
fn record_item(
    log: &mut HistoryLog<'_>,
    id: ItemId,
    operation: &'static str,
    before: Value,
    after: &Item,
) -> Result<()> {
    log.record(HistoryEntry {
        item_id: Some(id),
        block_id: None,
        operation,
        before: Some(before),
        after: Some(item_snapshot(after)),
        ref_seq: None,
    })
}
