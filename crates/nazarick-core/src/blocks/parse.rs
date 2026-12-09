//! The block grammar: the division of a Markdown text into blocks.
//!
//! The parser reads the text with pulldown-cmark and uses the source ranges of the events.
//! A block is a range of whole lines of the source, and its text is the source text of the
//! lines. The lines that no event covers (a link reference definition) join the previous
//! block, or the next block when there is no previous block. When the text has no other
//! block, they make one `html` block. The empty lines before a block give the gap of the
//! block.

use std::ops::Range;

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

use super::BlockDraft;
use crate::model::{BlockKind, Gap};

/// The options of the parser of the blocks: GFM tables, strikethrough, task lists and math.
pub(super) fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_MATH
}

/// The lines of the source text. The parser counts them one time.
struct Source<'a> {
    text: &'a str,
    /// The byte offset of the first character of each line.
    starts: Vec<usize>,
}

impl<'a> Source<'a> {
    fn new(text: &'a str) -> Self {
        let starts = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(i, _)| i + 1))
            .collect();
        Source { text, starts }
    }

    /// The index of the line that has the byte at `offset`.
    fn line_of(&self, offset: usize) -> usize {
        let offset = offset.min(self.text.len());
        self.starts.partition_point(|&start| start <= offset) - 1
    }

    /// The line at the index, without the line break.
    fn line(&self, index: usize) -> &'a str {
        let start = self.starts[index];
        let end = self
            .starts
            .get(index + 1)
            .map_or(self.text.len(), |next| next - 1);
        &self.text[start..end]
    }

    /// The number of lines. A text that ends with a line break has an empty last line.
    fn line_count(&self) -> usize {
        self.starts.len()
    }
}

/// A line is empty when it has whitespace only, or blockquote markers with whitespace only.
/// In a blockquote, a line with the marker only is an empty line.
fn is_empty_line(line: &str) -> bool {
    let mut rest = line;
    loop {
        rest = rest.trim_start_matches([' ', '\t']);
        match rest.strip_prefix('>') {
            Some(after) => rest = after,
            None => return rest.trim().is_empty(),
        }
    }
}

/// A block in construction: a range of lines of the source.
struct Span {
    kind: BlockKind,
    start_line: usize,
    end_line: usize,
    /// The item that holds this item.
    parent: Option<usize>,
    /// The closing fence that rule 4 adds to a fenced code block that the text does not
    /// close: the last line of the code block, and the fence after that line.
    fence: Option<(usize, String)>,
    /// The block is a paragraph in a blockquote.
    quote_paragraph: bool,
    /// The start offset of the blockquote that holds the block.
    quote: Option<usize>,
}

/// An open container or block. The `End` event of the container or the block closes the
/// frame at the top of the stack.
enum Frame {
    /// A blockquote, with its start offset.
    Quote(usize),
    /// A list item, with its index in `items`.
    Item(usize),
    /// A paragraph that is a block, with its index in `spans`.
    Paragraph(usize),
    /// A code block, with the index of its block. The index is `None` in a list item.
    Code(Option<usize>),
    /// Another construct that is a block, with its index in `spans`.
    Block(usize),
    /// The header of a table, with the index of its block in `spans`.
    TableHead(usize),
    /// A container or a construct that is not a block.
    Other,
}

/// The `End` event closes the frame at the top of the stack. These are the tags that get a
/// frame in `Blocks::frame`. The inline tags and the cells of a table get no frame.
fn closes_frame(tag: TagEnd) -> bool {
    match tag {
        TagEnd::Paragraph
        | TagEnd::Heading(_)
        | TagEnd::BlockQuote(_)
        | TagEnd::CodeBlock
        | TagEnd::HtmlBlock
        | TagEnd::List(_)
        | TagEnd::Item
        | TagEnd::Table
        | TagEnd::TableHead
        | TagEnd::TableRow
        | TagEnd::FootnoteDefinition
        | TagEnd::MetadataBlock(_)
        | TagEnd::DefinitionList
        | TagEnd::DefinitionListTitle
        | TagEnd::DefinitionListDefinition => true,
        TagEnd::TableCell
        | TagEnd::Emphasis
        | TagEnd::Strong
        | TagEnd::Strikethrough
        | TagEnd::Superscript
        | TagEnd::Subscript
        | TagEnd::Link
        | TagEnd::Image => false,
    }
}

