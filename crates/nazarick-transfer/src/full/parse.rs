//! The parser of a file `nazarick-full` (FR-50): the inverse of [`super::render_full`].

use std::result::Result;

use nazarick_core::blocks::{parse_blocks, split_frontmatter};
use nazarick_core::model::{BlockKind, Kind, Origin, Status};
use serde::Deserialize;
use serde_json::Value;

use super::{Direction, FullBlock, FullItem, FullOther, FullRelation};
use crate::frontmatter::Frontmatter;

/// The keys of the frontmatter, in the order of FR-50. Another key is an error.
const KEYS: [&str; 16] = [
    "format",
    "format_version",
    "id",
    "kind",
    "slug",
    "title",
    "status",
    "project",
    "tags",
    "version",
    "source",
    "fields",
    "created_at",
    "updated_at",
    "default_origin",
    "relations",
];

/// The line that starts the section of the relations.
const RELATIONS_LINE: &str = "<!-- nz-relations -->";

/// The error of a file of the format `nazarick-full`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileError {
    /// The line of the error, from 1. `None` when the file as a whole is the cause.
    pub line: Option<usize>,
    /// The reason, in English.
    pub reason: String,
}

/// Parses the text `text` of a file of the format `nazarick-full` (version 1).
///
/// The outgoing relations come from the frontmatter. The incoming relations come from the
/// section of the relations: the text lines `#<id> <kind>: <title>` give the id of the item at
/// the other end, and a link gives its target in [`FullRelation::link`] (the import resolves
/// it). A line that the parser cannot read is ignored. The item at the other end of a relation
/// has `deleted: false`, an empty slug, the title of the link or of the line, and the kind of
/// the line when the line has one (`task` in the other cases).
pub fn parse_full(text: &str) -> Result<FullItem, FileError> {
    parse(text, false)
}

/// Parses the text `text` of a file of the format `nazarick-full` for the command `edit`
/// (FR-60). The result is the result of [`parse_full`], with three differences:
///
/// - A block that no marker and no inline id names gets a synthetic id: a negative number
///   as a string (`-1`, `-2`, ...), in the order of the page. A synthetic id never has the
///   form of the id of a block of the store.
/// - A row of a table that the line `nz-rows` does not cover gets a synthetic id. A line
///   `nz-rows` that names more ids than the table has rows is accepted: the extra ids are
///   dropped.
pub fn parse_full_for_edit(text: &str) -> Result<FullItem, FileError> {
    parse(text, true).map_err(|mut error| {
        // The advice is for the human who edits the file; the strict parser keeps its error.
        if error.reason == "no block stands before the marker" {
            error.reason.push_str(
                ". A marker <!-- nz:<id> --> must follow its block: put an empty line between \
                 the marker and the next block",
            );
        }
        error
    })
}

