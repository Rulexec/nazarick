//! The commands of the recovery: `restore`, `undo`, `snapshot`, `snapshots` and `purge`.
//!
//! Each command sends its request to the daemon, but `restore --snapshot <file>`: it is the
//! only command that opens the database file directly, and the daemon must be stopped.

use std::io::Write;
use std::path::Path;

use nazarick_app::api::Api;
use nazarick_app::clock::SystemClock;
use nazarick_app::dto::{
    PurgeAnswer, PurgeInput, RestoreAnswer, RestoreInput, SnapshotView, UndoAnswer, UndoInput,
};
use nazarick_app::recovery::{SnapshotRestoreResult, restore_from_snapshot};
use nazarick_core::config::Config;
use nazarick_core::error::{Error, ErrorCode, Result};
use serde_json::json;

use crate::client;
use crate::commands::print_answer;
use crate::output::table;

/// The options of `restore` with `--to`, as the parser of the command line reads them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreArgs {
    /// The time of the target state.
    pub to: String,
    /// The item to restore, or `None` for each item.
    pub item: Option<i64>,
    /// `true` applies the plan.
    pub apply: bool,
}

/// Shows the plan of `restore` to the time `to`, or applies it.
pub fn restore(api: &dyn Api, out: &mut dyn Write, json: bool, args: RestoreArgs) -> Result<()> {
    let request = RestoreInput {
        to: Some(args.to),
        item: args.item.map(nazarick_core::model::ItemId),
        snapshot: None,
        apply: args.apply,
    };
    let answer = api.restore(request)?;
    print_answer(&answer, restore_text, json, out)
}

/// Shows the plan of `undo` for the identity `identity` from `since`, or applies it.
pub fn undo(
    api: &dyn Api,
    out: &mut dyn Write,
    json: bool,
    identity: String,
    since: String,
    apply: bool,
) -> Result<()> {
    let request = UndoInput {
        identity,
        since,
        apply,
    };
    let answer = api.undo(request)?;
    print_answer(&answer, undo_text, json, out)
}

/// Makes a snapshot with the reason `manual`.
pub fn snapshot(api: &dyn Api, out: &mut dyn Write, json: bool) -> Result<()> {
    let answer = api.snapshot()?;
    print_answer(&answer, snapshot_text, json, out)
}

/// Lists the snapshots, the newest first.
pub fn snapshots(api: &dyn Api, out: &mut dyn Write, json: bool) -> Result<()> {
    let answer = api.snapshots()?;
    print_answer(
        &answer,
        |answer| snapshots_text(&answer.snapshots),
        json,
        out,
    )
}

/// Shows the plan of `purge`, or applies it.
pub fn purge(api: &dyn Api, out: &mut dyn Write, json: bool, apply: bool) -> Result<()> {
    let answer = api.purge(PurgeInput { apply })?;
    print_answer(&answer, purge_text, json, out)
}

/// Replaces the database with the snapshot `path` (FR-65). The daemon must be stopped: the
/// command tests the port first and refuses with `conflict` when a daemon answers. It opens
/// nothing in that case.
pub fn restore_snapshot(
    config: &Config,
    path: &Path,
    json: bool,
    out: &mut dyn Write,
) -> Result<()> {
    if client::daemon_runs(config) {
        return Err(Error::new(
            ErrorCode::Conflict,
            format!(
                "The daemon runs on 127.0.0.1:{}. Stop it and run the command again.",
                config.server.port
            ),
            json!({}),
        ));
    }
    let result = restore_from_snapshot(config, path, &SystemClock)?;
    print_answer(&result, snapshot_restore_text, json, out)
}

