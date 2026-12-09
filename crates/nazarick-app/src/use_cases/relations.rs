//! The targets of a relation (FR-25).
//!
//! The target of a relation is an item id, the key of an item of the stub kind of the
//! relation type, or the slug of an item of the scope of the item that starts the relation
//! (its project, or the items that have no project), of a kind that the relation type
//! points to. When the relation type has a stub kind and no item agrees, [`resolve_target`]
//! gives the stub to make, and [`create_stub`] makes it.

use nazarick_core::error::{Error, ErrorCode, Result};
use nazarick_core::model::{Item, ItemId, Kind, RelationType, Status};
use nazarick_core::schema::Schema;
use nazarick_store::ops;
use nazarick_store::repo::items;
use nazarick_store::rusqlite::{Connection, Transaction};
use nazarick_store::store::{HistoryEntry, HistoryLog};
use serde_json::{Map, Value};

use super::slug::free_slug;
use super::state;
use nazarick_core::slug::slugify;

/// The source of a stub item.
pub const STUB_SOURCE: &str = "stub";

/// The status of a stub item.
pub const STUB_STATUS: &str = "Active";

/// The target of a relation: an item of the database, or the stub to make.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    /// The item of the database that the relation points to.
    Found(ItemId),
    /// No item agrees: the stub to make.
    Stub(StubSpec),
}

/// The stub to make for a target that no item has.
#[derive(Debug, Clone, PartialEq)]
pub struct StubSpec {
    /// The kind of the stub: the stub kind of the relation type.
    pub kind: Kind,
    /// The key field of the kind of the stub.
    pub field: String,
    /// The value of the key field: the target.
    pub value: Value,
    /// The title: the target.
    pub title: String,
    /// The slug: `slugify` of the target, free for the kind.
    pub slug: String,
}

/// The kind of the stub of the relation type `type_` (FR-25), or `None` when the relation
/// type makes no stub.
pub fn stub_kind(type_: &str) -> Option<Kind> {
    match type_ {
        "tracks-ticket" => Some(Kind::Ticket),
        "on-branch" | "from-branch" => Some(Kind::Branch),
        "has-pr" => Some(Kind::Pr),
        "has-requirement" => Some(Kind::Doc),
        _ => None,
    }
}

/// The key field of the kind `kind` of a stub, and the value of the target `to`. For a
/// pull request, the key is `number` when `to` is an integer, and `url` in the other cases.
fn key(kind: Kind, to: &str) -> Result<(&'static str, Value)> {
    let text = || Value::String(to.to_string());
    Ok(match (kind, to.parse::<i64>()) {
        (Kind::Ticket, _) => ("key", text()),
        (Kind::Branch, _) => ("name", text()),
        (Kind::Pr, Ok(number)) => ("number", Value::from(number)),
        (Kind::Pr, Err(_)) => ("url", text()),
        (Kind::Doc, _) => ("url", text()),
        _ => {
            return Err(Error::internal(format!(
                "A {} has no key field for a stub.",
                kind.as_str()
            )));
        }
    })
}

/// The items of the kind `kind` that have the value `to` in the key field of their fields
/// (step 2 of the resolution). For a pull request, the key is `number` when `to` is an
/// integer, and `url` in the other cases.
fn items_with_key(conn: &Connection, kind: Kind, to: &str) -> Result<Vec<Item>> {
    match (kind, to.parse::<i64>()) {
        (Kind::Ticket, _) => items::find_by_field(conn, kind, "key", to),
        (Kind::Branch, _) => items::find_by_field(conn, kind, "name", to),
        (Kind::Pr, Ok(number)) => items::find_by_field(conn, kind, "number", number),
        (Kind::Pr, Err(_)) => items::find_by_field(conn, kind, "url", to),
        (Kind::Doc, _) => items::find_by_field(conn, kind, "url", to),
        _ => Ok(Vec::new()),
    }
}

/// The error for a relation type that the schema does not have.
fn unknown_type(name: &str) -> Error {
    Error::invalid("type", format!("{name} is not a relation type."))
}

/// The error for a target that no item has, when the relation type makes no stub.
fn no_target(to: &str) -> Error {
    Error::invalid(
        "to",
        format!("No item has the id, the key or the slug `{to}`."),
    )
}

/// The error for a from item of a kind that the relation type does not start from.
fn not_a_from_kind(name: &str, kind: Kind, kinds: &[Kind]) -> Error {
    let kinds: Vec<&str> = kinds.iter().map(|kind| kind.as_str()).collect();
    Error::invalid(
        "from",
        format!(
            "A relation of the type {name} does not start from a {}; it starts from {}",
            kind.as_str(),
            kinds.join(", ")
        ),
    )
}

/// The stub to make for the target `to`, of the kind `kind`. The fields of the stub must
/// agree with the schema, and its slug must be free.
fn stub_spec(conn: &Connection, schema: &Schema, kind: Kind, to: &str) -> Result<StubSpec> {
    let (field, value) = key(kind, to)?;
    let mut fields = Map::new();
    fields.insert(field.to_string(), value.clone());
    schema.validate_fields(kind, &fields).map_err(|error| {
        Error::new(
            ErrorCode::InvalidArgument,
            format!("A stub for `{to}` is not possible: {}", error.message),
            serde_json::json!({ "field": "to" }),
        )
    })?;
    // A stub has no project: its slug must be free in the scope of the items that have no
    // project.
    let slug = free_slug(conn, None, &slugify(to))?;
    Ok(StubSpec {
        kind,
        field: field.to_string(),
        value,
        title: to.to_string(),
        slug,
    })
}

