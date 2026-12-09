//! The join of the blocks of a page.
//!
//! Before each block after the first, the gap of the block gives the text between the
//! blocks: `Newline` gives one line break, `Blank` gives an empty line, and `Quote` gives a
//! line with the blockquote marker. The result ends with one line break.
//!
//! [`render_blocks`] gives the Markdown of the page. [`render_with_ids`] gives the same text
//! with the id of each block in marker lines: `<!-- nz:<id> -->` after each block, and one
//! line `<!-- nz-rows: [...] -->` after each table.

use crate::model::{Block, BlockId, BlockKind, Gap};

use super::BlockDraft;

/// A block that [`render_blocks`] renders: a draft of the parser or a block of the store.
pub trait BlockText {
    /// The empty space before the block.
    fn gap_before(&self) -> Gap;
    /// The markup of the block.
    fn markdown(&self) -> &str;
}

impl BlockText for BlockDraft {
    fn gap_before(&self) -> Gap {
        self.gap_before
    }

    fn markdown(&self) -> &str {
        &self.markdown
    }
}

impl BlockText for Block {
    fn gap_before(&self) -> Gap {
        self.gap_before
    }

    fn markdown(&self) -> &str {
        &self.markdown
    }
}

/// The text before a block, from its gap.
fn separator(gap: Gap) -> &'static str {
    match gap {
        Gap::Newline => "\n",
        Gap::Blank => "\n\n",
        Gap::Quote => "\n>\n",
    }
}

/// Joins the blocks to the Markdown of the page.
///
/// The line breaks at the end of the markup of a block are removed, so that the result ends
/// with exactly one line break. No block gives the empty string.
pub fn render_blocks<'a, B: BlockText + 'a>(blocks: impl IntoIterator<Item = &'a B>) -> String {
    let mut text = String::new();
    let mut first = true;
    for block in blocks {
        if !first {
            text.push_str(separator(block.gap_before()));
        }
        first = false;
        text.push_str(block.markdown().trim_end_matches('\n'));
    }
    if !text.is_empty() {
        text.push('\n');
    }
    text
}

/// A block that [`render_with_ids`] renders: a block of the store, with its id and its kind.
pub trait BlockWithId: BlockText {
    /// The id of the block.
    fn id(&self) -> &BlockId;
    /// The kind of the block.
    fn kind(&self) -> BlockKind;
}

impl BlockWithId for Block {
    fn id(&self) -> &BlockId {
        &self.id
    }

    fn kind(&self) -> BlockKind {
        self.kind
    }
}

/// The text of one block with the marker of its id. [`render_blocks`] reads it as a block:
/// the markup of the block is the text of the block, then a line break and the marker line
/// when the block ends with a marker line.
struct MarkedText {
    gap_before: Gap,
    markdown: String,
}

impl BlockText for MarkedText {
    fn gap_before(&self) -> Gap {
        self.gap_before
    }

    fn markdown(&self) -> &str {
        &self.markdown
    }
}

/// Joins the blocks to the Markdown of the page, with the id of each block.
///
/// The gaps are the gaps of [`render_blocks`]. Two rules give the marker of the id:
///
/// - FR-34: each block that is not a table row is followed by the comment line
///   `<!-- nz:<id> -->`: the text of the block, one line break, and the marker line.
/// - FR-50: no id and no comment stands inside a table. The rows of a table (a run of blocks
///   of the kind `table_row` that follow each other with the gap `Newline`) give one line,
///   `<!-- nz-rows: ["<id>", ...] -->`, after the last row of the table, the header first.
///
/// A marker line is a line of its own: it never stands inside the text of a block. The gap
/// of the next block comes after the marker line. The text without the marker lines and their
/// line breaks is the text of [`render_blocks`].
pub fn render_with_ids<'a, B: BlockWithId + 'a>(blocks: impl IntoIterator<Item = &'a B>) -> String {
    render_blocks(&marked_texts(blocks))
}

/// The text of each block with the marker of its id.
fn marked_texts<'a, B: BlockWithId + 'a>(
    blocks: impl IntoIterator<Item = &'a B>,
) -> Vec<MarkedText> {
    let blocks: Vec<&B> = blocks.into_iter().collect();
    let mut texts = Vec::with_capacity(blocks.len());
    // The ids of the rows of the table in progress.
    let mut rows: Vec<&str> = Vec::new();
    for (index, block) in blocks.iter().enumerate() {
        let id = block.id().as_str();
        let markdown = block.markdown().trim_end_matches('\n');
        let text = if block.kind() == BlockKind::TableRow {
            if !continues_table(&blocks, index) {
                rows.clear();
            }
            rows.push(id);
            if continues_table(&blocks, index + 1) {
                // FR-50: no line stands inside a table.
                markdown.to_string()
            } else {
                let ids = serde_json::to_string(&rows).unwrap_or_default();
                rows.clear();
                format!("{markdown}\n<!-- nz-rows: {ids} -->")
            }
        } else {
            format!("{markdown}\n<!-- nz:{id} -->")
        };
        texts.push(MarkedText {
            gap_before: block.gap_before(),
            markdown: text,
        });
    }
    texts
}