/// The text form of the answer of `restore`: the time of the target state, then one line for
/// each item and its notes, then the counts of the apply.
pub fn restore_text(answer: &RestoreAnswer) -> String {
    let mut lines = vec![format!("to {}", answer.to)];
    if answer.applied {
        lines.push("applied".to_string());
    }
    for item in &answer.items {
        match &item.diff {
            None => lines.push(format!("#{} unavailable", item.item_id)),
            Some(diff) => {
                let fields = if diff.item_changed.is_some() || diff.undelete {
                    "yes"
                } else {
                    "no"
                };
                lines.push(format!(
                    "#{} {}: {} blocks to insert, {} to replace, {} to delete, fields changed {}",
                    item.item_id,
                    item.title,
                    diff.blocks_to_insert.len(),
                    diff.blocks_to_replace.len(),
                    diff.blocks_to_delete.len(),
                    fields
                ));
                if !diff.relations_to_add.is_empty() {
                    lines.push(format!(
                        "  {} relations to add",
                        diff.relations_to_add.len()
                    ));
                }
            }
        }
        for note in &item.notes {
            lines.push(format!("  note: {note}"));
        }
    }
    if let Some(result) = &answer.result {
        lines.push(format!(
            "restored {}, unchanged {}, unavailable {}",
            result.restored, result.unchanged, result.unavailable
        ));
    }
    lines.join("\n")
}

/// The text form of the answer of `undo`: one line for each step, the newest first, then the
/// counts of the apply.
pub fn undo_text(answer: &UndoAnswer) -> String {
    let mut lines = Vec::new();
    for step in &answer.steps {
        let mut line = format!(
            "{} {} #{} at {}",
            match step.action {
                nazarick_app::recovery::UndoAction::Reverse => "reverse",
                nazarick_app::recovery::UndoAction::Skip => "skip",
            },
            step.operation,
            step.item_id
                .map(|id| id.0.to_string())
                .unwrap_or_else(|| "-".to_string()),
            step.at
        );
        if let Some(reason) = &step.reason {
            line.push_str(&format!(": {reason}"));
        }
        lines.push(line);
    }
    if let Some(result) = &answer.result {
        lines.push(format!(
            "reversed {}, skipped {}",
            result.reversed, result.skipped
        ));
    }
    lines.join("\n")
}

/// The text form of the answer of `snapshot`: the path, the time and the size.
pub fn snapshot_text(snapshot: &SnapshotView) -> String {
    format!(
        "{}  at={}  size={} bytes  reason={}",
        snapshot.path.display(),
        snapshot.at,
        snapshot.size,
        snapshot.reason
    )
}

/// The text form of the answer of `snapshots`: a table with the time, the size, the reason
/// and the path of each snapshot, the newest first.
pub fn snapshots_text(snapshots: &[SnapshotView]) -> String {
    let rows = snapshots
        .iter()
        .map(|snapshot| {
            vec![
                snapshot.at.clone(),
                format!("{} bytes", snapshot.size),
                snapshot.reason.clone(),
                snapshot.path.display().to_string(),
            ]
        })
        .collect::<Vec<_>>();
    table(&["time", "size", "reason", "path"], &rows)
}

/// The text form of the answer of `purge`: one line for each item, then the counts, then the
/// counts of the apply.
pub fn purge_text(answer: &PurgeAnswer) -> String {
    let mut lines: Vec<String> = answer
        .items
        .iter()
        .map(|item| {
            format!(
                "#{} {} {} deleted {}",
                item.id,
                item.kind.as_str(),
                item.title,
                item.deleted_at
            )
        })
        .collect();
    lines.push(format!(
        "items {}, blocks {}, history rows {}",
        answer.items.len(),
        answer.blocks,
        answer.history_rows
    ));
    if let Some(result) = &answer.result {
        lines.push(format!("purged {}", result.purged));
        if let Some(snapshot) = &result.snapshot {
            lines.push(format!("snapshot {}", snapshot.path.display()));
        }
    }
    lines.join("\n")
}