/// The state of the parser while it reads the events.
struct Blocks<'a> {
    src: &'a Source<'a>,
    /// The frames of the open containers and blocks.
    stack: Vec<Frame>,
    /// The blocks that are not list items.
    spans: Vec<Span>,
    /// The list items.
    items: Vec<Span>,
    /// The number of display math spans in the open paragraph that is a block.
    math_count: usize,
    /// The length in bytes of the first display math span of the open paragraph.
    math_len: Option<usize>,
}

/// The opening fence of a fenced code block on a line: the text before the fence, the
/// character of the fence, and the number of characters. The text before the fence holds
/// the indentation, the blockquote markers and the marker of a list item.
fn opening_fence(line: &str) -> Option<(&str, char, usize)> {
    for (index, character) in line.char_indices() {
        match character {
            ' ' | '\t' | '>' | '-' | '+' | '*' | '.' | ')' | '0'..='9' => {}
            '`' | '~' => {
                let length = line[index..]
                    .chars()
                    .take_while(|&c| c == character)
                    .count();
                return (length >= 3).then_some((&line[..index], character, length));
            }
            _ => return None,
        }
    }
    None
}

/// The line is the closing fence of a fenced code block: only the indentation, the
/// blockquote markers, the character of the fence (at least `length` times) and spaces.
fn is_closing_fence(line: &str, character: char, length: usize) -> bool {
    let mut rest = line;
    loop {
        rest = rest.trim_start_matches([' ', '\t']);
        match rest.strip_prefix('>') {
            Some(after) => rest = after,
            None => break,
        }
    }
    let fence = rest.trim_end();
    fence.len() >= length && fence.chars().all(|c| c == character)
}

/// The closing fence of rule 4. It has the same character and the same length as the
/// opening fence. The marker of a list item becomes the indentation of the content.
fn closing_fence(prefix: &str, character: char, length: usize) -> String {
    let mut fence: String = prefix
        .chars()
        .map(|c| match c {
            ' ' | '\t' | '>' => c,
            _ => ' ',
        })
        .collect();
    fence.extend(std::iter::repeat_n(character, length));
    fence
}

impl<'a> Blocks<'a> {
    /// The block is inside a list item. Each construct in a list item is part of the item.
    fn in_item(&self) -> bool {
        self.stack
            .iter()
            .any(|frame| matches!(frame, Frame::Item(_)))
    }

    /// The block is inside a blockquote.
    fn in_quote(&self) -> bool {
        self.stack
            .iter()
            .any(|frame| matches!(frame, Frame::Quote(_)))
    }

    /// The start offset of the outermost blockquote that holds the block. The gap `quote`
    /// puts one line with the marker between two blocks. That line keeps the outermost
    /// blockquote, but it can end a blockquote that is in it. Thus the gap rule compares
    /// the outermost blockquotes, and the rule gives the same gap after a render.
    fn quote_start(&self) -> Option<usize> {
        self.stack.iter().find_map(|frame| match frame {
            Frame::Quote(start) => Some(*start),
            _ => None,
        })
    }

    /// The index of the list item that holds the construct: the innermost open item.
    fn innermost_item(&self) -> Option<usize> {
        self.stack.iter().rev().find_map(|frame| match frame {
            Frame::Item(index) => Some(*index),
            _ => None,
        })
    }

    /// Starts a block of the lines of a construct.
    fn new_block(&mut self, kind: BlockKind, start: usize, quote_paragraph: bool) -> usize {
        let in_quote = self.in_quote();
        let line = self.src.line_of(start);
        self.spans.push(Span {
            kind: if in_quote { BlockKind::Quote } else { kind },
            start_line: line,
            end_line: line,
            parent: None,
            fence: None,
            quote_paragraph: in_quote && quote_paragraph,
            quote: if in_quote { self.quote_start() } else { None },
        });
        self.spans.len() - 1
    }

