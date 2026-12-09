//! The schema of Nazarick: the kinds with their statuses, fields and relation types, and the
//! rules for the changes of the statuses.
//!
//! This part holds the built-in data (FR-5, FR-6, FR-7) and the pure rules for the transitions
//! of the statuses. The struct `Schema` adds the extras of the config on top of this data.

use std::collections::BTreeMap;

use crate::config::Config;
use crate::error::{Error, ErrorCode, Result};
use crate::model::{FieldType, Kind, Status};
use serde_json::{Map, Value, json};

/// The definition of a field of a kind.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FieldDef {
    /// The name of the field, in snake_case.
    pub name: String,
    /// The type of the value.
    pub type_: FieldType,
    /// `true` when an item of the kind must have a value for the field.
    pub required: bool,
}

/// The definition of a relation type. Each side lists the kinds that the relation accepts on
/// that side. The type `any` of FR-6 lists each kind.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RelationTypeDef {
    /// The name of the type.
    pub name: String,
    /// The kinds that the relation starts from.
    pub from: Vec<Kind>,
    /// The kinds that the relation points to.
    pub to: Vec<Kind>,
}

/// The statuses before `Completed`, in the order of FR-5. `Cancelled` is not in this order.
const TASK_ORDER: [&str; 6] = [
    "Initial",
    "Draft",
    "Implementation",
    "PR",
    "Merged",
    "Completed",
];

/// The statuses that a task goes to from `Completed` or from `Cancelled`.
const TASK_REOPEN: [&str; 2] = ["PR", "Implementation"];

/// The names of the built-in statuses of a kind, in the order of FR-5.
fn status_names(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Task => &[
            "Initial",
            "Draft",
            "Implementation",
            "PR",
            "Merged",
            "Completed",
            "Cancelled",
        ],
        Kind::Plan => &["Draft", "Approved", "Implemented", "Archived"],
        Kind::Ticket | Kind::Branch | Kind::Pr | Kind::Memory | Kind::Skill | Kind::Doc => {
            &["Active", "Archived"]
        }
    }
}

/// The names of the terminal statuses of a kind, in the order of FR-5.
fn terminal_names(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Task => &["Completed", "Cancelled"],
        _ => &["Archived"],
    }
}

fn statuses(names: &[&str]) -> Vec<Status> {
    names
        .iter()
        .map(|name| Status((*name).to_string()))
        .collect()
}

/// The built-in statuses of a kind, in the order of FR-5. `Cancelled` comes after `Completed`
/// for `task`.
pub fn builtin_statuses(kind: Kind) -> Vec<Status> {
    statuses(status_names(kind))
}

/// The terminal statuses among the built-in statuses of a kind. An item with a terminal status
/// is archived (FR-30).
pub fn builtin_terminal_statuses(kind: Kind) -> Vec<Status> {
    statuses(terminal_names(kind))
}

fn field(name: &str, type_: FieldType) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        type_,
        required: false,
    }
}

/// The built-in fields of a kind, in the order of FR-7. Each built-in field has
/// `required = false`.
pub fn builtin_fields(kind: Kind) -> Vec<FieldDef> {
    match kind {
        Kind::Task => vec![field(
            "priority",
            FieldType::Enum {
                values: vec!["High".to_string(), "Normal".to_string(), "Low".to_string()],
            },
        )],
        Kind::Plan => vec![
            field("phase", FieldType::Integer),
            field("approved_at", FieldType::Date),
        ],
        Kind::Ticket => vec![
            field("key", FieldType::Text),
            field("url", FieldType::Url),
            field("state", FieldType::Text),
        ],
        Kind::Branch => vec![
            field("repo", FieldType::Text),
            field("name", FieldType::Text),
            field("state", FieldType::Text),
        ],
        Kind::Pr => vec![
            field("number", FieldType::Integer),
            field("url", FieldType::Url),
            field("state", FieldType::Text),
            field("merged_at", FieldType::Date),
        ],
        Kind::Memory => vec![
            field("when_to_read", FieldType::Text),
            field("code_paths", FieldType::List(Box::new(FieldType::Text))),
        ],
        Kind::Skill => vec![
            field("description", FieldType::Text),
            field("trigger", FieldType::Text),
        ],
        Kind::Doc => vec![
            field("url", FieldType::Url),
            field("summary", FieldType::Text),
        ],
    }
}

fn relation(name: &str, from: &[Kind], to: &[Kind]) -> RelationTypeDef {
    RelationTypeDef {
        name: name.to_string(),
        from: from.to_vec(),
        to: to.to_vec(),
    }
}

/// The built-in relation types, in the reading order of the table of FR-6. The type `any`
/// accepts each of the eight kinds.
pub fn builtin_relation_types() -> Vec<RelationTypeDef> {
    vec![
        relation("has-plan", &[Kind::Task], &[Kind::Plan]),
        relation("tracks-ticket", &[Kind::Task], &[Kind::Ticket]),
        relation("on-branch", &[Kind::Task], &[Kind::Branch]),
        relation("has-pr", &[Kind::Task], &[Kind::Pr]),
        relation("from-branch", &[Kind::Pr], &[Kind::Branch]),
        relation("parent-plan", &[Kind::Plan], &[Kind::Plan]),
        relation("supersedes", &[Kind::Plan], &[Kind::Plan]),
        relation("parent-task", &[Kind::Task], &[Kind::Task]),
        relation("blocked-by", &[Kind::Task], &[Kind::Task]),
        relation("has-requirement", &Kind::ALL, &[Kind::Doc]),
        relation("documented-in", &Kind::ALL, &[Kind::Memory]),
        relation("see-also", &Kind::ALL, &Kind::ALL),
    ]
}

/// The statuses that a task can go to from the status `from`.
fn task_destinations(from: &Status) -> Vec<Status> {
    if from.as_str() == "Cancelled" {
        return statuses(&TASK_REOPEN);
    }
    match TASK_ORDER.iter().position(|name| *name == from.as_str()) {
        // A status before Completed: each later status, and Cancelled.
        Some(position) if position + 1 < TASK_ORDER.len() => {
            let mut allowed = statuses(&TASK_ORDER[position + 1..]);
            allowed.push(Status("Cancelled".to_string()));
            allowed
        }
        // Completed.
        Some(_) => statuses(&TASK_REOPEN),
        // A name that is not a built-in status of a task.
        None => Vec::new(),
    }
}

/// Makes the error of a rejected change of a status. The details hold the allowed statuses.
fn rejected(kind: Kind, from: &Status, to: &Status, allowed: &[Status]) -> Error {
    let kind = kind.as_str();
    let allowed: Vec<&str> = allowed.iter().map(|status| status.as_str()).collect();
    Error::new(
        ErrorCode::InvalidArgument,
        format!("A change of the status of a {kind} from {from} to {to} is not allowed"),
        json!({ "allowed": allowed }),
    )
}

/// Checks the change of the status of a task from `from` to `to` (FR-5), with the built-in
/// statuses only.
///
/// From a status before Completed, each later status is allowed (a skip is allowed), and
/// Cancelled is allowed. From Completed and from Cancelled, only PR and Implementation are
/// allowed. Each other change is rejected, and a change to the same status is one of them.
/// The error has the code `invalid_argument`, and `details.allowed` is the JSON array of the
/// names of the allowed statuses.
pub fn check_task_transition(from: &Status, to: &Status) -> Result<()> {
    let allowed = task_destinations(from);
    if allowed.contains(to) {
        return Ok(());
    }
    Err(rejected(Kind::Task, from, to, &allowed))
}

/// Checks the change of the status of an item of a kind other than `task` (FR-5): each change
/// between two statuses is allowed. A change to the same status is not a change: the error
/// has the code `invalid_argument`.
pub fn check_free_transition(kind: Kind, from: &Status, to: &Status) -> Result<()> {
    if from == to {
        let kind = kind.as_str();
        return Err(Error::invalid(
            "status",
            format!("A change of the status of a {kind} to {from} is not a change"),
        ));
    }
    Ok(())
}

