//! The types of the file format `nazarick-full`, version 1 (FR-50).
//!
//! A file has a frontmatter and a body. [`FullItem`] has each key of the frontmatter, and
//! the blocks of the body with their ids, gates, origins and times. [`render_full`] writes
//! the file of an item in one of the two flavors.

mod load;
mod parse;
mod render;

use nazarick_core::model::{BlockKind, Gap, Kind, Origin, Status};
use serde::{Deserialize, Serialize};
use serde_json::Map;

use crate::frontmatter::Frontmatter;

pub use load::{load_item, load_items};
pub use parse::{FileError, parse_full, parse_full_for_edit};
pub use render::render_full;

/// The flavor of a file `nazarick-full`: the flavor of the profile of the export.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Flavor {
    /// The ids are inline, and the relations are wikilinks.
    Obsidian,
    /// Standard Markdown: each id is in a comment line, and the relations are links.
    Plain,
}

/// The direction of a relation, from the point of view of the item of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// The item starts the relation.
    Out,
    /// The relation points to the item.
    In,
}

/// An item as one file of the format `nazarick-full`: the keys of the frontmatter, in the
/// order of FR-50, and the blocks of the body.
///
/// `relations` has the outgoing relations and the incoming relations. The frontmatter of the
/// file lists the outgoing relations only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FullItem {
    /// The name of the format: `nazarick-full`.
    pub format: String,
    /// The version of the format: `1`.
    pub format_version: i64,
    /// The id of the item.
    pub id: i64,
    /// The kind of the item.
    pub kind: Kind,
    /// The slug of the item.
    pub slug: String,
    /// The title of the item.
    pub title: String,
    /// The status of the item.
    pub status: Status,
    /// The name of the project, or `None`.
    pub project: Option<String>,
    /// The tags of the item.
    pub tags: Vec<String>,
    /// The version of the item.
    pub version: i64,
    /// The name of the import source, `stub`, or `None`.
    pub source: Option<String>,
    /// The values of the fields of the item.
    pub fields: Map<String, serde_json::Value>,
    /// The time of the creation of the item, in RFC 3339 in UTC.
    pub created_at: String,
    /// The time of the last change of the item, in RFC 3339 in UTC.
    pub updated_at: String,
    /// The default origin of the blocks: the most frequent, or `human` for an empty page.
    pub default_origin: Origin,
    /// The relations of the item: the outgoing relations and the incoming relations.
    pub relations: Vec<FullRelation>,
    /// The blocks of the body, in the order of the page.
    pub blocks: Vec<FullBlock>,
}

impl FullItem {
    /// The frontmatter of the file of this item, with the keys in the order of FR-50.
    pub fn frontmatter(&self) -> Frontmatter {
        let mut frontmatter = Frontmatter::new();
        let mut insert = |key: &str, value: serde_json::Value| frontmatter.insert(key, value);
        insert("format", serde_json::json!(self.format));
        insert("format_version", serde_json::json!(self.format_version));
        insert("id", serde_json::json!(self.id));
        insert("kind", serde_json::json!(self.kind));
        insert("slug", serde_json::json!(self.slug));
        insert("title", serde_json::json!(self.title));
        insert("status", serde_json::json!(self.status));
        insert("project", serde_json::json!(self.project));
        insert("tags", serde_json::json!(self.tags));
        insert("version", serde_json::json!(self.version));
        insert("source", serde_json::json!(self.source));
        insert("fields", serde_json::Value::Object(self.fields.clone()));
        insert("created_at", serde_json::json!(self.created_at));
        insert("updated_at", serde_json::json!(self.updated_at));
        insert(
            "default_origin",
            match &self.default_origin {
                Origin::Human => serde_json::json!("human"),
                origin => serde_json::json!(origin),
            },
        );
        let relations: Vec<serde_json::Value> = self
            .relations
            .iter()
            .filter(|relation| relation.direction == Direction::Out && relation.link.is_none())
            .map(|relation| {
                let mut map = Map::new();
                map.insert("type".to_string(), serde_json::json!(relation.type_));
                map.insert("to".to_string(), serde_json::json!(relation.to));
                serde_json::Value::Object(map)
            })
            .collect();
        insert("relations", serde_json::Value::Array(relations));
        frontmatter
    }
}

/// A block of the body of a file `nazarick-full`.
///
/// `position` is the position of the block on the page, from 0. `created_at` and `updated_at`
/// are the times of the block when they differ from the times of the item, or `None`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FullBlock {
    /// The id of the block: 8 characters, `^[a-z][a-z0-9]{7}$`.
    pub id: String,
    /// The position of the block on the page, from 0.
    pub position: i64,
    /// The kind of the block.
    pub kind: BlockKind,
    /// The empty space before the block.
    pub gap_before: Gap,
    /// The markup of the block, with its indentation.
    pub markdown: String,
    /// The label of the gate of the block, or `None`.
    pub gate: Option<String>,
    /// Who wrote the block.
    pub origin: Origin,
    /// The time of the creation of the block when it differs from the time of the item.
    pub created_at: Option<String>,
    /// The time of the last change of the block when it differs from the time of the item.
    pub updated_at: Option<String>,
}

/// A relation of the item of the file, with the item at the other end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FullRelation {
    /// The type of the relation. The JSON name is `type`.
    #[serde(rename = "type")]
    pub type_: String,
    /// The id of the item at the other end of the relation.
    pub to: i64,
    /// The direction of the relation, from the point of view of the item of the file.
    pub direction: Direction,
    /// The item at the other end of the relation.
    pub other: FullOther,
    /// The target of the link of the file for this relation: `Some` when the file gives a
    /// link (`[[<name>|<title>]]` or `[<title>](<path>)`) and not an id. Then `to` is 0,
    /// and the import resolves the link with the manifest of the export.
    #[serde(default)]
    pub link: Option<String>,
}

/// The item at the other end of a relation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FullOther {
    /// The id of the item.
    pub id: i64,
    /// The kind of the item.
    pub kind: Kind,
    /// The slug of the item.
    pub slug: String,
    /// The title of the item.
    pub title: String,
    /// `true` when the item is deleted.
    pub deleted: bool,
}

/// The default origin of the blocks of `item`: the most frequent; among equals, the first in
/// the order of the page; `human` for an empty page.
pub fn default_origin(blocks: &[FullBlock]) -> Origin {
    let mut counts: Vec<(&Origin, usize)> = Vec::new();
    for block in blocks {
        match counts
            .iter_mut()
            .find(|(origin, _)| *origin == &block.origin)
        {
            Some((_, count)) => *count += 1,
            None => counts.push((&block.origin, 1)),
        }
    }
    counts
        .into_iter()
        .enumerate()
        // `max_by_key` keeps the last of two equal keys, thus the rank of the position is
        // reversed to keep the first in the order of the page.
        .max_by_key(|(index, (_, count))| (*count, usize::MAX - index))
        .map_or(Origin::Human, |(_, (origin, _))| origin.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flavor_has_the_two_names() {
        assert_eq!(serde_json::to_value(Flavor::Obsidian).unwrap(), "obsidian");
        assert_eq!(serde_json::to_value(Flavor::Plain).unwrap(), "plain");
        let back: Flavor = serde_json::from_value("plain".into()).unwrap();
        assert_eq!(back, Flavor::Plain);
        assert!(serde_json::from_value::<Flavor>("markdown".into()).is_err());
    }

    #[test]
    fn an_empty_page_has_the_human_origin() {
        assert_eq!(default_origin(&[]), Origin::Human);
    }
}
