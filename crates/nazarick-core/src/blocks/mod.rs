//! The block grammar of a page (FR-4, decision 5 of the grand plan).
//!
//! A page is an ordered list of blocks. [`parse_blocks`] divides a Markdown text into blocks
//! and keeps the source text of each block. [`render_blocks`] joins the blocks back to
//! Markdown with the gap before each block. Thus a page makes a round trip: to parse the
//! rendering of the blocks gives the same blocks.
//!
//! The rules of the grammar:
//!
//! - A list item at any depth is one block. Each construct in an item is part of the item,
//!   and the text of the item stops before the first line of a nested item.
//! - The header block of a table holds the header line and the separator line. Each other
//!   row is one block.
//! - Each construct in a blockquote is a `quote` block, and each list item in it is one
//!   block.
//! - A thematic break is an `html` block.
//! - The gap before a block comes from the empty lines before the block. No empty line
//!   gives `newline`. Empty lines give `quote` between two quote paragraphs of one
//!   blockquote, and `blank` in each other case. The first block has `blank`.
//! - A line that has no block, for example a link reference definition, joins the previous
//!   block, or the next block when there is no previous block. When the text has no other
//!   block, these lines make one `html` block.
//! - A fenced code block that the text does not close gets a closing fence with the same
//!   character and the same length as the opening fence.

mod parse;
mod render;

use pulldown_cmark::{Event, Parser, TagEnd};

use crate::model::{BlockKind, Gap};
pub use render::{BlockText, BlockWithId, render_blocks, render_with_ids};

/// A block that the parser makes from a Markdown text. The store gives the id of a block
/// (phase 2), thus a draft has no id.
///
/// `start_line` and `end_line` are the indexes (from 0) of the first line and the last line
/// of the block in the source. The lines that join the block are part of the range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockDraft {
    /// The kind of the block.
    pub kind: BlockKind,
    /// The empty space before the block.
    pub gap_before: Gap,
    /// The markup of the block, with its indentation.
    pub markdown: String,
    /// The index of the first line of the block in the source.
    pub start_line: usize,
    /// The index of the last line of the block in the source.
    pub end_line: usize,
}

/// Divides a Markdown text into blocks.
///
/// The text has no frontmatter: [`split_frontmatter`] removes it before the call. The text
/// of each block is the source text of its lines. The one exception is the closing fence
/// that an open fenced code block gets. An empty text, or a text with empty lines only,
/// gives no block.
pub fn parse_blocks(markdown: &str) -> Vec<BlockDraft> {
    parse::parse_blocks(markdown)
}

/// The frontmatter and the body of a Markdown file, as [`split_frontmatter`] gives them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SplitFrontmatter<'a> {
    /// The YAML block between the two `---` lines at the start of the text, or `None` when
    /// the text has no frontmatter. The block is empty when the two lines are adjacent.
    pub yaml: Option<&'a str>,
    /// The text after the closing line. It is the complete text when there is no frontmatter.
    pub body: &'a str,
}

/// Splits the frontmatter of a Markdown text from its body.
///
/// The frontmatter is the YAML block between two `---` lines at the very start of the text.
/// The YAML block does not include the two lines. When the first line is `---` and no later
/// line closes the block, the text has no frontmatter.
pub fn split_frontmatter(text: &str) -> SplitFrontmatter<'_> {
    let no_frontmatter = SplitFrontmatter {
        yaml: None,
        body: text,
    };
    let Some((first, rest)) = text.split_once('\n') else {
        return no_frontmatter;
    };
    if !is_frontmatter_fence(first) {
        return no_frontmatter;
    }
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        if is_frontmatter_fence(line) {
            let yaml = rest[..offset].strip_suffix('\n').unwrap_or(&rest[..offset]);
            return SplitFrontmatter {
                yaml: Some(yaml),
                body: &rest[offset + line.len()..],
            };
        }
        offset += line.len();
    }
    no_frontmatter
}

/// A line that opens or closes a frontmatter block: `---` with optional trailing spaces.
fn is_frontmatter_fence(line: &str) -> bool {
    line.trim_end_matches([' ', '\t', '\r', '\n']) == "---"
}

/// Gives the text of a heading block without the `#` marks and the inline markup.
///
/// The text of the lines, of the code spans and of the math spans is kept. The links keep
/// their text and the images keep their alternative text. The other markup is removed, and
/// the whitespace runs become one space.
pub fn heading_text(markdown: &str) -> String {
    let mut text = String::new();
    for event in Parser::new_ext(markdown, parse::options()) {
        match event {
            Event::Text(t) | Event::Code(t) | Event::InlineMath(t) | Event::DisplayMath(t) => {
                text.push_str(&t);
            }
            Event::SoftBreak | Event::HardBreak => text.push(' '),
            // The end of a paragraph or of a heading separates the texts of two blocks.
            Event::End(TagEnd::Paragraph | TagEnd::Heading(_)) => text.push(' '),
            _ => {}
        }
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Gives the number of lines of the page that the blocks make with [`render_blocks`].
pub fn page_lines<'a, B: BlockText + 'a>(blocks: impl IntoIterator<Item = &'a B>) -> usize {
    render_blocks(blocks).lines().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_and_paragraphs_are_blocks() {
        let blocks = parse_blocks("# Title\n\nFirst paragraph.\n\n## Section\n\nSecond.\n");
        let shape: Vec<_> = blocks
            .iter()
            .map(|b| (b.kind, b.gap_before, b.markdown.as_str()))
            .collect();
        assert_eq!(
            shape,
            vec![
                (BlockKind::Heading, Gap::Blank, "# Title"),
                (BlockKind::Paragraph, Gap::Blank, "First paragraph."),
                (BlockKind::Heading, Gap::Blank, "## Section"),
                (BlockKind::Paragraph, Gap::Blank, "Second."),
            ]
        );
        assert_eq!((blocks[1].start_line, blocks[1].end_line), (2, 2));
    }

    #[test]
    fn render_joins_the_blocks_with_their_gaps() {
        let source = "# Title\n\nFirst paragraph.\nline two\n\nSecond.\n";
        let blocks = parse_blocks(source);
        assert_eq!(render_blocks(&blocks), source);
        assert_eq!(page_lines(&blocks), 6);
    }

    #[test]
    fn no_block_gives_the_empty_text() {
        assert_eq!(parse_blocks(""), vec![]);
        assert_eq!(render_blocks(&[] as &[BlockDraft]), "");
        assert_eq!(page_lines(&[] as &[BlockDraft]), 0);
    }
}