/// The names of the fields that the system manages on each item. A custom field cannot have
/// one of these names (FR-8).
const SYSTEM_FIELDS: [&str; 13] = [
    "id",
    "slug",
    "kind",
    "title",
    "project",
    "status",
    "tags",
    "fields",
    "source",
    "version",
    "created_at",
    "updated_at",
    "deleted_at",
];

/// The schema of one kind: the built-in data (FR-5, FR-7) with the extras of the config on
/// top (FR-8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KindSchema {
    /// The kind.
    pub kind: Kind,
    /// The statuses, in order. The built-in statuses are in the order of FR-5. A custom
    /// status stands right after the status that its `after` names.
    pub statuses: Vec<Status>,
    /// The terminal statuses. An item with a terminal status is archived (FR-30).
    pub terminal: Vec<Status>,
    /// The fields: the built-in fields of FR-7, then the custom fields of the config.
    pub fields: Vec<FieldDef>,
}

/// The trunk and the workspaces of one configured project (FR-9).
#[derive(Debug, Clone, PartialEq, Eq)]
struct ProjectTrunks {
    name: String,
    trunk: String,
    workspaces: Vec<String>,
}

/// The schema of Nazarick, built from the config: the kinds with their statuses, fields and
/// relation types, and the trunks. The schema owns its data, thus it is cheap to share.
#[derive(Debug, Clone)]
pub struct Schema {
    kinds: BTreeMap<Kind, KindSchema>,
    relation_types: Vec<RelationTypeDef>,
    trunks: Vec<String>,
    projects: Vec<ProjectTrunks>,
}

/// Makes the error of `Schema::build` for one key of the config. The message has the form
/// `<key>: <reason>`. It has no file name: the CLI adds it.
fn config_error(key: String, reason: impl Into<String>) -> Error {
    Error::invalid(&key, format!("{key}: {}", reason.into()))
}

/// Builds the schema of one kind from the config.
fn build_kind(kind: Kind, config: &Config) -> Result<KindSchema> {
    let custom = config.kinds.get(&kind);
    let custom_statuses = custom.map_or(&[][..], |entry| entry.statuses.as_slice());
    let custom_fields = custom.map_or(&[][..], |entry| entry.fields.as_slice());
    let prefix = format!("kinds.{}", kind.as_str());
    let kind_name = kind.as_str();

    let builtin = builtin_statuses(kind);
    let mut statuses = builtin.clone();
    let mut terminal = builtin_terminal_statuses(kind);
    for (index, status) in custom_statuses.iter().enumerate() {
        let key = format!("{prefix}.statuses[{index}]");
        let name = status.name.as_str();
        if builtin.iter().any(|builtin| builtin.as_str() == name) {
            return Err(config_error(
                format!("{key}.name"),
                format!("the status {name} is a built-in status of a {kind_name}"),
            ));
        }
        if statuses.iter().any(|other| other.as_str() == name) {
            return Err(config_error(
                format!("{key}.name"),
                format!("the status {name} is already a status of a {kind_name}"),
            ));
        }
        if kind == Kind::Task && status.terminal {
            return Err(config_error(
                format!("{key}.terminal"),
                "a custom status of a task cannot be terminal",
            ));
        }
        // `statuses` holds the built-in statuses and the earlier custom statuses only, thus
        // `after` can name only one of them.
        let Some(after) = status.after.as_ref() else {
            return Err(config_error(
                format!("{key}.after"),
                format!("the status {name} needs the status that it comes after"),
            ));
        };
        let Some(position) = statuses.iter().position(|other| other == after) else {
            return Err(config_error(
                format!("{key}.after"),
                format!("unknown status {}", after.as_str()),
            ));
        };
        statuses.insert(position + 1, Status(name.to_string()));
        if status.terminal {
            terminal.push(Status(name.to_string()));
        }
    }

    let builtin = builtin_fields(kind);
    let mut fields = builtin.clone();
    for (index, field) in custom_fields.iter().enumerate() {
        let key = format!("{prefix}.fields[{index}].name");
        let name = field.name.as_str();
        if SYSTEM_FIELDS.contains(&name) {
            return Err(config_error(key, format!("{name} is a system field")));
        }
        if builtin.iter().any(|builtin| builtin.name == name) {
            return Err(config_error(
                key,
                format!("the field {name} is a built-in field of a {kind_name}"),
            ));
        }
        if fields.iter().any(|other| other.name == name) {
            return Err(config_error(
                key,
                format!("the field {name} is already a field of a {kind_name}"),
            ));
        }
        fields.push(FieldDef {
            name: field.name.clone(),
            type_: field.type_.clone(),
            required: field.required,
        });
    }

    Ok(KindSchema {
        kind,
        statuses,
        terminal,
        fields,
    })
}

/// The names of the kinds, separated by a comma, for the message of an error.
fn kind_names(kinds: &[Kind]) -> String {
    kinds
        .iter()
        .map(|kind| kind.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// `true` when the JSON value is an integer: a number without a fraction.
fn is_integer(value: &Value) -> bool {
    value.is_i64() || value.is_u64()
}

/// The description of the values that a type takes, for the message of an error.
fn expected(type_: &FieldType) -> String {
    match type_ {
        FieldType::Text | FieldType::Date | FieldType::Url => "a string".to_string(),
        FieldType::Integer => "an integer".to_string(),
        FieldType::Number => "a number".to_string(),
        FieldType::ItemRef => "an integer: the id of an item".to_string(),
        FieldType::Enum { values } => format!("one of the values {}", values.join(", ")),
        FieldType::List(inner) => format!("a list; each item takes {}", expected(inner)),
    }
}

/// Checks that the value agrees with the type of a field. The result is the reason of the
/// error, or `None` when the value agrees with the type. An empty value (`null` or `""`)
/// agrees with each type: `validate_fields` checks the required fields separately.
fn value_problem(type_: &FieldType, value: &Value) -> Option<String> {
    if is_empty(value) {
        return None;
    }
    let agrees = match type_ {
        FieldType::Text | FieldType::Date | FieldType::Url => value.is_string(),
        FieldType::Integer | FieldType::ItemRef => is_integer(value),
        FieldType::Number => value.is_number(),
        FieldType::Enum { values } => value
            .as_str()
            .is_some_and(|text| values.iter().any(|value| value == text)),
        FieldType::List(inner) => value.as_array().is_some_and(|items| {
            items
                .iter()
                .all(|item| value_problem(inner, item).is_none())
        }),
    };
    (!agrees).then(|| format!("takes {}", expected(type_)))
}

/// `true` when the value is empty: `null` or `""`.
fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.is_empty(),
        _ => false,
    }
}

/// The key of a field in the request, for `details.field` of an error.
fn field_key(name: &str) -> String {
    format!("fields.{name}")
}

impl Schema {
    /// Builds the schema from the config: the built-in data with the extras of the config
    /// on top (FR-8). The message of an error names the key of the config and the reason,
    /// for example `kinds.task.statuses[0].after: unknown status Review`.
    pub fn build(config: &Config) -> Result<Schema> {
        let kinds = Kind::ALL
            .iter()
            .map(|kind| build_kind(*kind, config).map(|schema| (*kind, schema)))
            .collect::<Result<BTreeMap<Kind, KindSchema>>>()?;

        let mut relation_types = builtin_relation_types();
        for (index, custom) in config.relation_types.iter().enumerate() {
            let name = custom.name.as_str();
            if relation_types
                .iter()
                .any(|definition| definition.name == custom.name)
            {
                return Err(config_error(
                    format!("relation_types[{index}].name"),
                    format!("the relation type {name} is already defined"),
                ));
            }
            relation_types.push(RelationTypeDef {
                name: custom.name.clone(),
                from: custom.from.clone(),
                to: custom.to.clone(),
            });
        }

        let projects = config
            .projects
            .iter()
            .map(|(name, project)| ProjectTrunks {
                name: name.clone(),
                trunk: project.trunk.clone(),
                workspaces: project.workspaces.clone(),
            })
            .collect();

        Ok(Schema {
            kinds,
            relation_types,
            trunks: config.defaults.trunks.clone(),
            projects,
        })
    }

