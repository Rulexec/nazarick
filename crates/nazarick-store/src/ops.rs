//! The names of the operations of the history.
//!
//! Each constant is the name of one operation in the column `history.operation`. `HistoryEntry`
//! takes one of them as `operation`.

/// The creation of an item.
pub const ITEM_CREATE: &str = "item_create";

/// The deletion of an item (`deleted_at` gets a time).
pub const ITEM_DELETE: &str = "item_delete";

/// The return of a deleted item (`deleted_at` becomes `null`).
pub const ITEM_UNDELETE: &str = "item_undelete";

/// The change of an item as a whole.
pub const ITEM_REPLACE: &str = "item_replace";

/// The change of the title.
pub const SET_TITLE: &str = "set_title";

/// The change of the slug.
pub const SET_SLUG: &str = "set_slug";

/// The change of the project.
pub const SET_PROJECT: &str = "set_project";

/// The change of the status.
pub const SET_STATUS: &str = "set_status";

/// The change of the tags.
pub const SET_TAGS: &str = "set_tags";

/// The change of the fields.
pub const SET_FIELDS: &str = "set_fields";

/// The insertion of a block.
pub const BLOCK_INSERT: &str = "block_insert";

/// The replacement of a block.
pub const BLOCK_REPLACE: &str = "block_replace";

/// The deletion of a block.
pub const BLOCK_DELETE: &str = "block_delete";

/// The change of the gate of a block.
pub const BLOCK_SET_GATE: &str = "block_set_gate";

/// The addition of a relation.
pub const RELATION_ADD: &str = "relation_add";

/// The removal of a relation.
pub const RELATION_REMOVE: &str = "relation_remove";

/// The release of a gate.
pub const GATE_RELEASE: &str = "gate_release";

/// The discard of a gate.
pub const GATE_DISCARD: &str = "gate_discard";

/// The change of the label of a gate.
pub const GATE_RENAME: &str = "gate_rename";

/// A restore from a snapshot of the state.
pub const RESTORE: &str = "restore";

/// The reversal of an entry of the history.
pub const UNDO: &str = "undo";

/// The names of the 21 operations: the 20 of the plan of phase 2, and `set_project`.
pub const ALL: [&str; 21] = [
    ITEM_CREATE,
    ITEM_DELETE,
    ITEM_UNDELETE,
    ITEM_REPLACE,
    SET_TITLE,
    SET_SLUG,
    SET_PROJECT,
    SET_STATUS,
    SET_TAGS,
    SET_FIELDS,
    BLOCK_INSERT,
    BLOCK_REPLACE,
    BLOCK_DELETE,
    BLOCK_SET_GATE,
    RELATION_ADD,
    RELATION_REMOVE,
    GATE_RELEASE,
    GATE_DISCARD,
    GATE_RENAME,
    RESTORE,
    UNDO,
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn the_21_names_are_the_names_of_the_plan_and_each_one_is_unique() {
        let expected = [
            "item_create",
            "item_delete",
            "item_undelete",
            "item_replace",
            "set_title",
            "set_slug",
            "set_project",
            "set_status",
            "set_tags",
            "set_fields",
            "block_insert",
            "block_replace",
            "block_delete",
            "block_set_gate",
            "relation_add",
            "relation_remove",
            "gate_release",
            "gate_discard",
            "gate_rename",
            "restore",
            "undo",
        ];
        assert_eq!(ALL, expected);
        let unique: HashSet<&str> = ALL.iter().copied().collect();
        assert_eq!(unique.len(), 21);
    }
}
