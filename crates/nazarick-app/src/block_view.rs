//! The views of the blocks and the flags of FR-19.
//!
//! No read hides a block. Each block in each read result has `phantom` and `phantom_for_you`:
//!
//! - `phantom` is `true` when the block has a gate and that gate is `open`.
//! - `phantom_for_you` is `phantom`, and `false` when the reader has the branch of the origin
//!   of the block, or the gate of the block. The human identity has no branch and no gate, thus
//!   each phantom block is phantom for the human.
//!
//! The states of the gates come from the database. A call loads them one time
//! ([`gate_states`]) and gives them to each block.
//!
//! A page with no block that is phantom for the reader comes from [`visible_blocks`]: the
//! format `clean` of `get_item` and the tool `load_skill` use it.

use std::collections::BTreeMap;

use nazarick_core::error::Result;
use nazarick_core::model::{Block, BlockId, GateState, Item, ItemId, Origin};
use nazarick_store::repo::{blocks, gates};
use nazarick_store::rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::caller::Caller;

/// A block in a read result, with the flags of FR-19.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlockView {
    /// The id of the block.
    pub id: BlockId,
    /// The position of the block on the page, from 0.
    pub position: i64,
    /// The kind of the block.
    pub kind: nazarick_core::model::BlockKind,
    /// The empty space before the block.
    pub gap_before: nazarick_core::model::Gap,
    /// The markup of the block, with its indentation.
    pub markdown: String,
    /// The label of the gate of the block, or `None`.
    pub gate: Option<String>,
    /// Who wrote the block.
    pub origin: Origin,
    /// The block has a gate and that gate is open.
    pub phantom: bool,
    /// The block is phantom for the reader.
    pub phantom_for_you: bool,
    /// The time of the creation, in RFC 3339 in UTC.
    pub created_at: String,
    /// The time of the last change, in RFC 3339 in UTC.
    pub updated_at: String,
}

/// An item with the views of the blocks of its page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemView {
    /// The item.
    pub item: Item,
    /// The blocks of the page, in the order of the positions.
    pub blocks: Vec<BlockView>,
}

/// The state of each gate of the database, by label.
pub type GateStates = BTreeMap<String, GateState>;

/// The state of each gate of the database, by label.
pub fn gate_states(conn: &Connection) -> Result<GateStates> {
    let states = gates::list(conn, None, None)?
        .into_iter()
        .map(|row| (row.gate.label, row.gate.state))
        .collect();
    Ok(states)
}

/// `phantom` (FR-18): the block has a gate and that gate is `open`. A gate that the database
/// does not have is not open.
pub fn is_phantom(block: &Block, gate_states: &GateStates) -> bool {
    block
        .gate
        .as_deref()
        .is_some_and(|label| gate_states.get(label) == Some(&GateState::Open))
}

/// `phantom_for_you` (FR-19): the block is phantom, and the reader has neither the branch of
/// the origin of the block nor the gate of the block.
pub fn is_phantom_for_you(block: &Block, reader: &Caller, gate_states: &GateStates) -> bool {
    if !is_phantom(block, gate_states) {
        return false;
    }
    let same_branch = match &block.origin {
        Origin::Agent { branch, .. } => reader.has_branch(branch),
        Origin::Human | Origin::Import { .. } => false,
    };
    !(same_branch || reader.has_gate(block.gate.as_deref()))
}

/// The view of `block` for `reader`.
pub fn block_view(block: &Block, gate_states: &GateStates, reader: &Caller) -> BlockView {
    BlockView {
        id: block.id.clone(),
        position: block.position,
        kind: block.kind,
        gap_before: block.gap_before,
        markdown: block.markdown.clone(),
        gate: block.gate.clone(),
        origin: block.origin.clone(),
        phantom: is_phantom(block, gate_states),
        phantom_for_you: is_phantom_for_you(block, reader, gate_states),
        created_at: block.created_at.clone(),
        updated_at: block.updated_at.clone(),
    }
}

/// The views of `blocks` for `reader`, in the order of `blocks`.
pub fn block_views(blocks: &[Block], gate_states: &GateStates, reader: &Caller) -> Vec<BlockView> {
    blocks
        .iter()
        .map(|block| block_view(block, gate_states, reader))
        .collect()
}

/// The blocks of the page of the item `item` that are not phantom for `reader`, in the order
/// of the positions. The function loads the states of the gates one time.
pub fn visible_blocks(conn: &Connection, item: ItemId, reader: &Caller) -> Result<Vec<Block>> {
    let states = gate_states(conn)?;
    Ok(blocks::list(conn, item)?
        .into_iter()
        .filter(|block| !is_phantom_for_you(block, reader, &states))
        .collect())
}