/// The parser of the two public functions. With `lenient`, a block without an id gets a
/// synthetic id.
fn parse(text: &str, lenient: bool) -> Result<FullItem, FileError> {
    let split = split_frontmatter(text);
    let yaml = split.yaml.ok_or_else(|| FileError {
        line: Some(1),
        reason: "frontmatter: the file has no frontmatter at its start".to_string(),
    })?;
    let frontmatter = Frontmatter::parse_yaml(yaml).map_err(|reason| FileError {
        line: Some(1),
        reason: format!("frontmatter: {reason}"),
    })?;
    for (key, _) in frontmatter.iter() {
        if !KEYS.contains(&key) {
            return Err(frontmatter_error(key, "unknown key"));
        }
    }
    let keys = Keys(&frontmatter);
    let format = keys.string("format")?;
    if format != "nazarick-full" {
        return Err(FileError {
            line: Some(1),
            reason: format!("format is {format}"),
        });
    }
    let format_version = keys.integer("format_version")?;
    if format_version != 1 {
        return Err(FileError {
            line: Some(1),
            reason: format!("format_version is {format_version}"),
        });
    }
    let default_origin = keys.origin("default_origin")?;
    let mut relations = keys.relations("relations")?;

    // The file line of the line `index` of the body. The body starts after the closing line
    // of the frontmatter.
    let offset = split.body.as_ptr() as usize - text.as_ptr() as usize;
    let line_base = text[..offset].matches('\n').count();
    let file_line = |index: usize| Some(line_base + index + 1);

    let body = Body::read(split.body, line_base)?;
    let drafts = parse_blocks(&body.text);
    // The first line and the last line of each block, in the body.
    let last_line = body.lines.len().saturating_sub(1);
    let lines: Vec<(usize, usize)> = drafts
        .iter()
        .map(|draft| {
            (
                body.lines
                    .get(draft.start_line)
                    .copied()
                    .unwrap_or(last_line),
                body.lines.get(draft.end_line).copied().unwrap_or(last_line),
            )
        })
        .collect();

    // The id of each block with the line of its marker, and the comment of each block.
    let mut ids: Vec<Option<(String, usize)>> = vec![None; drafts.len()];
    let mut comments: Vec<Option<Comment>> = vec![None; drafts.len()];
    for marker in &body.markers {
        let index = marker.line;
        match &marker.kind {
            MarkerKind::Inline(id) => {
                let block = lines
                    .iter()
                    .position(|(start, end)| *start <= index && index <= *end)
                    .ok_or_else(|| at(file_line(index), "the inline id is not in a block"))?;
                set_id(&mut ids, block, id, index, file_line)?;
            }
            MarkerKind::Id(id) => {
                let block = block_before(&lines, index, file_line)?;
                set_id(&mut ids, block, id, index, file_line)?;
            }
            MarkerKind::Rows(rows) => {
                let last = block_before(&lines, index, file_line)?;
                // The run of the rows of the table that ends at `last`.
                let first = (0..=last)
                    .rev()
                    .take_while(|&block| drafts[block].kind == BlockKind::TableRow)
                    .last()
                    .unwrap_or(last + 1);
                let count = last + 1 - first;
                if count != rows.len() && !lenient {
                    return Err(at(
                        file_line(index),
                        format!(
                            "the marker nz-rows has {} ids for {count} table rows",
                            rows.len()
                        ),
                    ));
                }
                // With `lenient`, an id after the `count`-th names a row that is not there:
                // it is dropped, and its row (when it exists) gets a synthetic id.
                for (offset, (block, id)) in (first..=last).zip(rows).enumerate() {
                    if offset < count {
                        set_id(&mut ids, block, id, index, file_line)?;
                    }
                }
            }
            MarkerKind::Comment(comment) => {
                let block = match &comment.block {
                    Some(id) => ids
                        .iter()
                        .position(|some| some.as_ref().is_some_and(|(found, _)| found == id))
                        .ok_or_else(|| {
                            at(
                                file_line(index),
                                format!(
                                    "the comment names the block `{id}` that has no id line before it"
                                ),
                            )
                        })?,
                    None => block_before(&lines, index, file_line)?,
                };
                if comments[block].is_some() {
                    return Err(at(file_line(index), "the block has two comments"));
                }
                comments[block] = Some(comment.clone());
            }
        }
    }

    // A block without an id: an error, or a synthetic id in the order of the page.
    let mut without_id: Vec<usize> = Vec::new();
    for (position, id) in ids.iter().enumerate() {
        if id.is_none() {
            if !lenient {
                return Err(at(
                    file_line(lines[position].0),
                    "the block has no id: no marker and no inline id names it",
                ));
            }
            without_id.push(position);
        }
    }
    without_id.sort_unstable();
    for (number, position) in without_id.into_iter().enumerate() {
        ids[position] = Some((format!("-{}", number + 1), lines[position].0));
    }

    let mut blocks = Vec::with_capacity(drafts.len());
    for (position, ((draft, id), comment)) in drafts
        .into_iter()
        .zip(ids.iter().cloned())
        .zip(comments)
        .enumerate()
    {
        let (id, id_line) = id.ok_or_else(|| {
            at(
                file_line(lines[position].0),
                "the block has no id: no marker and no inline id names it",
            )
        })?;
        if ids
            .iter()
            .take(position)
            .any(|other| other.as_ref().is_some_and(|(found, _)| found == &id))
        {
            return Err(at(
                file_line(id_line),
                format!("the id `{id}` is two times in the file"),
            ));
        }
        let comment = comment.unwrap_or_default();
        blocks.push(FullBlock {
            id,
            position: position as i64,
            kind: draft.kind,
            gap_before: draft.gap_before,
            markdown: draft.markdown,
            gate: comment.gate.clone().filter(|gate| !gate.is_empty()),
            origin: comment
                .origin
                .clone()
                .unwrap_or_else(|| default_origin.clone()),
            created_at: comment.created_at.clone(),
            updated_at: comment.updated_at.clone(),
        });
    }

    if let Some(section) = &body.relations_section {
        read_relations(section, &mut relations);
    }
    Ok(FullItem {
        format,
        format_version,
        id: keys.integer("id")?,
        kind: keys.kind("kind")?,
        slug: keys.string("slug")?,
        title: keys.string("title")?,
        status: Status(keys.string("status")?),
        project: keys.opt_string("project")?,
        tags: keys.strings("tags")?,
        version: keys.integer("version")?,
        source: keys.opt_string("source")?,
        fields: keys.object("fields")?,
        created_at: keys.string("created_at")?,
        updated_at: keys.string("updated_at")?,
        default_origin,
        relations,
        blocks,
    })
}

