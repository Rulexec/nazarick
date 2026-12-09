//! The use case `describe` (FR-57): what this Nazarick knows (the kinds, the relation types
//! and the projects) and what it does (the tools and the commands of the CLI).

use nazarick_core::error::{ErrorCode, Result};
use nazarick_core::model::{FieldType, Kind, Status};
use nazarick_core::schema::{
    FieldDef, Schema, builtin_fields, builtin_statuses, builtin_terminal_statuses,
};

use super::UseCases;
use crate::dto::{
    DescribeCli, DescribeDefaults, DescribeField, DescribeKind, DescribeOutput, DescribeProject,
    DescribeRelationType,
};

/// The names of the 17 tools of MCP, in the order of FR-55. `load_skill` is after the tools
/// of FR-55.
pub const TOOLS: [&str; 17] = [
    "identity",
    "whoami",
    "describe",
    "search",
    "ask",
    "list_items",
    "get_item",
    "graph",
    "load_skill",
    "create_item",
    "update_item",
    "delete_item",
    "undelete_item",
    "gates",
    "release_gate",
    "discard_gate",
    "rename_gate",
];

/// The tools of MCP that accept a call with no token: the tools of a read. `identity` needs
/// no token either. Each other tool needs the token of an identity. The names are in
/// [`TOOLS`], in the same order.
pub const READ_TOOLS: [&str; 7] = [
    "describe",
    "search",
    "ask",
    "list_items",
    "get_item",
    "graph",
    "load_skill",
];

/// The 6 error codes of Nazarick: their JSON names are the codes of the answers of the API.
pub const ERROR_CODES: [ErrorCode; 6] = [
    ErrorCode::Unauthorized,
    ErrorCode::InvalidArgument,
    ErrorCode::NotFound,
    ErrorCode::Conflict,
    ErrorCode::Internal,
    ErrorCode::Unavailable,
];

/// The groups of the commands of the CLI (`nazarick-ctl`) and their commands, in the order of
/// FR-59. A command that has a word after it (for example `identity issue`) is one command.
/// The bridge `nazarick mcp` is a command of the other binary, thus it is not in the list.
pub const CLI: [(&str, &[&str]); 8] = [
    ("Run", &["serve", "reload", "restart", "status"]),
    ("Files", &["import", "export"]),
    ("Read", &["search", "ask", "list", "show", "graph"]),
    ("Write", &["new", "edit"]),
    ("Gates", &["gates", "release", "discard", "rename-gate"]),
    (
        "Identity",
        &["identity issue", "identity release", "identity whoami"],
    ),
    (
        "Recovery",
        &[
            "history",
            "restore",
            "undo",
            "snapshot",
            "snapshots",
            "purge",
        ],
    ),
    ("Help", &["describe", "skill"]),
];

impl UseCases {
    /// Describes this Nazarick (FR-57): its version, the kinds with the statuses and the
    /// fields of each kind, the relation types, the projects with their trunks, the default
    /// trunks, the tools of MCP and the commands of the CLI.
    pub fn describe(&self) -> Result<DescribeOutput> {
        let current = self.current();
        let schema = &current.schema;
        let config = &current.config;
        let kinds = Kind::ALL
            .iter()
            .map(|kind| describe_kind(schema, *kind))
            .collect();
        let relation_types = schema
            .relation_types()
            .iter()
            .map(|relation_type| DescribeRelationType {
                name: relation_type.name.clone(),
                from: relation_type.from.clone(),
                to: relation_type.to.clone(),
            })
            .collect();
        let projects = config
            .projects
            .iter()
            .map(|(name, project)| DescribeProject {
                name: name.clone(),
                trunk: project.trunk.clone(),
                workspaces: project.workspaces.clone(),
                anonymous_reads: project.anonymous_reads,
            })
            .collect();
        Ok(DescribeOutput {
            version: env!("CARGO_PKG_VERSION").to_string(),
            kinds,
            relation_types,
            projects,
            defaults: DescribeDefaults {
                trunks: config.defaults.trunks.clone(),
            },
            tools: TOOLS.iter().map(|tool| tool.to_string()).collect(),
            cli: CLI
                .iter()
                .map(|(group, commands)| DescribeCli {
                    group: group.to_string(),
                    commands: commands.iter().map(|command| command.to_string()).collect(),
                })
                .collect(),
        })
    }
}

