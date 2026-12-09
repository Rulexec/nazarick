//! The command `describe`.

use std::fmt::Display;
use std::io::Write;

use nazarick_app::api::{Api, Auth};
use nazarick_app::dto::{DescribeField, DescribeOutput};
use nazarick_core::error::Result;
use nazarick_core::model::Kind;

use crate::commands::print_answer;

/// Prints what this Nazarick knows: the kinds, the relation types, the projects.
pub fn describe(api: &dyn Api, out: &mut dyn Write, json: bool) -> Result<()> {
    let output = api.describe(&Auth::Human)?;
    print_answer(&output, describe_text, json, out)
}

/// The text form of the answer of `describe`. It has no line break at its end.
pub fn describe_text(output: &DescribeOutput) -> String {
    let mut lines = vec![format!("nazarick {}", output.version), String::new()];

    lines.push("Kinds:".to_string());
    for kind in &output.kinds {
        let mut line = format!("  {}: {}", kind.name.as_str(), comma(&kind.statuses));
        if !kind.terminal.is_empty() {
            line.push_str(&format!(" (archived: {})", comma(&kind.terminal)));
        }
        lines.push(line);
        for field in &kind.fields {
            lines.push(format!(
                "      {}: {}{}",
                field.name,
                field_type(field),
                if field.required { " *" } else { "" }
            ));
        }
    }

    lines.push(String::new());
    lines.push("Relation types:".to_string());
    for relation_type in &output.relation_types {
        lines.push(format!(
            "  {}: {} -> {}",
            relation_type.name,
            comma(&kinds(&relation_type.from)),
            comma(&kinds(&relation_type.to))
        ));
    }

    lines.push(String::new());
    if output.projects.is_empty() {
        lines.push("Projects: none".to_string());
    } else {
        lines.push("Projects:".to_string());
        for project in &output.projects {
            // A project that refuses the reads without an identity says it.
            let anonymous = if project.anonymous_reads {
                ""
            } else {
                "; no anonymous reads"
            };
            lines.push(format!(
                "  {}: trunk {}; workspaces: {}{anonymous}",
                project.name,
                project.trunk,
                comma(&project.workspaces)
            ));
        }
    }

    lines.push(String::new());
    lines.push("CLI:".to_string());
    for group in &output.cli {
        lines.push(format!("  {}: {}", group.group, comma(&group.commands)));
    }

    lines.join("\n")
}

/// The type of a field as the DTO gives it: `text`, `url`, `enum: a, b`.
fn field_type(field: &DescribeField) -> String {
    match &field.values {
        Some(values) if !values.is_empty() => format!("{}: {}", field.type_, comma(values)),
        _ => field.type_.clone(),
    }
}

/// The names of the kinds.
fn kinds(kinds: &[Kind]) -> Vec<&'_ str> {
    kinds.iter().map(Kind::as_str).collect()
}

/// The items, separated by a comma and a space.
fn comma<T: Display>(items: &[T]) -> String {
    items
        .iter()
        .map(T::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use nazarick_app::dto::{
        DescribeCli, DescribeDefaults, DescribeKind, DescribeProject, DescribeRelationType,
    };
    use nazarick_core::model::Status;

    /// A status from its name.
    fn status(name: &str) -> Status {
        Status(name.to_string())
    }

    /// An answer of `describe` with one kind of three fields: a required one, an enumeration
    /// and a plain one.
    fn sample() -> DescribeOutput {
        DescribeOutput {
            version: "0.1.0".to_string(),
            kinds: vec![DescribeKind {
                name: Kind::Task,
                statuses: vec![status("Open"), status("Done")],
                terminal: vec![status("Done")],
                fields: vec![
                    DescribeField {
                        name: "title".to_string(),
                        type_: "text".to_string(),
                        required: true,
                        values: None,
                    },
                    DescribeField {
                        name: "priority".to_string(),
                        type_: "enum".to_string(),
                        required: false,
                        values: Some(vec!["low".to_string(), "high".to_string()]),
                    },
                    DescribeField {
                        name: "link".to_string(),
                        type_: "url".to_string(),
                        required: false,
                        values: None,
                    },
                ],
            }],
            relation_types: vec![DescribeRelationType {
                name: "blocks".to_string(),
                from: vec![Kind::Task],
                to: vec![Kind::Task, Kind::Plan],
            }],
            projects: vec![DescribeProject {
                name: "demo".to_string(),
                trunk: "main".to_string(),
                workspaces: vec!["ws".to_string()],
                anonymous_reads: true,
            }],
            defaults: DescribeDefaults {
                trunks: vec!["main".to_string()],
            },
            tools: vec![],
            cli: vec![DescribeCli {
                group: "identity".to_string(),
                commands: vec!["identity issue".to_string(), "identity whoami".to_string()],
            }],
        }
    }

    #[test]
    fn describe_text_has_the_parts() {
        let text = describe_text(&sample());
        let lines: Vec<&str> = text.lines().collect();
        for title in [
            "nazarick 0.1.0",
            "Kinds:",
            "Relation types:",
            "Projects:",
            "CLI:",
        ] {
            assert!(lines.contains(&title), "no line {title:?} in {lines:?}");
        }
        assert!(lines.contains(&"  task: Open, Done (archived: Done)"));
        assert!(lines.contains(&"  blocks: task -> task, plan"));
        assert!(lines.contains(&"  demo: trunk main; workspaces: ws"));
        assert!(lines.contains(&"  identity: identity issue, identity whoami"));
    }

    #[test]
    fn describe_text_marks_the_required_field_only() {
        let text = describe_text(&sample());
        assert!(text.contains("\n      title: text *\n"));
        assert!(text.contains("\n      priority: enum: low, high\n"));
        assert!(text.contains("\n      link: url\n"));
        assert_eq!(text.matches(" *\n").count(), 1);
    }

    #[test]
    fn describe_text_has_one_line_for_no_project() {
        let mut output = sample();
        output.projects.clear();
        let text = describe_text(&output);
        assert!(text.contains("\nProjects: none\n"));
        assert!(!text.contains("Projects:\n"));
    }

    #[test]
    fn describe_text_names_the_project_that_refuses_the_reads_without_an_identity() {
        let mut output = sample();
        output.projects[0].anonymous_reads = false;
        let text = describe_text(&output);
        assert!(text.contains("\n  demo: trunk main; workspaces: ws; no anonymous reads\n"));
        assert!(!text.contains("\n  demo: trunk main; workspaces: ws\n"));
    }
}