    /// The frame of the `Start` event of a tag, or `None` when the tag gets no frame. The
    /// tags that get a frame are the tags of [`closes_frame`].
    fn frame(&mut self, tag: Tag, range: Range<usize>) -> Option<Frame> {
        let frame = match tag {
            Tag::BlockQuote(_) => Frame::Quote(range.start),
            // A list item at any depth is one block. In a blockquote, its kind is `quote`.
            Tag::Item => {
                let index = self.items.len();
                let line = self.src.line_of(range.start);
                self.items.push(Span {
                    kind: if self.in_quote() {
                        BlockKind::Quote
                    } else {
                        BlockKind::ListItem
                    },
                    start_line: line,
                    end_line: line,
                    parent: self.innermost_item(),
                    fence: None,
                    quote_paragraph: false,
                    quote: None,
                });
                Frame::Item(index)
            }
            Tag::Paragraph => {
                if self.in_item() {
                    Frame::Other
                } else {
                    Frame::Paragraph(self.new_block(BlockKind::Paragraph, range.start, true))
                }
            }
            Tag::Heading { .. } => {
                if self.in_item() {
                    Frame::Other
                } else {
                    Frame::Block(self.new_block(BlockKind::Heading, range.start, false))
                }
            }
            // Rule 4 is for fenced code blocks only. An indented code block can have fence
            // characters as its content.
            Tag::CodeBlock(CodeBlockKind::Fenced(_)) => {
                let block = if self.in_item() {
                    None
                } else {
                    Some(self.new_block(BlockKind::CodeBlock, range.start, false))
                };
                Frame::Code(block)
            }
            Tag::CodeBlock(CodeBlockKind::Indented) => {
                if self.in_item() {
                    Frame::Other
                } else {
                    Frame::Block(self.new_block(BlockKind::CodeBlock, range.start, false))
                }
            }
            Tag::HtmlBlock | Tag::MetadataBlock(_) => {
                if self.in_item() {
                    Frame::Other
                } else {
                    Frame::Block(self.new_block(BlockKind::Html, range.start, false))
                }
            }
            // The header block of a table holds the header line and the separator line.
            Tag::TableHead => {
                if self.in_item() {
                    Frame::Other
                } else {
                    Frame::TableHead(self.new_block(BlockKind::TableRow, range.start, false))
                }
            }
            Tag::TableRow => {
                if self.in_item() || self.in_table_head() {
                    Frame::Other
                } else {
                    Frame::Block(self.new_block(BlockKind::TableRow, range.start, false))
                }
            }
            Tag::List(_)
            | Tag::Table(_)
            | Tag::FootnoteDefinition(_)
            | Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition => Frame::Other,
            // The inline tags and the cells of a table get no frame.
            Tag::Emphasis
            | Tag::Strong
            | Tag::Strikethrough
            | Tag::Superscript
            | Tag::Subscript
            | Tag::Link { .. }
            | Tag::Image { .. }
            | Tag::TableCell => return None,
        };
        Some(frame)
    }

    /// The block is inside the header of a table.
    fn in_table_head(&self) -> bool {
        self.stack
            .iter()
            .any(|frame| matches!(frame, Frame::TableHead(_)))
    }

    /// Handles a `Start` event.
    fn start(&mut self, tag: Tag, range: Range<usize>) {
        if let Some(frame) = self.frame(tag, range) {
            self.stack.push(frame);
        }
    }

    /// Handles a thematic break. The break is an HTML block of one line.
    fn rule(&mut self, range: Range<usize>) {
        if !self.in_item() {
            self.new_block(BlockKind::Html, range.start, false);
        }
    }

    /// Handles a display math span in the open paragraph.
    fn display_math(&mut self, range: Range<usize>) {
        if matches!(self.stack.last(), Some(Frame::Paragraph(_))) {
            self.math_count += 1;
            self.math_len.get_or_insert(range.end - range.start);
        }
    }