    /// The statuses of the kind, in order.
    pub fn statuses(&self, kind: Kind) -> &[Status] {
        &self.kinds[&kind].statuses
    }

    /// The first status of the kind: the status of a new item.
    pub fn first_status(&self, kind: Kind) -> &Status {
        self.statuses(kind)
            .first()
            .expect("each kind has its built-in statuses")
    }

    /// `true` when the status is a terminal status of the kind. An item with a terminal
    /// status is archived (FR-30).
    pub fn is_terminal(&self, kind: Kind, status: &Status) -> bool {
        self.kinds[&kind].terminal.contains(status)
    }

    /// The schema of the kind: its statuses, its terminal statuses and its fields. The schema
    /// has each built-in kind; the result is `None` for a kind that it does not have.
    pub fn kind_schema(&self, kind: Kind) -> Option<&KindSchema> {
        self.kinds.get(&kind)
    }

    /// The relation types: the built-in types, then the types of the config.
    pub fn relation_types(&self) -> &[RelationTypeDef] {
        &self.relation_types
    }

    /// The statuses that a task can go to from the status `from` (FR-5). From `Completed`
    /// and from `Cancelled`, only PR and Implementation. From each other status (the
    /// built-in statuses before Completed, and each custom status), each later status in
    /// the order, and Cancelled.
    fn task_destinations(&self, from: &Status) -> Vec<Status> {
        if from.as_str() == "Completed" || from.as_str() == "Cancelled" {
            return statuses(&TASK_REOPEN);
        }
        let all = self.statuses(Kind::Task);
        let position = all
            .iter()
            .position(|status| status == from)
            .expect("the caller checks that the status is a status of a task");
        all[position + 1..].to_vec()
    }

    /// Checks the change of the status of an item of the kind from `from` to `to` (FR-5).
    ///
    /// For `task`, the rules of FR-5 apply, with the custom statuses in the order of the
    /// schema. A rejected change gives `invalid_argument`, and `details.allowed` is the
    /// JSON array of the names of the allowed statuses. The other kinds accept each change
    /// between their statuses.
    ///
    /// A status that the kind does not have gives `invalid_argument`, and the message names
    /// the status. A change to the same status is not a change: it is rejected.
    pub fn check_transition(&self, kind: Kind, from: &Status, to: &Status) -> Result<()> {
        for status in [from, to] {
            if !self.statuses(kind).contains(status) {
                return Err(Error::invalid(
                    "status",
                    format!("{status} is not a status of a {}", kind.as_str()),
                ));
            }
        }
        if kind != Kind::Task {
            return check_free_transition(kind, from, to);
        }
        let allowed = self.task_destinations(from);
        if allowed.contains(to) {
            return Ok(());
        }
        Err(rejected(Kind::Task, from, to, &allowed))
    }

    /// The definition of the field of the kind, or `None` when the kind has no field with
    /// the name.
    pub fn field(&self, kind: Kind, name: &str) -> Option<&FieldDef> {
        self.kinds[&kind]
            .fields
            .iter()
            .find(|field| field.name == name)
    }

    /// Checks the values of the fields of an item of the kind against the fields of the
    /// kind (FR-7, FR-8). Each error has the code `invalid_argument` and names the field:
    /// an unknown field, a value of a wrong type, and a required field that is empty
    /// (missing, `""` or `null`).
    pub fn validate_fields(&self, kind: Kind, fields: &Map<String, Value>) -> Result<()> {
        let kind_name = kind.as_str();
        for (name, value) in fields {
            let Some(definition) = self.field(kind, name) else {
                return Err(Error::invalid(
                    &field_key(name),
                    format!("{name} is not a field of a {kind_name}"),
                ));
            };
            if let Some(reason) = value_problem(&definition.type_, value) {
                return Err(Error::invalid(
                    &field_key(name),
                    format!("The field {name} of a {kind_name} {reason}"),
                ));
            }
        }
        for definition in self.kinds[&kind]
            .fields
            .iter()
            .filter(|field| field.required)
        {
            let empty = fields.get(definition.name.as_str()).is_none_or(is_empty);
            if empty {
                return Err(Error::invalid(
                    &field_key(&definition.name),
                    format!("The field {} of a {kind_name} is required", definition.name),
                ));
            }
        }
        Ok(())
    }

    /// The definition of the relation type, or `None` when the type is not known.
    pub fn relation(&self, name: &str) -> Option<&RelationTypeDef> {
        self.relation_types
            .iter()
            .find(|definition| definition.name == name)
    }

    /// Checks that a relation of the type can go from the kind `from` to the kind `to`
    /// (FR-6). An unknown type, and a kind that does not agree with the definition, give
    /// `invalid_argument`.
    pub fn check_relation(&self, name: &str, from: Kind, to: Kind) -> Result<()> {
        let Some(definition) = self.relation(name) else {
            return Err(Error::invalid(
                "type",
                format!("{name} is not a relation type"),
            ));
        };
        if !definition.from.contains(&from) {
            return Err(Error::invalid(
                "from",
                format!(
                    "A relation of the type {name} does not start from a {}; it starts from {}",
                    from.as_str(),
                    kind_names(&definition.from)
                ),
            ));
        }
        if !definition.to.contains(&to) {
            return Err(Error::invalid(
                "to",
                format!(
                    "A relation of the type {name} does not point to a {}; it points to {}",
                    to.as_str(),
                    kind_names(&definition.to)
                ),
            ));
        }
        Ok(())
    }

    /// `true` when the branch is a trunk (FR-9): the branch is the `trunk` of the
    /// configured project, or the project is empty and the branch is in `defaults.trunks`.
    /// A project that is not configured has no trunk.
    pub fn is_trunk(&self, project: Option<&str>, branch: &str) -> bool {
        match project {
            Some(project) => self
                .projects
                .iter()
                .any(|entry| entry.name == project && entry.trunk == branch),
            None => self.trunks.iter().any(|trunk| trunk == branch),
        }
    }

    /// The name of the project that has the workspace, or `None`.
    ///
    /// A value of `workspaces` is an id or a path pattern (a value that ends with `*`). The
    /// comparison uses the normalized texts ([`normalize_workspace`]) and reads no file:
    ///
    /// 1. The ids of each project are tested first, in the alphabetical order of the projects.
    /// 2. Then the patterns of each project, in the same order. A pattern agrees with a
    ///    workspace that starts with its text before the `*`, and with that directory itself.
    ///
    /// Thus an id agrees before each pattern. When two patterns of two projects agree with one
    /// workspace, the first project in the alphabetical order wins.
    pub fn project_for_workspace(&self, workspace: &str) -> Option<&str> {
        let workspace = normalize_workspace(workspace);
        self.projects
            .iter()
            .find(|entry| {
                entry
                    .workspaces
                    .iter()
                    .any(|value| !is_pattern(value) && normalize_workspace(value) == workspace)
            })
            .or_else(|| {
                self.projects.iter().find(|entry| {
                    entry
                        .workspaces
                        .iter()
                        .any(|value| is_pattern(value) && pattern_agrees(value, &workspace))
                })
            })
            .map(|entry| entry.name.as_str())
    }
}

