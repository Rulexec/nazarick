//! The commands `edit` and `new` (FR-60): the templates of the files of the edit, and the
//! change from the parsed file to the operations of `update_item` or to the request of
//! `create_item`.
//!
//! The file of an edit has the format `nazarick-full` in the flavor `plain` (phase 5). The
//! command parses it with `parse_full_for_edit`: a block without an id has a synthetic id, a
//! negative number as a string.

use std::collections::HashMap;

use nazarick_core::blocks::{BlockText, render_blocks};
use nazarick_core::error::{Error, Result};
use nazarick_core::model::{Kind, Status};
use nazarick_transfer::full::{
    Direction as FileDirection, FileError, Flavor, FullBlock, FullItem, FullOther, FullRelation,
    default_origin, parse_full_for_edit, render_full,
};
use serde_json::{Map, Value};

use crate::block_view::BlockView;
use crate::dto::{CreateItemRequest, Direction, InsertPoint, ItemFull, Operation};

/// The message of the error of an empty title in `new`.
pub const EMPTY_TITLE: &str = "the title is empty";

/// The time of the template of `new`: the item does not exist, thus the key has a fixed
/// value.
const NO_TIME: &str = "1970-01-01T00:00:00Z";

/// The plan of an edit: the operations of one `update_item`, and the notes for the user.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EditPlan {
    /// The operations, in the order of their application.
    pub ops: Vec<Operation>,
    /// The notes: a change in the file that gives no operation.
    pub notes: Vec<String>,
}

impl EditPlan {
    /// `true` when the file gives no operation.
    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }
}

/// Renders the template of the edit of `item`: the format `nazarick-full` in the flavor
/// `plain`, with the section of the relations. A relation is a text line: the file is alone,
/// thus no path of another item is known.
pub fn render_edit_template(item: &ItemFull) -> String {
    render_full(&full_item(item), Flavor::Plain, &HashMap::new())
}

/// Renders the template of `new` for the kind `kind`: the frontmatter of the format, with an
/// empty title, the status `status`, and an empty body.
pub fn render_new_template(kind: Kind, status: &Status) -> String {
    let mut item = full_item(&empty_item(kind));
    item.status = status.clone();
    let mut text = item.frontmatter().to_yaml();
    // The blank line, then the empty body.
    text.push('\n');
    text
}

/// Makes the request of `create_item` from the parsed file of `new`. `kind` is the kind of
/// the command line. The slug is empty: Nazarick makes it. An empty title gives
/// `invalid_argument` for `title` with the message [`EMPTY_TITLE`]. The key `project` of
/// the file gives the project of the new item: an empty text gives no project.
pub fn plan_new(parsed: FullItem, kind: Kind) -> Result<CreateItemRequest> {
    if parsed.title.trim().is_empty() {
        return Err(Error::invalid("title", EMPTY_TITLE));
    }
    Ok(CreateItemRequest {
        kind,
        title: parsed.title,
        project: project_of(parsed.project),
        status: Some(parsed.status),
        slug: None,
        tags: (!parsed.tags.is_empty()).then_some(parsed.tags),
        fields: (!parsed.fields.is_empty()).then_some(parsed.fields),
        markdown: (!parsed.blocks.is_empty()).then(|| markdown_of(&parsed.blocks)),
        relations: None,
        gate: None,
    })
}

/// The project of a file of `new`: the text without the spaces at its ends, or `None` when
/// the key is absent or empty.
fn project_of(project: Option<String>) -> Option<String> {
    project
        .map(|project| project.trim().to_string())
        .filter(|project| !project.is_empty())
}

/// The item of a file of an edit, as [`parse_edit_file`] gives it.
pub type ParsedFile = FullItem;

/// Parses the text of a file of an edit. The block without an id has a synthetic id; see
/// [`parse_full_for_edit`].
///
/// The section of the relations is at the end of the file. The parser ignores a line of the
/// section that it cannot read, thus a paragraph that stands after the start of the section
/// would be lost without an error. Such a line gives an error.
pub fn parse_edit_file(text: &str) -> std::result::Result<FullItem, FileError> {
    text_in_relations_section(text)?;
    parse_full_for_edit(text)
}