    /// Handles the end of a paragraph that is a block. The paragraph is a math block when
    /// it has one display math span and no other text.
    fn end_paragraph(&mut self, index: usize, range: &Range<usize>) {
        let text = self.src.text[range.clone()].trim();
        if self.math_count == 1
            && self.math_len == Some(text.len())
            && self.spans[index].kind == BlockKind::Paragraph
        {
            self.spans[index].kind = BlockKind::Math;
        }
        self.math_count = 0;
        self.math_len = None;
    }

    /// Handles the end of a fenced code block. Rule 4: when the text does not close the
    /// block, the block that holds it gets a closing fence.
    fn close_code_block(&mut self, owner: Option<usize>, range: &Range<usize>) {
        let start_line = self.src.line_of(range.start);
        let mut end_line = self
            .src
            .line_of(range.end.saturating_sub(1).max(range.start));
        while end_line > start_line && is_empty_line(self.src.line(end_line)) {
            end_line -= 1;
        }
        let Some((prefix, character, length)) = opening_fence(self.src.line(start_line)) else {
            return;
        };
        if end_line > start_line && is_closing_fence(self.src.line(end_line), character, length) {
            return;
        }
        let fence = closing_fence(prefix, character, length);
        let target = match owner {
            Some(index) => &mut self.spans[index].fence,
            None => match self.innermost_item() {
                Some(index) => &mut self.items[index].fence,
                None => return,
            },
        };
        // The fence stands after the last line of the code. Lines that join the block
        // later come after the fence.
        target.replace((end_line, fence));
    }

    /// Handles an `End` event. The range ends after the last line of the construct.
    fn end(&mut self, tag: TagEnd, range: Range<usize>) {
        if !closes_frame(tag) {
            return;
        }
        let Some(frame) = self.stack.pop() else {
            return;
        };
        let end_line = self
            .src
            .line_of(range.end.saturating_sub(1).max(range.start));
        match frame {
            Frame::Block(index) => self.spans[index].end_line = end_line,
            // The separator line of a table follows the header line. The event stream does
            // not contain it.
            Frame::TableHead(index) => {
                self.spans[index].end_line = (end_line + 1).min(self.src.line_count() - 1);
            }
            Frame::Paragraph(index) => {
                self.spans[index].end_line = end_line;
                self.end_paragraph(index, &range);
            }
            Frame::Code(owner) => self.close_code_block(owner, &range),
            Frame::Item(index) => self.items[index].end_line = end_line,
            _ => {}
        }
    }

    /// The outermost item that holds an item.
    fn top_item(&self, index: usize) -> usize {
        let mut top = index;
        while let Some(parent) = self.items[top].parent {
            top = parent;
        }
        top
    }

    /// Sets the last line of each list item. The text of an item stops before the first
    /// line of the item that follows it at any depth. The item that has no follower ends
    /// with the content of the outermost item that holds it.
    fn end_items(&mut self) {
        for index in 0..self.items.len() {
            let top = self.top_item(index);
            let limit = self
                .items
                .get(index + 1)
                .map_or(usize::MAX, |next| next.start_line - 1);
            let end = self.items[top]
                .end_line
                .min(limit)
                .max(self.items[index].start_line);
            self.items[index].end_line = end;
        }
    }

    /// Rule 2: the lines without a block that have no previous block and no next block make
    /// one `html` block. Its text goes from the first line of the source that is not empty
    /// to the last one. The result is `None` when each line of the source is empty.
    fn whole_text_block(&self) -> Option<Span> {
        let not_empty = |line: usize| !is_empty_line(self.src.line(line));
        Some(Span {
            kind: BlockKind::Html,
            start_line: (0..self.src.line_count()).find(|&line| not_empty(line))?,
            end_line: (0..self.src.line_count())
                .rev()
                .find(|&line| not_empty(line))?,
            parent: None,
            fence: None,
            quote_paragraph: false,
            quote: None,
        })
    }

