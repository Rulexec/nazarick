//! The builder of [`ItemFull`]: an item with its page, its relations and, when the caller
//! asks for it, its history.

use nazarick_core::error::{Error, Result};
use nazarick_core::model::{Item, ItemId, Kind, Status};
use nazarick_store::repo::relations::Direction as RowDirection;
use nazarick_store::repo::{blocks, history, items, relations, tags};
use nazarick_store::rusqlite::Connection;
use serde_json::Value;

use crate::block_view::{block_views, gate_states};
use crate::caller::Caller;
use crate::dto::{Direction, HistoryView, ItemFull, ItemRow, RelationView};

/// The row of the item `item` for a list of items. `priority` is the field `priority` of a
/// task when it is a string; `deleted` is `true` when the item has a `deleted_at`;
/// `token_count` is the count of the tokens of its page.
pub fn item_row(item: &Item) -> ItemRow {
    ItemRow {
        id: item.id,
        kind: item.kind,
        slug: item.slug.clone(),
        title: item.title.clone(),
        status: item.status.clone(),
        project: item.project.clone(),
        priority: priority(item),
        updated_at: item.updated_at.clone(),
        token_count: item.token_count,
        deleted: item.deleted_at.is_some(),
    }
}

/// The field `priority` of a task when its value is a string.
fn priority(item: &Item) -> Option<String> {
    if item.kind != Kind::Task {
        return None;
    }
    item.fields
        .get("priority")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The row of an item that the database does not have (a dangling relation). It has its id
/// only. The type `Kind` has no empty value, thus the kind is `task`. The item has no page,
/// thus its count of tokens is 0.
fn missing_row(id: ItemId) -> ItemRow {
    ItemRow {
        id,
        kind: Kind::Task,
        slug: String::new(),
        title: String::new(),
        status: Status(String::new()),
        project: None,
        priority: None,
        updated_at: String::new(),
        token_count: 0,
        deleted: true,
    }
}

/// The relations of the item `id`, on its two sides. The `other` item of a view is the `to`
/// item for a relation that starts from the item, and the `from` item for a relation that
/// points to it. For a dangling relation, `other` has its id only.
fn relation_views(conn: &Connection, id: ItemId) -> Result<Vec<RelationView>> {
    relations::both(conn, id)?
        .into_iter()
        .map(|row| {
            let other_id = if row.direction == RowDirection::Out {
                row.to
            } else {
                row.from
            };
            let other = items::get(conn, other_id)?;
            Ok(RelationView {
                type_: row.type_,
                direction: Direction::from(row.direction),
                other: other
                    .as_ref()
                    .map(item_row)
                    .unwrap_or_else(|| missing_row(other_id)),
                dangling: row.dangling,
            })
        })
        .collect()
}

/// The item `id` with its page, its relations and its history. The flags of the blocks
/// (`phantom`, `phantom_for_you`) are for the `reader`. `history` is `Some` (the newest
/// entry first) only when `with_history` is `true`. An unknown item gives `not_found`.
pub fn item_full(
    conn: &Connection,
    id: ItemId,
    reader: &Caller,
    with_history: bool,
) -> Result<ItemFull> {
    let item = items::get(conn, id)?.ok_or_else(|| Error::not_found("item", id))?;
    let tags = tags::of_item(conn, id)?;
    let page = blocks::list(conn, id)?;
    let gate_states = gate_states(conn)?;
    let relations_of_item = relation_views(conn, id)?;
    let history = if with_history {
        Some(
            history::for_item(conn, id)?
                .into_iter()
                .map(HistoryView::from_row)
                .collect(),
        )
    } else {
        None
    };
    Ok(ItemFull {
        id: item.id,
        kind: item.kind,
        slug: item.slug,
        title: item.title,
        project: item.project,
        status: item.status,
        tags,
        fields: item.fields,
        source: item.source,
        version: item.version,
        created_at: item.created_at,
        updated_at: item.updated_at,
        deleted_at: item.deleted_at,
        token_count: item.token_count,
        relations: relations_of_item,
        blocks: block_views(&page, &gate_states, reader),
        history,
    })
}
