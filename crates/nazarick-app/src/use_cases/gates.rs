//! The use cases of the gates: `gates`, `release_gate`, `discard_gate` and `rename_gate`
//! (FR-20, FR-21).
//!
//! A label that the database does not have, or that is for a gate that is not `open`, gives
//! `invalid_argument` with `details.gate_state`. Each call reads each label of the list before
//! its first change, thus an error changes nothing. Each call is one write with its entries of
//! the history in the same transaction: one entry `gate_release` for each released gate, one
//! entry `gate_discard` for each discarded gate and one entry `block_delete` for each deleted
//! block, and one entry `gate_rename`.

use std::collections::BTreeSet;

use nazarick_core::error::{Error, Result};
use nazarick_core::model::{Block, BlockId, GateState, ItemId};
use nazarick_store::ops;
use nazarick_store::repo::gates::{self, Gate};
use nazarick_store::repo::{blocks, items};
use nazarick_store::rusqlite::{Connection, Transaction};
use nazarick_store::store::HistoryEntry;
use serde_json::Value;

use crate::block_view::{block_view, block_views, gate_states};
use crate::caller::Caller;
use crate::dto::{
    DiscardGateResponse, GateView, GatesRequest, GatesResponse, ReleaseGateResponse,
    RenameGateResponse,
};
use crate::use_cases::UseCases;
use crate::use_cases::gate_error;
use crate::use_cases::gate_label;
use crate::use_cases::identity::required;
use crate::use_cases::state::{self, entity, gate_state};

impl UseCases {
    /// The gates (FR-20), by label. The filter of the state keeps the gates in that state.
    /// The filter of the branch keeps the gates that an identity of that branch picked.
    pub fn gates(&self, request: GatesRequest) -> Result<GatesResponse> {
        self.store.read(|conn| {
            let rows = gates::list(conn, request.state, request.branch.as_deref())?;
            Ok(GatesResponse {
                gates: rows.into_iter().map(GateView::from).collect(),
            })
        })
    }

    /// Releases each gate of `labels` (FR-20): the gate becomes `released`, and its blocks
    /// lose their gate. Each item with a changed block gets `version` plus one.
    pub fn release_gate(&self, caller: &Caller, labels: &[String]) -> Result<ReleaseGateResponse> {
        self.before_write();
        self.store.write(caller.identity_id(), |tx, log| {
            let targets = open_gates(tx, labels)?;
            let mut changed_items = BTreeSet::new();
            let mut blocks_changed = 0usize;
            for gate in &targets {
                let page = blocks::list_by_gate(tx, gate.id)?;
                log.record(gate_entry(
                    ops::GATE_RELEASE,
                    gate_snapshot(&gate.label, GateState::Open, &page),
                    gate_snapshot(&gate.label, GateState::Released, &[]),
                ))?;
                for block in &page {
                    blocks::set_gate(tx, &block.id, None)?;
                    changed_items.insert(block.item_id);
                }
                blocks_changed += page.len();
                gates::set_state(tx, gate.id, GateState::Released, log.now())?;
            }
            for item_id in changed_items {
                bump_version(tx, item_id, log.now())?;
            }
            Ok(ReleaseGateResponse {
                gates: views(tx, &targets)?,
                blocks_changed: blocks_changed as i64,
            })
        })
    }

    /// Discards each gate of `labels` (FR-20).
    ///
    /// With `dry_run`, the call gives the blocks of the gates and changes nothing. Without it,
    /// each block gets one entry `block_delete` in the history, then the block is deleted;
    /// the gates become `discarded`. An item that loses all its blocks stays.
    pub fn discard_gate(
        &self,
        caller: &Caller,
        labels: &[String],
        dry_run: bool,
    ) -> Result<DiscardGateResponse> {
        if dry_run {
            self.discard_gate_dry_run(caller, labels)
        } else {
            self.discard_gate_now(caller, labels)
        }
    }

    /// The dry run of [`UseCases::discard_gate`]: one read, and nothing changes.
    fn discard_gate_dry_run(
        &self,
        caller: &Caller,
        labels: &[String],
    ) -> Result<DiscardGateResponse> {
        self.store.read(|conn| {
            let states = gate_states(conn)?;
            let targets = open_gates(conn, labels)?;
            let mut page = Vec::new();
            for gate in &targets {
                page.extend(block_views(
                    &blocks::list_by_gate(conn, gate.id)?,
                    &states,
                    caller,
                ));
            }
            Ok(DiscardGateResponse {
                dry_run: true,
                gates: views(conn, &targets)?,
                blocks: page,
                deleted: 0,
            })
        })
    }

    /// [`UseCases::discard_gate`] without the dry run: one write.
    fn discard_gate_now(&self, caller: &Caller, labels: &[String]) -> Result<DiscardGateResponse> {
        self.before_write();
        self.store.write(caller.identity_id(), |tx, log| {
            // The flags of the views of the blocks: at this moment the gates are open.
            let states = gate_states(tx)?;
            let targets = open_gates(tx, labels)?;
            let mut page = Vec::new();
            for gate in &targets {
                let blocks_of_gate = blocks::list_by_gate(tx, gate.id)?;
                for block in &blocks_of_gate {
                    page.push(block_view(block, &states, caller));
                    log.record(HistoryEntry {
                        item_id: Some(block.item_id),
                        block_id: Some(block.id.clone()),
                        operation: ops::BLOCK_DELETE,
                        before: Some(entity(state::BLOCK, state::block_state(tx, block)?)),
                        after: None,
                        ref_seq: None,
                    })?;
                    blocks::delete(tx, &block.id)?;
                }
                gates::set_state(tx, gate.id, GateState::Discarded, log.now())?;
                log.record(gate_entry(
                    ops::GATE_DISCARD,
                    gate_snapshot(&gate.label, GateState::Open, &blocks_of_gate),
                    gate_snapshot(&gate.label, GateState::Discarded, &[]),
                ))?;
            }
            Ok(DiscardGateResponse {
                dry_run: false,
                gates: views(tx, &targets)?,
                deleted: page.len() as i64,
                blocks: page,
            })
        })
    }

