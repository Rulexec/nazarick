//! `undo` (FR-63): the plan of the reversal of the history entries of one identity, and its
//! apply.
//!
//! - [`plan_undo`] changes nothing: it takes the entries of the identity from a time, the
//!   newest first, and tells for each one whether the apply reverses it or skips it.
//! - [`apply_undo`] reverses the steps of the plan as new entries `undo` by the human
//!   identity, in one transaction.

use std::collections::BTreeSet;

use nazarick_core::error::{Error, Result};
use nazarick_core::model::{Block, BlockId, GateState, Item, ItemId, Relation, RelationType};
use nazarick_store::ids;
use nazarick_store::ops;
use nazarick_store::repo::identities::{self, HUMAN_ID};
use nazarick_store::repo::{blocks, gates, history, items, relations};
use nazarick_store::rusqlite::{Connection, Transaction};
use nazarick_store::store::{HistoryEntry, HistoryLog};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::restore::{self, RESTORE_ENTITY};
use super::{decode, parts};
use crate::time_args::parse_time_field;
use crate::use_cases::UseCases;
use crate::use_cases::state;

/// The action of the apply for one step of a plan of `undo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UndoAction {
    /// The apply reverses the entry.
    Reverse,
    /// The apply changes nothing for the entry.
    Skip,
}

/// One step of a plan of `undo`: the reversal of one history entry, or its skip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UndoStep {
    /// The `seq` of the transaction of the entry.
    pub seq: i64,
    /// The time of the entry, as RFC 3339 text in UTC with milliseconds.
    pub at: String,
    /// The name of the operation of the entry.
    pub operation: String,
    /// The item of the entry, or `None` when the entry is for a gate.
    pub item_id: Option<ItemId>,
    /// The block of the entry, or `None` when the entry is for no block.
    pub block_id: Option<BlockId>,
    /// The entity of the entry: `item`, `block`, `relation`, `gate` or `restore`.
    pub entity: String,
    /// The action of the apply.
    pub action: UndoAction,
    /// The reason of a skip, or a note of a reversal.
    pub reason: Option<String>,
    /// The snapshots of the entry. They are not in the JSON: the apply needs a plan that
    /// comes from [`plan_undo`].
    #[serde(skip)]
    entry: Option<UndoEntry>,
}

/// The snapshots of the entry of a step, with the identity of that entry.
#[derive(Debug, Clone, PartialEq)]
struct UndoEntry {
    identity_id: i64,
    before: Option<Value>,
    after: Option<Value>,
}

/// The plan of `undo`: the steps for the entries of one identity from a time, the newest
/// first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UndoPlan {
    /// The name of the identity.
    pub identity: String,
    /// The time of the first entry of the plan, as RFC 3339 text in UTC with milliseconds.
    pub since: String,
    /// The steps, the newest first.
    pub steps: Vec<UndoStep>,
    /// `true` when the plan was applied.
    pub applied: bool,
}

/// The result of the apply of a plan of `undo`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UndoResult {
    /// The plan, with `applied` = `true` and the reasons of the skips and the notes.
    pub plan: UndoPlan,
    /// The number of the steps that changed something.
    pub reversed: usize,
    /// The number of the steps that changed nothing.
    pub skipped: usize,
}

/// The entity of a step for the rule of the skips: the block, or the item (an entry of an
/// item or of a relation).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Item(ItemId),
    Block(BlockId),
}

/// The state of a gate in a snapshot of the history.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct GateSnapshot {
    label: String,
    state: GateState,
    #[serde(default)]
    block_ids: Vec<BlockId>,
}

/// One change of the list `changes` of the state of an entry `restore`.
#[derive(Debug, Clone, Deserialize)]
struct RestoreChange {
    operation: String,
    #[serde(default)]
    block_id: Option<BlockId>,
    #[serde(default)]
    type_: Option<String>,
    #[serde(default)]
    to: Option<i64>,
}

/// What the reversal of one step did: whether something changed, and the notes.
#[derive(Debug, Default)]
struct Outcome {
    reversed: bool,
    notes: Vec<String>,
}

impl Outcome {
    /// The outcome of a step that changed nothing, with the reason `reason`.
    fn skipped(reason: impl Into<String>) -> Outcome {
        Outcome {
            reversed: false,
            notes: vec![reason.into()],
        }
    }

    /// The outcome of a step that changed something, with the notes `notes`.
    fn reversed(notes: Vec<String>) -> Outcome {
        Outcome {
            reversed: true,
            notes,
        }
    }
}