    /// Makes the blocks from the spans: the order, the lines without a block, and the gaps.
    fn finish(mut self) -> Vec<BlockDraft> {
        self.end_items();
        let mut spans = std::mem::take(&mut self.spans);
        spans.append(&mut self.items);
        spans.sort_by_key(|span| span.start_line);

        // The empty lines at the end of a block are not part of the block.
        for span in &mut spans {
            while span.end_line > span.start_line && is_empty_line(self.src.line(span.end_line)) {
                span.end_line -= 1;
            }
        }

        // The lines without a block join the previous block, or the next block when there
        // is no previous block.
        let mut previous_end: Option<usize> = None;
        for index in 0..spans.len() {
            let first = previous_end.map_or(0, |end| end + 1);
            let mut content = (first..spans[index].start_line)
                .filter(|&line| !is_empty_line(self.src.line(line)));
            if index == 0 {
                if let Some(line) = content.next() {
                    spans[index].start_line = line;
                }
            } else if let Some(line) = content.next_back() {
                spans[index - 1].end_line = line;
            }
            previous_end = Some(spans[index].end_line);
        }
        if let Some(last) = spans.last_mut() {
            let first = last.end_line + 1;
            let mut content =
                (first..self.src.line_count()).filter(|&line| !is_empty_line(self.src.line(line)));
            if let Some(line) = content.next_back() {
                last.end_line = line;
            }
        }

        // The lines without a block have no previous block and no next block when the text
        // has no other block. Then they make one `html` block.
        if spans.is_empty()
            && let Some(block) = self.whole_text_block()
        {
            spans.push(block);
        }

        // The gap comes from the empty lines between the previous block and the block.
        let mut gaps = Vec::with_capacity(spans.len());
        for pair in spans.windows(2) {
            let (previous, block) = (&pair[0], &pair[1]);
            let empty_lines = previous.end_line + 1 < block.start_line;
            let same_quote = previous.quote.is_some() && previous.quote == block.quote;
            let gap = if !empty_lines {
                Gap::Newline
            } else if previous.quote_paragraph && block.quote_paragraph && same_quote {
                Gap::Quote
            } else {
                Gap::Blank
            };
            gaps.push(gap);
        }

        spans
            .into_iter()
            .enumerate()
            .map(|(index, span)| BlockDraft {
                kind: span.kind,
                gap_before: if index == 0 {
                    Gap::Blank
                } else {
                    gaps[index - 1]
                },
                markdown: self.markdown(&span),
                start_line: span.start_line,
                end_line: span.end_line,
            })
            .collect()
    }

    /// The text of a block: its lines, with the closing fence that rule 4 adds after the
    /// last line of the fenced code block that the text does not close.
    fn markdown(&self, span: &Span) -> String {
        let fence = span
            .fence
            .as_ref()
            .filter(|(after, _)| span.start_line <= *after && *after <= span.end_line);
        let mut text = String::new();
        for index in span.start_line..=span.end_line {
            if index > span.start_line {
                text.push('\n');
            }
            text.push_str(self.src.line(index));
            if let Some((after, fence)) = fence
                && *after == index
            {
                text.push('\n');
                text.push_str(fence);
            }
        }
        text
    }
}

/// Divides a Markdown text into blocks.
pub(super) fn parse_blocks(markdown: &str) -> Vec<BlockDraft> {
    let src = Source::new(markdown);
    let mut blocks = Blocks {
        src: &src,
        stack: Vec::new(),
        spans: Vec::new(),
        items: Vec::new(),
        math_count: 0,
        math_len: None,
    };
    for (event, range) in Parser::new_ext(markdown, options()).into_offset_iter() {
        match event {
            Event::Start(tag) => blocks.start(tag, range),
            Event::End(tag) => blocks.end(tag, range),
            Event::Rule => blocks.rule(range),
            Event::DisplayMath(_) => blocks.display_math(range),
            _ => {}
        }
    }
    blocks.finish()
}