/// The error for a line of the page that stands after the start of the section of the
/// relations. The parser reads no block after that start: the section has text lines only.
fn text_in_relations_section(text: &str) -> std::result::Result<(), FileError> {
    let Some(start) = text.lines().position(|line| line.trim() == RELATIONS_LINE) else {
        return Ok(());
    };
    for (index, line) in text.lines().enumerate().skip(start + 1) {
        let line = line.trim();
        if line.is_empty() || line.starts_with("- ") || line.starts_with('#') {
            continue;
        }
        return Err(FileError {
            line: Some(index + 1),
            reason: format!(
                "the text after the relations marker is not a block of the item: put the \
                 new blocks before the line {RELATIONS_LINE}"
            ),
        });
    }
    Ok(())
}

/// The line that starts the section of the relations in a file `nazarick-full`.
const RELATIONS_LINE: &str = "<!-- nz-relations -->";

/// Makes the plan of the change of `item` to the file `parsed` (FR-60).
///
/// Without a `base`, the file is compared with `item` as it is now.
/// Blocks: a block with the id of an old block is the same block; a different text gives
/// `replace_block`. A block without an id with the text of an old block without a match is
/// the same block. A block that moved gives `delete_block` and a new block. Each other block
/// is new: one `insert_blocks` for each run of new blocks. An old block that is not in the
/// file gives `delete_block`.
///
/// With a `base` (the item at the `version` of the file), each point is compared with the
/// base, and the change applies only when the current item still agrees with the base on
/// that point. The changes that came after the base stay: a block that another caller
/// added stays, and a block whose text another caller changed keeps its change (a note).
/// A new block of the file goes after the last old block before it that still exists.
///
/// The order of the operations is: the deletions, the replacements, the operations of the
/// frontmatter, the insertions. Thus the `after` of an insertion is an old block id that
/// still exists.
pub fn diff_item_file(parsed: FullItem, item: ItemFull, base: Option<&ItemFull>) -> EditPlan {
    let mut plan = EditPlan::default();
    let Some(base) = base else {
        let analysis = analyze(&parsed, &item);
        for (index, _) in &analysis.deleted {
            plan.ops.push(Operation::DeleteBlock {
                block_id: item.blocks[*index].id.clone(),
            });
        }
        for (index, markdown) in &analysis.replaced {
            plan.ops.push(Operation::ReplaceBlock {
                block_id: item.blocks[*index].id.clone(),
                markdown: markdown.clone(),
            });
        }
        analysis.notes(&mut plan);
        frontmatter(&parsed, &item, &mut plan);
        for (_, anchor, markdown) in &analysis.runs {
            plan.ops.push(Operation::InsertBlocks {
                after: anchor.map_or(InsertPoint::Start, |index| after_point(index, &item.blocks)),
                markdown: markdown.clone(),
            });
        }
        return plan;
    };
    let analysis = analyze(&parsed, base);
    let current = |id: &str| item.blocks.iter().find(|block| block.id.0 == id);
    // A block of the base that the file changed or removed: the operation only when the
    // current block still has the text of the base.
    let changed_meanwhile = |plan: &mut EditPlan, id: &str| {
        add_note(
            plan,
            &format!("block {id} changed in the meantime: the file does not change it"),
        );
    };
    for (index, _) in &analysis.deleted {
        let old = &base.blocks[*index];
        match current(old.id.0.as_str()) {
            Some(block) if block.markdown == old.markdown => {
                plan.ops.push(Operation::DeleteBlock {
                    block_id: old.id.clone(),
                })
            }
            Some(_) => changed_meanwhile(&mut plan, old.id.0.as_str()),
            None => {}
        }
    }
    for (index, markdown) in &analysis.replaced {
        let old = &base.blocks[*index];
        match current(old.id.0.as_str()) {
            Some(block) if block.markdown == old.markdown => {
                plan.ops.push(Operation::ReplaceBlock {
                    block_id: old.id.clone(),
                    markdown: markdown.clone(),
                })
            }
            Some(_) => changed_meanwhile(&mut plan, old.id.0.as_str()),
            None => {}
        }
    }
    analysis.notes(&mut plan);
    frontmatter_with_base(&parsed, &item, base, &mut plan);
    // A block that another caller added after the base stays: the file does not know it.
    for block in &item.blocks {
        if !base.blocks.iter().any(|old| old.id == block.id) {
            add_note(
                &mut plan,
                &format!("block {} was added in the meantime: it stays", block.id),
            );
        }
    }
    for (first, _, markdown) in &analysis.runs {
        plan.ops.push(Operation::InsertBlocks {
            after: insertion_point(*first, &analysis.same, base, &item),
            markdown: markdown.clone(),
        });
    }
    plan
}