/// The views of `items` with the blocks of their pages, for `reader`. The function loads the
/// states of the gates one time.
pub fn item_views(conn: &Connection, items: &[Item], reader: &Caller) -> Result<Vec<ItemView>> {
    let states = gate_states(conn)?;
    items
        .iter()
        .map(|item| {
            let page = blocks::list(conn, item.id)?;
            Ok(ItemView {
                item: item.clone(),
                blocks: block_views(&page, &states, reader),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nazarick_core::model::{BlockKind, Gap, ItemId};

    /// The states of the gates `g1` (open), `g2` (open) and `old` (released).
    fn states() -> GateStates {
        [
            ("g1".to_string(), GateState::Open),
            ("g2".to_string(), GateState::Open),
            ("old".to_string(), GateState::Released),
        ]
        .into_iter()
        .collect()
    }

    /// A block with the gate `gate`, written by the agent `branch`.
    fn written(gate: Option<&str>, branch: &str) -> Block {
        Block {
            id: BlockId("abcd1234".to_string()),
            item_id: ItemId(1),
            position: 0,
            kind: BlockKind::Paragraph,
            gap_before: Gap::Newline,
            markdown: "Text.".to_string(),
            gate: gate.map(str::to_string),
            origin: Origin::Agent {
                name: "a".to_string(),
                workspace: "ws".to_string(),
                branch: branch.to_string(),
            },
            created_at: "2026-11-26T10:00:00.000Z".to_string(),
            updated_at: "2026-11-26T10:00:00.000Z".to_string(),
        }
    }

    /// An agent on the branch `branch` with the gate `gate`.
    fn reader(branch: &str, gate: Option<&str>) -> Caller {
        Caller::agent(nazarick_core::model::Identity {
            id: 2,
            name: "reader".to_string(),
            workspace: "ws".to_string(),
            project: None,
            branch: Some(branch.to_string()),
            gate: gate.map(str::to_string),
        })
    }

    fn flags(block: &Block, reader: &Caller) -> (bool, bool) {
        let view = block_view(block, &states(), reader);
        (view.phantom, view.phantom_for_you)
    }

    #[test]
    fn a_block_with_an_open_gate_is_phantom() {
        let block = written(Some("g1"), "f1");
        assert_eq!(flags(&block, &Caller::Human), (true, true));
    }

    #[test]
    fn a_block_with_a_closed_gate_is_not_phantom() {
        let block = written(Some("old"), "f1");
        assert_eq!(flags(&block, &Caller::Human), (false, false));
        assert_eq!(flags(&block, &reader("f2", Some("old"))), (false, false));
    }

    #[test]
    fn a_block_with_no_gate_is_not_phantom() {
        let block = written(None, "main");
        assert_eq!(flags(&block, &Caller::Human), (false, false));
        assert_eq!(flags(&block, &reader("main", None)), (false, false));
    }

    #[test]
    fn a_gate_that_the_database_does_not_have_is_not_open() {
        let block = written(Some("no-such-gate"), "f1");
        assert_eq!(flags(&block, &Caller::Human), (false, false));
    }

    #[test]
    fn a_block_written_by_a_human_is_phantom_for_each_agent_of_another_branch() {
        let mut block = written(Some("g1"), "f1");
        block.origin = Origin::Human;
        // No agent has the branch of a human block: only the gate of the block counts.
        assert_eq!(flags(&block, &reader("f1", Some("g2"))), (true, true));
        assert_eq!(flags(&block, &reader("f2", Some("g1"))), (true, false));
    }

    #[test]
    fn the_flags_of_the_table_of_the_plan() {
        // Agent A on the branch `f1` with the gate `g1` wrote the block.
        let block = written(Some("g1"), "f1");

        // Agent B on the branch `f2` with the gate `g2` reads.
        assert_eq!(flags(&block, &reader("f2", Some("g2"))), (true, true));
        // Agent C on the branch `f1` with the gate `g2` reads: the same branch.
        assert_eq!(flags(&block, &reader("f1", Some("g2"))), (true, false));
        // Agent D on the branch `f2` with the gate `g1` reads: the same gate.
        assert_eq!(flags(&block, &reader("f2", Some("g1"))), (true, false));
        // The human reads.
        assert_eq!(flags(&block, &Caller::Human), (true, true));
    }

    #[test]
    fn the_view_keeps_the_other_columns_of_the_block() {
        let block = written(Some("g1"), "f1");
        let view = block_view(&block, &states(), &Caller::Human);
        assert_eq!(view.id, block.id);
        assert_eq!(view.position, 0);
        assert_eq!(view.kind, BlockKind::Paragraph);
        assert_eq!(view.gap_before, Gap::Newline);
        assert_eq!(view.markdown, "Text.");
        assert_eq!(view.gate.as_deref(), Some("g1"));
        assert_eq!(view.origin, block.origin);
        assert_eq!(view.created_at, block.created_at);
        assert_eq!(view.updated_at, block.updated_at);

        let views = block_views(std::slice::from_ref(&block), &states(), &Caller::Human);
        assert_eq!(views, vec![view.clone()]);
        assert_eq!(
            serde_json::to_value(&view).unwrap()["phantom_for_you"],
            serde_json::json!(true)
        );
    }
}