/// `true` when `id` has the form of a block id: `^[a-z][a-z0-9]{7}$`.
fn is_valid_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    bytes.len() == 8
        && bytes[0].is_ascii_lowercase()
        && bytes[1..]
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
}

/// Sets the id of the block `block`. The block must have no id, and the id must have the
/// correct form.
fn set_id(
    ids: &mut [Option<(String, usize)>],
    block: usize,
    id: &str,
    index: usize,
    file_line: impl Fn(usize) -> Option<usize>,
) -> Result<(), FileError> {
    if !is_valid_id(id) {
        return Err(at(
            file_line(index),
            format!("the id `{id}` has not the form `^[a-z][a-z0-9]{{7}}$`"),
        ));
    }
    if ids[block].is_some() {
        return Err(at(
            file_line(index),
            format!("the block has two ids: `{id}` and another one"),
        ));
    }
    ids[block] = Some((id.to_string(), index));
    Ok(())
}

/// The last block that ends before the line `index`.
fn block_before(
    lines: &[(usize, usize)],
    index: usize,
    file_line: impl Fn(usize) -> Option<usize>,
) -> Result<usize, FileError> {
    lines
        .iter()
        .rposition(|(_, end)| *end < index)
        .ok_or_else(|| at(file_line(index), "no block stands before the marker"))
}

/// An error at the line `line`.
fn at(line: Option<usize>, reason: impl Into<String>) -> FileError {
    FileError {
        line,
        reason: reason.into(),
    }
}

/// An error of a key of the frontmatter. The frontmatter is at the line 1.
fn frontmatter_error(key: &str, reason: impl Into<String>) -> FileError {
    at(Some(1), format!("frontmatter: {key}: {}", reason.into()))
}

/// The values of the frontmatter, by the name of the key.
struct Keys<'a>(&'a Frontmatter);