/// Normalizes the text of a workspace or of a value of `workspaces`, before a comparison.
///
/// The text is cut at each `/`. The segments that are empty and the segments `.` are removed.
/// A segment `..` removes the segment before it. When there is none, the `..` stays in a
/// relative text, and goes away at the root of an absolute text. A text that starts with `/`
/// keeps its `/` at the start, and the text `/` gives `/`. A text with no `/` does not change.
/// The function reads no file: it changes the text only.
///
/// Examples: `/a/b/`, `/a//b`, `/a/./b` and `/a/c/../b` give `/a/b`. `/../a` gives `/a`.
/// `a/../..` gives `..`.
pub(crate) fn normalize_workspace(text: &str) -> String {
    let absolute = text.starts_with('/');
    let mut segments: Vec<&str> = Vec::new();
    for segment in text.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                if segments.last().is_some_and(|last| *last != "..") {
                    segments.pop();
                } else if !absolute {
                    segments.push("..");
                }
            }
            other => segments.push(other),
        }
    }
    let mut normalized = segments.join("/");
    if absolute {
        normalized.insert(0, '/');
    }
    normalized
}

/// `true` when a value of `workspaces` is a path pattern: the value ends with `*`.
pub(crate) fn is_pattern(value: &str) -> bool {
    value.ends_with('*')
}

