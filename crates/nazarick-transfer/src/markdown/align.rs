//! The alignment of the blocks of a file with the blocks of the item for a re-import
//! (FR-45).
//!
//! [`align_blocks`] compares the blocks of the file and the blocks of the item that come
//! from the same import. It gives the changes that make the stored blocks agree with the
//! file. The import applies the changes and puts the other blocks of the item after the
//! blocks of the file.

use nazarick_core::blocks::BlockDraft;
use nazarick_core::model::{Block, BlockId};

/// One change of the blocks of an item.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// The stored block `old` becomes the block `new` of the file at the rank `at`.
    Replace {
        /// The id of the stored block.
        old: BlockId,
        /// The rank of the new block among the blocks of the file.
        at: i64,
        /// The block of the file.
        new: BlockDraft,
    },
    /// The block `new` of the file is new. It goes at the rank `at`.
    Insert {
        /// The rank of the new block among the blocks of the file.
        at: i64,
        /// The block of the file.
        new: BlockDraft,
    },
    /// The stored block `old` is not in the file.
    Delete {
        /// The id of the stored block.
        old: BlockId,
    },
}

impl Change {
    /// The rank of the block among the blocks of the file, or `None` for a `Delete`.
    pub fn at(&self) -> Option<i64> {
        match self {
            Change::Replace { at, .. } | Change::Insert { at, .. } => Some(*at),
            Change::Delete { .. } => None,
        }
    }
}

/// Gives the changes that make `stored` agree with `file`.
///
/// `file` is the blocks of the file. `stored` is the blocks of the item with the origin of
/// this import and no gate, in the order of the page. `at` is the rank among the blocks of
/// the file.
///
/// The longest common subsequence of the two lists, by equal `markdown`, gives the blocks
/// that stay. Between 2 matches (and at the start and at the end), the stored blocks
/// without a match are `a`, and the file blocks without a match are `b`. The first
/// `min(len(a), len(b))` of each list make a `Replace`, in order. The rest of `b` makes an
/// `Insert`. The rest of `a` makes a `Delete`.
pub fn align_blocks(file: &[BlockDraft], stored: &[Block]) -> Vec<Change> {
    // The pairs `(i, j)` of a match, in the order of the file.
    let matches = longest_common_subsequence(
        &file
            .iter()
            .map(|block| block.markdown.as_str())
            .collect::<Vec<_>>(),
        &stored
            .iter()
            .map(|block| block.markdown.as_str())
            .collect::<Vec<_>>(),
    );
    let mut changes = Vec::new();
    let mut i = 0;
    let mut j = 0;
    for (mi, mj) in matches
        .iter()
        .copied()
        .chain(std::iter::once((file.len(), stored.len())))
    {
        let a = &stored[j..mj];
        let b = &file[i..mi];
        let paired = a.len().min(b.len());
        for (offset, (old, new)) in a.iter().zip(b).enumerate() {
            changes.push(Change::Replace {
                old: old.id.clone(),
                at: (i + offset) as i64,
                new: new.clone(),
            });
        }
        for (offset, new) in b[paired..].iter().enumerate() {
            changes.push(Change::Insert {
                at: (i + paired + offset) as i64,
                new: new.clone(),
            });
        }
        for old in &a[paired..] {
            changes.push(Change::Delete {
                old: old.id.clone(),
            });
        }
        // The next segment starts after the match.
        i = mi + 1;
        j = mj + 1;
    }
    changes
}