/// The analysis of the file against an item `old`: the item as it is now, or the base.
struct Analysis<'a> {
    /// For each block of the file, the index of the old block that is the same block.
    same: Vec<Option<usize>>,
    /// The indexes of the old blocks that are not in the file.
    deleted: Vec<(usize, &'a str)>,
    /// The old blocks whose text changed: the index and the new Markdown.
    replaced: Vec<(usize, String)>,
    /// The runs of new blocks: the index of the first block of the run in the file, the
    /// index of the last matched old block before the run (the anchor), and the Markdown.
    runs: Vec<(usize, Option<usize>, String)>,
    /// `true` when a block kept its text but not its gap.
    gap_changed: bool,
    /// `true` when a block moved.
    moved: bool,
}

/// Analyzes the file `parsed` against the item `old`.
fn analyze<'a>(parsed: &'a FullItem, old: &'a ItemFull) -> Analysis<'a> {
    let new = &parsed.blocks;
    let old_blocks = &old.blocks;
    let by_id: HashMap<&str, usize> = old_blocks
        .iter()
        .enumerate()
        .map(|(index, block)| (block.id.0.as_str(), index))
        .collect();

    // The old block of each block of the file, when it is the same block.
    let mut same: Vec<Option<usize>> = Vec::with_capacity(new.len());
    for block in new {
        // A synthetic id is no id: the block can be the same block by its text only.
        let by_identifier = if is_synthetic(&block.id) {
            None
        } else {
            by_id.get(block.id.as_str()).copied()
        };
        same.push(by_identifier);
    }
    // A block without an id with the text of an old block without a match is the same block.
    for (index, block) in new.iter().enumerate() {
        if same[index].is_some() || !is_synthetic(&block.id) {
            continue;
        }
        same[index] = old_blocks
            .iter()
            .enumerate()
            .find(|(old_index, old_block)| {
                !same.contains(&Some(*old_index)) && same_text(old_block, block)
            })
            .map(|(old_index, _)| old_index);
    }
    // A block that moved leaves the longest increasing subsequence of the order of the old
    // blocks: it gives `delete_block` and a new block.
    let order: Vec<usize> = same.iter().flatten().copied().collect();
    let mut kept_in_order = longest_increasing(&order).into_iter();
    let mut moved = false;
    for matched in &mut same {
        if matched.is_some_and(|_| !kept_in_order.next().expect("one flag per matched block")) {
            *matched = None;
            moved = true;
        }
    }

    let deleted = old_blocks
        .iter()
        .enumerate()
        .filter(|(index, _)| !same.contains(&Some(*index)))
        .map(|(index, block)| (index, block.id.0.as_str()))
        .collect();
    let mut replaced = Vec::new();
    let mut gap_changed = false;
    for (block, matched) in new.iter().zip(&same) {
        let Some(index) = matched else {
            continue;
        };
        if !same_text(&old_blocks[*index], block) {
            replaced.push((*index, block.markdown.clone()));
        } else if old_blocks[*index].gap_before != block.gap_before {
            gap_changed = true;
        }
    }
    // The runs of new blocks. The anchor is the last matched old block before the run.
    let mut runs = Vec::new();
    let mut run: Vec<&FullBlock> = Vec::new();
    let mut first = 0;
    let mut after = None;
    for (position, (block, matched)) in new.iter().zip(&same).enumerate() {
        match matched {
            Some(index) => {
                if !run.is_empty() {
                    runs.push((first, after, markdown_of(run.iter().copied())));
                    run.clear();
                }
                after = Some(*index);
            }
            None => {
                if run.is_empty() {
                    first = position;
                }
                run.push(block);
            }
        }
    }
    if !run.is_empty() {
        runs.push((first, after, markdown_of(run.iter().copied())));
    }
    Analysis {
        same,
        deleted,
        replaced,
        runs,
        gap_changed,
        moved,
    }
}

