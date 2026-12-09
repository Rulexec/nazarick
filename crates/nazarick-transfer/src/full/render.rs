//! The renderer of a file `nazarick-full` (FR-50).

use std::collections::HashMap;

use nazarick_core::blocks::{BlockText, render_blocks};
use nazarick_core::model::{BlockKind, Gap, Origin};

use super::{Direction, Flavor, FullBlock, FullItem};

/// The markers of a line with a JSON object. The object goes between the two parts.
const JSON_LINE: (&str, &str) = ("<!-- nz ", " -->");

/// Renders the item `item` as one file of the format `nazarick-full` in the flavor `flavor`.
///
/// `paths` gives the path of each item of the same export, relative to the directory of the
/// file of `item` (for the links of the section of the relations). A relation to an item that
/// `paths` does not have is a text line.
pub fn render_full(item: &FullItem, flavor: Flavor, paths: &HashMap<i64, String>) -> String {
    let mut text = item.frontmatter().to_yaml();
    // The blank line, then the body: the body is empty for a page with no block.
    text.push('\n');
    text.push_str(&render_body(item, flavor));
    if !item.relations.is_empty() {
        text.push_str("<!-- nz-relations -->\n## Relations\n\n");
        for relation in &item.relations {
            text.push_str("- ");
            text.push_str(&relation.type_);
            match relation.direction {
                Direction::Out => text.push_str(" \u{2192} "),
                Direction::In => text.push_str(" \u{2190} "),
            }
            text.push_str(&relation_target(relation, flavor, paths));
            text.push('\n');
        }
    }
    text
}

/// The body of the file: the blocks with their ids and their comments, in the text of
/// [`render_blocks`] of the core.
fn render_body(item: &FullItem, flavor: Flavor) -> String {
    render_blocks(&marked_texts(item, flavor))
}

/// A block of the page with the lines of its id and of its comment after its markup. The core
/// reads it as a block, thus [`render_blocks`] gives the gaps of the core.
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

/// The text of each block with the lines of its markers.
fn marked_texts(item: &FullItem, flavor: Flavor) -> Vec<MarkedText> {
    let blocks = &item.blocks;
    let mut texts = Vec::with_capacity(blocks.len());
    // The ids of the rows of the table in progress.
    let mut rows: Vec<&str> = Vec::new();
    for (index, block) in blocks.iter().enumerate() {
        let id = block.id.as_str();
        let markdown = block.markdown.trim_end_matches('\n');
        // `true` when the block is the last row of its table, thus when its id line stands
        // between its markup and its comment.
        let mut ends_table = false;
        let mut text = if block.kind == BlockKind::TableRow {
            if !continues_table(blocks, index) {
                rows.clear();
            }
            rows.push(id);
            if continues_table(blocks, index + 1) {
                // FR-50: no line stands inside a table.
                markdown.to_string()
            } else {
                ends_table = true;
                let ids = serde_json::to_string(&rows).unwrap_or_default();
                rows.clear();
                format!("{markdown}\n<!-- nz-rows: {ids} -->")
            }
        } else {
            text_with_id(block, markdown, id, flavor)
        };
        // The comment has the key `block` when blocks are directly before it with no gap: the
        // marker of the id of this block alone does not name it.
        let block_key = ends_table || (index > 0 && block.gap_before == Gap::Newline);
        if let Some(json) = comment_json(item, block, block_key) {
            text.push('\n');
            text.push_str(JSON_LINE.0);
            text.push_str(&json);
            text.push_str(JSON_LINE.1);
        }
        texts.push(MarkedText {
            gap_before: block.gap_before,
            markdown: text,
        });
    }
    texts
}

/// `true` when the block at `index` is a row of the table of the block before it: the two
/// blocks are table rows, and the gap of the second block is `Newline`.
fn continues_table(blocks: &[FullBlock], index: usize) -> bool {
    match blocks.get(index) {
        Some(block) => {
            index > 0
                && blocks[index - 1].kind == BlockKind::TableRow
                && block.kind == BlockKind::TableRow
                && block.gap_before == Gap::Newline
        }
        None => false,
    }
}

