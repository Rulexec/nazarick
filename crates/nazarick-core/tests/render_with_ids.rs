//! The tests of [`render_with_ids`] on the fixtures of the block grammar: the text with the
//! ids of the blocks is the text of [`render_blocks`] with the marker lines only; each block
//! that is not a table row has one marker line after it, and each table has one line with
//! the ids of its rows.

use std::fs;
use std::path::PathBuf;

use nazarick_core::blocks::{parse_blocks, render_blocks, render_with_ids};
use nazarick_core::model::{Block, BlockId, BlockKind, Gap, ItemId, Origin};

/// The number of the fixtures of `tests/fixtures/blocks`.
const MINIMUM_FIXTURES: usize = 20;

/// The path of the fixtures of the block grammar.
fn fixtures() -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> =
        fs::read_dir(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/blocks"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "md"))
            .collect();
    paths.sort();
    paths
}

/// The blocks of the page `doc`, as the store keeps them: each block has an id of four
/// digits, in the order of the page.
fn blocks_of(doc: &str) -> Vec<Block> {
    parse_blocks(doc)
        .into_iter()
        .enumerate()
        .map(|(position, draft)| Block {
            id: BlockId(format!("b{position:04}")),
            item_id: ItemId(1),
            position: position as i64,
            kind: draft.kind,
            gap_before: draft.gap_before,
            markdown: draft.markdown,
            gate: None,
            origin: Origin::Human,
            created_at: String::new(),
            updated_at: String::new(),
        })
        .collect()
}

/// `true` when the block is a row of a table.
fn is_table_row(block: &Block) -> bool {
    block.kind == BlockKind::TableRow
}

/// The tables of the page `blocks`: for each table, the positions of its rows in `blocks`. A
/// table is a run of blocks of the kind `table_row` that follow each other with the gap
/// `Newline`.
fn tables(blocks: &[Block]) -> Vec<Vec<usize>> {
    let mut tables: Vec<Vec<usize>> = Vec::new();
    for (index, block) in blocks.iter().enumerate() {
        if !is_table_row(block) {
            continue;
        }
        let starts_table =
            index == 0 || !is_table_row(&blocks[index - 1]) || block.gap_before != Gap::Newline;
        if starts_table {
            tables.push(Vec::new());
        }
        tables.last_mut().expect("a table is open").push(index);
    }
    tables
}

/// The marker line of the block `block`, for a block that is not a table row.
fn marker_line(block: &Block) -> String {
    format!("<!-- nz:{} -->", block.id.as_str())
}

/// The line with the ids of the rows of a table, the header first. `table` gives the
/// positions of the rows in `blocks`.
fn rows_line(blocks: &[Block], table: &[usize]) -> String {
    let ids: Vec<String> = table
        .iter()
        .map(|&index| format!("\"{}\"", blocks[index].id.as_str()))
        .collect();
    format!("<!-- nz-rows: [{}] -->", ids.join(","))
}

/// The text `text` without the marker lines of the page `blocks`, and without the line break
/// that each marker line adds.
fn without_markers(text: &str, blocks: &[Block]) -> String {
    let mut text = text.to_string();
    for block in blocks.iter().filter(|block| !is_table_row(block)) {
        text = text.replace(&format!("\n{}", marker_line(block)), "");
    }
    for table in &tables(blocks) {
        text = text.replace(&format!("\n{}", rows_line(blocks, table)), "");
    }
    text
}

#[test]
fn each_fixture_gives_its_text_with_the_marker_lines_only() {
    let paths = fixtures();
    assert!(paths.len() >= MINIMUM_FIXTURES);
    for path in &paths {
        let doc = fs::read_to_string(path).unwrap();
        let blocks = blocks_of(&doc);
        let with_ids = render_with_ids(&blocks);

        if with_ids.is_empty() {
            assert_eq!(render_blocks(&blocks), "", "{}", path.display());
            continue;
        }
        assert_eq!(
            without_markers(&with_ids, &blocks),
            render_blocks(&blocks),
            "{}",
            path.display()
        );
    }
}

#[test]
fn each_block_has_one_marker_line_and_each_table_has_one_line_after_it() {
    for path in fixtures() {
        let doc = fs::read_to_string(&path).unwrap();
        let blocks = blocks_of(&doc);
        let with_ids = render_with_ids(&blocks);
        let tables = tables(&blocks);

        // The lines of the text that start like a marker line are exactly one marker line for
        // each block that is not a table row, in the order of the page.
        let marker_lines: Vec<&str> = with_ids
            .lines()
            .filter(|line| line.starts_with("<!-- nz:"))
            .collect();
        let expected: Vec<String> = blocks
            .iter()
            .filter(|block| !is_table_row(block))
            .map(marker_line)
            .collect();
        assert_eq!(
            marker_lines,
            expected,
            "one marker line for each block that is not a table row: {}",
            path.display()
        );

        // The lines with the ids of the rows are exactly one line for each table, in the order
        // of the page, with the ids of the rows of the table, the header first.
        let rows_lines: Vec<&str> = with_ids
            .lines()
            .filter(|line| line.starts_with("<!-- nz-rows:"))
            .collect();
        let expected: Vec<String> = tables
            .iter()
            .map(|table| rows_line(&blocks, table))
            .collect();
        assert_eq!(
            rows_lines,
            expected,
            "one line with the ids of the rows for each table: {}",
            path.display()
        );

        // Each marker line comes directly after the text of its block, and the line of a table
        // comes directly after the last row of the table: the text up to the line, without
        // the marker lines, is the text of `render_blocks` for the blocks up to that block.
        let mut table_index = 0;
        for (index, block) in blocks.iter().enumerate() {
            let line = if !is_table_row(block) {
                marker_line(block)
            } else if tables[table_index].last() == Some(&index) {
                let table = &tables[table_index];
                table_index += 1;
                rows_line(&blocks, table)
            } else {
                continue;
            };
            let line = format!("{line}\n");
            let end = with_ids
                .find(&line)
                .expect("each marker line ends with a line break")
                + line.len();
            assert_eq!(
                without_markers(&with_ids[..end], &blocks[..=index]),
                render_blocks(&blocks[..=index]),
                "the marker line of the block {} comes after its text: {}",
                blocks[index].id.as_str(),
                path.display()
            );
        }

        // The text ends with one line break, as `render_blocks`; no block gives no text.
        if blocks.is_empty() {
            assert!(with_ids.is_empty(), "{}", path.display());
        } else {
            assert!(
                with_ids.ends_with('\n') && !with_ids.ends_with("\n\n"),
                "one line break at the end: {}",
                path.display()
            );
        }
    }
}
