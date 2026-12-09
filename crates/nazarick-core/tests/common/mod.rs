//! The properties of the block grammar, for the tests of the blocks.
//!
//! Each test file of the blocks has `mod common;` and uses [`check_properties`] or
//! [`failures`] on a document.

use nazarick_core::blocks::{BlockDraft, parse_blocks, render_blocks};
use nazarick_core::model::{BlockKind, Gap};

/// The parts of the blocks that P1 compares: the kind, the gap and the text.
pub fn shape(blocks: &[BlockDraft]) -> Vec<(BlockKind, Gap, String)> {
    blocks
        .iter()
        .map(|block| (block.kind, block.gap_before, block.markdown.clone()))
        .collect()
}

/// An empty line has whitespace only, or blockquote markers with whitespace only. In a
/// blockquote, a line with the marker only is an empty line: it is the gap between two
/// paragraphs of the blockquote.
pub fn is_empty_line(line: &str) -> bool {
    let mut rest = line;
    loop {
        rest = rest.trim_start_matches([' ', '\t']);
        match rest.strip_prefix('>') {
            Some(after) => rest = after,
            None => return rest.trim().is_empty(),
        }
    }
}

/// P1: `parse_blocks(render_blocks(parse_blocks(doc)))` is equal to `parse_blocks(doc)`.
pub fn check_p1(doc: &str) -> Result<(), String> {
    let first = parse_blocks(doc);
    let rendered = render_blocks(&first);
    let second = parse_blocks(&rendered);
    if shape(&first) == shape(&second) {
        Ok(())
    } else {
        Err(format!(
            "P1: the blocks of the rendering are not the blocks of the document\n\
             document: {doc:?}\n\
             rendering: {rendered:?}\n\
             first: {:#?}\n\
             second: {:#?}",
            shape(&first),
            shape(&second)
        ))
    }
}

/// P2: each non-empty line of `doc` is in exactly one block. A block has the lines of the
/// source from its first line to its last line.
pub fn check_p2(doc: &str) -> Result<(), String> {
    let blocks = parse_blocks(doc);
    for (index, line) in doc.split('\n').enumerate() {
        if is_empty_line(line) {
            continue;
        }
        let owners = blocks
            .iter()
            .filter(|block| block.start_line <= index && index <= block.end_line)
            .count();
        if owners != 1 {
            return Err(format!(
                "P2: the line {index} {line:?} is in {owners} blocks\n{doc:?}\n{:#?}",
                shape(&blocks)
            ));
        }
    }
    Ok(())
}

/// P3: the text of each block is the source text. Rule 4 is the one exception: a closing
/// fence can stand after a line of the block.
pub fn check_p3(doc: &str) -> Result<(), String> {
    let lines: Vec<&str> = doc.split('\n').collect();
    for block in parse_blocks(doc) {
        let source = lines[block.start_line..=block.end_line].join("\n");
        if block.markdown != source && !has_one_closing_fence(&block.markdown, &source) {
            return Err(format!(
                "P3: the text of the block is not the source text\n\
                 block: {:?}\n\
                 source: {source:?}\n\
                 document: {doc:?}",
                block.markdown
            ));
        }
    }
    Ok(())
}

/// The text is the source text with one closing fence after one of its lines.
fn has_one_closing_fence(text: &str, source: &str) -> bool {
    let source: Vec<&str> = source.split('\n').collect();
    let text: Vec<&str> = text.split('\n').collect();
    (0..text.len()).any(|index| {
        if !is_fence_line(text[index]) {
            return false;
        }
        let mut rest = text.clone();
        rest.remove(index);
        rest == source
    })
}

/// The line is a closing fence: only blockquote markers, spaces and three or more of one
/// fence character.
fn is_fence_line(line: &str) -> bool {
    let mut rest = line;
    loop {
        rest = rest.trim_start_matches([' ', '\t']);
        match rest.strip_prefix('>') {
            Some(after) => rest = after,
            None => break,
        }
    }
    let fence = rest.trim_end();
    let Some(character) = fence.chars().next() else {
        return false;
    };
    (character == '`' || character == '~')
        && fence.len() >= 3
        && fence.chars().all(|c| c == character)
}

/// The messages of the properties that the document does not obey.
pub fn failures(doc: &str) -> Vec<String> {
    [check_p1(doc), check_p2(doc), check_p3(doc)]
        .into_iter()
        .filter_map(Result::err)
        .collect()
}

/// P1, P2 and P3 on one document. The properties that the document does not obey fail
/// the test.
pub fn check_properties(doc: &str) {
    let broken = failures(doc);
    assert!(broken.is_empty(), "{}", broken.join("\n\n"));
}
