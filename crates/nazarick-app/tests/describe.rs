//! The integration tests of `describe` (FR-57).

mod common;

use common::{config, open};
use nazarick_app::dto::{DescribeCli, DescribeProject};
use nazarick_app::use_cases::describe::{CLI, TOOLS};
use nazarick_core::config::Config;
use nazarick_core::model::{FieldType, Kind, Status};
use nazarick_core::schema::{
    builtin_fields, builtin_relation_types, builtin_statuses, builtin_terminal_statuses,
};
use serde_json::json;

/// The names of the statuses `statuses`.
fn names(statuses: &[Status]) -> Vec<&str> {
    statuses.iter().map(Status::as_str).collect()
}

#[test]
fn the_kinds_have_their_statuses_and_their_fields() {
    let app = open(config());
    let output = app.use_cases.describe().unwrap();

    assert_eq!(output.kinds.len(), 8);
    for (described, kind) in output.kinds.iter().zip(Kind::ALL) {
        assert_eq!(described.name, kind);
        assert_eq!(described.statuses, builtin_statuses(kind));
        assert_eq!(described.terminal, builtin_terminal_statuses(kind));

        let definitions = builtin_fields(kind);
        assert_eq!(described.fields.len(), definitions.len());
        for (field, definition) in described.fields.iter().zip(&definitions) {
            assert_eq!(field.name, definition.name);
            assert_eq!(field.type_, definition.type_.as_str());
            assert_eq!(field.required, definition.required);
            match &definition.type_ {
                FieldType::Enum { values } => assert_eq!(field.values.as_ref(), Some(values)),
                _ => assert_eq!(field.values, None),
            }
        }
    }
}

#[test]
fn the_task_has_its_seven_statuses_and_its_two_terminal_statuses() {
    let app = open(config());
    let output = app.use_cases.describe().unwrap();

    let task = &output.kinds[0];
    assert_eq!(task.name, Kind::Task);
    assert_eq!(
        names(&task.statuses),
        [
            "Initial",
            "Draft",
            "Implementation",
            "PR",
            "Merged",
            "Completed",
            "Cancelled",
        ]
    );
    assert_eq!(names(&task.terminal), ["Completed", "Cancelled"]);
    assert_eq!(task.fields.len(), 1);
    assert_eq!(task.fields[0].name, "priority");
    assert_eq!(task.fields[0].type_, "enum");
    assert!(!task.fields[0].required);
    assert_eq!(
        task.fields[0].values.as_deref(),
        Some(["High".to_string(), "Normal".to_string(), "Low".to_string()].as_slice())
    );

    let memory = &output.kinds[5];
    assert_eq!(memory.name, Kind::Memory);
    assert_eq!(names(&memory.statuses), ["Active", "Archived"]);
    assert_eq!(names(&memory.terminal), ["Archived"]);
    assert_eq!(memory.fields[1].name, "code_paths");
    assert_eq!(memory.fields[1].type_, "list");
}

#[test]
fn the_relation_types_are_the_12_built_in_types() {
    let app = open(config());
    let output = app.use_cases.describe().unwrap();

    let names: Vec<&str> = output
        .relation_types
        .iter()
        .map(|relation_type| relation_type.name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "has-plan",
            "tracks-ticket",
            "on-branch",
            "has-pr",
            "from-branch",
            "parent-plan",
            "supersedes",
            "parent-task",
            "blocked-by",
            "has-requirement",
            "documented-in",
            "see-also",
        ]
    );
    for (described, definition) in output.relation_types.iter().zip(builtin_relation_types()) {
        assert_eq!(described.name, definition.name);
        assert_eq!(described.from, definition.from);
        assert_eq!(described.to, definition.to);
    }
}

#[test]
fn the_projects_and_the_trunks_are_those_of_the_config() {
    let app = open(config());
    let output = app.use_cases.describe().unwrap();

    assert_eq!(
        output.projects,
        [DescribeProject {
            name: "nazarick".to_string(),
            trunk: "stable".to_string(),
            workspaces: vec!["ws-naz".to_string()],
            // The config does not set the key: the default.
            anonymous_reads: true,
        }]
    );
    assert_eq!(output.defaults.trunks, Config::default().defaults.trunks);
    assert_eq!(
        output.defaults.trunks,
        ["main", "master", "trunk", "develop"]
    );

    // A project that refuses the reads without an identity.
    let mut config = config();
    config.projects.get_mut("nazarick").unwrap().anonymous_reads = false;
    let app = open(config);
    let output = app.use_cases.describe().unwrap();
    assert!(!output.projects[0].anonymous_reads);
}

#[test]
fn the_tools_are_the_17_names_in_order() {
    let app = open(config());
    let output = app.use_cases.describe().unwrap();

    assert_eq!(output.tools.len(), 17);
    assert_eq!(TOOLS.len(), 17);
    assert_eq!(
        output.tools,
        [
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
        ]
    );
}

#[test]
fn the_cli_has_the_8_groups_of_fr_59_in_order() {
    let app = open(config());
    let output = app.use_cases.describe().unwrap();

    assert_eq!(CLI.len(), 8);
    let group = |group: &str, commands: &[&str]| DescribeCli {
        group: group.to_string(),
        commands: commands.iter().map(|command| command.to_string()).collect(),
    };
    assert_eq!(
        output.cli,
        [
            group("Run", &["serve", "reload", "restart", "status"]),
            group("Files", &["import", "export"]),
            group("Read", &["search", "ask", "list", "show", "graph"]),
            group("Write", &["new", "edit"]),
            group("Gates", &["gates", "release", "discard", "rename-gate"]),
            group(
                "Identity",
                &["identity issue", "identity release", "identity whoami"],
            ),
            group(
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
            group("Help", &["describe", "skill"]),
        ]
    );
}

#[test]
fn the_version_is_the_version_of_the_package() {
    let app = open(config());
    let output = app.use_cases.describe().unwrap();

    assert!(!output.version.is_empty());
    assert_eq!(output.version, env!("CARGO_PKG_VERSION"));
}

#[test]
fn the_json_names_are_those_of_the_plan() {
    let app = open(config());
    let output = app.use_cases.describe().unwrap();

    let value = serde_json::to_value(&output).unwrap();
    // The JSON object sorts its keys; the answer has these seven keys and no other key.
    let keys: Vec<&str> = value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        [
            "cli",
            "defaults",
            "kinds",
            "projects",
            "relation_types",
            "tools",
            "version",
        ]
    );
    assert_eq!(
        value["kinds"][0]["fields"][0],
        json!({
            "name": "priority",
            "type": "enum",
            "required": false,
            "values": ["High", "Normal", "Low"],
        })
    );
    assert_eq!(value["kinds"][5]["fields"][1]["type"], "list");
    assert_eq!(value["projects"][0]["trunk"], "stable");
    assert_eq!(value["cli"][2]["commands"][3], "show");
    // `load_skill` is after the 7 tools of a read; `rename_gate` is the last tool.
    assert_eq!(value["tools"][8], "load_skill");
    assert_eq!(value["tools"][16], "rename_gate");
}