impl Analysis<'_> {
    /// Adds the notes of the gaps and of the blocks that moved.
    fn notes(&self, plan: &mut EditPlan) {
        if self.gap_changed {
            add_note(plan, "gap changes do not apply");
        }
        if self.moved {
            add_note(plan, "a block that moved gets a new id");
        }
    }
}

/// The insertion point of the run of new blocks that starts at the file position `first`:
/// after the last old block before the run that the current item still has, else `start`.
/// The block is the last block of the current page: `end`.
fn insertion_point(
    first: usize,
    same: &[Option<usize>],
    base: &ItemFull,
    current: &ItemFull,
) -> InsertPoint {
    for index in (0..first).rev() {
        let Some(old) = same[index].map(|old| &base.blocks[old]) else {
            continue;
        };
        match current.blocks.iter().position(|block| block.id == old.id) {
            Some(position) if position + 1 == current.blocks.len() => return InsertPoint::End,
            Some(_) => return InsertPoint::After(old.id.clone()),
            None => {}
        }
    }
    InsertPoint::Start
}

/// The anchor of an insertion that stands after the old block `index`: `end` when the block
/// is the last old block, else the id of the block.
fn after_point(index: usize, old: &[BlockView]) -> InsertPoint {
    if index + 1 == old.len() {
        InsertPoint::End
    } else {
        InsertPoint::After(old[index].id.clone())
    }
}

/// Adds the note `text` when the plan does not have it.
fn add_note(plan: &mut EditPlan, text: &str) {
    if !plan.notes.iter().any(|note| note == text) {
        plan.notes.push(text.to_string());
    }
}

/// `true` when the two blocks have the same kind and the same markup.
fn same_text(old: &BlockView, block: &FullBlock) -> bool {
    old.kind == block.kind && old.markdown == block.markdown
}

/// `true` for a synthetic id of `parse_full_for_edit`: a negative number as a string.
fn is_synthetic(id: &str) -> bool {
    id.strip_prefix('-')
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit()))
}

/// The flags of the longest strictly increasing subsequence of `order`: `true` at each index
/// of the subsequence.
fn longest_increasing(order: &[usize]) -> Vec<bool> {
    let len = order.len();
    let mut length = vec![1usize; len];
    for i in 0..len {
        for j in 0..i {
            if order[j] < order[i] {
                length[i] = length[i].max(length[j] + 1);
            }
        }
    }
    let mut flags = vec![false; len];
    let mut want = length.iter().copied().max().unwrap_or(0);
    let mut last = usize::MAX;
    for i in (0..len).rev() {
        if length[i] == want && order[i] < last {
            flags[i] = true;
            want -= 1;
            last = order[i];
        }
    }
    flags
}

/// The Markdown of the blocks `blocks` of a file with their gaps.
fn markdown_of<'a>(blocks: impl IntoIterator<Item = &'a FullBlock>) -> String {
    struct Text<'a>(&'a FullBlock);
    impl BlockText for Text<'_> {
        fn gap_before(&self) -> nazarick_core::model::Gap {
            self.0.gap_before
        }
        fn markdown(&self) -> &str {
            &self.0.markdown
        }
    }
    let texts: Vec<Text> = blocks.into_iter().map(Text).collect();
    render_blocks(&texts)
}

