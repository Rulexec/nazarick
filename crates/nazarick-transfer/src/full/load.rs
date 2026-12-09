//! The reader of an item of the store as a `FullItem`.

use nazarick_core::error::{Error, Result};
use nazarick_core::model::ItemId;
use nazarick_store::repo::{blocks, items, relations};
use nazarick_store::rusqlite::Connection;

use super::{Direction, FullBlock, FullItem, FullOther, FullRelation};

/// Reads the item `id` of the store as a `FullItem`: the item, its blocks in order, and
/// its relations in both directions.
///
/// A dangling relation (the item at the other end is not in the database) is left out.
pub fn load_item(conn: &Connection, id: ItemId) -> Result<FullItem> {
    let Some(item) = items::get(conn, id)? else {
        return Err(Error::not_found("item", id.0));
    };
    let blocks: Vec<FullBlock> = blocks::list(conn, id)?
        .into_iter()
        .map(|block| {
            let differs = |time: &str, of_item: &str| (time != of_item).then(|| time.to_string());
            Ok(FullBlock {
                id: block.id.0,
                position: block.position,
                kind: block.kind,
                gap_before: block.gap_before,
                markdown: block.markdown,
                gate: block.gate,
                origin: block.origin,
                created_at: differs(&block.created_at, &item.created_at),
                updated_at: differs(&block.updated_at, &item.updated_at),
            })
        })
        .collect::<Result<_>>()?;
    let mut full_relations = Vec::new();
    for row in relations::both(conn, id)? {
        if row.dangling {
            continue;
        }
        let other_id = if row.direction == relations::Direction::Out {
            row.to
        } else {
            row.from
        };
        let Some(other) = items::get(conn, other_id)? else {
            continue;
        };
        full_relations.push(FullRelation {
            type_: row.type_.0,
            to: other_id.0,
            direction: if row.direction == relations::Direction::Out {
                Direction::Out
            } else {
                Direction::In
            },
            other: FullOther {
                id: other.id.0,
                kind: other.kind,
                slug: other.slug,
                title: other.title,
                deleted: other.deleted_at.is_some(),
            },
            link: None,
        });
    }
    Ok(FullItem {
        format: "nazarick-full".to_string(),
        format_version: 1,
        id: item.id.0,
        kind: item.kind,
        slug: item.slug,
        title: item.title,
        status: item.status,
        project: item.project,
        tags: item.tags,
        version: item.version,
        source: item.source,
        fields: item.fields,
        created_at: item.created_at,
        updated_at: item.updated_at,
        default_origin: super::default_origin(&blocks),
        relations: full_relations,
        blocks,
    })
}

/// Reads each item of `ids`, in the order of the list.
pub fn load_items(conn: &Connection, ids: &[ItemId]) -> Result<Vec<FullItem>> {
    ids.iter().map(|id| load_item(conn, *id)).collect()
}