/// `true` when the pattern agrees with the workspace. `workspace` is normalized.
///
/// With P the normalized text before the `*` of the pattern, with `/` at the end: the pattern
/// agrees with a workspace that starts with P, and with the directory P without its final `/`.
/// Thus `/a/b/*` agrees with `/a/b` and with `/a/b/c`, and not with `/a/b2`.
fn pattern_agrees(pattern: &str, workspace: &str) -> bool {
    let directory = normalize_workspace(pattern.strip_suffix('*').unwrap_or(pattern));
    let mut prefix = directory;
    if !prefix.ends_with('/') {
        prefix.push('/');
    }
    workspace.starts_with(&prefix) || workspace == prefix.strip_suffix('/').unwrap_or(&prefix)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TASK_STATUSES: [&str; 7] = [
        "Initial",
        "Draft",
        "Implementation",
        "PR",
        "Merged",
        "Completed",
        "Cancelled",
    ];

    /// The relation types of FR-6 that start from `any`.
    const ANY_FROM: [&str; 3] = ["has-requirement", "documented-in", "see-also"];

    fn status(name: &str) -> Status {
        Status(name.to_string())
    }

    /// The statuses that FR-5 allows for a task, for each built-in status.
    fn allowed_for_task(from: &str) -> Vec<&'static str> {
        match from {
            "Initial" => vec![
                "Draft",
                "Implementation",
                "PR",
                "Merged",
                "Completed",
                "Cancelled",
            ],
            "Draft" => vec!["Implementation", "PR", "Merged", "Completed", "Cancelled"],
            "Implementation" => vec!["PR", "Merged", "Completed", "Cancelled"],
            "PR" => vec!["Merged", "Completed", "Cancelled"],
            "Merged" => vec!["Completed", "Cancelled"],
            "Completed" => vec!["PR", "Implementation"],
            "Cancelled" => vec!["PR", "Implementation"],
            other => panic!("{other} is not a built-in status of a task"),
        }
    }

    /// The fields of FR-7, in the order of the table.
    fn expected_fields(kind: Kind) -> Vec<(&'static str, FieldType)> {
        let values = || vec!["High".to_string(), "Normal".to_string(), "Low".to_string()];
        match kind {
            Kind::Task => vec![("priority", FieldType::Enum { values: values() })],
            Kind::Plan => vec![
                ("phase", FieldType::Integer),
                ("approved_at", FieldType::Date),
            ],
            Kind::Ticket => vec![
                ("key", FieldType::Text),
                ("url", FieldType::Url),
                ("state", FieldType::Text),
            ],
            Kind::Branch => vec![
                ("repo", FieldType::Text),
                ("name", FieldType::Text),
                ("state", FieldType::Text),
            ],
            Kind::Pr => vec![
                ("number", FieldType::Integer),
                ("url", FieldType::Url),
                ("state", FieldType::Text),
                ("merged_at", FieldType::Date),
            ],
            Kind::Memory => vec![
                ("when_to_read", FieldType::Text),
                ("code_paths", FieldType::List(Box::new(FieldType::Text))),
            ],
            Kind::Skill => vec![
                ("description", FieldType::Text),
                ("trigger", FieldType::Text),
            ],
            Kind::Doc => vec![("url", FieldType::Url), ("summary", FieldType::Text)],
        }
    }

    #[test]
    fn each_pair_of_task_statuses_gives_the_result_of_fr5() {
        let mut allowed_changes = 0;
        for from in TASK_STATUSES {
            for to in TASK_STATUSES {
                let result = check_task_transition(&status(from), &status(to));
                let allowed = allowed_for_task(from);
                if allowed.contains(&to) {
                    assert!(result.is_ok(), "the change from {from} to {to} is allowed");
                    allowed_changes += 1;
                } else {
                    let error = result.expect_err("the change is rejected");
                    assert_eq!(error.code, ErrorCode::InvalidArgument, "{from} -> {to}");
                    assert_eq!(
                        error.details,
                        json!({ "allowed": allowed }),
                        "{from} -> {to}"
                    );
                }
            }
        }
        // Initial 6, Draft 5, Implementation 4, PR 3, Merged 2, Completed 2, Cancelled 2.
        assert_eq!(allowed_changes, 24);
    }

    #[test]
    fn the_error_of_a_rejected_task_transition_lists_the_allowed_statuses() {
        let error = check_task_transition(&status("Merged"), &status("Initial"))
            .expect_err("a change to an earlier status is rejected");
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert_eq!(
            error.message,
            "A change of the status of a task from Merged to Initial is not allowed"
        );
        assert_eq!(
            error.details,
            json!({ "allowed": ["Completed", "Cancelled"] })
        );

        // The same status is not a change.
        let error = check_task_transition(&status("Initial"), &status("Initial"))
            .expect_err("a change to the same status is rejected");
        assert_eq!(
            error.details,
            json!({ "allowed": ["Draft", "Implementation", "PR", "Merged", "Completed", "Cancelled"] })
        );
    }

    #[test]
    fn a_task_goes_back_only_to_pr_and_implementation_from_a_terminal_status() {
        for terminal in ["Completed", "Cancelled"] {
            for to in ["PR", "Implementation"] {
                assert!(check_task_transition(&status(terminal), &status(to)).is_ok());
            }
            for rejected_to in ["Initial", "Draft", "Merged", "Cancelled", "Completed"] {
                if rejected_to == terminal {
                    continue;
                }
                assert!(
                    check_task_transition(&status(terminal), &status(rejected_to)).is_err(),
                    "{terminal} -> {rejected_to}"
                );
            }
        }
    }

    #[test]
    fn a_task_with_a_name_that_is_not_a_builtin_status_can_change_to_nothing() {
        let error = check_task_transition(&status("Review"), &status("Merged"))
            .expect_err("Review is not a built-in status of a task");
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert_eq!(error.details, json!({ "allowed": [] }));

        // A name that is not a built-in status is not allowed as the new status. The error
        // lists the statuses that are allowed from the current status.
        let error = check_task_transition(&status("Initial"), &status("Review"))
            .expect_err("Review is not a built-in status of a task");
        assert_eq!(
            error.details,
            json!({ "allowed": ["Draft", "Implementation", "PR", "Merged", "Completed", "Cancelled"] })
        );
    }

    #[test]
    fn the_other_kinds_accept_each_change_and_reject_the_same_status() {
        for kind in Kind::ALL {
            if kind == Kind::Task {
                continue;
            }
            let names = builtin_statuses(kind);
            for from in &names {
                for to in &names {
                    let result = check_free_transition(kind, from, to);
                    if from == to {
                        let error = result.expect_err("a change to the same status is rejected");
                        assert_eq!(error.code, ErrorCode::InvalidArgument);
                        assert_eq!(error.details, json!({ "field": "status" }));
                    } else {
                        assert!(
                            result.is_ok(),
                            "a change of the status of a {} is allowed",
                            kind.as_str()
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn each_kind_has_its_builtin_statuses_in_order() {
        for kind in Kind::ALL {
            let expected: Vec<&str> = match kind {
                Kind::Task => TASK_STATUSES.to_vec(),
                Kind::Plan => vec!["Draft", "Approved", "Implemented", "Archived"],
                _ => vec!["Active", "Archived"],
            };
            let all = builtin_statuses(kind);
            let actual: Vec<&str> = all.iter().map(|status| status.as_str()).collect();
            assert_eq!(actual, expected, "the statuses of a {}", kind.as_str());
        }
    }

    #[test]
    fn each_kind_has_its_terminal_statuses() {
        for kind in Kind::ALL {
            let expected: Vec<&str> = match kind {
                Kind::Task => vec!["Completed", "Cancelled"],
                _ => vec!["Archived"],
            };
            let all = builtin_statuses(kind);
            let terminal = builtin_terminal_statuses(kind);
            assert!(terminal.iter().all(|status| all.contains(status)));
            let actual: Vec<&str> = terminal.iter().map(|status| status.as_str()).collect();
            assert_eq!(
                actual,
                expected,
                "the terminal statuses of a {}",
                kind.as_str()
            );
        }
    }

    #[test]
    fn each_kind_has_its_builtin_fields_of_fr7() {
        for kind in Kind::ALL {
            let fields = builtin_fields(kind);
            let expected = expected_fields(kind);
            assert_eq!(
                fields.len(),
                expected.len(),
                "the fields of a {}",
                kind.as_str()
            );
            for (field, (name, type_)) in fields.iter().zip(expected) {
                assert_eq!(field.name, name, "a field of a {}", kind.as_str());
                assert_eq!(field.type_, type_, "the type of the field {name}");
                assert!(!field.required, "a value of the field {name} can be empty");
            }
        }
    }

    #[test]
    fn the_builtin_relation_types_are_those_of_fr6() {
        let any = || Kind::ALL.to_vec();
        let expected: [(&str, Vec<Kind>, Vec<Kind>); 12] = [
            ("has-plan", vec![Kind::Task], vec![Kind::Plan]),
            ("tracks-ticket", vec![Kind::Task], vec![Kind::Ticket]),
            ("on-branch", vec![Kind::Task], vec![Kind::Branch]),
            ("has-pr", vec![Kind::Task], vec![Kind::Pr]),
            ("from-branch", vec![Kind::Pr], vec![Kind::Branch]),
            ("parent-plan", vec![Kind::Plan], vec![Kind::Plan]),
            ("supersedes", vec![Kind::Plan], vec![Kind::Plan]),
            ("parent-task", vec![Kind::Task], vec![Kind::Task]),
            ("blocked-by", vec![Kind::Task], vec![Kind::Task]),
            ("has-requirement", any(), vec![Kind::Doc]),
            ("documented-in", any(), vec![Kind::Memory]),
            ("see-also", any(), any()),
        ];
        let types = builtin_relation_types();
        assert_eq!(types.len(), expected.len());
        for (definition, (name, from, to)) in types.iter().zip(expected) {
            assert_eq!(definition.name, name);
            assert_eq!(definition.from, from, "the from side of {name}");
            assert_eq!(definition.to, to, "the to side of {name}");

            // `any` agrees with each kind. Each other side rejects a kind.
            let rejects_from = Kind::ALL.iter().any(|kind| !definition.from.contains(kind));
            let rejects_to = Kind::ALL.iter().any(|kind| !definition.to.contains(kind));
            assert_eq!(
                rejects_from,
                !ANY_FROM.contains(&name),
                "the from side of {name}"
            );
            assert_eq!(rejects_to, name != "see-also", "the to side of {name}");
        }
    }

    // The tests of `Schema`.

    use crate::config::{
        Config, FieldConfig, KindConfig, ProjectConfig, RelationTypeConfig, StatusConfig,
    };

    /// The names of the statuses, in their order.
    fn names(all: &[Status]) -> Vec<&str> {
        all.iter().map(|status| status.as_str()).collect()
    }

    /// Builds the schema of the config. The config is valid.
    fn schema_of(config: &Config) -> Schema {
        Schema::build(config).expect("the config gives a schema")
    }

    /// The message of the error of `Schema::build` for the config.
    fn build_error(config: &Config) -> String {
        Schema::build(config)
            .expect_err("the config gives an error")
            .message
    }

    /// A config with the custom fields and the custom statuses of one kind.
    fn config_with(kind: Kind, fields: Vec<FieldConfig>, statuses: Vec<StatusConfig>) -> Config {
        let mut config = Config::default();
        config.kinds.insert(kind, KindConfig { fields, statuses });
        config
    }

    fn custom_status(name: &str, after: &str) -> StatusConfig {
        StatusConfig {
            name: name.to_string(),
            after: Some(status(after)),
            terminal: false,
        }
    }

    fn custom_field(name: &str, type_: FieldType) -> FieldConfig {
        FieldConfig {
            name: name.to_string(),
            type_,
            required: false,
        }
    }

    /// A config with a project that has a trunk and two workspaces.
    fn config_with_project() -> Config {
        let mut config = Config::default();
        config.defaults.trunks = vec!["main".to_string(), "trunk".to_string()];
        config.projects.insert(
            "demo_web_app".to_string(),
            ProjectConfig {
                trunk: "main".to_string(),
                workspaces: vec!["ws-one".to_string(), "ws-two".to_string()],
                ..ProjectConfig::default()
            },
        );
        config
    }

    #[test]
    fn schema_gives_each_pair_of_task_statuses_the_result_of_fr5() {
        let schema = schema_of(&Config::default());
        assert_eq!(names(schema.statuses(Kind::Task)), TASK_STATUSES);
        assert_eq!(schema.first_status(Kind::Task), &status("Initial"));
        for from in TASK_STATUSES {
            for to in TASK_STATUSES {
                let result = schema.check_transition(Kind::Task, &status(from), &status(to));
                // The schema agrees with the pure function on the built-in statuses.
                assert_eq!(
                    result,
                    check_task_transition(&status(from), &status(to)),
                    "{from} -> {to}"
                );
                let allowed = allowed_for_task(from);
                if allowed.contains(&to) {
                    assert!(result.is_ok(), "the change from {from} to {to} is allowed");
                } else {
                    let error = result.expect_err("the change is rejected");
                    assert_eq!(error.code, ErrorCode::InvalidArgument, "{from} -> {to}");
                    assert_eq!(
                        error.details,
                        json!({ "allowed": allowed }),
                        "{from} -> {to}"
                    );
                }
            }
        }
    }

    #[test]
    fn schema_rejects_a_status_that_the_kind_does_not_have() {
        let schema = schema_of(&Config::default());
        for (from, to) in [("Review", "Draft"), ("Initial", "Review")] {
            let error = schema
                .check_transition(Kind::Task, &status(from), &status(to))
                .expect_err("Review is not a status of a task");
            assert_eq!(error.code, ErrorCode::InvalidArgument);
            assert_eq!(error.details, json!({ "field": "status" }));
            assert!(error.message.contains("Review"), "{}", error.message);
        }
        let error = schema
            .check_transition(Kind::Plan, &status("Draft"), &status("Initial"))
            .expect_err("Initial is not a status of a plan");
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert_eq!(error.message, "Initial is not a status of a plan");
    }

    #[test]
    fn schema_accepts_each_change_of_the_other_kinds_and_rejects_the_same_status() {
        let schema = schema_of(&Config::default());
        for kind in Kind::ALL {
            if kind == Kind::Task {
                continue;
            }
            let all = schema.statuses(kind).to_vec();
            assert_eq!(schema.first_status(kind), &all[0]);
            for from in &all {
                for to in &all {
                    let result = schema.check_transition(kind, from, to);
                    if from == to {
                        let error = result.expect_err("a change to the same status is rejected");
                        assert_eq!(error.code, ErrorCode::InvalidArgument);
                        assert_eq!(error.details, json!({ "field": "status" }));
                    } else {
                        assert!(result.is_ok(), "a change of a {}", kind.as_str());
                    }
                }
            }
        }
    }

    #[test]
    fn a_custom_status_comes_after_the_status_in_after() {
        let mut config = config_with(
            Kind::Task,
            Vec::new(),
            vec![
                custom_status("Review", "PR"),
                custom_status("Audit", "Review"),
            ],
        );
        config.kinds.insert(
            Kind::Plan,
            KindConfig {
                fields: Vec::new(),
                statuses: vec![custom_status("OnHold", "Draft")],
            },
        );
        config.kinds.insert(
            Kind::Skill,
            KindConfig {
                fields: Vec::new(),
                statuses: vec![StatusConfig {
                    name: "Dropped".to_string(),
                    after: Some(status("Active")),
                    terminal: true,
                }],
            },
        );
        let schema = schema_of(&config);

        assert_eq!(
            names(schema.statuses(Kind::Task)),
            [
                "Initial",
                "Draft",
                "Implementation",
                "PR",
                "Review",
                "Audit",
                "Merged",
                "Completed",
                "Cancelled",
            ]
        );
        assert_eq!(
            names(schema.statuses(Kind::Plan)),
            ["Draft", "OnHold", "Approved", "Implemented", "Archived"]
        );
        assert_eq!(names(schema.statuses(Kind::Ticket)), ["Active", "Archived"]);

        // A custom status of a task is a status before Completed: each later status is
        // allowed, and Cancelled is allowed.
        for (from, to) in [
            ("Initial", "Review"),
            ("PR", "Review"),
            ("Review", "Audit"),
            ("Review", "Merged"),
            ("Audit", "Completed"),
            ("Review", "Cancelled"),
        ] {
            assert!(
                schema
                    .check_transition(Kind::Task, &status(from), &status(to))
                    .is_ok(),
                "{from} -> {to}"
            );
        }
        for (from, to) in [
            ("Review", "PR"),
            ("Review", "Initial"),
            ("Review", "Review"),
            ("Merged", "Review"),
            ("Completed", "Review"),
            ("Cancelled", "Audit"),
        ] {
            let error = schema
                .check_transition(Kind::Task, &status(from), &status(to))
                .expect_err("the change is rejected");
            assert_eq!(error.code, ErrorCode::InvalidArgument, "{from} -> {to}");
            assert!(error.details["allowed"].is_array(), "{from} -> {to}");
        }
        let error = schema
            .check_transition(Kind::Task, &status("Initial"), &status("Initial"))
            .expect_err("the same status is not a change");
        assert_eq!(
            error.details,
            json!({ "allowed": [
                "Draft", "Implementation", "PR", "Review", "Audit", "Merged", "Completed",
                "Cancelled",
            ] })
        );
        let error = schema
            .check_transition(Kind::Task, &status("Review"), &status("PR"))
            .expect_err("a change to an earlier status is rejected");
        assert_eq!(
            error.details,
            json!({ "allowed": ["Audit", "Merged", "Completed", "Cancelled"] })
        );
        for terminal in ["Completed", "Cancelled"] {
            let error = schema
                .check_transition(Kind::Task, &status(terminal), &status("Review"))
                .expect_err("only PR and Implementation");
            assert_eq!(
                error.details,
                json!({ "allowed": ["PR", "Implementation"] })
            );
        }

        assert!(!schema.is_terminal(Kind::Task, &status("Review")));
        assert!(!schema.is_terminal(Kind::Plan, &status("OnHold")));
        assert!(schema.is_terminal(Kind::Skill, &status("Dropped")));
        assert!(schema.is_terminal(Kind::Skill, &status("Archived")));
        assert!(!schema.is_terminal(Kind::Skill, &status("Active")));
        assert!(!schema.is_terminal(Kind::Plan, &status("Initial")));
    }

    #[test]
    fn build_rejects_a_custom_status_with_a_bad_name_or_a_bad_after() {
        let cases: Vec<(Vec<StatusConfig>, String)> =
            vec![
            (
                vec![custom_status("Review", "NoSuch")],
                "kinds.task.statuses[0].after: unknown status NoSuch".to_string(),
            ),
            (
                vec![custom_status("Review", "Audit"), custom_status("Audit", "PR")],
                "kinds.task.statuses[0].after: unknown status Audit".to_string(),
            ),
            (
                vec![custom_status("Draft", "PR")],
                "kinds.task.statuses[0].name: the status Draft is a built-in status of a task"
                    .to_string(),
            ),
            (
                vec![custom_status("Initial", "Completed")],
                "kinds.task.statuses[0].name: the status Initial is a built-in status of a task"
                    .to_string(),
            ),
            (
                vec![custom_status("Review", "PR"), custom_status("Review", "PR")],
                "kinds.task.statuses[1].name: the status Review is already a status of a task"
                    .to_string(),
            ),
            (
                vec![StatusConfig {
                    name: "Review".to_string(),
                    after: None,
                    terminal: false,
                }],
                "kinds.task.statuses[0].after: the status Review needs the status that it \
                 comes after"
                    .to_string(),
            ),
        ];
        for (statuses, expected) in cases {
            let config = config_with(Kind::Task, Vec::new(), statuses);
            assert_eq!(build_error(&config), expected);
        }

        // The key names the kind and the index of the status.
        let mut config = config_with(Kind::Plan, Vec::new(), Vec::new());
        config.kinds.get_mut(&Kind::Plan).unwrap().statuses = vec![
            custom_status("OnHold", "Draft"),
            custom_status("Later", "Nope"),
        ];
        assert_eq!(
            build_error(&config),
            "kinds.plan.statuses[1].after: unknown status Nope"
        );
    }

    #[test]
    fn a_custom_terminal_status_of_task_is_rejected() {
        let config = config_with(
            Kind::Task,
            Vec::new(),
            vec![StatusConfig {
                name: "Review".to_string(),
                after: Some(status("PR")),
                terminal: true,
            }],
        );
        assert_eq!(
            build_error(&config),
            "kinds.task.statuses[0].terminal: a custom status of a task cannot be terminal"
        );
    }

    #[test]
    fn a_custom_field_with_a_system_name_is_rejected() {
        for name in SYSTEM_FIELDS {
            let config = config_with(
                Kind::Task,
                vec![custom_field(name, FieldType::Text)],
                Vec::new(),
            );
            assert_eq!(
                build_error(&config),
                format!("kinds.task.fields[0].name: {name} is a system field"),
                "the system field {name}"
            );
        }

        let config = config_with(
            Kind::Task,
            vec![custom_field("priority", FieldType::Text)],
            Vec::new(),
        );
        assert_eq!(
            build_error(&config),
            "kinds.task.fields[0].name: the field priority is a built-in field of a task"
        );

        // A custom field cannot appear twice.
        let config = config_with(
            Kind::Task,
            vec![
                custom_field("area", FieldType::Text),
                custom_field("area", FieldType::Text),
            ],
            Vec::new(),
        );
        assert_eq!(
            build_error(&config),
            "kinds.task.fields[1].name: the field area is already a field of a task"
        );
    }

    #[test]
    fn the_schema_has_the_builtin_fields_and_the_custom_fields() {
        let config = config_with(
            Kind::Task,
            vec![
                FieldConfig {
                    name: "area".to_string(),
                    type_: FieldType::Text,
                    required: true,
                },
                custom_field("steps", FieldType::List(Box::new(FieldType::Integer))),
            ],
            Vec::new(),
        );
        let schema = schema_of(&config);
        assert_eq!(
            schema.field(Kind::Task, "priority"),
            builtin_fields(Kind::Task).first()
        );
        let area = schema
            .field(Kind::Task, "area")
            .expect("area is a field of a task");
        assert_eq!(area.type_, FieldType::Text);
        assert!(area.required);
        assert_eq!(
            schema
                .field(Kind::Task, "steps")
                .map(|field| field.type_.clone()),
            Some(FieldType::List(Box::new(FieldType::Integer)))
        );
        assert_eq!(schema.field(Kind::Task, "id"), None);
        assert_eq!(schema.field(Kind::Plan, "area"), None);
        assert_eq!(
            schema.field(Kind::Memory, "code_paths"),
            builtin_fields(Kind::Memory).last()
        );
    }

    fn check_each_builtin_relation_type(schema: &Schema) {
        for definition in builtin_relation_types() {
            assert_eq!(schema.relation(&definition.name), Some(&definition));
            for from in &definition.from {
                for to in &definition.to {
                    assert!(
                        schema.check_relation(&definition.name, *from, *to).is_ok(),
                        "{}: {} -> {}",
                        definition.name,
                        from.as_str(),
                        to.as_str()
                    );
                }
            }
            for kind in Kind::ALL {
                let other = definition.from[0];
                if !definition.from.contains(&kind) {
                    let error = schema
                        .check_relation(&definition.name, kind, other)
                        .expect_err("the kind does not agree with the from side");
                    assert_eq!(error.code, ErrorCode::InvalidArgument);
                    assert_eq!(error.details, json!({ "field": "from" }));
                    assert!(error.message.contains(&definition.name));
                }
                let other = definition.from[0];
                if !definition.to.contains(&kind) {
                    let error = schema
                        .check_relation(&definition.name, other, kind)
                        .expect_err("the kind does not agree with the to side");
                    assert_eq!(error.code, ErrorCode::InvalidArgument);
                    assert_eq!(error.details, json!({ "field": "to" }));
                    assert!(error.message.contains(&definition.name));
                }
            }
        }
    }

    #[test]
    fn each_builtin_relation_type_accepts_its_kinds_and_rejects_a_wrong_kind() {
        let schema = schema_of(&Config::default());
        check_each_builtin_relation_type(&schema);

        let error = schema
            .check_relation("has-plan", Kind::Plan, Kind::Task)
            .expect_err("the kinds are in the wrong order");
        assert_eq!(
            error.message,
            "A relation of the type has-plan does not start from a plan; it starts from task"
        );
        let error = schema
            .check_relation("has-plan", Kind::Task, Kind::Task)
            .expect_err("has-plan does not point to a task");
        assert_eq!(
            error.message,
            "A relation of the type has-plan does not point to a task; it points to plan"
        );
    }

    #[test]
    fn an_unknown_relation_type_is_rejected() {
        let schema = schema_of(&Config::default());
        assert_eq!(schema.relation("depends-on"), None);
        let error = schema
            .check_relation("depends-on", Kind::Task, Kind::Task)
            .expect_err("the type is not known");
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert_eq!(error.details, json!({ "field": "type" }));
        assert!(error.message.contains("depends-on"));
    }

    #[test]
    fn the_schema_has_the_custom_relation_types() {
        let config = Config {
            relation_types: vec![RelationTypeConfig {
                name: "depends-on".to_string(),
                from: vec![Kind::Task],
                to: vec![Kind::Task, Kind::Plan],
            }],
            ..Config::default()
        };
        let schema = schema_of(&config);
        check_each_builtin_relation_type(&schema);

        assert!(
            schema
                .check_relation("depends-on", Kind::Task, Kind::Plan)
                .is_ok()
        );
        let error = schema
            .check_relation("depends-on", Kind::Plan, Kind::Task)
            .expect_err("a plan does not start a depends-on relation");
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert_eq!(error.details, json!({ "field": "from" }));
        let error = schema
            .check_relation("depends-on", Kind::Task, Kind::Doc)
            .expect_err("a depends-on relation does not point to a doc");
        assert_eq!(error.details, json!({ "field": "to" }));
        assert_eq!(
            error.message,
            "A relation of the type depends-on does not point to a doc; it points to task, plan"
        );
    }

    #[test]
    fn build_rejects_a_custom_relation_type_with_a_known_name() {
        let config = Config {
            relation_types: vec![
                RelationTypeConfig {
                    name: "depends-on".to_string(),
                    from: vec![Kind::Task],
                    to: vec![Kind::Task],
                },
                RelationTypeConfig {
                    name: "see-also".to_string(),
                    from: vec![Kind::Task],
                    to: vec![Kind::Task],
                },
            ],
            ..Config::default()
        };
        assert_eq!(
            build_error(&config),
            "relation_types[1].name: the relation type see-also is already defined"
        );
    }

    #[test]
    fn is_trunk_agrees_with_the_projects_and_the_default_trunks() {
        let schema = schema_of(&config_with_project());

        // A configured project: only its trunk is a trunk.
        assert!(schema.is_trunk(Some("demo_web_app"), "main"));
        assert!(!schema.is_trunk(Some("demo_web_app"), "trunk"));
        assert!(!schema.is_trunk(Some("demo_web_app"), "feature/x"));

        // A project that is not configured: no branch is a trunk.
        assert!(!schema.is_trunk(Some("other_project"), "main"));
        assert!(!schema.is_trunk(Some("other_project"), "trunk"));

        // An empty project: the trunks of the defaults.
        assert!(schema.is_trunk(None, "main"));
        assert!(schema.is_trunk(None, "trunk"));
        assert!(!schema.is_trunk(None, "master"));
        assert!(!schema.is_trunk(None, "feature/x"));

        let schema = schema_of(&Config::default());
        for trunk in ["main", "master", "trunk", "develop"] {
            assert!(
                schema.is_trunk(None, trunk),
                "{trunk} is a trunk by default"
            );
        }
    }

    #[test]
    fn project_for_workspace_gives_the_project_of_the_workspace() {
        let schema = schema_of(&config_with_project());
        assert_eq!(schema.project_for_workspace("ws-one"), Some("demo_web_app"));
        assert_eq!(schema.project_for_workspace("ws-two"), Some("demo_web_app"));
        assert_eq!(schema.project_for_workspace("ws-unknown"), None);
        assert_eq!(
            schema_of(&Config::default()).project_for_workspace("ws-one"),
            None
        );
    }

    /// A config with one project for each pair `(name, workspaces)`. The trunk is `main`.
    fn config_with_workspaces<const N: usize>(projects: [(&str, &[&str]); N]) -> Config {
        let mut config = Config::default();
        for (name, workspaces) in projects {
            config.projects.insert(
                name.to_string(),
                ProjectConfig {
                    trunk: "main".to_string(),
                    workspaces: workspaces.iter().map(|value| value.to_string()).collect(),
                    ..ProjectConfig::default()
                },
            );
        }
        config
    }

    #[test]
    fn normalize_workspace_removes_the_empty_segments_the_dots_and_the_dot_dots() {
        for (text, normalized) in [
            ("/a/b/", "/a/b"),
            ("/a//b", "/a/b"),
            ("/a/./b", "/a/b"),
            ("/a/c/../b", "/a/b"),
            ("/../a", "/a"),
            ("a/../..", ".."),
            ("/", "/"),
            ("ws-one", "ws-one"),
        ] {
            assert_eq!(normalize_workspace(text), normalized, "{text}");
        }
    }

    #[test]
    fn a_pattern_agrees_with_the_directory_and_with_each_path_below_it() {
        let schema = schema_of(&config_with_workspaces([(
            "demo",
            &["/Users/u/some_project/*"],
        )]));
        for workspace in [
            "/Users/u/some_project",
            "/Users/u/some_project/wt/feature",
            "/Users/u/some_project/",
            "/Users/u/some_project/./wt/../wt2",
        ] {
            assert_eq!(
                schema.project_for_workspace(workspace),
                Some("demo"),
                "{workspace}"
            );
        }
        for workspace in ["/Users/u/some_project2", "Users/u/some_project", "/Users/u"] {
            assert_eq!(schema.project_for_workspace(workspace), None, "{workspace}");
        }

        // The pattern `/*` has the prefix `/` and agrees with each absolute path.
        let schema = schema_of(&config_with_workspaces([("demo", &["/*"])]));
        assert_eq!(schema.project_for_workspace("/Users/u/x"), Some("demo"));
        assert_eq!(schema.project_for_workspace("/"), Some("demo"));
        assert_eq!(schema.project_for_workspace("ws-one"), None);
    }

    #[test]
    fn an_id_agrees_before_a_pattern_and_the_first_project_in_alphabetical_order_wins() {
        // `z_id` is after `a_pattern`, but an id agrees before each pattern.
        let schema = schema_of(&config_with_workspaces([
            ("a_pattern", &["/p/*"]),
            ("z_id", &["/p/wt"]),
        ]));
        assert_eq!(schema.project_for_workspace("/p/wt"), Some("z_id"));
        assert_eq!(schema.project_for_workspace("/p/wt/x"), Some("a_pattern"));

        // `zeta` is in the config before `alpha`, but `alpha` is first in the alphabetical
        // order.
        let schema = schema_of(&config_with_workspaces([
            ("zeta", &["/p/*"]),
            ("alpha", &["/p/wt/*"]),
        ]));
        assert_eq!(schema.project_for_workspace("/p/wt/x"), Some("alpha"));
    }

    #[test]
    fn validate_fields_rejects_an_unknown_field() {
        let schema = schema_of(&Config::default());
        let error = schema
            .validate_fields(
                Kind::Task,
                &json!({ "estimate": 3 }).as_object().unwrap().clone(),
            )
            .expect_err("estimate is not a field of a task");
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert_eq!(error.details, json!({ "field": "fields.estimate" }));
        assert!(error.message.contains("estimate"), "{}", error.message);

        // A field of another kind is unknown.
        let error = schema
            .validate_fields(
                Kind::Task,
                &json!({ "phase": 1 }).as_object().unwrap().clone(),
            )
            .expect_err("phase is a field of a plan");
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(error.message.contains("phase"));
    }

    #[test]
    fn validate_fields_rejects_a_wrong_type() {
        let mut config = config_with(
            Kind::Task,
            vec![custom_field(
                "steps",
                FieldType::List(Box::new(FieldType::Integer)),
            )],
            Vec::new(),
        );
        config.kinds.insert(
            Kind::Ticket,
            KindConfig {
                fields: vec![custom_field("parent", FieldType::ItemRef)],
                statuses: Vec::new(),
            },
        );
        config.kinds.insert(
            Kind::Doc,
            KindConfig {
                fields: vec![custom_field(
                    "size",
                    FieldType::Enum {
                        values: vec!["S".to_string(), "M".to_string()],
                    },
                )],
                statuses: Vec::new(),
            },
        );
        let schema = schema_of(&config);

        let cases = [
            (
                Kind::Task,
                json!({ "priority": 3 }),
                "The field priority of a task takes one of the values High, Normal, Low",
            ),
            (
                Kind::Task,
                json!({ "priority": "Urgent" }),
                "The field priority of a task takes one of the values High, Normal, Low",
            ),
            (
                Kind::Task,
                json!({ "priority": ["High"] }),
                "The field priority of a task takes one of the values High, Normal, Low",
            ),
            (
                Kind::Task,
                json!({ "steps": "one" }),
                "The field steps of a task takes a list; each item takes an integer",
            ),
            (
                Kind::Task,
                json!({ "steps": [1, "two"] }),
                "The field steps of a task takes a list; each item takes an integer",
            ),
            (
                Kind::Plan,
                json!({ "phase": "two" }),
                "The field phase of a plan takes an integer",
            ),
            (
                Kind::Plan,
                json!({ "phase": 1.5 }),
                "The field phase of a plan takes an integer",
            ),
            (
                Kind::Plan,
                json!({ "approved_at": 20261126 }),
                "The field approved_at of a plan takes a string",
            ),
            (
                Kind::Memory,
                json!({ "code_paths": "src" }),
                "The field code_paths of a memory takes a list; each item takes a string",
            ),
            (
                Kind::Memory,
                json!({ "code_paths": [null, 7] }),
                "The field code_paths of a memory takes a list; each item takes a string",
            ),
            (
                Kind::Ticket,
                json!({ "parent": "7" }),
                "The field parent of a ticket takes an integer: the id of an item",
            ),
            (
                Kind::Ticket,
                json!({ "parent": 7.5 }),
                "The field parent of a ticket takes an integer: the id of an item",
            ),
            (
                Kind::Doc,
                json!({ "size": "L" }),
                "The field size of a doc takes one of the values S, M",
            ),
            (
                Kind::Doc,
                json!({ "url": 5 }),
                "The field url of a doc takes a string",
            ),
        ];
        for (kind, fields, expected) in cases {
            let fields = fields.as_object().unwrap().clone();
            let error = schema
                .validate_fields(kind, &fields)
                .expect_err("the value has a wrong type");
            assert_eq!(error.code, ErrorCode::InvalidArgument, "{expected}");
            assert_eq!(error.message, expected);
        }

        // The values that agree with the types.
        let good = [
            (Kind::Task, json!({ "priority": "High", "steps": [1, 2] })),
            (Kind::Task, json!({ "priority": null, "steps": [] })),
            (
                Kind::Plan,
                json!({ "phase": 2, "approved_at": "2026-11-26" }),
            ),
            (Kind::Memory, json!({ "code_paths": ["src", "crates"] })),
            (
                Kind::Ticket,
                json!({ "key": "PRINTER-2256", "url": "https://example.invalid", "parent": 7 }),
            ),
            (Kind::Doc, json!({ "size": "M", "summary": "" })),
            (Kind::Pr, json!({ "number": 12, "merged_at": null })),
            (Kind::Branch, json!({})),
        ];
        for (kind, fields) in good {
            let fields = fields.as_object().unwrap().clone();
            assert!(
                schema.validate_fields(kind, &fields).is_ok(),
                "the fields of a {} agree with the types",
                kind.as_str()
            );
        }
    }

    #[test]
    fn validate_fields_rejects_a_required_field_that_is_empty() {
        let config = config_with(
            Kind::Task,
            vec![FieldConfig {
                name: "area".to_string(),
                type_: FieldType::Text,
                required: true,
            }],
            Vec::new(),
        );
        let schema = schema_of(&config);

        for fields in [
            json!({}),
            json!({ "priority": "Low" }),
            json!({ "area": "" }),
            json!({ "area": null }),
        ] {
            let fields = fields.as_object().unwrap().clone();
            let error = schema
                .validate_fields(Kind::Task, &fields)
                .expect_err("area is required");
            assert_eq!(error.code, ErrorCode::InvalidArgument);
            assert_eq!(error.details, json!({ "field": "fields.area" }));
            assert_eq!(error.message, "The field area of a task is required");
        }

        let fields = json!({ "area": "auth", "priority": "Low" });
        assert!(
            schema
                .validate_fields(Kind::Task, fields.as_object().unwrap())
                .is_ok()
        );

        // A built-in field is never required: an empty value is correct.
        let schema = schema_of(&Config::default());
        let fields = json!({ "priority": "" });
        assert!(
            schema
                .validate_fields(Kind::Task, fields.as_object().unwrap())
                .is_ok()
        );
    }

    #[test]
    fn validate_fields_rejects_an_enum_value_that_is_not_allowed() {
        let schema = schema_of(&Config::default());
        let error = schema
            .validate_fields(
                Kind::Task,
                &json!({ "priority": "Urgent" }).as_object().unwrap().clone(),
            )
            .expect_err("Urgent is not a value of priority");
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert_eq!(error.details, json!({ "field": "fields.priority" }));
        assert_eq!(
            error.message,
            "The field priority of a task takes one of the values High, Normal, Low"
        );
        for value in ["High", "Normal", "Low"] {
            let fields = json!({ "priority": value });
            assert!(
                schema
                    .validate_fields(Kind::Task, fields.as_object().unwrap())
                    .is_ok(),
                "{value} is a value of priority"
            );
        }
    }
}