/// Makes the plan of `undo` for the identity with the name `name` (FR-63). Changes nothing.
///
/// The steps are the history entries of each identity with that name from the time `since`
/// (`at >= since`), the newest first. `since` is RFC 3339 text in UTC with milliseconds, the
/// form of `at` in the history. A step is `Skip` when another identity changed the entity
/// of the entry after it, and when a newer step of the same entity is `Skip`. A gate entry
/// is always `Reverse`: the blocks that another identity changed later do not get the gate
/// again, and the step has the note. An entry `restore` is a summary: its step reverses each
/// change of its list. An identity that the database does not have gives `not_found`.
pub fn plan_undo(conn: &Connection, name: &str, since: &str) -> Result<UndoPlan> {
    let since = parse_time_field("since", since)?;
    if identities::find_by_name(conn, name)?.is_empty() {
        return Err(Error::not_found("identity", name));
    }
    let mut plan = UndoPlan {
        identity: name.to_string(),
        since,
        steps: Vec::new(),
        applied: false,
    };
    // The entities with a step that is `Skip`: the older entries of these entities are
    // `Skip` too, because the state that they would return to is not there.
    let mut skipped: BTreeSet<Key> = BTreeSet::new();
    for row in history::by_identity_name(conn, name, &plan.since)? {
        let entity = entity_of(&row)?;
        let mut step = UndoStep {
            seq: row.seq,
            at: row.at,
            operation: row.operation,
            item_id: row.item_id,
            block_id: row.block_id.clone(),
            entity: entity.to_string(),
            action: UndoAction::Reverse,
            reason: None,
            entry: Some(UndoEntry {
                identity_id: row.identity.id,
                before: row.before,
                after: row.after,
            }),
        };
        match entity {
            state::BLOCK | state::ITEM | state::RELATION => {
                let no_state = step
                    .entry
                    .as_ref()
                    .is_none_or(|entry| entry.before.is_none() && entry.after.is_none());
                let key = key_of(entity, step.item_id, step.block_id.as_ref());
                match (no_state, key) {
                    (true, _) | (false, None) => {
                        step.skip("The entry has no entity or no state.");
                    }
                    (false, Some(key)) if skipped.contains(&key) => {
                        step.skip("The newer entry of the same entity is skipped.");
                    }
                    (false, Some(key)) => {
                        if let Some(other) =
                            later_identity(conn, &step, step.item_id, step.block_id.as_ref())?
                        {
                            step.skip(format!("changed later by {other}"));
                            skipped.insert(key);
                        }
                    }
                }
            }
            state::GATE => step.reason = gate_notes(conn, &step)?,
            RESTORE_ENTITY => step.reason = restore_notes(conn, &step)?,
            _ => {}
        }
        plan.steps.push(step);
    }
    Ok(plan)
}

/// Applies the plan `plan` (FR-63): each step that is `Reverse` gets one entry `undo` by the
/// human identity, in one transaction for all the steps, the newest first. When one step
/// fails, nothing changes. A plan with no step to reverse makes no transaction.
///
/// Each entry `undo` has `ref_seq` = the `seq` of the reversed entry, the entity of that
/// entry, and the state of the entity before and after the reversal. The items of the
/// reversals get `version` plus one and `updated_at` = now.
pub fn apply_undo(use_cases: &UseCases, plan: &UndoPlan) -> Result<UndoResult> {
    let mut result = UndoResult {
        plan: plan.clone(),
        reversed: 0,
        skipped: 0,
    };
    result.plan.applied = true;
    if !plan
        .steps
        .iter()
        .any(|step| step.action == UndoAction::Reverse)
    {
        result.skipped = count(&result.plan, UndoAction::Skip);
        return Ok(result);
    }
    use_cases.before_write();
    let (steps, reversed, skipped) = use_cases.store.write(HUMAN_ID, |tx, log| {
        let now = log.now().to_string();
        let mut undoing = Undoing {
            tx,
            log,
            now,
            handled: BTreeSet::new(),
            touched: BTreeSet::new(),
            written: BTreeSet::new(),
        };
        let mut steps = plan.steps.clone();
        let mut reversed = 0;
        let mut skipped = 0;
        for (index, step) in plan.steps.iter().enumerate() {
            if step.action == UndoAction::Skip {
                skipped += 1;
                continue;
            }
            let outcome = undoing.one(step)?;
            if outcome.reversed {
                reversed += 1;
            } else {
                steps[index].action = UndoAction::Skip;
                skipped += 1;
            }
            steps[index].reason = notes_of(step.reason.clone(), &outcome.notes);
        }
        undoing.bump_versions()?;
        Ok((steps, reversed, skipped))
    })?;
    result.plan.steps = steps;
    result.reversed = reversed;
    result.skipped = skipped;
    Ok(result)
}

