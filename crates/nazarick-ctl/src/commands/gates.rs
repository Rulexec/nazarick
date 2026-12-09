//! The commands `gates`, `release`, `discard` and `rename-gate`.

use std::io::Write;

use nazarick_app::api::{Api, Auth};
use nazarick_app::block_view::BlockView;
use nazarick_app::dto::{
    DiscardGateRequest, DiscardGateResponse, GateView, GatesRequest, GatesResponse,
    ReleaseGateRequest, ReleaseGateResponse, RenameGateRequest, RenameGateResponse,
};
use nazarick_core::error::{Error, Result};
use nazarick_core::model::GateState;

use crate::commands::print_answer;
use crate::output::one_line;

/// The text of `gates` when the database has no gate (or no gate with that state).
const NO_GATES: &str = "no gates";

/// Lists the gates. `state` is the name of a state (see [`parse_state`]), or `None` for each
/// state. `branch` keeps the gates that an identity of that branch picked.
pub fn gates(
    api: &dyn Api,
    out: &mut dyn Write,
    json: bool,
    state: Option<String>,
    branch: Option<String>,
) -> Result<()> {
    let state = state.as_deref().map(parse_state).transpose()?;
    let response = api.gates(&Auth::Human, GatesRequest { state, branch })?;
    print_answer(&response, gates_text, json, out)
}

/// Releases gates. Each label must be the label of a gate that exists and is open.
pub fn release(api: &dyn Api, out: &mut dyn Write, json: bool, gates: Vec<String>) -> Result<()> {
    let response = api.release_gate(&Auth::Human, ReleaseGateRequest { gates })?;
    print_answer(&response, release_text, json, out)
}

/// Discards gates. Without `apply`, the call is a dry run: it lists the blocks and changes
/// nothing. With `apply`, the call deletes the blocks of the gates.
pub fn discard(
    api: &dyn Api,
    out: &mut dyn Write,
    json: bool,
    gates: Vec<String>,
    apply: bool,
) -> Result<()> {
    let response = api.discard_gate(
        &Auth::Human,
        DiscardGateRequest {
            gates,
            dry_run: !apply,
        },
    )?;
    print_answer(&response, discard_text, json, out)
}

/// Renames the gate `from`: its new label is `to`.
pub fn rename(
    api: &dyn Api,
    out: &mut dyn Write,
    json: bool,
    from: String,
    to: String,
) -> Result<()> {
    let response = api.rename_gate(&Auth::Human, RenameGateRequest { from, to })?;
    print_answer(&response, rename_text, json, out)
}

/// The state of a gate with its name: `open`, `released`, `discarded` or `merged`. Another
/// name gives an `invalid_argument` error for the field `state`.
pub fn parse_state(name: &str) -> Result<GateState> {
    GateState::parse(name)
        .ok_or_else(|| Error::invalid("state", "the state is open, released, discarded or merged"))
}

/// The text form of the answer of `gates`: one line per gate, or `no gates`.
pub fn gates_text(response: &GatesResponse) -> String {
    if response.gates.is_empty() {
        return NO_GATES.to_string();
    }
    response
        .gates
        .iter()
        .map(gate_line)
        .collect::<Vec<_>>()
        .join("\n")
}

/// The line of a gate: its label, its state, its counts, and the times of its first and last
/// write.
pub fn gate_line(gate: &GateView) -> String {
    one_line(&[
        ("label", gate.label.clone()),
        ("state", gate.state.as_str().to_string()),
        ("blocks", gate.block_count.to_string()),
        ("items", gate.item_count.to_string()),
        ("first_write", gate.first_write.clone().unwrap_or_default()),
        ("last_write", gate.last_write.clone().unwrap_or_default()),
    ])
}

/// The text form of the answer of `release`: one line per gate, then the number of the blocks
/// that changed.
pub fn release_text(response: &ReleaseGateResponse) -> String {
    let mut lines: Vec<String> = response.gates.iter().map(gate_line).collect();
    lines.push(format!("blocks changed={}", response.blocks_changed));
    lines.join("\n")
}

/// The text form of the answer of `discard`. A dry run gives the number of the blocks, then one
/// line per block. A real run gives the number of the deleted blocks.
pub fn discard_text(response: &DiscardGateResponse) -> String {
    if !response.dry_run {
        return format!("deleted {} blocks", response.deleted);
    }
    let mut lines = vec![format!(
        "dry run: {} blocks would be deleted",
        response.blocks.len()
    )];
    lines.extend(response.blocks.iter().map(block_line));
    lines.join("\n")
}

/// The line of a block of a dry run of `discard`: its id, its kind, and the first line of its
/// markup without the indentation, or `-` when the markup is empty.
fn block_line(block: &BlockView) -> String {
    let first_line = block.markdown.lines().next().unwrap_or_default().trim();
    let text = if first_line.is_empty() {
        "-"
    } else {
        first_line
    };
    format!("  block={}  kind={}  {text}", block.id, block.kind.as_str())
}