/// The text form of the result of `restore --snapshot`.
pub fn snapshot_restore_text(result: &SnapshotRestoreResult) -> String {
    format!(
        "restored {}; before: {}; max seq {} at {}",
        result.snapshot.display(),
        result.before_restore.display(),
        result.max_seq,
        result.at
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use nazarick_app::dto::{PurgeCounts, RestoreCounts, RestoreItem};
    use nazarick_app::recovery::{PurgeItem, UndoPlan};
    use nazarick_core::model::{ItemId, Kind};

    #[test]
    fn restore_text_has_one_line_for_each_item_and_its_notes() {
        let answer = RestoreAnswer::from_plan(nazarick_app::recovery::RestorePlan {
            to: "2026-11-26T10:00:00.000Z".to_string(),
            items: vec![RestoreItem {
                item_id: ItemId(4),
                title: "Notes".to_string(),
                diff: None,
                notes: vec!["unavailable".to_string()],
            }],
            applied: false,
        });
        let text = restore_text(&answer);
        assert!(text.contains("\n#4 unavailable"), "{text}");
        assert!(text.contains("\n  note: unavailable"), "{text}");
        assert!(!text.contains("applied"), "{text}");
        let mut applied = answer.clone();
        applied.applied = true;
        applied.result = Some(RestoreCounts {
            restored: 0,
            unchanged: 0,
            unavailable: 1,
        });
        let text = restore_text(&applied);
        assert!(text.contains("applied\n"), "{text}");
        assert!(
            text.ends_with("restored 0, unchanged 0, unavailable 1"),
            "{text}"
        );
    }

    #[test]
    fn restore_text_counts_the_blocks_of_an_item() {
        let plan = nazarick_app::recovery::RestorePlan {
            to: "2026-11-26T10:00:00.000Z".to_string(),
            items: vec![RestoreItem {
                item_id: ItemId(4),
                title: "Notes".to_string(),
                diff: Some(nazarick_app::recovery::ItemDiff {
                    item_id: ItemId(4),
                    blocks_to_insert: Vec::new(),
                    blocks_to_replace: Vec::new(),
                    blocks_to_delete: Vec::new(),
                    block_order: Vec::new(),
                    relations_to_add: Vec::new(),
                    item_changed: None,
                    undelete: false,
                }),
                notes: vec![],
            }],
            applied: false,
        };
        let text = restore_text(&RestoreAnswer::from_plan(plan));
        assert!(
            text.contains(
                "\n#4 Notes: 0 blocks to insert, 0 to replace, 0 to delete, fields changed no"
            ),
            "{text}"
        );
    }

    #[test]
    fn undo_text_has_one_line_for_each_step() {
        let answer = UndoAnswer::from_plan(UndoPlan {
            identity: "a".to_string(),
            since: "2026-11-26T10:00:00.000Z".to_string(),
            steps: vec![
                serde_json::from_value(serde_json::json!({
                    "seq": 7,
                    "at": "2026-11-26T11:00:00.000Z",
                    "operation": "block_replace",
                    "item_id": 4,
                    "block_id": null,
                    "entity": "block",
                    "action": "skip",
                    "reason": "changed later by b"
                }))
                .unwrap(),
            ],
            applied: false,
        });
        let text = undo_text(&answer);
        assert!(
            text.contains("skip block_replace #4 at 2026-11-26T11:00:00.000Z: changed later by b"),
            "{text}"
        );
    }

    #[test]
    fn the_snapshot_and_the_purge_have_their_text() {
        let snapshot = SnapshotView {
            path: Path::new("/tmp/snap.db").to_path_buf(),
            at: "2026-11-26T10:00:00.000Z".to_string(),
            size: 4096,
            reason: "manual".to_string(),
        };
        assert_eq!(
            snapshot_text(&snapshot),
            "/tmp/snap.db  at=2026-11-26T10:00:00.000Z  size=4096 bytes  reason=manual"
        );
        let table = snapshots_text(std::slice::from_ref(&snapshot));
        assert!(table.starts_with("time"), "{table}");
        assert!(table.contains("manual"), "{table}");

        let mut answer = PurgeAnswer::from_plan(nazarick_app::recovery::PurgePlan {
            items: vec![PurgeItem {
                id: ItemId(9),
                kind: Kind::Task,
                title: "Gone".to_string(),
                deleted_at: "2026-11-26T12:00:00.000Z".to_string(),
            }],
            blocks: 2,
            history_rows: 5,
            applied: false,
        });
        assert_eq!(
            purge_text(&answer),
            "#9 task Gone deleted 2026-11-26T12:00:00.000Z\nitems 1, blocks 2, history rows 5"
        );
        answer.applied = true;
        answer.result = Some(PurgeCounts {
            purged: 1,
            snapshot: None,
        });
        assert!(purge_text(&answer).ends_with("\npurged 1"), "{answer:?}");
    }
}