/// The operations of the frontmatter with a base. The file is compared with the base; a
/// key gives its operation only when the current value is still the value of the base.
/// Else the change that came after the base stays, with a note.
fn frontmatter_with_base(
    parsed: &FullItem,
    current: &ItemFull,
    base: &ItemFull,
    plan: &mut EditPlan,
) {
    let changed_meanwhile = |plan: &mut EditPlan, key: &str| {
        add_note(
            plan,
            &format!("{key} changed in the meantime: the file does not change it"),
        )
    };
    let keys: [(&str, bool, bool); 5] = [
        (
            "title",
            parsed.title != base.title,
            current.title == base.title,
        ),
        ("slug", parsed.slug != base.slug, current.slug == base.slug),
        (
            "status",
            parsed.status != base.status,
            current.status == base.status,
        ),
        (
            "project",
            parsed.project != base.project,
            current.project == base.project,
        ),
        (
            "tags",
            sorted(&parsed.tags) != sorted(&base.tags),
            sorted(&current.tags) == sorted(&base.tags),
        ),
    ];
    for (key, file_changed, current_is_base) in keys {
        if !file_changed {
            continue;
        }
        if !current_is_base {
            changed_meanwhile(plan, key);
        }
    }
    if parsed.title != base.title && current.title == base.title {
        plan.ops.push(Operation::SetTitle {
            title: parsed.title.clone(),
        });
    }
    if parsed.slug != base.slug && current.slug == base.slug {
        plan.ops.push(Operation::SetSlug {
            slug: parsed.slug.clone(),
        });
    }
    if parsed.status != base.status && current.status == base.status {
        plan.ops.push(Operation::SetStatus {
            status: parsed.status.clone(),
        });
    }
    if parsed.project != base.project && current.project == base.project {
        plan.ops.push(Operation::SetProject {
            project: parsed.project.clone().unwrap_or_default(),
        });
    }
    if sorted(&parsed.tags) != sorted(&base.tags) && sorted(&current.tags) == sorted(&base.tags) {
        plan.ops.push(Operation::SetTags {
            tags: parsed.tags.clone(),
        });
    }
    // Each key of the fields has its own comparison.
    let mut fields = Map::new();
    for (name, value) in &parsed.fields {
        if base.fields.get(name) == Some(value) {
            continue;
        }
        if current.fields.get(name) == base.fields.get(name) {
            fields.insert(name.clone(), value.clone());
        } else {
            changed_meanwhile(plan, &format!("field {name}"));
        }
    }
    for name in base.fields.keys() {
        if parsed.fields.contains_key(name) {
            continue;
        }
        if current.fields.get(name) == base.fields.get(name) {
            fields.insert(name.clone(), Value::Null);
        } else {
            changed_meanwhile(plan, &format!("field {name}"));
        }
    }
    if !fields.is_empty() {
        plan.ops.push(Operation::SetFields { fields });
    }
    // The keys that the edit does not change.
    let notes: [(&str, bool); 8] = [
        ("id", parsed.id != base.id.0),
        ("kind", parsed.kind != base.kind),
        ("version", parsed.version != base.version),
        ("source", parsed.source != base.source),
        ("created_at", parsed.created_at != base.created_at),
        ("updated_at", parsed.updated_at != base.updated_at),
        ("format", parsed.format != "nazarick-full"),
        ("format_version", parsed.format_version != 1),
    ];
    for (key, changed) in notes {
        if changed {
            add_note(plan, &format!("{key} does not change in edit"));
        }
    }
}

/// The operations of the frontmatter, and the notes of the keys that the edit does not
/// change.
fn frontmatter(parsed: &FullItem, item: &ItemFull, plan: &mut EditPlan) {
    if parsed.title != item.title {
        plan.ops.push(Operation::SetTitle {
            title: parsed.title.clone(),
        });
    }
    if parsed.slug != item.slug {
        plan.ops.push(Operation::SetSlug {
            slug: parsed.slug.clone(),
        });
    }
    if parsed.status != item.status {
        plan.ops.push(Operation::SetStatus {
            status: parsed.status.clone(),
        });
    }
    // An empty `project` in the file gives an empty text: the operation removes the project.
    if parsed.project != item.project {
        plan.ops.push(Operation::SetProject {
            project: parsed.project.clone().unwrap_or_default(),
        });
    }
    if sorted(&parsed.tags) != sorted(&item.tags) {
        plan.ops.push(Operation::SetTags {
            tags: parsed.tags.clone(),
        });
    }
    let mut fields = Map::new();
    for (name, value) in &parsed.fields {
        if item.fields.get(name) != Some(value) {
            fields.insert(name.clone(), value.clone());
        }
    }
    for name in item.fields.keys() {
        if !parsed.fields.contains_key(name) {
            fields.insert(name.clone(), Value::Null);
        }
    }
    if !fields.is_empty() {
        plan.ops.push(Operation::SetFields { fields });
    }
    let template = full_item(item);
    let notes: [(&str, bool); 9] = [
        ("id", parsed.id != template.id),
        ("kind", parsed.kind != template.kind),
        ("version", parsed.version != template.version),
        ("source", parsed.source != template.source),
        ("created_at", parsed.created_at != template.created_at),
        ("updated_at", parsed.updated_at != template.updated_at),
        ("format", parsed.format != template.format),
        (
            "format_version",
            parsed.format_version != template.format_version,
        ),
        (
            "default_origin",
            parsed.default_origin != template.default_origin,
        ),
    ];
    for (key, changed) in notes {
        if changed {
            add_note(plan, &format!("{key} does not change in edit"));
        }
    }
    if !same_relations(parsed, &template) {
        add_note(plan, "relations does not change in edit");
    }
}