impl Keys<'_> {
    fn value(&self, key: &str) -> Result<&Value, FileError> {
        self.0
            .get(key)
            .ok_or_else(|| frontmatter_error(key, "the key is missing"))
    }

    fn string(&self, key: &str) -> Result<String, FileError> {
        match self.value(key)? {
            Value::String(value) => Ok(value.clone()),
            _ => Err(frontmatter_error(key, "the value is not a string")),
        }
    }

    fn opt_string(&self, key: &str) -> Result<Option<String>, FileError> {
        match self.value(key)? {
            Value::Null => Ok(None),
            Value::String(value) => Ok(Some(value.clone())),
            _ => Err(frontmatter_error(key, "the value is not a string or null")),
        }
    }

    fn integer(&self, key: &str) -> Result<i64, FileError> {
        self.value(key)?
            .as_i64()
            .ok_or_else(|| frontmatter_error(key, "the value is not an integer"))
    }

    fn strings(&self, key: &str) -> Result<Vec<String>, FileError> {
        let Value::Array(values) = self.value(key)? else {
            return Err(frontmatter_error(key, "the value is not a list"));
        };
        values
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .map(str::to_string)
                    .ok_or_else(|| frontmatter_error(key, "an element of the list is not a string"))
            })
            .collect()
    }

    fn object(&self, key: &str) -> Result<serde_json::Map<String, Value>, FileError> {
        match self.value(key)? {
            Value::Object(map) => Ok(map.clone()),
            _ => Err(frontmatter_error(key, "the value is not a map")),
        }
    }

    fn kind(&self, key: &str) -> Result<Kind, FileError> {
        let name = self.string(key)?;
        Kind::parse(&name).ok_or_else(|| frontmatter_error(key, "the value is not a kind"))
    }

    /// The origin: the bare string `human`, or the map of the JSON forms of `Origin`.
    fn origin(&self, key: &str) -> Result<Origin, FileError> {
        match self.value(key)? {
            Value::String(value) if value == "human" => Ok(Origin::Human),
            Value::Object(_) => serde_json::from_value(self.value(key)?.clone()).map_err(|cause| {
                frontmatter_error(key, format!("the value is not an origin: {cause}"))
            }),
            _ => Err(frontmatter_error(key, "the value is not an origin")),
        }
    }

    /// The outgoing relations of the frontmatter: `{type, to}`.
    fn relations(&self, key: &str) -> Result<Vec<FullRelation>, FileError> {
        let Value::Array(values) = self.value(key)? else {
            return Err(frontmatter_error(key, "the value is not a list"));
        };
        let mut relations = Vec::with_capacity(values.len());
        for value in values {
            let relation: RelationLine =
                serde_json::from_value(value.clone()).map_err(|cause| {
                    frontmatter_error(key, format!("an element is not a relation: {cause}"))
                })?;
            relations.push(FullRelation {
                type_: relation.type_,
                to: relation.to,
                direction: Direction::Out,
                other: FullOther {
                    id: relation.to,
                    kind: Kind::Task,
                    slug: String::new(),
                    title: String::new(),
                    deleted: false,
                },
                link: None,
            });
        }
        Ok(relations)
    }
}

/// An element of `relations` in the frontmatter.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RelationLine {
    /// The type of the relation.
    #[serde(rename = "type")]
    type_: String,
    /// The id of the item at the other end.
    to: i64,
}

/// The JSON object of a comment `<!-- nz {...} -->`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Comment {
    /// The id of the block when blocks are directly before the comment with no gap.
    block: Option<String>,
    /// The label of the gate.
    gate: Option<String>,
    /// The origin of the block.
    origin: Option<Origin>,
    /// The time of the creation of the block.
    created_at: Option<String>,
    /// The time of the last change of the block.
    updated_at: Option<String>,
}

/// The kind of a marker line of the body.
#[derive(Debug, Clone)]
enum MarkerKind {
    /// An inline id. The line is content.
    Inline(String),
    /// The line `<!-- nz:<id> -->` or the line `^<id>`.
    Id(String),
    /// The line `<!-- nz-rows: [<id>, ...] -->`.
    Rows(Vec<String>),
    /// The line `<!-- nz {...} -->`.
    Comment(Comment),
}

/// A marker of the body.
#[derive(Debug, Clone)]
struct Marker {
    /// The index of the line of the marker in the body.
    line: usize,
    /// The marker.
    kind: MarkerKind,
}

/// The body without its marker lines, with the position of each marker.
struct Body {
    /// The text without the marker lines and without the section of the relations.
    text: String,
    /// For each line of `text`, the index of the line in the body.
    lines: Vec<usize>,
    /// The markers, in the order of the page.
    markers: Vec<Marker>,
    /// The lines of the section of the relations, when the body has one.
    relations_section: Option<Vec<String>>,
}