/// The text form of the answer of `rename-gate`: the new label of the gate.
pub fn rename_text(response: &RenameGateResponse) -> String {
    response.gate.label.clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nazarick_core::model::{BlockId, BlockKind, Gap, Origin};

    /// A gate with a label and a state. It has no block, no identity and no time of write.
    fn gate_view(label: &str, state: GateState) -> GateView {
        GateView {
            label: label.to_string(),
            state,
            block_count: 0,
            item_count: 0,
            identities: Vec::new(),
            first_write: None,
            last_write: None,
            created_at: "2026-11-26T10:00:00Z".to_string(),
        }
    }

    /// A block of the gate `draft`, with an id, a kind and a markup.
    fn block_view(id: &str, kind: BlockKind, markdown: &str) -> BlockView {
        BlockView {
            id: BlockId(id.to_string()),
            position: 0,
            kind,
            gap_before: Gap::Newline,
            markdown: markdown.to_string(),
            gate: Some("draft".to_string()),
            origin: Origin::Human,
            phantom: true,
            phantom_for_you: true,
            created_at: "2026-11-26T10:00:00Z".to_string(),
            updated_at: "2026-11-26T10:00:00Z".to_string(),
        }
    }

    /// The answer of a dry run of `discard` with its blocks.
    fn dry_run(blocks: Vec<BlockView>) -> DiscardGateResponse {
        DiscardGateResponse {
            dry_run: true,
            gates: Vec::new(),
            blocks,
            deleted: 0,
        }
    }

    #[test]
    fn gate_line_gives_a_dash_for_the_two_times_of_write_that_are_absent() {
        let gate = GateView {
            block_count: 2,
            item_count: 1,
            ..gate_view("draft", GateState::Open)
        };
        assert_eq!(
            gate_line(&gate),
            "label=draft  state=open  blocks=2  items=1  first_write=-  last_write=-"
        );
    }

    #[test]
    fn gate_line_gives_the_two_times_of_write_when_the_gate_has_them() {
        let gate = GateView {
            first_write: Some("2026-11-26T10:00:00Z".to_string()),
            last_write: Some("2026-11-27T09:30:00Z".to_string()),
            ..gate_view("draft", GateState::Released)
        };
        assert_eq!(
            gate_line(&gate),
            "label=draft  state=released  blocks=0  items=0  \
             first_write=2026-11-26T10:00:00Z  last_write=2026-11-27T09:30:00Z"
        );
    }

    #[test]
    fn gates_text_says_no_gates_when_there_is_no_gate() {
        assert_eq!(gates_text(&GatesResponse { gates: Vec::new() }), "no gates");
    }

    #[test]
    fn gates_text_gives_one_line_per_gate() {
        let response = GatesResponse {
            gates: vec![
                gate_view("draft", GateState::Open),
                gate_view("old", GateState::Discarded),
            ],
        };
        assert_eq!(
            gates_text(&response),
            [
                "label=draft  state=open  blocks=0  items=0  first_write=-  last_write=-",
                "label=old  state=discarded  blocks=0  items=0  first_write=-  last_write=-",
            ]
            .join("\n")
        );
    }

    #[test]
    fn release_text_ends_with_the_number_of_the_changed_blocks() {
        let response = ReleaseGateResponse {
            gates: vec![gate_view("draft", GateState::Released)],
            blocks_changed: 3,
        };
        assert_eq!(
            release_text(&response),
            [
                "label=draft  state=released  blocks=0  items=0  first_write=-  last_write=-",
                "blocks changed=3",
            ]
            .join("\n")
        );
    }

    #[test]
    fn discard_text_lists_the_blocks_of_a_dry_run() {
        let response = dry_run(vec![
            block_view(
                "a1b2c3d4",
                BlockKind::ListItem,
                "  - Do the thing\n  - And the other",
            ),
            block_view("e5f6g7h8", BlockKind::Paragraph, ""),
        ]);
        assert_eq!(
            discard_text(&response),
            [
                "dry run: 2 blocks would be deleted",
                "  block=a1b2c3d4  kind=list_item  - Do the thing",
                "  block=e5f6g7h8  kind=paragraph  -",
            ]
            .join("\n")
        );
    }

    #[test]
    fn discard_text_gives_the_number_of_the_deleted_blocks_of_a_real_run() {
        let response = DiscardGateResponse {
            dry_run: false,
            gates: Vec::new(),
            blocks: vec![
                block_view("a1b2c3d4", BlockKind::Paragraph, "One."),
                block_view("e5f6g7h8", BlockKind::Paragraph, "Two."),
            ],
            deleted: 2,
        };
        assert_eq!(discard_text(&response), "deleted 2 blocks");
    }

    #[test]
    fn rename_text_is_the_new_label() {
        let response = RenameGateResponse {
            gate: gate_view("new-name", GateState::Open),
        };
        assert_eq!(rename_text(&response), "new-name");
    }

    #[test]
    fn parse_state_reads_the_four_names() {
        assert_eq!(parse_state("open").unwrap(), GateState::Open);
        assert_eq!(parse_state("released").unwrap(), GateState::Released);
        assert_eq!(parse_state("discarded").unwrap(), GateState::Discarded);
        assert_eq!(parse_state("merged").unwrap(), GateState::Merged);
    }

    #[test]
    fn parse_state_refuses_another_name() {
        let error = parse_state("closed").unwrap_err();
        assert_eq!(
            error.message,
            "the state is open, released, discarded or merged"
        );
    }
}