/// The names sorted: the order of the tags is not a change.
fn sorted(tags: &[String]) -> Vec<&str> {
    let mut names: Vec<&str> = tags.iter().map(String::as_str).collect();
    names.sort_unstable();
    names
}

/// `true` when the type, the target and the direction of each relation are the same.
fn same_relations(parsed: &FullItem, item: &FullItem) -> bool {
    let parsed_keys: Vec<_> = parsed.relations.iter().map(relation_key).collect();
    let item_keys: Vec<_> = item.relations.iter().map(relation_key).collect();
    parsed_keys == item_keys
}

/// What identifies a relation for the edit: its type, its target and its direction.
fn relation_key(relation: &FullRelation) -> (String, i64, FileDirection) {
    (relation.type_.clone(), relation.to, relation.direction)
}

/// The blocks of `item` as the blocks of a file. A time of a block is in the file only when
/// it differs from the time of the item.
fn full_blocks(item: &ItemFull) -> Vec<FullBlock> {
    item.blocks
        .iter()
        .map(|block| FullBlock {
            id: block.id.0.clone(),
            position: block.position,
            kind: block.kind,
            gap_before: block.gap_before,
            markdown: block.markdown.clone(),
            gate: block.gate.clone(),
            origin: block.origin.clone(),
            created_at: differs(&block.created_at, &item.created_at),
            updated_at: differs(&block.updated_at, &item.updated_at),
        })
        .collect()
}

/// The time `time` of a block when it differs from the time `of_item` of the item.
fn differs(time: &str, of_item: &str) -> Option<String> {
    (time != of_item).then(|| time.to_string())
}

/// An item that does not exist: the base of the template of `new`.
fn empty_item(kind: Kind) -> ItemFull {
    ItemFull {
        id: nazarick_core::model::ItemId(0),
        kind,
        slug: String::new(),
        title: String::new(),
        project: None,
        status: Status(String::new()),
        tags: Vec::new(),
        fields: Map::new(),
        source: None,
        version: 0,
        created_at: NO_TIME.to_string(),
        updated_at: NO_TIME.to_string(),
        deleted_at: None,
        token_count: 0,
        relations: Vec::new(),
        blocks: Vec::new(),
        history: None,
    }
}

/// The item `item` as the item of a file `nazarick-full`. A relation is a text line: the
/// file is alone, thus no path of another item is known.
fn full_item(item: &ItemFull) -> FullItem {
    let blocks = full_blocks(item);
    FullItem {
        format: "nazarick-full".to_string(),
        format_version: 1,
        id: item.id.0,
        kind: item.kind,
        slug: item.slug.clone(),
        title: item.title.clone(),
        status: item.status.clone(),
        project: item.project.clone(),
        tags: item.tags.clone(),
        version: item.version,
        source: item.source.clone(),
        fields: item.fields.clone(),
        created_at: item.created_at.clone(),
        updated_at: item.updated_at.clone(),
        default_origin: default_origin(&blocks),
        relations: item
            .relations
            .iter()
            .map(|relation| FullRelation {
                type_: relation.type_.as_str().to_string(),
                to: relation.other.id.0,
                direction: match relation.direction {
                    Direction::Out => FileDirection::Out,
                    Direction::In => FileDirection::In,
                },
                other: FullOther {
                    id: relation.other.id.0,
                    kind: relation.other.kind,
                    slug: relation.other.slug.clone(),
                    title: relation.other.title.clone(),
                    deleted: relation.other.deleted,
                },
                link: None,
            })
            .collect(),
        blocks,
    }
}