impl Body {
    /// Reads the body: finds its markers and removes their lines. A marker with a JSON value
    /// that the parser cannot read is an error. `line_base` is the number of lines of the file
    /// before the body.
    fn read(body: &str, line_base: usize) -> Result<Body, FileError> {
        let file_line = |index: usize| Some(line_base + index + 1);
        let mut text_lines: Vec<&str> = Vec::new();
        let mut lines = Vec::new();
        let mut markers = Vec::new();
        let mut fence: Option<(char, usize)> = None;
        let mut section = Vec::new();
        // The section of the relations: the parser ignores everything after its first line.
        let mut in_section = false;
        for (index, raw) in body.split_inclusive('\n').enumerate() {
            let line = raw.trim_end_matches(['\n', '\r']);
            if in_section {
                section.push(line.to_string());
                continue;
            }
            if fence.is_none() && line.trim() == RELATIONS_LINE {
                in_section = true;
                continue;
            }
            let marker = if let Some((character, length)) = fence {
                // Inside a fence, no line is a marker.
                if closes_fence(line, character, length) {
                    fence = None;
                }
                None
            } else if let Some(opened) = opens_fence(line) {
                fence = Some(opened);
                None
            } else if let Some(list) = line
                .strip_prefix("<!-- nz-rows:")
                .and_then(|rest| rest.strip_suffix("-->"))
            {
                let rows: Vec<String> = serde_json::from_str(list).map_err(|cause| {
                    at(
                        file_line(index),
                        format!("the marker nz-rows has no JSON list: {cause}"),
                    )
                })?;
                Some(MarkerKind::Rows(rows))
            } else if let Some(json) = line
                .strip_prefix("<!-- nz ")
                .and_then(|rest| rest.strip_suffix("-->"))
            {
                let comment: Comment = serde_json::from_str(json).map_err(|cause| {
                    at(
                        file_line(index),
                        format!("the comment has no JSON object of the format: {cause}"),
                    )
                })?;
                Some(MarkerKind::Comment(comment))
            } else if let Some(id) = line_id(line) {
                Some(MarkerKind::Id(id))
            } else if let Some(id) = inline_id(line) {
                // The suffix of the inline id is removed: the line is content.
                text_lines.push(&line[..line.len() - id.len() - 2]);
                lines.push(index);
                Some(MarkerKind::Inline(id.to_string()))
            } else {
                None
            };
            match marker {
                Some(kind) => {
                    // The line of an inline id is already in the text, without its suffix.
                    markers.push(Marker { line: index, kind });
                }
                None => {
                    text_lines.push(line);
                    lines.push(index);
                }
            }
        }
        let mut text = text_lines.join("\n");
        if !text.is_empty() {
            text.push('\n');
        }
        Ok(Body {
            text,
            lines,
            markers,
            relations_section: in_section.then_some(section),
        })
    }
}

/// The id of a line that is a marker of one id: the line `<!-- nz:<id> -->`, or the line
/// `^<id>` with an id of the correct form.
fn line_id(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if let Some(id) = trimmed
        .strip_prefix("<!-- nz:")
        .and_then(|rest| rest.strip_suffix(" -->"))
    {
        return Some(id.trim().to_string());
    }
    trimmed
        .strip_prefix('^')
        .filter(|id| is_valid_id(id))
        .map(str::to_string)
}

/// The inline id of a line that ends with a space and `^<id>`, when the id has the correct
/// form.
fn inline_id(line: &str) -> Option<&str> {
    let line = line.trim_end();
    // A space, `^`, then the id.
    let start = line.len().checked_sub(10)?;
    let id = line.get(start + 2..)?;
    (line.get(start..start + 2)? == " ^" && is_valid_id(id)).then_some(id)
}

/// The fence that the line opens: the character and the length of the fence. A fence has 3 or
/// more of the same character, with at most 3 spaces of indentation.
fn opens_fence(line: &str) -> Option<(char, usize)> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let character = trimmed.chars().next()?;
    let length = trimmed
        .chars()
        .take_while(|other| *other == character)
        .count();
    matches!(character, '`' | '~')
        .then_some((character, length))
        .filter(|(_, length)| *length >= 3)
}

/// `true` when the line closes the fence: the same character, the same length or more, and
/// nothing else.
fn closes_fence(line: &str, character: char, length: usize) -> bool {
    let trimmed = line.trim();
    trimmed.len() >= length
        && trimmed.starts_with(character)
        && trimmed.chars().all(|other| other == character)
}

