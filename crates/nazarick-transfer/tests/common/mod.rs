//! The fixture of the renderer: one item with a block of each kind, a gated block, a block
//! with an agent origin, a block with an import origin, a block with other times, and four
//! relations.

#![allow(dead_code)]

use std::collections::HashMap;

use nazarick_core::blocks::parse_blocks;
use nazarick_core::model::{Block, BlockId, BlockKind, ItemId, Kind, Origin, Status};
use nazarick_transfer::full::{
    Direction, Flavor, FullBlock, FullItem, FullOther, FullRelation, render_full,
};

/// The source of the body of the fixture: the blocks in the order of the page, with the gaps
/// of the block grammar.
pub const BODY: &str = "# Workforce filter\n\
\n\
The filter keeps the rows of the active teams.\n\
\n\
- read the spec\n\
- write the tests\n\
  - check the nested item\n\
- [ ] run the export\n\
\n\
| team | count |\n\
| --- | --- |\n\
| core | 3 |\n\
| web | 2 |\n\
\n\
```rust\n\
fn main() {}\n\
```\n\
\n\
> Quoted paragraph.\n\
\n\
$$\n\
x = y\n\
$$\n\
\n\
<div>\n\
Text.\n\
</div>\n\
\n\
---\n\
\n\
Draft: the second approach.\n\
\n\
The agent wrote this paragraph.\n\
\n\
The import wrote this paragraph.\n\
\n\
This paragraph has other times.\n";

/// The id, the gate, the origin and the times of each block of the body, in the order of the
/// page. `None` gives the default: no gate, the origin `human` and the times of the item.
type Extra = (
    &'static str,
    Option<&'static str>,
    Option<Origin>,
    Option<&'static str>,
    Option<&'static str>,
);

/// The extras of the 19 blocks of [`BODY`].
pub fn extras() -> Vec<Extra> {
    vec![
        ("a1b2c3d4", None, None, None, None),
        ("e5f6g7h8", None, None, None, None),
        ("h9i0j1k2", None, None, None, None),
        ("i0j1k2l3", None, None, None, None),
        ("j1k2l3m4", None, None, None, None),
        ("k2l3m4n5", Some("export"), None, None, None),
        ("m3n4o5p6", None, None, None, None),
        ("n4o5p6q7", None, None, None, None),
        ("o5p6q7r8", None, None, None, None),
        ("p6q7r8s9", None, None, None, None),
        ("q7r8s9t0", None, None, None, None),
        ("r8s9t0u1", None, None, None, None),
        ("s9t0u1v2", None, None, None, None),
        ("t0u1v2w3", None, None, None, None),
        ("u1v2w3x4", Some("g1"), None, None, None),
        (
            "v2w3x4y5",
            None,
            Some(Origin::Agent {
                name: "code".to_string(),
                workspace: "ws-one".to_string(),
                branch: "feature/x".to_string(),
            }),
            None,
            None,
        ),
        (
            "w3x4y5z6",
            None,
            Some(Origin::Import {
                source: "work".to_string(),
            }),
            None,
            None,
        ),
        (
            "x4y5z6a7",
            None,
            None,
            Some("2026-11-26T10:30:00Z"),
            Some("2026-11-26T11:00:00Z"),
        ),
    ]
}

/// The item of the fixture.
pub fn fixture_item() -> FullItem {
    let drafts = parse_blocks(BODY);
    let extras = extras();
    assert_eq!(
        drafts.len(),
        extras.len(),
        "each block of the body has its extras"
    );
    let origin_human = Origin::Human;
    let created_at = "2026-11-26T10:00:00Z";
    let updated_at = "2026-11-26T11:30:00Z";
    let blocks: Vec<FullBlock> = drafts
        .into_iter()
        .zip(extras)
        .enumerate()
        .map(
            |(position, (draft, (id, gate, origin, created, updated)))| FullBlock {
                id: id.to_string(),
                position: position as i64,
                kind: draft.kind,
                gap_before: draft.gap_before,
                markdown: draft.markdown,
                gate: gate.map(str::to_string),
                origin: origin.unwrap_or_else(|| origin_human.clone()),
                created_at: created.map(str::to_string),
                updated_at: updated.map(str::to_string),
            },
        )
        .collect();
    FullItem {
        format: "nazarick-full".to_string(),
        format_version: 1,
        id: 42,
        kind: Kind::Task,
        slug: "workforce-filter".to_string(),
        title: "Workforce filter".to_string(),
        status: Status("Implementation".to_string()),
        project: Some("demo_web_app".to_string()),
        tags: vec!["infra".to_string(), "search".to_string()],
        version: 7,
        source: None,
        fields: [
            ("priority".to_string(), serde_json::json!("High")),
            ("estimate".to_string(), serde_json::json!(3)),
        ]
        .into_iter()
        .collect(),
        created_at: created_at.to_string(),
        updated_at: updated_at.to_string(),
        default_origin: nazarick_transfer::full::default_origin(&blocks),
        relations: vec![
            relation(
                "has-plan",
                43,
                Direction::Out,
                Kind::Plan,
                "workforce-plan",
                "Workforce plan",
                false,
            ),
            relation(
                "parent-task",
                41,
                Direction::In,
                Kind::Task,
                "do-the-work",
                "Do [the] work",
                false,
            ),
            relation(
                "see-also",
                57,
                Direction::Out,
                Kind::Doc,
                "infra-overview",
                "Infra overview",
                false,
            ),
            relation(
                "blocks",
                60,
                Direction::In,
                Kind::Ticket,
                "fix-the-login",
                "Fix the login",
                true,
            ),
        ],
        blocks,
    }
}

fn relation(
    type_: &str,
    to: i64,
    direction: Direction,
    kind: Kind,
    slug: &str,
    title: &str,
    deleted: bool,
) -> FullRelation {
    FullRelation {
        type_: type_.to_string(),
        to,
        direction,
        other: FullOther {
            id: to,
            kind,
            slug: slug.to_string(),
            title: title.to_string(),
            deleted,
        },
        link: None,
    }
}

/// The paths of the items of the same export as the fixture, relative to the directory of
/// the file of the fixture. The items 57 and 60 are outside the export.
pub fn paths() -> HashMap<i64, String> {
    [
        (42, "task/workforce filter.md".to_string()),
        (41, "../task/do the work.md".to_string()),
        (43, "../plan/43-workforce-plan.md".to_string()),
    ]
    .into_iter()
    .collect()
}

/// The item of the fixture without its relations.
pub fn item_without_relations() -> FullItem {
    let mut item = fixture_item();
    item.relations.clear();
    item
}

/// Renders the fixture in the flavor `flavor`.
pub fn render(flavor: Flavor) -> String {
    render_full(&fixture_item(), flavor, &paths())
}

/// The blocks of the fixture as the core keeps them, for [`nazarick_core::blocks::render_blocks`].
pub fn core_blocks(item: &FullItem) -> Vec<Block> {
    item.blocks
        .iter()
        .map(|block| Block {
            id: BlockId(block.id.clone()),
            item_id: ItemId(item.id),
            position: block.position,
            kind: block.kind,
            gap_before: block.gap_before,
            markdown: block.markdown.clone(),
            gate: block.gate.clone(),
            origin: block.origin.clone(),
            created_at: String::new(),
            updated_at: String::new(),
        })
        .collect()
}

/// The kinds of the blocks of the fixture.
pub fn kinds(item: &FullItem) -> Vec<BlockKind> {
    item.blocks.iter().map(|block| block.kind).collect()
}