/// The description of the kind `kind`. The statuses and the fields come from the schema. A
/// kind that the schema does not have keeps the built-in statuses and the built-in fields.
pub(crate) fn describe_kind(schema: &Schema, kind: Kind) -> DescribeKind {
    let built_in_statuses = builtin_statuses(kind);
    let built_in_terminal = builtin_terminal_statuses(kind);
    let built_in_fields = builtin_fields(kind);
    let (statuses, terminal, fields): (&[Status], &[Status], &[FieldDef]) =
        match schema.kind_schema(kind) {
            Some(known) => (&known.statuses, &known.terminal, &known.fields),
            None => (&built_in_statuses, &built_in_terminal, &built_in_fields),
        };
    DescribeKind {
        name: kind,
        statuses: statuses.to_vec(),
        terminal: terminal.to_vec(),
        fields: fields.iter().map(describe_field).collect(),
    }
}

/// The description of the field `field`. `type` is the JSON name of the type of the field,
/// and `values` is the list of the values of an enumeration.
fn describe_field(field: &FieldDef) -> DescribeField {
    let values = match &field.type_ {
        FieldType::Enum { values } => Some(values.clone()),
        _ => None,
    };
    DescribeField {
        name: field.name.clone(),
        type_: field.type_.as_str().to_string(),
        required: field.required,
        values,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tools_are_the_17_names_in_order() {
        assert_eq!(TOOLS.len(), 17);
        assert_eq!(TOOLS[0], "identity");
        assert_eq!(TOOLS[8], "load_skill");
        assert_eq!(TOOLS[16], "rename_gate");
        for name in TOOLS {
            assert_eq!(
                TOOLS.iter().filter(|other| **other == name).count(),
                1,
                "each tool is one time: {name}"
            );
        }
    }

    #[test]
    fn the_7_tools_of_a_read_are_tools_in_the_order_of_the_tools() {
        assert_eq!(READ_TOOLS.len(), 7);
        for name in READ_TOOLS {
            assert!(TOOLS.contains(&name), "{name} is a tool");
        }
        let positions: Vec<usize> = READ_TOOLS
            .iter()
            .map(|name| TOOLS.iter().position(|tool| tool == name).expect("a tool"))
            .collect();
        assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
        for tool in ["whoami", "create_item", "update_item", "gates"] {
            assert!(!READ_TOOLS.contains(&tool), "{tool} needs a token");
        }
    }

    #[test]
    fn the_error_codes_are_the_6_names() {
        assert_eq!(ERROR_CODES.len(), 6);
        let names: Vec<&str> = ERROR_CODES.iter().map(ErrorCode::as_str).collect();
        assert_eq!(
            names,
            [
                "unauthorized",
                "invalid_argument",
                "not_found",
                "conflict",
                "internal",
                "unavailable"
            ]
        );
    }

    #[test]
    fn the_cli_has_the_8_groups_of_fr_59_in_order() {
        let groups: Vec<&str> = CLI.iter().map(|(group, _)| *group).collect();
        assert_eq!(
            groups,
            [
                "Run", "Files", "Read", "Write", "Gates", "Identity", "Recovery", "Help"
            ]
        );
        assert_eq!(CLI[0].1, ["serve", "reload", "restart", "status"]);
        assert_eq!(
            CLI[5].1,
            ["identity issue", "identity release", "identity whoami"]
        );
        assert_eq!(CLI[6].0, "Recovery");
        assert_eq!(CLI[7].0, "Help");
        assert_eq!(CLI[7].1, ["describe", "skill"]);
    }
}
