//! The slugs of the items (the phase plan 3, "Writes").
//!
//! The slug of an item is unique in one scope, in each kind. A scope is a project, or the
//! set of the items that have no project. A deleted item keeps its slug: the slug is
//! taken until the item is purged. [`nazarick_core::slug::slugify`] makes the slug of a
//! text; this module has the rules that need the store.

use nazarick_core::error::{Error, ErrorCode, Result};
use nazarick_core::model::ItemId;
use nazarick_store::repo::items;
use nazarick_store::rusqlite::Connection;
use serde_json::json;

/// The text that names the scope `project` in the messages of the errors: the item of a
/// project, or the item that has no project.
fn item_of_scope(project: Option<&str>) -> String {
    match project {
        Some(project) => format!("an item of the project `{project}`"),
        None => "an item that has no project".to_string(),
    }
}

/// `true` when `ch` can be in a slug: an ASCII digit, or a letter (in any script) that is
/// not uppercase.
fn is_slug_char(ch: char) -> bool {
    ch.is_ascii_digit() || (ch.is_alphabetic() && !ch.is_uppercase())
}

/// Validates the slug `slug` after the trim. It must agree with `^[a-z0-9]+(-[a-z0-9]+)*$`,
/// where a letter of any script that is not uppercase takes the place of `a-z`: words of
/// letters and digits with one `-` between the words. The error is an `invalid_argument`
/// error for the field `slug`.
pub fn check_slug(slug: &str) -> Result<()> {
    let slug = slug.trim();
    let valid = !slug.is_empty()
        && !slug.starts_with('-')
        && !slug.ends_with('-')
        && !slug.contains("--")
        && slug.chars().all(|ch| ch == '-' || is_slug_char(ch));
    if !valid {
        return Err(Error::invalid(
            "slug",
            format!(
                "The slug must be lowercase words of letters and digits with one `-` \
                 between the words, for example `notes-2`. `{slug}` does not agree with the rule."
            ),
        ));
    }
    Ok(())
}

/// The slug `slug` when no item of the scope `project` has it, else the slug with the
/// suffix `-2`, `-3`, and so on. `None` for `project` is the scope of the items that have
/// no project. A deleted item keeps its slug.
pub fn free_slug(conn: &Connection, project: Option<&str>, slug: &str) -> Result<String> {
    if items::get_by_slug(conn, slug, project)?.is_none() {
        return Ok(slug.to_string());
    }
    let mut number = 2;
    loop {
        let candidate = format!("{slug}-{number}");
        if items::get_by_slug(conn, &candidate, project)?.is_none() {
            return Ok(candidate);
        }
        number += 1;
    }
}

/// The error for a slug that an item of the scope `project` has: `invalid_argument` with
/// the field `slug` and `details.suggestion`, a slug that is free in that scope.
/// `details.project` is the project of the other item, or `null` when it has none.
pub fn slug_taken(slug: &str, project: Option<&str>, suggestion: String) -> Error {
    Error::new(
        ErrorCode::InvalidArgument,
        format!(
            "The slug `{slug}` is the slug of {}. The slug `{suggestion}` is free.",
            item_of_scope(project)
        ),
        json!({ "field": "slug", "suggestion": suggestion, "project": project }),
    )
}