/// The item at the other end of a line of the section of the relations, when the parser can
/// read it. A link has no id and no kind: the import resolves them.
struct Target {
    /// The id of the item, when the line has it.
    id: Option<i64>,
    /// The kind of the item, when the line has it.
    kind: Option<Kind>,
    /// The title of the item: the title of the link or of the line.
    title: String,
    /// The target of the link: the name of a wikilink, or the path of a Markdown link.
    link: Option<String>,
}

/// Reads the section of the relations. The outgoing relations that the frontmatter has get the
/// title and the kind of their line. The incoming relations that the text lines and the links
/// name are added. A line that the parser cannot read is ignored.
fn read_relations(section: &[String], relations: &mut Vec<FullRelation>) {
    for line in section {
        let Some(rest) = line.trim().strip_prefix("- ") else {
            continue;
        };
        let (type_, direction, target) =
            if let Some((type_, target)) = rest.split_once(" \u{2192} ") {
                (type_.trim(), Direction::Out, target)
            } else if let Some((type_, target)) = rest.split_once(" \u{2190} ") {
                (type_.trim(), Direction::In, target)
            } else {
                continue;
            };
        let Some(target) = parse_target(target.trim()) else {
            continue;
        };
        match direction {
            Direction::Out => {
                // The frontmatter has the id of the target. The line is the line of the
                // relation when it has the id, or when the type has one relation only.
                let mut found = relations.iter_mut().filter(|relation| {
                    relation.direction == Direction::Out
                        && relation.type_ == type_
                        && target.id.is_none_or(|id| relation.to == id)
                });
                let found = match (found.next(), found.next()) {
                    (Some(relation), None) => Some(relation),
                    _ => None,
                };
                if let Some(relation) = found {
                    relation.other.title.clone_from(&target.title);
                    if let Some(kind) = target.kind {
                        relation.other.kind = kind;
                    }
                }
            }
            Direction::In => {
                // An incoming relation has the id of the item when the line is a text line.
                // A link gives no id: the relation keeps the target of the link, and the
                // import resolves it.
                let known = relations.iter().any(|relation| {
                    relation.direction == Direction::In
                        && relation.type_ == type_
                        && match (&target.link, &relation.link) {
                            (Some(link), Some(found)) => link == found,
                            (None, None) => {
                                target.id.is_some() && relation.to == target.id.unwrap_or(0)
                            }
                            _ => false,
                        }
                });
                if known {
                    continue;
                }
                relations.push(FullRelation {
                    type_: type_.to_string(),
                    to: target.id.unwrap_or(0),
                    direction,
                    other: FullOther {
                        id: target.id.unwrap_or(0),
                        kind: target.kind.unwrap_or(Kind::Task),
                        slug: String::new(),
                        title: target.title,
                        deleted: false,
                    },
                    link: target.link,
                });
            }
        }
    }
}

/// The target of a line of the section of the relations: a text line `#<id> <kind>: <title>`,
/// a wikilink `[[<name>|<title>]]` or a Markdown link `[<title>](<path>)`.
fn parse_target(target: &str) -> Option<Target> {
    let (id, kind, title, link) = if let Some(rest) = target.strip_prefix('#') {
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if digits.is_empty() {
            return None;
        }
        let (kind, title) = rest[digits.len()..].strip_prefix(' ')?.split_once(": ")?;
        let title = title.strip_suffix(" (deleted)").unwrap_or(title);
        (
            digits.parse().ok(),
            Kind::parse(kind),
            title.to_string(),
            None,
        )
    } else if let Some(inner) = target
        .strip_prefix("[[")
        .and_then(|rest| rest.strip_suffix("]]"))
    {
        // A wikilink: `[[<name>|<title>]]` or `[[<name>]]`.
        let (name, title) = inner.split_once('|').unwrap_or((inner, inner));
        (None, None, title.to_string(), Some(name.trim().to_string()))
    } else {
        // A Markdown link: `[<title>](<path>)`.
        let (title, path) = target
            .strip_prefix('[')?
            .strip_suffix(')')?
            .rsplit_once("](")?;
        (None, None, title.to_string(), Some(path.trim().to_string()))
    };
    let title = title.trim();
    (!title.is_empty()).then(|| Target {
        id,
        kind,
        title: title.to_string(),
        link,
    })
}