/// `true` when the block at `index` is a row of the table of the block before it: the two
/// blocks are table rows, and the gap of the second block is `Newline`.
fn continues_table<B: BlockWithId>(blocks: &[&B], index: usize) -> bool {
    match blocks.get(index) {
        Some(block) => {
            index > 0
                && blocks[index - 1].kind() == BlockKind::TableRow
                && block.kind() == BlockKind::TableRow
                && block.gap_before() == Gap::Newline
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ItemId, Origin};

    /// A block of the item 1 with the id `id`, the position `position`, the kind `kind`, the
    /// gap `gap` and the markup `markdown`.
    fn block(id: &str, position: i64, kind: BlockKind, gap: Gap, markdown: &str) -> Block {
        Block {
            id: BlockId(id.to_string()),
            item_id: ItemId(1),
            position,
            kind,
            gap_before: gap,
            markdown: markdown.to_string(),
            gate: None,
            origin: Origin::Human,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    /// A page with at least one block of each kind: a heading, a paragraph, a list of two
    /// items, a code block, a math block, an HTML block, a quote and a table with two body
    /// rows.
    fn page() -> Vec<Block> {
        vec![
            block("h", 0, BlockKind::Heading, Gap::Newline, "# Title\n"),
            block(
                "p",
                1,
                BlockKind::Paragraph,
                Gap::Blank,
                "Intro paragraph.\n",
            ),
            block("l1", 2, BlockKind::ListItem, Gap::Blank, "- first item\n"),
            block(
                "l2",
                3,
                BlockKind::ListItem,
                Gap::Newline,
                "- second item\n  with a second line\n",
            ),
            block(
                "c",
                4,
                BlockKind::CodeBlock,
                Gap::Blank,
                "```rust\nfn main() {}\n```\n",
            ),
            block("m", 5, BlockKind::Math, Gap::Blank, "$$\nx = y\n$$\n"),
            block(
                "html",
                6,
                BlockKind::Html,
                Gap::Blank,
                "<div>\nText.\n</div>\n",
            ),
            block("q", 7, BlockKind::Quote, Gap::Blank, "> quoted text\n"),
            block(
                "th",
                8,
                BlockKind::TableRow,
                Gap::Blank,
                "| a | b |\n|---|---|\n",
            ),
            block("r1", 9, BlockKind::TableRow, Gap::Newline, "| 1 | 2 |\n"),
            block("r2", 10, BlockKind::TableRow, Gap::Newline, "| 3 | 4 |\n"),
        ]
    }

    #[test]
    fn each_block_has_its_marker_and_a_table_has_one_line() {
        let lines = [
            "# Title",
            "<!-- nz:h -->",
            "",
            "Intro paragraph.",
            "<!-- nz:p -->",
            "",
            "- first item",
            "<!-- nz:l1 -->",
            "- second item",
            "  with a second line",
            "<!-- nz:l2 -->",
            "",
            "```rust",
            "fn main() {}",
            "```",
            "<!-- nz:c -->",
            "",
            "$$",
            "x = y",
            "$$",
            "<!-- nz:m -->",
            "",
            "<div>",
            "Text.",
            "</div>",
            "<!-- nz:html -->",
            "",
            "> quoted text",
            "<!-- nz:q -->",
            "",
            // FR-50: no line stands inside the table.
            "| a | b |",
            "|---|---|",
            "| 1 | 2 |",
            "| 3 | 4 |",
            "<!-- nz-rows: [\"th\",\"r1\",\"r2\"] -->",
        ];
        let text = render_with_ids(&page());
        assert_eq!(text, format!("{}\n", lines.join("\n")));
        // One marker line for each of the 8 blocks that are not table rows, one line with the
        // ids of the 3 rows of the table, and no inline marker.
        assert_eq!(text.matches("<!-- nz:").count(), 8);
        assert_eq!(text.matches("<!-- nz-rows:").count(), 1);
        assert_eq!(text.matches('^').count(), 0);
    }

    #[test]
    fn without_the_marker_lines_the_text_is_the_text_of_render_blocks() {
        let page = page();
        let mut text = render_with_ids(&page);
        for block in &page {
            let id = block.id.as_str();
            text = text.replace(&format!("\n<!-- nz:{id} -->"), "");
        }
        text = text.replace("\n<!-- nz-rows: [\"th\",\"r1\",\"r2\"] -->", "");
        assert_eq!(text, render_blocks(&page));
    }

    #[test]
    fn a_table_that_follows_a_table_with_an_empty_line_has_its_own_line() {
        let page = [
            block("th", 0, BlockKind::TableRow, Gap::Newline, "| a |\n|---|\n"),
            block("r1", 1, BlockKind::TableRow, Gap::Newline, "| 1 |\n"),
            block("th2", 2, BlockKind::TableRow, Gap::Blank, "| b |\n|---|\n"),
            block("r2", 3, BlockKind::TableRow, Gap::Newline, "| 2 |\n"),
        ];
        let text = render_with_ids(&page);
        assert_eq!(
            text,
            "| a |\n\
             |---|\n\
             | 1 |\n\
             <!-- nz-rows: [\"th\",\"r1\"] -->\n\
             \n\
             | b |\n\
             |---|\n\
             | 2 |\n\
             <!-- nz-rows: [\"th2\",\"r2\"] -->\n"
        );
        assert_eq!(
            text.matches("<!-- nz-rows:").count(),
            2,
            "one line for each table"
        );
    }

    #[test]
    fn the_gaps_are_the_gaps_of_render_blocks() {
        let page = [
            block("a", 0, BlockKind::Paragraph, Gap::Newline, "First.\n"),
            block("b", 1, BlockKind::Paragraph, Gap::Quote, "> Second.\n"),
            block("c", 2, BlockKind::Heading, Gap::Blank, "## Title\n"),
            block("d", 3, BlockKind::Paragraph, Gap::Newline, "Third.\n"),
        ];
        assert_eq!(
            render_with_ids(&page),
            "First.\n\
             <!-- nz:a -->\n\
             >\n\
             > Second.\n\
             <!-- nz:b -->\n\
             \n\
             ## Title\n\
             <!-- nz:c -->\n\
             Third.\n\
             <!-- nz:d -->\n"
        );
    }

    #[test]
    fn no_block_gives_the_empty_string() {
        let page: [Block; 0] = [];
        assert_eq!(render_with_ids(&page), "");
    }
}