/// The number of the steps with the action `action`.
fn count(plan: &UndoPlan, action: UndoAction) -> usize {
    plan.steps
        .iter()
        .filter(|step| step.action == action)
        .count()
}

/// The reason of a step after the apply: the note of the plan, then the notes of the apply.
fn notes_of(reason: Option<String>, notes: &[String]) -> Option<String> {
    let mut all: Vec<String> = reason.into_iter().collect();
    all.extend(notes.iter().cloned());
    (!all.is_empty()).then(|| all.join("; "))
}

impl UndoStep {
    /// Puts the step at `Skip` with the reason `reason`.
    fn skip(&mut self, reason: impl Into<String>) {
        self.action = UndoAction::Skip;
        self.reason = Some(reason.into());
    }

    /// The snapshots of the entry of the step.
    fn entry(&self) -> Result<&UndoEntry> {
        self.entry.as_ref().ok_or_else(|| {
            Error::internal(
                "A step of `undo` has no snapshot of its entry: the plan must come from `plan_undo`.",
            )
        })
    }
}

/// The kind of the entity of the row: the `entity` of its `before`, or of its `after` when
/// the entity did not exist before the change.
fn entity_of(row: &history::HistoryRow) -> Result<&'static str> {
    let snapshot = row.before.as_ref().or(row.after.as_ref()).ok_or_else(|| {
        Error::internal(format!(
            "The history has an entry `{}` with neither `before` nor `after`.",
            row.operation
        ))
    })?;
    let (entity, _) = parts(snapshot)?;
    Ok(match entity {
        state::ITEM => state::ITEM,
        state::BLOCK => state::BLOCK,
        state::RELATION => state::RELATION,
        state::GATE => state::GATE,
        RESTORE_ENTITY => RESTORE_ENTITY,
        other => {
            return Err(Error::internal(format!(
                "The history has an entry with the entity `{other}`."
            )));
        }
    })
}

/// The entity of the rule of the skips for the step: the block, or the item.
fn key_of(entity: &str, item_id: Option<ItemId>, block_id: Option<&BlockId>) -> Option<Key> {
    match (entity, item_id, block_id) {
        (state::BLOCK, _, Some(block_id)) => Some(Key::Block(block_id.clone())),
        (_, Some(item_id), _) => Some(Key::Item(item_id)),
        _ => None,
    }
}

/// The name of the first other identity that changed the entity after the entry of the
/// step, or `None`. The entity is the block `block_id` when the caller gives one, else the
/// item `item_id`.
fn later_identity(
    conn: &Connection,
    step: &UndoStep,
    item_id: Option<ItemId>,
    block_id: Option<&BlockId>,
) -> Result<Option<String>> {
    let identity_id = step.entry()?.identity_id;
    let item_id = item_id.or(step.item_id);
    if !history::changed_after_by_other(conn, item_id, block_id, step.seq, identity_id)? {
        return Ok(None);
    }
    let rows = match block_id {
        Some(block_id) => history::for_block(conn, block_id)?,
        None => match item_id {
            Some(item_id) => history::for_item(conn, item_id)?,
            None => Vec::new(),
        },
    };
    Ok(rows
        .into_iter()
        .find(|row| row.seq > step.seq && row.identity.id != identity_id)
        .map(|row| row.identity.name))
}

/// The notes of the plan for a step of a gate: the blocks of the entry that another identity
/// changed later. They do not get the gate again.
fn gate_notes(conn: &Connection, step: &UndoStep) -> Result<Option<String>> {
    let mut notes = Vec::new();
    for block_id in gate_candidates(step)? {
        let Some(block) = blocks::get(conn, &block_id)? else {
            continue;
        };
        let Some(other) = later_identity(conn, step, Some(block.item_id), Some(&block_id))? else {
            continue;
        };
        notes.push(no_gate_again(&block_id, &other));
    }
    Ok(join(notes))
}