    /// Renames the gate `from` to `to` (FR-20): each block with `from` gets `to`, and `from`
    /// becomes `merged`. `to` must be `open` or new; a new gate gets now as its `created_at`.
    pub fn rename_gate(&self, caller: &Caller, from: &str, to: &str) -> Result<RenameGateResponse> {
        let from = required(from, "from")?;
        let to = required(to, "to")?;
        if from == to {
            return Err(Error::invalid(
                "to",
                "The gates `from` and `to` are the same gate.",
            ));
        }
        let to = gate_label(&to, "to")?;
        self.before_write();
        self.store.write(caller.identity_id(), |tx, log| {
            let source = open_gate(tx, "from", &from)?;
            let target = match gates::get_by_label(tx, &to)? {
                Some(gate) if gate.state != GateState::Open => {
                    return Err(not_open("to", &to, Some(gate.state)));
                }
                Some(gate) => gate,
                None => gates::insert(tx, &to, GateState::Open, log.now())?,
            };
            let page = blocks::list_by_gate(tx, source.id)?;
            for block in &page {
                blocks::set_gate(tx, &block.id, Some(target.id))?;
            }
            gates::set_state(tx, source.id, GateState::Merged, log.now())?;
            log.record(gate_entry(
                ops::GATE_RENAME,
                gate_snapshot(&from, GateState::Open, &page),
                gate_snapshot(&to, GateState::Open, &page),
            ))?;
            Ok(RenameGateResponse {
                gate: views(tx, &[target])?.remove(0),
            })
        })
    }
}

/// The gates of the labels `labels`: one time each, in the order of the list. Each label must
/// be for a gate that exists and is `open`. The function reads each label before it returns,
/// thus the caller can make its changes after the validation of the whole list.
fn open_gates(conn: &Connection, labels: &[String]) -> Result<Vec<Gate>> {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut targets = Vec::new();
    for label in labels {
        let label = label.trim();
        if seen.insert(label) {
            targets.push(open_gate(conn, "gates", label)?);
        }
    }
    Ok(targets)
}

/// The gate with the label `label` when it exists and is `open`, else the error
/// `invalid_argument` with `details.gate_state` for the field `field`.
fn open_gate(conn: &Connection, field: &str, label: &str) -> Result<Gate> {
    match gates::get_by_label(conn, label)? {
        Some(gate) if gate.state == GateState::Open => Ok(gate),
        Some(gate) => Err(not_open(field, label, Some(gate.state))),
        None => Err(not_open(field, label, None)),
    }
}

/// The error for a label that the database does not have, or that is for a gate that is not
/// open. `details.gate_state` is the state of the gate, or `null` when the gate does not
/// exist.
fn not_open(field: &str, label: &str, state: Option<GateState>) -> Error {
    let is = state.map_or_else(
        || "does not exist".to_string(),
        |state| format!("is {}", state.as_str()),
    );
    gate_error(
        field,
        label,
        state,
        format!("The gate `{label}` {is}. The gate must exist and be open."),
    )
}

/// The entry of the history for the change of the state of one gate: the full state of the
/// gate before and after the change.
fn gate_entry(operation: &'static str, before: Value, after: Value) -> HistoryEntry {
    HistoryEntry {
        item_id: None,
        block_id: None,
        operation,
        before: Some(before),
        after: Some(after),
        ref_seq: None,
    }
}

/// The snapshot of the gate `label` in the state `gate_is`, with the blocks that have it.
fn gate_snapshot(label: &str, gate_is: GateState, blocks: &[Block]) -> Value {
    let ids: Vec<BlockId> = blocks.iter().map(|block| block.id.clone()).collect();
    entity(state::GATE, gate_state(label, gate_is, &ids))
}

/// The views of the gates `gates`, in the order of `gates`.
fn views(conn: &Connection, gates: &[Gate]) -> Result<Vec<GateView>> {
    let rows = gates::list(conn, None, None)?;
    gates
        .iter()
        .map(|gate| {
            rows.iter()
                .find(|row| row.gate.id == gate.id)
                .cloned()
                .map(GateView::from)
                .ok_or_else(|| {
                    Error::internal(format!(
                        "The gate `{}` is missing after the change",
                        gate.label
                    ))
                })
        })
        .collect()
}

/// Sets `version` plus one and `updated_at` on the item `id`, with no other change.
fn bump_version(tx: &Transaction, id: ItemId, now: &str) -> Result<()> {
    let item = items::get(tx, id)?.ok_or_else(|| Error::not_found("item", id))?;
    items::update_versioned(
        tx,
        id,
        item.version,
        items::ItemChanges {
            slug: None,
            title: None,
            project: None,
            status: None,
            fields: None,
            source: None,
            now: now.to_string(),
        },
    )
}