/// The longest common subsequence of `a` and `b` by equal items: the pairs of indexes, in
/// the order of the two lists.
///
/// The dynamic program keeps 2 rows of lengths (`previous` and `current`) and, for each
/// row, 2 rows of bits. The walk back from the last cell follows these bits.
fn longest_common_subsequence<'a>(a: &[&'a str], b: &[&'a str]) -> Vec<(usize, usize)> {
    let width = b.len() / 64 + 1;
    // The bits of a row: `above` and `match_`. The bit `j` is set when the length at
    // `(i, j)` comes from the row above, or from a match. A bit that is not set in either
    // word says that the length comes from the left.
    let empty = || vec![0u64; width];
    let mut rows: Vec<(Vec<u64>, Vec<u64>)> = Vec::with_capacity(a.len() + 1);
    rows.push((empty(), empty()));
    let mut previous = vec![0u32; b.len() + 1];
    for a_item in a {
        let mut current = vec![0u32; b.len() + 1];
        let mut above = empty();
        let mut match_ = empty();
        // The length at `(i, 0)` comes from the row above: an empty prefix of `b`.
        above[0] = 1;
        for (bj, b_item) in b.iter().enumerate() {
            let j = bj + 1;
            let bit = 1u64 << (j % 64);
            if a_item == b_item {
                current[j] = previous[j - 1] + 1;
                match_[j / 64] |= bit;
            } else if previous[j] >= current[j - 1] {
                current[j] = previous[j];
                above[j / 64] |= bit;
            } else {
                current[j] = current[j - 1];
            }
        }
        rows.push((above, match_));
        previous = current;
    }
    // The walk back, from the last cell to a cell of an empty prefix.
    let mut pairs = Vec::new();
    let mut i = a.len();
    let mut j = b.len();
    while i > 0 && j > 0 {
        let (above, match_) = &rows[i];
        let bit = 1u64 << (j % 64);
        if match_[j / 64] & bit != 0 {
            pairs.push((i - 1, j - 1));
            i -= 1;
            j -= 1;
        } else if above[j / 64] & bit != 0 {
            i -= 1;
        } else {
            j -= 1;
        }
    }
    pairs.reverse();
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;
    use nazarick_core::blocks::parse_blocks;
    use nazarick_core::model::{BlockKind, Gap, ItemId, Origin};

    fn drafts(text: &str) -> Vec<BlockDraft> {
        let mut blocks = parse_blocks(text);
        if let Some(first) = blocks.first_mut() {
            first.gap_before = Gap::Blank;
        }
        blocks
    }

    /// A stored block for the draft `draft` with the id `id`.
    fn stored_block(id: &str, draft: &BlockDraft) -> Block {
        Block {
            id: BlockId(id.to_string()),
            item_id: ItemId(1),
            position: 0,
            kind: draft.kind,
            gap_before: draft.gap_before,
            markdown: draft.markdown.clone(),
            gate: None,
            origin: Origin::Import {
                source: "plans".to_string(),
            },
            created_at: "2026-01-01T00:00:00Z".to_string(),
            updated_at: "2026-01-01T00:00:00Z".to_string(),
        }
    }

    /// The blocks of the first import of `text`.
    fn first_import(text: &str) -> Vec<Block> {
        drafts(text)
            .iter()
            .enumerate()
            .map(|(index, draft)| {
                let mut block = stored_block(&format!("old{index}"), draft);
                block.created_at = "2026-01-01T00:00:00Z".to_string();
                block
            })
            .collect()
    }

    /// Applies `changes` to `stored`, as the import does: the blocks of the file in the
    /// order of the file. A `Replace` keeps the id, `position` and `created_at` of the old
    /// block. An `Insert` makes a new block.
    fn apply(file: &[BlockDraft], stored: &[Block], changes: &[Change]) -> Vec<Block> {
        let now = "2026-02-01T00:00:00Z";
        file.iter()
            .enumerate()
            .map(|(at, draft)| {
                let change = changes.iter().find(|change| change.at() == Some(at as i64));
                match change {
                    Some(Change::Replace { old, new, .. }) => {
                        let before = stored
                            .iter()
                            .find(|block| block.id == *old)
                            .expect("the old block is in the stored blocks");
                        let mut block = stored_block(old.0.as_str(), new);
                        block.created_at = before.created_at.clone();
                        block.updated_at = now.to_string();
                        block
                    }
                    Some(Change::Insert { new, .. }) => {
                        let mut block = stored_block(&format!("new{at:05}"), new);
                        block.created_at = now.to_string();
                        block.updated_at = now.to_string();
                        block
                    }
                    // A block without a change is a match: the stored block stays.
                    _ => stored
                        .iter()
                        .find(|block| block.markdown == draft.markdown)
                        .cloned()
                        .expect("a block without a change has its match"),
                }
            })
            .collect()
    }

    fn summary(changes: &[Change]) -> Vec<String> {
        changes
            .iter()
            .map(|change| match change {
                Change::Replace { old, at, new } => {
                    format!("replace {} at {at} with {:?}", old.0, new.markdown)
                }
                Change::Insert { at, new } => format!("insert at {at} {:?}", new.markdown),
                Change::Delete { old } => format!("delete {}", old.0),
            })
            .collect()
    }

    const FIRST: &str = "One.\n\nTwo.\n\nThree.";

    #[test]
    fn the_same_file_two_times_gives_no_change() {
        let stored = first_import(FIRST);
        assert!(align_blocks(&drafts(FIRST), &stored).is_empty());
        // Property P5: the first application gives the blocks of the file, so the second
        // alignment is empty.
        for (text, edited) in edits() {
            let stored = first_import(text);
            let changes = align_blocks(&drafts(edited), &stored);
            assert!(!changes.is_empty(), "{edited}");
            let after = apply(&drafts(edited), &stored, &changes);
            let again = align_blocks(&drafts(edited), &after);
            assert!(again.is_empty(), "{}", summary(&again).join("; "));
        }
    }

    /// The pairs of a text and of its edited form: one changed paragraph, one inserted
    /// paragraph at the start, in the middle and at the end, and one removed paragraph.
    fn edits() -> Vec<(&'static str, &'static str)> {
        vec![
            (FIRST, "One.\n\nChanged.\n\nThree."),
            ("One.\n\nTwo.", "Zero.\n\nOne.\n\nTwo."),
            (FIRST, "One.\n\nTwo and a half.\n\nThree."),
            (FIRST, "One.\n\nTwo.\n\nThree.\n\nFour."),
            (FIRST, "One.\n\nThree."),
        ]
    }

    #[test]
    fn one_changed_paragraph() {
        let stored = first_import(FIRST);
        let changes = align_blocks(&drafts("One.\n\nChanged.\n\nThree."), &stored);
        assert_eq!(
            summary(&changes),
            ["replace old1 at 1 with \"Changed.\"".to_string()]
        );
        let after = apply(&drafts("One.\n\nChanged.\n\nThree."), &stored, &changes);
        assert_eq!(after[1].id, BlockId("old1".to_string()));
        assert_eq!(
            after[1].created_at, "2026-01-01T00:00:00Z",
            "a replace keeps created_at"
        );
        assert_eq!(after[0].id, stored[0].id);
        assert_eq!(after[2].id, stored[2].id);
    }

    #[test]
    fn one_inserted_paragraph_at_the_start_in_the_middle_and_at_the_end() {
        let (text, edited) = edits()[1];
        let changes = align_blocks(&drafts(edited), &first_import(text));
        assert_eq!(summary(&changes), ["insert at 0 \"Zero.\"".to_string()]);

        // In the middle: the new block is between 2 blocks that stay.
        let changes = align_blocks(
            &drafts("One.\n\nHalf.\n\nTwo.\n\nThree."),
            &first_import(FIRST),
        );
        assert_eq!(summary(&changes), ["insert at 1 \"Half.\"".to_string()]);
        // A block that takes the place of a stored block is a replace, not an insert.
        let changes = align_blocks(
            &drafts("One.\n\nTwo and a half.\n\nThree."),
            &first_import(FIRST),
        );
        assert_eq!(
            summary(&changes),
            ["replace old1 at 1 with \"Two and a half.\"".to_string()]
        );

        let changes = align_blocks(
            &drafts("One.\n\nTwo.\n\nThree.\n\nFour."),
            &first_import(FIRST),
        );
        assert_eq!(summary(&changes), ["insert at 3 \"Four.\"".to_string()]);
    }

    #[test]
    fn one_removed_paragraph() {
        let changes = align_blocks(&drafts("One.\n\nThree."), &first_import(FIRST));
        assert_eq!(summary(&changes), ["delete old1".to_string()]);
    }

    #[test]
    fn between_two_matches_the_replaces_come_first_then_the_inserts() {
        let stored = first_import("A.\n\nB.\n\nC.\n\nD.\n\nE.");
        // `B`, `C` and `D` take a new text, and `X` is new.
        let changes = align_blocks(&drafts("A.\n\nB2.\n\nX.\n\nY.\n\nZ.\n\nE."), &stored);
        assert_eq!(
            summary(&changes),
            [
                "replace old1 at 1 with \"B2.\"".to_string(),
                "replace old2 at 2 with \"X.\"".to_string(),
                "replace old3 at 3 with \"Y.\"".to_string(),
                "insert at 4 \"Z.\"".to_string(),
            ]
        );
    }

    #[test]
    fn between_two_matches_the_replaces_come_first_then_the_deletes() {
        let stored = first_import("A.\n\nB.\n\nC.\n\nD.\n\nE.");
        // `B` takes a new text, and `C` and `D` are gone.
        let changes = align_blocks(&drafts("A.\n\nB2.\n\nE."), &stored);
        assert_eq!(
            summary(&changes),
            [
                "replace old1 at 1 with \"B2.\"".to_string(),
                "delete old2".to_string(),
                "delete old3".to_string(),
            ]
        );
    }

    #[test]
    fn no_stored_block_and_no_file_block() {
        let blocks = drafts(FIRST);
        assert_eq!(align_blocks(&blocks, &[]).len(), 3);
        assert!(matches!(
            align_blocks(&blocks, &[])[0],
            Change::Insert { at: 0, .. }
        ));
        assert_eq!(
            summary(&align_blocks(&[], &first_import(FIRST))),
            ["delete old0", "delete old1", "delete old2"]
        );
    }

    #[test]
    fn a_long_page_aligns_the_blocks_that_stay() {
        // 200 blocks; the odd ones change.
        let text = (0..200)
            .map(|n| format!("Block {n}."))
            .collect::<Vec<_>>()
            .join("\n\n");
        let edited = (0..200)
            .map(|n| {
                if n % 2 == 0 {
                    format!("Block {n}.")
                } else {
                    format!("New {n}.")
                }
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        let stored = first_import(&text);
        let changes = align_blocks(&drafts(&edited), &stored);
        assert_eq!(changes.len(), 100);
        assert!(
            changes
                .iter()
                .all(|change| matches!(change, Change::Replace { .. }))
        );
        assert_eq!(
            longest_common_subsequence(&["a", "b", "c", "d"], &["b", "c", "d", "a"]),
            vec![(1, 0), (2, 1), (3, 2)]
        );
        assert_eq!(
            longest_common_subsequence(&["x"], &["y"]),
            Vec::<(usize, usize)>::new()
        );
    }

    #[test]
    fn the_kind_and_the_gap_of_a_block_are_not_a_match_key() {
        // Two blocks with the same text and different gaps are one match: the match is by
        // `markdown`.
        let mut file = drafts("One.\n\nTwo.");
        file[1].gap_before = Gap::Newline;
        file[1].kind = BlockKind::Html;
        assert!(align_blocks(&file, &first_import("One.\n\nTwo.")).is_empty());
    }
}