/// The notes of the plan for a step of an entry `restore`: the changes of its list that
/// another identity changed later.
fn restore_notes(conn: &Connection, step: &UndoStep) -> Result<Option<String>> {
    let mut notes = Vec::new();
    for change in restore_changes(step.entry()?)? {
        let note = match (&change.block_id, change.to) {
            (Some(block_id), _) => later_identity(conn, step, None, Some(block_id))?
                .map(|other| format!("the block {block_id} stays: changed later by {other}")),
            (None, Some(_)) => later_identity(conn, step, None, None)?
                .map(|other| format!("the relation stays: changed later by {other}")),
            (None, None) => None,
        };
        notes.extend(note);
    }
    Ok(join(notes))
}

/// The notes as one text, or `None` when there is no note.
fn join(notes: Vec<String>) -> Option<String> {
    (!notes.is_empty()).then(|| notes.join("; "))
}

/// The note of a block that does not get its gate again.
fn no_gate_again(block_id: &BlockId, other: &str) -> String {
    format!("the block {block_id} does not get the gate again: changed later by {other}")
}

/// The blocks that a step of a gate names: the blocks of `before`, and for `gate_rename` the
/// blocks of `after` too (they have the gate `to`).
fn gate_candidates(step: &UndoStep) -> Result<Vec<BlockId>> {
    let entry = step.entry()?;
    let before: GateSnapshot = decode(state_of(entry.before.as_ref())?)?;
    let mut ids = before.block_ids;
    if step.operation == ops::GATE_RENAME
        && let Some(after) = &entry.after
    {
        let after: GateSnapshot = decode(state_of(Some(after))?)?;
        ids.extend(after.block_ids);
    }
    let mut seen = BTreeSet::new();
    Ok(ids
        .into_iter()
        .filter(|block_id| seen.insert(block_id.clone()))
        .collect())
}

/// The state of a snapshot `{"entity": <kind>, "state": <snapshot>}`.
fn state_of(snapshot: Option<&Value>) -> Result<&Value> {
    snapshot
        .and_then(|snapshot| snapshot.get("state"))
        .filter(|state| !state.is_null())
        .ok_or_else(|| Error::internal("The history has an entry without state."))
}

/// The changes of the list `changes` of the state of an entry `restore`.
fn restore_changes(entry: &UndoEntry) -> Result<Vec<RestoreChange>> {
    let changes = state_of(entry.before.as_ref())?
        .get("changes")
        .ok_or_else(|| Error::internal("The entry `restore` has no list of changes."))?;
    decode(changes)
}

/// The key of a block for the changes that the reversal of an entry `restore` made.
fn block_key(block_id: &BlockId) -> String {
    format!("block:{block_id}")
}

/// The error of a block that left the database inside the undo.
fn missing_block(block_id: &BlockId) -> Error {
    Error::internal(format!(
        "The block {block_id} is not in the database after its undo."
    ))
}

/// The item `id` when the database has it, else the error `not_found`.
fn item_of(conn: &Connection, id: ItemId) -> Result<Item> {
    items::get(conn, id)?.ok_or_else(|| Error::not_found("item", id))
}

/// The apply of the steps of a plan, inside the transaction.
struct Undoing<'a, 'b, 'c> {
    tx: &'a Transaction<'b>,
    log: &'a mut HistoryLog<'c>,
    now: String,
    /// The changes that the reversal of an entry `restore` made: the `seq` of the entry
    /// and the entity.
    handled: BTreeSet<(i64, String)>,
    /// The items of the reversals: they get `version` plus one.
    touched: BTreeSet<ItemId>,
    /// The items whose reversal wrote the item, with its version.
    written: BTreeSet<ItemId>,
}