/// The error of `set_project` when another item has the slug `slug` in the scope
/// `project`: `invalid_argument` with the field `project`. `details.item` is the id of the
/// other item.
pub fn project_taken(slug: &str, project: Option<&str>, other: ItemId) -> Error {
    Error::new(
        ErrorCode::InvalidArgument,
        format!(
            "The slug `{slug}` is the slug of {}. Change the slug before you move the item \
             to that project.",
            item_of_scope(project)
        ),
        json!({ "field": "project", "item": other }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use nazarick_core::model::{Kind, Status};
    use serde_json::Map;

    #[test]
    fn a_valid_slug_agrees_with_the_rule() {
        for slug in [
            "a",
            "item",
            "notes",
            "notes-2",
            "a-b-c",
            "nazarick-v1",
            "задача-1",
            "日本語-タスク",
            "  trimmed  ",
        ] {
            check_slug(slug).unwrap_or_else(|error| panic!("{slug:?}: {error:?}"));
        }
    }

    #[test]
    fn an_invalid_slug_is_an_invalid_argument_error_for_the_field_slug() {
        for slug in [
            "",
            " ",
            "-a",
            "a-",
            "a--b",
            "A b",
            "Notes",
            "École",
            "a_b",
            "a.b",
            "a/b",
            "a b",
            "ΔΟΚΙΜΗ",
            "٣",
            "x-",
        ] {
            let error = check_slug(slug).expect_err(slug);
            assert_eq!(error.code, ErrorCode::InvalidArgument, "{slug:?}");
            assert_eq!(error.details, json!({ "field": "slug" }), "{slug:?}");
        }
    }

    /// A database with the last version of the schema.
    fn open() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        nazarick_store::migrate::apply(&mut conn, None).unwrap();
        conn
    }

    /// Inserts an item of the kind `kind` with the slug `slug` and the project `project`.
    fn insert(conn: &mut Connection, kind: Kind, slug: &str, project: Option<&str>) {
        let tx = conn.transaction().unwrap();
        items::insert(
            &tx,
            items::NewItem {
                kind,
                slug: slug.to_string(),
                title: slug.to_string(),
                project: project.map(str::to_string),
                status: Status("Active".to_string()),
                fields: Map::new(),
                source: None,
                now: "2026-11-26T10:00:00.000Z".to_string(),
            },
        )
        .unwrap();
        tx.commit().unwrap();
    }

    #[test]
    fn the_free_slug_is_the_slug_then_the_slug_with_a_suffix() {
        let mut conn = open();
        assert_eq!(free_slug(&conn, None, "notes").unwrap(), "notes");
        assert_eq!(
            free_slug(&conn, Some("nazarick"), "notes").unwrap(),
            "notes"
        );

        insert(&mut conn, Kind::Memory, "notes", None);
        assert_eq!(free_slug(&conn, None, "notes").unwrap(), "notes-2");
        // Another scope has its own slugs.
        assert_eq!(
            free_slug(&conn, Some("nazarick"), "notes").unwrap(),
            "notes"
        );

        insert(&mut conn, Kind::Memory, "notes-2", None);
        assert_eq!(free_slug(&conn, None, "notes").unwrap(), "notes-3");

        // A kind is not an argument: the scope decides alone, in each kind.
        insert(&mut conn, Kind::Task, "notes", Some("nazarick"));
        assert_eq!(
            free_slug(&conn, Some("nazarick"), "notes").unwrap(),
            "notes-2"
        );
    }

    #[test]
    fn a_deleted_item_keeps_its_slug() {
        let mut conn = open();
        let item = {
            let tx = conn.transaction().unwrap();
            let item = items::insert(
                &tx,
                items::NewItem {
                    kind: Kind::Memory,
                    slug: "notes".to_string(),
                    title: "Notes".to_string(),
                    project: None,
                    status: Status("Active".to_string()),
                    fields: Map::new(),
                    source: None,
                    now: "2026-11-26T10:00:00.000Z".to_string(),
                },
            )
            .unwrap();
            items::set_deleted_at(&tx, item.id, Some("2026-11-26T11:00:00.000Z".to_string()))
                .unwrap();
            tx.commit().unwrap();
            item
        };
        assert!(item.deleted_at.is_none());
        assert_eq!(free_slug(&conn, None, "notes").unwrap(), "notes-2");
    }

    #[test]
    fn the_error_of_a_taken_slug_has_the_field_the_suggestion_and_the_project() {
        let error = slug_taken("notes", None, "notes-2".to_string());
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert_eq!(
            error.details,
            json!({ "field": "slug", "suggestion": "notes-2", "project": null })
        );
        assert_eq!(
            error.message,
            "The slug `notes` is the slug of an item that has no project. The slug \
             `notes-2` is free."
        );

        let error = slug_taken("notes", Some("nazarick"), "notes-2".to_string());
        assert_eq!(error.details["project"], json!("nazarick"));
        assert_eq!(
            error.message,
            "The slug `notes` is the slug of an item of the project `nazarick`. The slug \
             `notes-2` is free."
        );
    }

    #[test]
    fn the_error_of_a_taken_project_has_the_field_and_the_other_item() {
        let error = project_taken("notes", Some("sample_app"), ItemId(7));
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert_eq!(error.details, json!({ "field": "project", "item": 7 }));
        assert_eq!(
            error.message,
            "The slug `notes` is the slug of an item of the project `sample_app`. Change the \
             slug before you move the item to that project."
        );
    }
}