/// Ends the resolution with the item `target`: the relation must point to its kind, and an
/// item cannot have a relation to itself.
fn found(
    schema: &Schema,
    from: ItemId,
    from_kind: Kind,
    name: &str,
    target: Item,
) -> Result<Target> {
    if target.id == from {
        return Err(Error::invalid(
            "to",
            "A relation of an item to itself is not permitted.",
        ));
    }
    schema.check_relation(name, from_kind, target.kind)?;
    Ok(Target::Found(target.id))
}

/// Finds the target of a relation of the type `type_` that starts from the item `from`
/// (FR-25). The function reads the database and changes nothing.
///
/// The target `to` is, in this order:
///
/// 1. An integer: the item with that id.
/// 2. When the relation type has a stub kind: an item of that kind with the key field equal
///    to `to`.
/// 3. An item of the scope of the item `from` (its project, or the items that have no
///    project) with the slug `to`, when the relation type points to its kind.
/// 4. When `allow_stub` is `true` and the relation type has a stub kind: the stub to make.
///
/// In each other case the result is an `invalid_argument` error for the field `to`. An
/// unknown relation type is an error for the field `type`.
pub fn resolve_target(
    conn: &Connection,
    schema: &Schema,
    from: ItemId,
    type_: &RelationType,
    to: &str,
    allow_stub: bool,
) -> Result<Target> {
    let name = type_.as_str();
    let definition = schema.relation(name).ok_or_else(|| unknown_type(name))?;
    let to = to.trim();
    if to.is_empty() {
        return Err(Error::invalid(
            "to",
            "The target of a relation is empty: it must be an item id, a key or a slug.",
        ));
    }
    let from_item = items::get(conn, from)?.ok_or_else(|| Error::not_found("item", from))?;
    let from_kind = from_item.kind;
    if !definition.from.contains(&from_kind) {
        return Err(not_a_from_kind(name, from_kind, &definition.from));
    }

    // 1. An integer is the id of the item.
    if let Ok(id) = to.parse::<i64>()
        && let Some(item) = items::get(conn, ItemId(id))?
    {
        return found(schema, from, from_kind, name, item);
    }
    let stub_kind = stub_kind(name);
    // 2. The key of an item of the stub kind.
    if let Some(kind) = stub_kind
        && let Some(item) = items_with_key(conn, kind, to)?.into_iter().next()
    {
        return found(schema, from, from_kind, name, item);
    }
    // 3. The slug of an item of the scope of the item, of a kind that the relation type
    //    points to. The slug is unique in one scope, thus the scope gives one item at most.
    if let Some(item) = items::get_by_slug(conn, to, from_item.project.as_deref())?
        && definition.to.contains(&item.kind)
    {
        return found(schema, from, from_kind, name, item);
    }
    // 4. A stub.
    if allow_stub && let Some(kind) = stub_kind {
        schema.check_relation(name, from_kind, kind)?;
        return Ok(Target::Stub(stub_spec(conn, schema, kind, to)?));
    }
    // 5. No target.
    Err(no_target(to))
}

/// Makes the stub `spec` (FR-25): one item with `source` `stub`, the status `Active`, an
/// empty page and the key field of the spec, with version 1. The history gets one entry
/// `item_create` (`before` = `null`, `after` = the item).
pub fn create_stub(
    tx: &Transaction<'_>,
    log: &mut HistoryLog<'_>,
    spec: &StubSpec,
    now: &str,
) -> Result<ItemId> {
    let mut fields = Map::new();
    fields.insert(spec.field.clone(), spec.value.clone());
    let stub = items::insert(
        tx,
        items::NewItem {
            kind: spec.kind,
            slug: spec.slug.clone(),
            title: spec.title.clone(),
            project: None,
            status: Status(STUB_STATUS.to_string()),
            fields,
            source: Some(STUB_SOURCE.to_string()),
            now: now.to_string(),
        },
    )?;
    log.record(HistoryEntry {
        item_id: Some(stub.id),
        block_id: None,
        operation: ops::ITEM_CREATE,
        before: None,
        after: Some(state::entity(state::ITEM, state::item_state(tx, stub.id)?)),
        ref_seq: None,
    })?;
    Ok(stub.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stub_kind_follows_the_relation_type() {
        for (type_, kind) in [
            ("tracks-ticket", Kind::Ticket),
            ("on-branch", Kind::Branch),
            ("from-branch", Kind::Branch),
            ("has-pr", Kind::Pr),
            ("has-requirement", Kind::Doc),
        ] {
            assert_eq!(stub_kind(type_), Some(kind), "{type_}");
        }
        for type_ in ["has-plan", "see-also", "", "tracks_ticket"] {
            assert_eq!(stub_kind(type_), None, "{type_}");
        }
    }

    #[test]
    fn the_key_of_a_pull_request_is_its_number_or_its_url() {
        assert_eq!(key(Kind::Pr, "42").unwrap(), ("number", Value::from(42)));
        assert_eq!(
            key(Kind::Pr, "https://x.test/pull/42").unwrap(),
            ("url", Value::String("https://x.test/pull/42".to_string()))
        );
        assert_eq!(
            key(Kind::Ticket, "NAZ-42").unwrap(),
            ("key", Value::String("NAZ-42".to_string()))
        );
        assert_eq!(key(Kind::Branch, "x").unwrap().0, "name");
        assert_eq!(key(Kind::Doc, "x").unwrap().0, "url");
        assert!(key(Kind::Task, "x").is_err());
    }
}
