//! The use cases of the recovery: the admin operations `restore`, `undo`, `snapshot`,
//! `snapshots` and `purge` (phase 8).

use nazarick_core::error::{Error, ErrorCode, Result};
use serde_json::json;

use super::UseCases;
use crate::dto::{
    PurgeAnswer, PurgeCounts, PurgeInput, RestoreAnswer, RestoreCounts, RestoreInput, SnapshotView,
    UndoAnswer, UndoCounts, UndoInput,
};
use crate::recovery::{
    PurgePlan, PurgeResult, RestorePlan, RestoreResult, UndoPlan, UndoResult, apply_purge,
    apply_restore, apply_undo, plan_purge, plan_restore, plan_undo,
};

/// The message of `restore` with `snapshot` through the daemon: only the CLI does it, with
/// the daemon stopped.
pub const SNAPSHOT_NEEDS_STOP: &str =
    "restore --snapshot needs the daemon to be stopped: run it with the CLI";

impl UseCases {
    /// The admin operation `restore` (FR-62). With `to`: the plan of the differences with
    /// the state at that time, for the item `item` or for each item; with `apply`, the plan
    /// is applied and the answer has the counts. With `snapshot`: an error, because the
    /// restore of a snapshot file needs the daemon to be stopped.
    pub fn restore(&self, request: RestoreInput) -> Result<RestoreAnswer> {
        request.validate()?;
        if request.snapshot.is_some() {
            return Err(Error::new(
                ErrorCode::Conflict,
                SNAPSHOT_NEEDS_STOP,
                json!({}),
            ));
        }
        let to = request.to.as_deref().unwrap_or_default();
        let plan = self
            .store
            .read(|conn| plan_restore(conn, to, request.item))?;
        if !request.apply {
            return Ok(RestoreAnswer::from_plan(plan));
        }
        let result = apply_restore(self, &plan)?;
        Ok(RestoreAnswer::from_result(&result))
    }

    /// The admin operation `undo` (FR-63): the plan of the reversal of the entries of one
    /// identity from a time; with `apply`, the plan is applied and the answer has the counts.
    pub fn undo(&self, request: UndoInput) -> Result<UndoAnswer> {
        let plan = self
            .store
            .read(|conn| plan_undo(conn, &request.identity, &request.since))?;
        if !request.apply {
            return Ok(UndoAnswer::from_plan(plan));
        }
        let result = apply_undo(self, &plan)?;
        Ok(UndoAnswer::from_result(&result))
    }

    /// The admin operation `snapshot` (FR-64): a snapshot with the reason `manual`.
    pub fn snapshot(&self) -> Result<SnapshotView> {
        let manager = self.snapshots.as_ref().ok_or_else(|| {
            Error::invalid(
                "snapshots.dir",
                "the config has no directory for the snapshots",
            )
        })?;
        let snapshot = manager.manual(&self.store, self.clock.as_ref())?;
        Ok(SnapshotView::from(&snapshot))
    }

    /// The admin operation `snapshots` (FR-64): the list, the newest first.
    pub fn snapshots(&self) -> Result<Vec<SnapshotView>> {
        let manager = self.snapshots.as_ref().ok_or_else(|| {
            Error::invalid(
                "snapshots.dir",
                "the config has no directory for the snapshots",
            )
        })?;
        Ok(manager.list()?.iter().map(SnapshotView::from).collect())
    }

    /// The admin operation `purge` (FR-66): the plan of the deleted items with the counts;
    /// with `apply`, the items go and the answer has the counts of the purge.
    pub fn purge(&self, request: PurgeInput) -> Result<PurgeAnswer> {
        let plan = self.store.read(plan_purge)?;
        if !request.apply {
            return Ok(PurgeAnswer::from_plan(plan));
        }
        let result = apply_purge(self, &plan)?;
        Ok(PurgeAnswer::from_result(&result))
    }
}

impl RestoreAnswer {
    /// The answer of a plan that was not applied.
    pub fn from_plan(plan: RestorePlan) -> RestoreAnswer {
        RestoreAnswer {
            to: plan.to,
            items: plan.items,
            applied: plan.applied,
            result: None,
        }
    }

    /// The answer of an apply: the plan after the apply, and the counts.
    pub fn from_result(result: &RestoreResult) -> RestoreAnswer {
        let mut answer = RestoreAnswer::from_plan(result.plan.clone());
        answer.result = Some(RestoreCounts {
            restored: result.restored,
            unchanged: result.unchanged,
            unavailable: result.unavailable,
        });
        answer
    }
}

impl UndoAnswer {
    /// The answer of a plan that was not applied.
    pub fn from_plan(plan: UndoPlan) -> UndoAnswer {
        UndoAnswer {
            identity: plan.identity,
            since: plan.since,
            steps: plan.steps,
            applied: plan.applied,
            result: None,
        }
    }

    /// The answer of an apply: the plan after the apply, and the counts.
    pub fn from_result(result: &UndoResult) -> UndoAnswer {
        let mut answer = UndoAnswer::from_plan(result.plan.clone());
        answer.result = Some(UndoCounts {
            reversed: result.reversed,
            skipped: result.skipped,
        });
        answer
    }
}

impl PurgeAnswer {
    /// The answer of a plan that was not applied.
    pub fn from_plan(plan: PurgePlan) -> PurgeAnswer {
        PurgeAnswer {
            items: plan.items,
            blocks: plan.blocks,
            history_rows: plan.history_rows,
            applied: plan.applied,
            result: None,
        }
    }

    /// The answer of an apply: the plan after the apply, and the counts.
    pub fn from_result(result: &PurgeResult) -> PurgeAnswer {
        let mut answer = PurgeAnswer::from_plan(result.plan.clone());
        answer.result = Some(PurgeCounts {
            purged: result.purged,
            snapshot: result.snapshot.as_ref().map(SnapshotView::from),
        });
        answer
    }
}