/// The markup of a block that is not a table row, with the marker of its id.
fn text_with_id(block: &FullBlock, markdown: &str, id: &str, flavor: Flavor) -> String {
    let line_marker = || format!("{markdown}\n<!-- nz:{id} -->");
    if flavor == Flavor::Plain {
        return line_marker();
    }
    match block.kind {
        // A space and the id at the end of the last line.
        BlockKind::Paragraph | BlockKind::Quote => format!("{markdown} ^{id}"),
        // A space and the id at the end of the first line.
        BlockKind::ListItem => match markdown.split_once('\n') {
            Some((first, rest)) => format!("{first} ^{id}\n{rest}"),
            None => format!("{markdown} ^{id}"),
        },
        // The id stands on the line after the closing fence.
        BlockKind::CodeBlock if has_fence(markdown) => format!("{markdown}\n^{id}"),
        BlockKind::Heading
        | BlockKind::TableRow
        | BlockKind::CodeBlock
        | BlockKind::Math
        | BlockKind::Html => line_marker(),
    }
}

/// `true` when the code block starts with a fence. The block has its closing fence: the core
/// adds it to a block that the text does not close.
fn has_fence(markdown: &str) -> bool {
    let first = markdown.lines().next().unwrap_or_default();
    let first = first.trim_start_matches(' ');
    first.starts_with("```") || first.starts_with("~~~")
}

/// The JSON object of the comment of a block, without the markers, or `None` when the block
/// needs no comment. The object has only the keys that differ from the default, in the order
/// `block`, `gate`, `origin`, `created_at`, `updated_at`.
fn comment_json(item: &FullItem, block: &FullBlock, block_key: bool) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if let Some(gate) = block.gate.as_deref().filter(|gate| !gate.is_empty()) {
        parts.push(format!("\"gate\": {}", string(gate)));
    }
    if block.origin != item.default_origin {
        parts.push(format!("\"origin\": {}", origin_json(&block.origin)));
    }
    if let Some(time) = block
        .created_at
        .as_deref()
        .filter(|time| *time != item.created_at)
    {
        parts.push(format!("\"created_at\": {}", string(time)));
    }
    if let Some(time) = block
        .updated_at
        .as_deref()
        .filter(|time| *time != item.updated_at)
    {
        parts.push(format!("\"updated_at\": {}", string(time)));
    }
    // A block that differs in nothing has no comment, with or without the key `block`.
    if parts.is_empty() {
        return None;
    }
    if block_key {
        parts.insert(0, format!("\"block\": {}", string(&block.id)));
    }
    Some(format!("{{{}}}", parts.join(", ")))
}

/// The JSON of an origin, with a space after each colon: `{"human": true}`,
/// `{"import": "<source>"}` or `{"agent": .., "workspace": .., "branch": ..}`.
fn origin_json(origin: &Origin) -> String {
    match origin {
        Origin::Human => "{\"human\": true}".to_string(),
        Origin::Import { source } => format!("{{\"import\": {}}}", string(source)),
        Origin::Agent {
            name,
            workspace,
            branch,
        } => format!(
            "{{\"agent\": {}, \"workspace\": {}, \"branch\": {}}}",
            string(name),
            string(workspace),
            string(branch)
        ),
    }
}

/// The JSON string of `text`.
fn string(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_default()
}

/// The target of a relation on its line: a link to an item of the same export, or the text
/// line for an item outside the export.
fn relation_target(
    relation: &super::FullRelation,
    flavor: Flavor,
    paths: &HashMap<i64, String>,
) -> String {
    let other = &relation.other;
    let title = link_text(&other.title);
    match paths.get(&relation.to) {
        Some(path) => match flavor {
            Flavor::Obsidian => format!("[[{}|{}]]", file_name(path), title),
            Flavor::Plain => format!("[{title}]({})", encode_spaces(path)),
        },
        None => {
            let mut text = format!("#{} {}: {}", relation.to, other.kind.as_str(), other.title);
            if other.deleted {
                text.push_str(" (deleted)");
            }
            text
        }
    }
}

/// The text of a link: a `[`, a `]` or a `|` becomes a space.
fn link_text(title: &str) -> String {
    title
        .chars()
        .map(|character| match character {
            '[' | ']' | '|' => ' ',
            other => other,
        })
        .collect()
}

/// The name of the file of the path, with no directory and no `.md`.
fn file_name(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name.strip_suffix(".md").unwrap_or(name).to_string()
}

/// The path of a Markdown link: each space is `%20`.
fn encode_spaces(path: &str) -> String {
    path.replace(' ', "%20")
}