impl Undoing<'_, '_, '_> {
    /// Reverses the step `step`. The result tells whether something changed, with the notes.
    fn one(&mut self, step: &UndoStep) -> Result<Outcome> {
        if step.entry.is_none() {
            return Ok(Outcome::skipped(
                "The step has no snapshot of its entry: the plan must come from `plan_undo`.",
            ));
        }
        match step.entity.as_str() {
            state::BLOCK => self.undo_block(step),
            state::ITEM => self.undo_item(step),
            state::RELATION => self.undo_relation(step),
            state::GATE => self.undo_gate(step),
            RESTORE_ENTITY => self.undo_restore(step),
            other => Err(Error::internal(format!(
                "The step has the entity `{other}`."
            ))),
        }
    }

    /// Gives `version` plus one and `updated_at` = now to each item of a reversal whose
    /// reversal did not write the item.
    fn bump_versions(&mut self) -> Result<()> {
        let ids: Vec<ItemId> = self
            .touched
            .iter()
            .filter(|id| !self.written.contains(id))
            .copied()
            .collect();
        for id in ids {
            let item = item_of(self.tx, id)?;
            items::update_versioned(self.tx, id, item.version, restore::time_change(&self.now))?;
        }
        Ok(())
    }

    /// Puts the entry `undo` of the step `step` in the history. `before` and `after` are
    /// the snapshots of the entity before and after the reversal.
    fn record(
        &mut self,
        step: &UndoStep,
        before: Option<Value>,
        after: Option<Value>,
    ) -> Result<()> {
        self.log.record(HistoryEntry {
            item_id: step.item_id,
            block_id: step.block_id.clone(),
            operation: ops::UNDO,
            before,
            after,
            ref_seq: Some(step.seq),
        })
    }

    /// The state of the block as a snapshot of the history.
    fn block_snapshot(&self, block: &Block) -> Result<Value> {
        Ok(state::entity(
            state::BLOCK,
            state::block_state(self.tx, block)?,
        ))
    }

    /// The id of the gate with the label `label` when that gate exists and is `open`, or
    /// `None`. A gate that is not `open` now gives a note: the block is common.
    fn gate_id(&self, label: Option<&str>, notes: &mut Vec<String>) -> Result<Option<i64>> {
        let Some(label) = label else {
            return Ok(None);
        };
        Ok(match gates::get_by_label(self.tx, label)? {
            Some(gate) if gate.state == GateState::Open => Some(gate.id),
            _ => {
                notes.push(format!(
                    "the gate `{label}` is not open now, so the block is common"
                ));
                None
            }
        })
    }

    /// Puts the page of the item `item_id` at the positions `0` to `n - 1`, in its order.
    fn renumber(&mut self, item_id: ItemId) -> Result<()> {
        let order: Vec<BlockId> = blocks::list(self.tx, item_id)?
            .iter()
            .map(|block| block.id.clone())
            .collect();
        blocks::set_positions(self.tx, item_id, &order)
    }

    /// The block comes back with the state `target`: with its old id `old_id` when that id
    /// is free, else with a new id (a note).
    fn insert_block(
        &mut self,
        item_id: ItemId,
        old_id: &BlockId,
        target: &Block,
    ) -> Result<(Block, Vec<String>)> {
        let mut notes = Vec::new();
        let id = if blocks::id_exists(self.tx, old_id)? {
            let new = ids::next_block_id(self.tx)?;
            notes.push(format!("block {old_id} has the new id {new}"));
            new
        } else {
            old_id.clone()
        };
        let gate_id = self.gate_id(target.gate.as_deref(), &mut notes)?;
        let block = blocks::insert(
            self.tx,
            blocks::NewBlock {
                id,
                item_id,
                position: target.position,
                kind: target.kind,
                gap_before: target.gap_before,
                markdown: target.markdown.clone(),
                gate_id,
                origin: target.origin.clone(),
                now: self.now.clone(),
            },
        )?;
        Ok((block, notes))
    }

    /// The block `block_id` gets the content, the kind, the gap, the gate and the origin of
    /// `target`.
    fn replace(&mut self, block_id: &BlockId, target: &Block) -> Result<Vec<String>> {
        let mut notes = Vec::new();
        let gate_id = self.gate_id(target.gate.as_deref(), &mut notes)?;
        blocks::replace(
            self.tx,
            block_id,
            blocks::BlockChanges {
                markdown: Some(target.markdown.clone()),
                kind: Some(target.kind),
                gap_before: Some(target.gap_before),
                gate_id: Some(gate_id),
                origin: Some(target.origin.clone()),
                now: self.now.clone(),
            },
        )?;
        Ok(notes)
    }

    /// The state of the block `block_id` before the entry `operation` of the transaction
    /// `seq`, or `None` when the history has no such entry with a `before`.
    fn block_before(&self, seq: i64, operation: &str, block_id: &BlockId) -> Result<Option<Block>> {
        let Some(row) = history::for_block(self.tx, block_id)?
            .into_iter()
            .find(|row| row.seq == seq && row.operation == operation)
        else {
            return Ok(None);
        };
        let Some(snapshot) = row.before else {
            return Ok(None);
        };
        Ok(Some(decode(state_of(Some(&snapshot))?)?))
    }

    /// Reverses an entry of a block: the state of `before` comes back.
    fn undo_block(&mut self, step: &UndoStep) -> Result<Outcome> {
        let (Some(block_id), Some(item_id)) = (step.block_id.clone(), step.item_id) else {
            return Ok(Outcome::skipped("The entry names no block."));
        };
        let key = block_key(&block_id);
        if self.handled.contains(&(step.seq, key.clone())) {
            return Ok(Outcome::skipped(format!(
                "the undo of the restore entry of the transaction {} reverses it",
                step.seq
            )));
        }
        let entry = step.entry()?;
        let before = match entry.before.as_ref() {
            // The block did not exist before the entry: it leaves.
            None => {
                let Some(old) = restore::block_of(self.tx, item_id, &block_id)? else {
                    return Ok(Outcome::skipped("the block is not in the database"));
                };
                let before = Some(self.block_snapshot(&old)?);
                blocks::delete(self.tx, &block_id)?;
                self.renumber(item_id)?;
                self.record(step, before, None)?;
                Vec::new()
            }
            Some(snapshot) => {
                let target: Block = decode(state_of(Some(snapshot))?)?;
                match restore::block_of(self.tx, item_id, &block_id)? {
                    // The block is there: it gets the state of `before`.
                    Some(old) => {
                        let before = Some(self.block_snapshot(&old)?);
                        let notes = self.replace(&block_id, &target)?;
                        let new = restore::block_of(self.tx, item_id, &block_id)?
                            .ok_or_else(|| missing_block(&block_id))?;
                        let after = Some(self.block_snapshot(&new)?);
                        self.record(step, before, after)?;
                        notes
                    }
                    // The block left: it comes back.
                    None => {
                        let (block, notes) = self.insert_block(item_id, &block_id, &target)?;
                        self.renumber(item_id)?;
                        let after = Some(self.block_snapshot(&block)?);
                        self.record(step, None, after)?;
                        notes
                    }
                }
            }
        };
        self.touched.insert(item_id);
        Ok(Outcome::reversed(before))
    }

    /// Reverses an entry of an item: the item gets the system fields of `before`.
    fn undo_item(&mut self, step: &UndoStep) -> Result<Outcome> {
        let Some(id) = step.item_id else {
            return Ok(Outcome::skipped("The entry names no item."));
        };
        let entry = step.entry()?;
        let before_now = Some(state::entity(state::ITEM, state::item_state(self.tx, id)?));
        let mut notes = Vec::new();
        let after = match entry.before.as_ref() {
            // The item did not exist before the entry: it is deleted.
            None => {
                let item = item_of(self.tx, id)?;
                items::update_versioned(
                    self.tx,
                    id,
                    item.version,
                    restore::time_change(&self.now),
                )?;
                items::set_deleted_at(self.tx, id, Some(self.now.clone()))?;
                state::item_state(self.tx, id)?
            }
            Some(snapshot) => {
                let target: Item = decode(state_of(Some(snapshot))?)?;
                let current = item_of(self.tx, id)?;
                // A slug is unique in one scope: the slug or the project of the target can
                // stay, and a note gives the reason.
                let (slug, project, slug_notes) =
                    super::slug_and_project(self.tx, id, &current, &target)?;
                notes = slug_notes;
                let title = (target.title != current.title).then(|| target.title.clone());
                items::update_versioned(
                    self.tx,
                    id,
                    current.version,
                    items::ItemChanges {
                        slug: (slug != current.slug).then_some(slug),
                        title,
                        project: Some(project),
                        status: Some(target.status.clone()),
                        fields: Some(target.fields.clone()),
                        source: Some(target.source.clone()),
                        now: self.now.clone(),
                    },
                )?;
                if target.tags != current.tags {
                    items::set_tags(self.tx, id, &target.tags)?;
                }
                if target.deleted_at != current.deleted_at {
                    items::set_deleted_at(self.tx, id, target.deleted_at.clone())?;
                }
                state::item_state(self.tx, id)?
            }
        };
        self.record(step, before_now, Some(state::entity(state::ITEM, after)))?;
        self.touched.insert(id);
        self.written.insert(id);
        Ok(Outcome::reversed(notes))
    }

    /// Reverses an entry of a relation: the relation of `before` comes back, or the relation
    /// that the entry added leaves.
    fn undo_relation(&mut self, step: &UndoStep) -> Result<Outcome> {
        let Some(item_id) = step.item_id else {
            return Ok(Outcome::skipped("The entry names no item."));
        };
        let entry = step.entry()?;
        let snapshot = entry
            .before
            .as_ref()
            .or(entry.after.as_ref())
            .ok_or_else(|| Error::internal("The entry of the relation has no state."))?;
        let relation: Relation = decode(state_of(Some(snapshot))?)?;
        if self.handled.contains(&(
            step.seq,
            format!(
                "relation:{}:{}:{}",
                relation.from.0,
                relation.type_.as_str(),
                relation.to.0
            ),
        )) {
            return Ok(Outcome::skipped(format!(
                "the undo of the restore entry of the transaction {} reverses it",
                step.seq
            )));
        }
        let state_value = state::entity(
            state::RELATION,
            state::relation_state(relation.from, &relation.type_, relation.to),
        );
        match entry.before.as_ref() {
            // The relation was added: it leaves.
            None => {
                relations::remove(self.tx, relation.from, &relation.type_, relation.to)?;
                self.record(step, Some(state_value), None)?;
            }
            // The relation was there before the entry: it comes back.
            Some(_) => {
                if items::get(self.tx, relation.to)?.is_none() {
                    return Ok(Outcome::skipped(format!(
                        "the item {} of the relation does not exist",
                        relation.to
                    )));
                }
                relations::add(
                    self.tx,
                    relation.from,
                    &relation.type_,
                    relation.to,
                    &self.now,
                )?;
                self.record(step, None, Some(state_value))?;
            }
        }
        self.touched.insert(item_id);
        Ok(Outcome::reversed(Vec::new()))
    }

    /// Reverses an entry of a gate: the gate gets the state of `before`, and the blocks of
    /// the entry get the gate again when another identity did not change them later.
    fn undo_gate(&mut self, step: &UndoStep) -> Result<Outcome> {
        let entry = step.entry()?;
        let before: GateSnapshot = decode(state_of(entry.before.as_ref())?)?;
        let Some(gate) = gates::get_by_label(self.tx, &before.label)? else {
            return Ok(Outcome::skipped(format!(
                "the gate `{}` does not exist",
                before.label
            )));
        };
        let before_now = Some(state::entity(
            state::GATE,
            self.gate_snapshot(&gate.label, gate.state)?,
        ));
        gates::set_state(self.tx, gate.id, before.state, &self.now)?;
        let mut notes = Vec::new();
        for block_id in gate_candidates(step)? {
            let Some(block) = blocks::get(self.tx, &block_id)? else {
                continue;
            };
            if let Some(other) =
                later_identity(self.tx, step, Some(block.item_id), Some(&block_id))?
            {
                notes.push(no_gate_again(&block_id, &other));
                continue;
            }
            blocks::set_gate(self.tx, &block.id, Some(gate.id))?;
            self.touched.insert(block.item_id);
        }
        let after = Some(state::entity(
            state::GATE,
            self.gate_snapshot(&gate.label, before.state)?,
        ));
        self.record(step, before_now, after)?;
        Ok(Outcome::reversed(notes))
    }

    /// The state of the gate `label` in the state `gate_is`, with the blocks that have it
    /// now.
    fn gate_snapshot(&self, label: &str, gate_is: GateState) -> Result<Value> {
        let Some(gate) = gates::get_by_label(self.tx, label)? else {
            return Ok(Value::Null);
        };
        let ids: Vec<BlockId> = blocks::list_by_gate(self.tx, gate.id)?
            .iter()
            .map(|block| block.id.clone())
            .collect();
        Ok(state::gate_state(label, gate_is, &ids))
    }

    /// Reverses an entry `restore`: each change of its list comes back, in the reverse order
    /// of the list, when another identity did not change it later.
    fn undo_restore(&mut self, step: &UndoStep) -> Result<Outcome> {
        let Some(item_id) = step.item_id else {
            return Ok(Outcome::skipped("The entry names no item."));
        };
        if step.operation == ops::UNDO {
            return Ok(Outcome::skipped(
                "An entry `undo` of a restore is not reversed.",
            ));
        }
        let item_before = state::item_state(self.tx, item_id)?;
        let mut notes = Vec::new();
        let mut reversed: Vec<Value> = Vec::new();
        for change in restore_changes(step.entry()?)?.iter().rev() {
            match change.operation.as_str() {
                ops::BLOCK_DELETE | ops::BLOCK_REPLACE | ops::BLOCK_INSERT => {
                    self.restore_block(step, item_id, change, &mut reversed, &mut notes)?
                }
                ops::RELATION_ADD => {
                    self.restore_relation(step, item_id, change, &mut reversed, &mut notes)?
                }
                other => notes.push(format!("the change `{other}` is not reversed")),
            }
        }
        if reversed.is_empty() {
            return Ok(Outcome {
                reversed: false,
                notes,
            });
        }
        let item_after = state::item_state(self.tx, item_id)?;
        let list = reversed.clone();
        let before = Some(state::entity(
            RESTORE_ENTITY,
            json!({ "item": item_before, "changes": list }),
        ));
        let after = Some(state::entity(
            RESTORE_ENTITY,
            json!({ "item": item_after, "changes": reversed }),
        ));
        self.record(step, before, after)?;
        self.touched.insert(item_id);
        Ok(Outcome::reversed(notes))
    }

    /// Reverses one change of a block of an entry `restore`: the block gets its state of
    /// before the restore.
    fn restore_block(
        &mut self,
        step: &UndoStep,
        item_id: ItemId,
        change: &RestoreChange,
        reversed: &mut Vec<Value>,
        notes: &mut Vec<String>,
    ) -> Result<()> {
        let Some(block_id) = &change.block_id else {
            notes.push("the change names no block".to_string());
            return Ok(());
        };
        let key = block_key(block_id);
        if self.handled.contains(&(step.seq, key.clone())) {
            return Ok(());
        }
        if let Some(other) = later_identity(self.tx, step, Some(item_id), Some(block_id))? {
            notes.push(format!(
                "the block {block_id} stays: changed later by {other}"
            ));
            return Ok(());
        }
        let undone = match change.operation.as_str() {
            // The restore inserted the block: it leaves.
            ops::BLOCK_INSERT => match restore::block_of(self.tx, item_id, block_id)? {
                Some(_) => {
                    blocks::delete(self.tx, block_id)?;
                    self.renumber(item_id)?;
                    ops::BLOCK_DELETE
                }
                None => {
                    notes.push(format!(
                        "the block {block_id} stays: it is not in the database"
                    ));
                    return Ok(());
                }
            },
            // The restore deleted the block, or replaced it: it gets its state of `before`.
            _ => {
                let Some(target) = self.block_before(step.seq, &change.operation, block_id)? else {
                    notes.push(format!(
                        "the block {block_id} stays: the history has no entry `{}` for it",
                        change.operation
                    ));
                    return Ok(());
                };
                if change.operation == ops::BLOCK_DELETE {
                    let (_block, mut more) = self.insert_block(item_id, block_id, &target)?;
                    notes.append(&mut more);
                    self.renumber(item_id)?;
                    ops::BLOCK_INSERT
                } else {
                    match restore::block_of(self.tx, item_id, block_id)? {
                        Some(_) => {
                            let more = self.replace(block_id, &target)?;
                            notes.extend(more);
                            ops::BLOCK_REPLACE
                        }
                        None => {
                            notes.push(format!(
                                "the block {block_id} stays: it is not in the database"
                            ));
                            return Ok(());
                        }
                    }
                }
            }
        };
        self.handled.insert((step.seq, key));
        reversed.push(json!({ "operation": undone, "block_id": block_id }));
        Ok(())
    }

    /// Reverses one change of a relation of an entry `restore`: the relation that the
    /// restore added leaves.
    fn restore_relation(
        &mut self,
        step: &UndoStep,
        item_id: ItemId,
        change: &RestoreChange,
        reversed: &mut Vec<Value>,
        notes: &mut Vec<String>,
    ) -> Result<()> {
        let (Some(type_), Some(to)) = (&change.type_, change.to) else {
            notes.push("the change names no relation".to_string());
            return Ok(());
        };
        let to = ItemId(to);
        let key = format!("relation:{item_id}:{type_}:{to}");
        if self.handled.contains(&(step.seq, key.clone())) {
            return Ok(());
        }
        if let Some(other) = later_identity(self.tx, step, Some(item_id), None)? {
            notes.push(format!("the relation stays: changed later by {other}"));
            return Ok(());
        }
        relations::remove(self.tx, item_id, &RelationType(type_.clone()), to)?;
        self.handled.insert((step.seq, key));
        reversed.push(json!({ "operation": ops::RELATION_REMOVE, "type": type_, "to": to }));
        Ok(())
    }
}
