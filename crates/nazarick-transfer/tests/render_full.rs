//! The tests of [`render_full`]: the golden files of the two flavors, the body without the
//! markers, the rule of the code fences and the tables, the section of the relations, and
//! [`default_origin`].

mod common;

use std::fs;
use std::path::PathBuf;

use common::{core_blocks, fixture_item, item_without_relations, kinds, render};
use nazarick_core::blocks::{parse_blocks, render_blocks, split_frontmatter};
use nazarick_core::model::{BlockKind, Origin};
use nazarick_transfer::full::{Flavor, FullBlock, default_origin, render_full};

/// The golden file of the flavor `flavor`.
fn golden(flavor: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(flavor)
        .join("item.md");
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// The body of a file: the text after the frontmatter, without the section of the relations.
fn body(file: &str) -> &str {
    let body = split_frontmatter(file).body;
    body.split("\n<!-- nz-relations -->\n")
        .next()
        .unwrap_or(body)
}

/// The body without each line of a marker, and without the inline ids of the flavor
/// `obsidian`.
fn without_markers(file: &str, item: &nazarick_transfer::full::FullItem) -> String {
    let mut text = body(file).to_string();
    for block in &item.blocks {
        let id = block.id.as_str();
        // The id line of a code block, and the inline id at the end of a line.
        text = text.replace(&format!("\n^{id}\n"), "\n");
        if matches!(
            block.kind,
            BlockKind::Paragraph | BlockKind::Quote | BlockKind::ListItem
        ) {
            text = text.replace(&format!(" ^{id}\n"), "\n");
        }
    }
    text.trim_start_matches('\n')
        .lines()
        .filter(|line| {
            !(line.starts_with("<!-- nz:")
                || line.starts_with("<!-- nz-rows:")
                || line.starts_with("<!-- nz "))
        })
        .map(|line| format!("{line}\n"))
        .collect()
}

#[test]
fn the_obsidian_flavor_gives_the_golden_file() {
    assert_eq!(render(Flavor::Obsidian), golden("obsidian"));
}

#[test]
fn the_plain_flavor_gives_the_golden_file() {
    assert_eq!(render(Flavor::Plain), golden("plain"));
}

#[test]
fn the_fixture_has_a_block_of_each_kind() {
    let item = fixture_item();
    for kind in [
        BlockKind::Heading,
        BlockKind::Paragraph,
        BlockKind::ListItem,
        BlockKind::TableRow,
        BlockKind::CodeBlock,
        BlockKind::Quote,
        BlockKind::Math,
        BlockKind::Html,
    ] {
        assert!(kinds(&item).contains(&kind), "{kind:?} is in the fixture");
    }
    assert_eq!(item.blocks.len(), 18);
    assert_eq!(item.relations.len(), 4);
}

#[test]
fn the_body_without_the_markers_is_render_blocks() {
    let item = fixture_item();
    let expected = render_blocks(&core_blocks(&item));
    for flavor in [Flavor::Obsidian, Flavor::Plain] {
        let file = render_full(&item, flavor, &common::paths());
        assert_eq!(without_markers(&file, &item), expected, "{flavor:?}");
    }
}

#[test]
fn no_id_and_no_comment_stands_in_a_code_fence_or_in_a_table() {
    let item = fixture_item();
    for flavor in [Flavor::Obsidian, Flavor::Plain] {
        let file = render_full(&item, flavor, &common::paths());
        let mut in_fence = false;
        for line in body(&file).lines() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("```") {
                in_fence = !in_fence;
                assert!(
                    line == "```" || line == "```rust",
                    "the line of a fence has no marker: {line}"
                );
                continue;
            }
            let is_marker = line.starts_with("<!-- nz")
                || (line.starts_with('^') && line.trim_end_matches('\n').len() == 9);
            if in_fence || line.starts_with('|') {
                assert!(!is_marker, "{flavor:?}: no marker here: {line}");
                assert!(!line.contains("<!-- nz"), "{flavor:?}: {line}");
                assert!(
                    !line.contains(" ^"),
                    "{flavor:?}: no inline id here: {line}"
                );
            }
        }
    }
}

#[test]
fn an_item_with_no_relation_has_no_section_of_the_relations() {
    let item = item_without_relations();
    for flavor in [Flavor::Obsidian, Flavor::Plain] {
        let file = render_full(&item, flavor, &common::paths());
        assert!(!file.contains("nz-relations"), "{flavor:?}");
        assert!(!file.contains("Relations"), "{flavor:?}");
        assert!(file.contains("\nrelations: []\n"), "{flavor:?}");
    }
}

/// A block with the origin `origin`.
fn block(id: &str, origin: Origin) -> FullBlock {
    let mut block = fixture_item().blocks[1].clone();
    block.id = id.to_string();
    block.origin = origin;
    block
}

fn agent() -> Origin {
    Origin::Agent {
        name: "code".to_string(),
        workspace: "ws-one".to_string(),
        branch: "feature/x".to_string(),
    }
}

fn import() -> Origin {
    Origin::Import {
        source: "work".to_string(),
    }
}

#[test]
fn the_default_origin_is_the_most_frequent() {
    let blocks = [
        block("a0000000", Origin::Human),
        block("a0000001", agent()),
        block("a0000002", agent()),
        block("a0000003", Origin::Human),
        block("a0000004", agent()),
    ];
    assert_eq!(default_origin(&blocks), agent());
}

#[test]
fn among_equals_the_first_in_the_order_of_the_page_wins() {
    let blocks = [
        block("a0000000", import()),
        block("a0000001", Origin::Human),
        block("a0000002", import()),
        block("a0000003", Origin::Human),
    ];
    assert_eq!(default_origin(&blocks), import());
    let reversed: Vec<FullBlock> = blocks.iter().rev().cloned().collect();
    assert_eq!(default_origin(&reversed), Origin::Human);
}

#[test]
fn an_empty_page_has_the_human_origin() {
    assert_eq!(default_origin(&[]), Origin::Human);
    let mut item = fixture_item();
    item.blocks.clear();
    item.relations.clear();
    item.default_origin = default_origin(&item.blocks);
    for flavor in [Flavor::Obsidian, Flavor::Plain] {
        let file = render_full(&item, flavor, &common::paths());
        assert!(file.ends_with("---\n\n"), "{flavor:?}: {file}");
        let parsed = split_frontmatter(&file);
        assert!(parsed.body.trim().is_empty());
    }
}

#[test]
fn a_title_with_a_colon_and_a_new_line_stays_a_string() {
    let mut item = item_without_relations();
    item.title = "A: title\nline two".to_string();
    let file = render_full(&item, Flavor::Plain, &common::paths());
    let yaml = split_frontmatter(&file).yaml.unwrap();
    assert!(yaml.contains("title: \"A: title\\nline two\"\n"), "{yaml}");
    let frontmatter = nazarick_transfer::frontmatter::Frontmatter::parse_yaml(yaml).unwrap();
    assert_eq!(
        frontmatter.get("title"),
        Some(&serde_json::json!(item.title))
    );
}

#[test]
fn the_fixture_body_parses_to_the_blocks_of_the_fixture() {
    let item = fixture_item();
    let drafts = parse_blocks(&render_blocks(&core_blocks(&item)));
    let shape: Vec<_> = drafts
        .iter()
        .map(|draft| (draft.kind, draft.gap_before, draft.markdown.as_str()))
        .collect();
    let expected: Vec<_> = item
        .blocks
        .iter()
        .map(|block| (block.kind, block.gap_before, block.markdown.as_str()))
        .collect();
    assert_eq!(shape, expected);
}
