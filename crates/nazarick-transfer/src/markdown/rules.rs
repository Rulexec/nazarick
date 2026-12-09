//! The rules of a file of a `markdown` source (FR-44): the title, the project, the status
//! and the fields. Each rule is a pure function: it reads the frontmatter, the blocks and
//! the relative path, and gives its value with the code of its note.

use globset::{GlobBuilder, GlobMatcher};
use nazarick_core::config::{FieldFrom, ProjectRule, StatusGlob, StatusRule, TitleRule};
use nazarick_core::model::{FieldType, Kind, Status};
use nazarick_core::schema::Schema;
use serde_json::{Number, Value};

use crate::frontmatter::Frontmatter;

/// The code of the note of the title that comes from the file name.
pub const TITLE_FROM_FILENAME: &str = "title_from_filename";
/// The code of the note of a project that is not configured.
pub const UNKNOWN_PROJECT: &str = "unknown_project";
/// The code of the note of a status that is not a status of the kind.
pub const UNKNOWN_STATUS: &str = "unknown_status";
/// The code of the note of a field that the file does not have.
pub const FIELD_MISSING: &str = "field_missing";
/// The code of the note of a value that does not convert.
pub const FIELD_SKIPPED: &str = "field_skipped";

/// The result of a rule: the value, and the code of the note when the rule did not get the
/// value in its first form.
pub type WithNote<T> = (T, Option<&'static str>);

/// Gives the title of the file.
///
/// - `FirstH1`: the text of the first heading of level 1 in `blocks`. With no such heading,
///   the file name stem `stem`, with the note `title_from_filename`.
/// - `Filename`: `stem`.
/// - `FromField`: the frontmatter key. With no key, `stem`, with the note.
///
/// A title that is empty after the trim takes `stem`.
pub fn title_rule(
    rule: &TitleRule,
    blocks: &[nazarick_core::blocks::BlockDraft],
    frontmatter: &Frontmatter,
    stem: &str,
) -> WithNote<String> {
    let from_filename = || (stem.to_string(), Some(TITLE_FROM_FILENAME));
    let (title, note) = match rule {
        TitleRule::Filename => (stem.to_string(), None),
        TitleRule::FirstH1 => {
            let heading = blocks
                .iter()
                .find(|block| {
                    block.kind == nazarick_core::model::BlockKind::Heading
                        && block.markdown.trim_start().starts_with("# ")
                })
                .map(|block| nazarick_core::blocks::heading_text(&block.markdown));
            match heading {
                Some(title) => (title, None),
                None => return from_filename(),
            }
        }
        TitleRule::FromField(key) => match text_of(frontmatter.get(key)) {
            Some(title) => (title, None),
            None => return from_filename(),
        },
    };
    if title.trim().is_empty() {
        return from_filename();
    }
    (title.trim().to_string(), note)
}

/// Gives the project of the file. `is_project` tells if a name is a configured project.
///
/// - `None`: no project.
/// - `FirstFolder`: the first directory of the relative path `rel_path`. No directory: no
///   project.
/// - `Fixed`: the name.
/// - `FromField`: the frontmatter key. A value that is not a configured project gives no
///   project, with the note `unknown_project`.
pub fn project_rule(
    rule: &ProjectRule,
    frontmatter: &Frontmatter,
    rel_path: &str,
    is_project: impl Fn(&str) -> bool,
) -> WithNote<Option<String>> {
    match rule {
        ProjectRule::None => (None, None),
        ProjectRule::FirstFolder => (first_folder(rel_path), None),
        ProjectRule::Fixed(name) => (Some(name.clone()), None),
        ProjectRule::FromField(key) => match text_of(frontmatter.get(key)) {
            None => (None, None),
            Some(name) if is_project(&name) => (Some(name), None),
            Some(_) => (None, Some(UNKNOWN_PROJECT)),
        },
    }
}

/// The first directory of the relative path, or `None` when the file is at the root.
fn first_folder(rel_path: &str) -> Option<String> {
    rel_path
        .split_once('/')
        .map(|(first, _)| first.to_string())
        .filter(|first| !first.is_empty())
}

/// Gives the status of the file.
///
/// - `Default`: the first status of the kind.
/// - `ByGlob`: the status of the first glob that agrees with the relative path `rel_path`.
///   With no glob that agrees, the default.
/// - `FromField`: the frontmatter key. A value that is not a status of the kind gives the
///   default, with the note `unknown_status`.
pub fn status_rule(
    rule: &StatusRule,
    frontmatter: &Frontmatter,
    rel_path: &str,
    schema: &Schema,
    kind: Kind,
) -> WithNote<Status> {
    let default = || (schema.first_status(kind).clone(), None);
    match rule {
        StatusRule::Default => default(),
        StatusRule::ByGlob(globs) => {
            for glob in globs {
                if glob_agrees(glob, rel_path) {
                    return (glob.status.clone(), None);
                }
            }
            default()
        }
        StatusRule::FromField(key) => match text_of(frontmatter.get(key)) {
            None => default(),
            Some(name) => {
                let status = Status(name);
                if schema.statuses(kind).contains(&status) {
                    (status, None)
                } else {
                    let (status, _) = default();
                    (status, Some(UNKNOWN_STATUS))
                }
            }
        },
    }
}

/// `true` when the glob of `glob` agrees with the relative path `rel_path`. A glob that is
/// not valid agrees with no path.
fn glob_agrees(glob: &StatusGlob, rel_path: &str) -> bool {
    let matcher: Option<GlobMatcher> = GlobBuilder::new(&glob.glob)
        .literal_separator(true)
        .build()
        .ok()
        .map(|glob| glob.compile_matcher());
    matcher.is_some_and(|matcher| matcher.is_match(rel_path))
}

/// The result of [`field_rule`] for one field.
#[derive(Debug, Clone, PartialEq)]
pub enum FieldValue {
    /// The value, as a JSON value of the type of the field.
    Found(Value),
    /// The frontmatter and the tables have no key `label`.
    Missing,
    /// The value does not convert to the type of the field. The string is the reason.
    Skipped(String),
}

/// Reads one field of the file (FR-44, "Fields").
///
/// 1. The frontmatter has the key `from`. Take that value.
/// 2. Else, `rows` (the rows of the two-column tables of the body) has a row whose first
///    cell is `from`, with no difference of case. Take the text of the second cell of the
///    first row that agrees.
/// 3. Else, [`FieldValue::Missing`].
///
/// The value converts to the type `type_`. A value that does not convert gives
/// [`FieldValue::Skipped`] with the reason.
pub fn field_rule(
    from: &FieldFrom,
    type_: &FieldType,
    frontmatter: &Frontmatter,
    rows: &[(String, String)],
) -> FieldValue {
    if let Some(value) = frontmatter.get(&from.from) {
        return convert_frontmatter(type_, value);
    }
    let label = from.from.trim().to_lowercase();
    let row = rows
        .iter()
        .find(|(first, _)| first.trim().to_lowercase() == label);
    match row {
        Some((_, second)) => convert_cell(type_, second),
        None => FieldValue::Missing,
    }
}

/// The text of a value of the frontmatter that is a string.
fn text_of(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::to_string)
}
/// Makes the value of a field that does not convert, with the reason.
fn skipped(reason: impl Into<String>) -> FieldValue {
    FieldValue::Skipped(reason.into())
}

/// Converts a value of the frontmatter to the type of the field.
fn convert_frontmatter(type_: &FieldType, value: &Value) -> FieldValue {
    match type_ {
        FieldType::Text | FieldType::Date | FieldType::Url | FieldType::Enum { .. } => {
            match value.as_str() {
                Some(text) => convert_text(type_, text),
                None => skipped(format!("`{value}` is not a string")),
            }
        }
        FieldType::Integer | FieldType::ItemRef => match integer_of(value) {
            Some(number) => FieldValue::Found(Value::Number(Number::from(number))),
            None => skipped(format!("`{value}` is not an integer")),
        },
        FieldType::Number => match number_of(value) {
            Some(number) => match Number::from_f64(number) {
                Some(number) => FieldValue::Found(Value::Number(number)),
                None => skipped(format!("`{value}` is not a number")),
            },
            None => skipped(format!("`{value}` is not a number")),
        },
        FieldType::List(inner) => match value {
            Value::Array(items) => {
                for item in items {
                    if let FieldValue::Skipped(reason) = convert_frontmatter(inner, item) {
                        return skipped(reason);
                    }
                }
                FieldValue::Found(value.clone())
            }
            // A string is a list with one element.
            Value::String(text) => {
                let one = convert_frontmatter(inner, &Value::String(text.clone()));
                match one {
                    FieldValue::Found(item) => FieldValue::Found(Value::Array(vec![item])),
                    other => other,
                }
            }
            _ => skipped(format!("`{value}` is not a list")),
        },
    }
}

/// The integer of a JSON value: an integer, a number with no decimal part, or a string
/// with an integer.
fn integer_of(value: &Value) -> Option<i64> {
    if let Some(number) = value.as_i64() {
        return Some(number);
    }
    if let Some(number) = value.as_u64() {
        return i64::try_from(number).ok();
    }
    let number = number_of(value)?;
    (number.fract() == 0.0 && number.abs() < i64::MAX as f64).then_some(number as i64)
}

/// Converts the text of a table cell to the type of the field.
fn convert_cell(type_: &FieldType, text: &str) -> FieldValue {
    let text = text.trim();
    let not = |what: &str| skipped(format!("`{text}` is not {what}"));
    match type_ {
        FieldType::Text => FieldValue::Found(Value::String(text.to_string())),
        FieldType::Date => FieldValue::Found(Value::String(text.to_string())),
        FieldType::Url | FieldType::Enum { .. } => convert_text(type_, text),
        FieldType::Integer | FieldType::ItemRef => integer_of(&Value::String(text.to_string()))
            .map(|number| FieldValue::Found(Value::Number(Number::from(number))))
            .unwrap_or_else(|| not("an integer")),
        FieldType::Number => text
            .parse::<f64>()
            .ok()
            .and_then(Number::from_f64)
            .map(|number| FieldValue::Found(Value::Number(number)))
            .unwrap_or_else(|| not("a number")),
        FieldType::List(inner) => {
            let mut items = Vec::new();
            for part in text
                .split([',', ';'])
                .map(str::trim)
                .filter(|part| !part.is_empty())
            {
                match convert_cell(inner, part) {
                    FieldValue::Found(item) => items.push(item),
                    FieldValue::Skipped(reason) => return skipped(reason),
                    FieldValue::Missing => {}
                }
            }
            FieldValue::Found(Value::Array(items))
        }
    }
}
fn convert_text(type_: &FieldType, text: &str) -> FieldValue {
    let agrees = match type_ {
        FieldType::Date => is_date(text),
        FieldType::Url => text.starts_with("http://") || text.starts_with("https://"),
        FieldType::Enum { values } => values.iter().any(|value| value == text),
        _ => true,
    };
    if !agrees {
        return skipped(format!(
            "`{text}` is not a value of the type {}",
            type_name(type_)
        ));
    }
    FieldValue::Found(Value::String(text.to_string()))
}

/// The number of a JSON value: a number, or a string with a number.
fn number_of(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|text| text.trim().parse().ok()))
}

/// `true` when the text is `YYYY-MM-DD` or a time RFC 3339.
fn is_date(text: &str) -> bool {
    match text.split_once('T') {
        None => is_calendar_date(text),
        Some((date, time)) => is_calendar_date(date) && !time.trim().is_empty(),
    }
}

/// `true` when the text is a calendar date `YYYY-MM-DD` with 4, 2 and 2 digits.
fn is_calendar_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    let digits = |range: std::ops::Range<usize>| bytes[range].iter().all(u8::is_ascii_digit);
    bytes.len() == 10
        && digits(0..4)
        && bytes[4] == b'-'
        && digits(5..7)
        && bytes[7] == b'-'
        && digits(8..10)
}

/// The name of the type, as in the config.
fn type_name(type_: &FieldType) -> &'static str {
    match type_ {
        FieldType::Text => "text",
        FieldType::Integer => "integer",
        FieldType::Number => "number",
        FieldType::Date => "date",
        FieldType::Enum { .. } => "enum",
        FieldType::Url => "url",
        FieldType::ItemRef => "item_ref",
        FieldType::List(_) => "list",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nazarick_core::blocks::parse_blocks;
    use nazarick_core::config::{Config, FieldConfig, KindConfig, ProjectConfig, StatusConfig};
    use serde_json::json;

    fn frontmatter(entries: &[(&str, Value)]) -> Frontmatter {
        let mut frontmatter = Frontmatter::new();
        for (key, value) in entries {
            frontmatter.insert(key, value.clone());
        }
        frontmatter
    }

    fn h1(text: &str) -> String {
        title_rule(
            &TitleRule::FirstH1,
            &parse_blocks(text),
            &Frontmatter::new(),
            "stem",
        )
        .0
    }

    // The title.

    #[test]
    fn the_title_is_the_first_heading_of_level_one() {
        assert_eq!(h1("## Second\n\n# *Real* title\n\n# Other\n"), "Real title");
        assert_eq!(h1("# Title"), "Title");
    }

    #[test]
    fn a_file_with_no_h1_gives_the_file_name_stem_and_the_note() {
        let (title, note) = title_rule(
            &TitleRule::FirstH1,
            &parse_blocks("## Second\n\nText."),
            &Frontmatter::new(),
            "my-note",
        );
        assert_eq!(title, "my-note");
        assert_eq!(note, Some("title_from_filename"));
        let (title, note) = title_rule(
            &TitleRule::FirstH1,
            &parse_blocks("Text only."),
            &Frontmatter::new(),
            "my-note",
        );
        assert_eq!(
            (title.as_str(), note),
            ("my-note", Some("title_from_filename"))
        );
    }

    #[test]
    fn a_title_from_the_frontmatter_and_a_title_from_the_file_name() {
        let fm = frontmatter(&[("name", json!("From the key"))]);
        assert_eq!(
            title_rule(&TitleRule::FromField("name".into()), &[], &fm, "stem"),
            ("From the key".to_string(), None)
        );
        assert_eq!(
            title_rule(
                &TitleRule::FromField("name".into()),
                &[],
                &Frontmatter::new(),
                "stem"
            ),
            ("stem".to_string(), Some("title_from_filename"))
        );
        assert_eq!(
            title_rule(&TitleRule::Filename, &parse_blocks("# H1"), &fm, "stem"),
            ("stem".to_string(), None)
        );
        let blank = frontmatter(&[("name", json!("  "))]);
        assert_eq!(
            title_rule(&TitleRule::FromField("name".into()), &[], &blank, "stem"),
            ("stem".to_string(), Some("title_from_filename")),
            "a title that is empty after the trim takes the file name stem"
        );
    }

    // The project.

    fn is_project(name: &str) -> bool {
        name == "nazarick"
    }

    #[test]
    fn the_project_has_four_forms() {
        let fm = frontmatter(&[("project", json!("nazarick"))]);
        assert_eq!(
            project_rule(&ProjectRule::None, &fm, "a/b.md", is_project),
            (None, None)
        );
        assert_eq!(
            project_rule(&ProjectRule::FirstFolder, &fm, "plans/alpha.md", is_project),
            (Some("plans".to_string()), None)
        );
        assert_eq!(
            project_rule(&ProjectRule::FirstFolder, &fm, "alpha.md", is_project),
            (None, None),
            "no directory: no project"
        );
        assert_eq!(
            project_rule(
                &ProjectRule::Fixed("nazarick".into()),
                &fm,
                "alpha.md",
                is_project
            ),
            (Some("nazarick".to_string()), None)
        );
        assert_eq!(
            project_rule(
                &ProjectRule::FromField("project".into()),
                &fm,
                "alpha.md",
                is_project
            ),
            (Some("nazarick".to_string()), None)
        );
    }

    #[test]
    fn an_unknown_frontmatter_project_gives_no_project_and_the_note() {
        let fm = frontmatter(&[("project", json!("other"))]);
        assert_eq!(
            project_rule(
                &ProjectRule::FromField("project".into()),
                &fm,
                "a.md",
                is_project
            ),
            (None, Some("unknown_project"))
        );
        let none = frontmatter(&[("project", json!(null))]);
        assert_eq!(
            project_rule(
                &ProjectRule::FromField("project".into()),
                &none,
                "a.md",
                is_project
            ),
            (None, None)
        );
    }

    // The status.

    /// A schema with the project `nazarick`, the custom status `Review` of a task, and three
    /// custom fields of a plan.
    fn test_config() -> Config {
        let mut config = Config::default();
        config.projects.insert(
            "nazarick".to_string(),
            ProjectConfig {
                trunk: "main".to_string(),
                workspaces: Vec::new(),
                ..ProjectConfig::default()
            },
        );
        config.kinds.insert(
            Kind::Task,
            KindConfig {
                fields: Vec::new(),
                statuses: vec![StatusConfig {
                    name: "Review".to_string(),
                    after: Some(Status("Implementation".to_string())),
                    terminal: false,
                }],
            },
        );
        config.kinds.insert(
            Kind::Plan,
            KindConfig {
                fields: vec![
                    FieldConfig {
                        name: "owner".to_string(),
                        type_: FieldType::Text,
                        required: false,
                    },
                    FieldConfig {
                        name: "ratio".to_string(),
                        type_: FieldType::Number,
                        required: false,
                    },
                    FieldConfig {
                        name: "state".to_string(),
                        type_: FieldType::Enum {
                            values: vec!["Draft".to_string(), "Final".to_string()],
                        },
                        required: false,
                    },
                    FieldConfig {
                        name: "home".to_string(),
                        type_: FieldType::Url,
                        required: false,
                    },
                    FieldConfig {
                        name: "parent".to_string(),
                        type_: FieldType::ItemRef,
                        required: false,
                    },
                    FieldConfig {
                        name: "labels".to_string(),
                        type_: FieldType::List(Box::new(FieldType::Text)),
                        required: false,
                    },
                ],
                statuses: Vec::new(),
            },
        );
        config
    }

    fn schema() -> Schema {
        Schema::build(&test_config()).expect("the config gives a schema")
    }

    fn globs(entries: &[(&str, &str)]) -> StatusRule {
        StatusRule::ByGlob(
            entries
                .iter()
                .map(|(glob, status)| StatusGlob {
                    glob: glob.to_string(),
                    status: Status(status.to_string()),
                })
                .collect(),
        )
    }

    #[test]
    fn the_status_has_three_forms() {
        let fm = frontmatter(&[("state", json!("Cancelled"))]);
        let schema = schema();
        assert_eq!(
            status_rule(&StatusRule::Default, &fm, "a.md", &schema, Kind::Task).0,
            Status("Initial".to_string()),
            "the default is the first status of the kind"
        );
        let rule = globs(&[("archive/**", "Archived"), ("tasks/**", "InProgress")]);
        assert_eq!(
            status_rule(&rule, &fm, "archive/old.md", &schema, Kind::Task).0,
            Status("Archived".to_string())
        );
        assert_eq!(
            status_rule(&rule, &fm, "other/old.md", &schema, Kind::Task).0,
            Status("Initial".to_string()),
            "no glob that agrees: the default"
        );
        assert_eq!(
            status_rule(
                &StatusRule::FromField("state".into()),
                &fm,
                "a.md",
                &schema,
                Kind::Task
            ),
            (Status("Cancelled".to_string()), None)
        );
    }

    #[test]
    fn the_first_glob_that_agrees_wins() {
        let rule = globs(&[("tasks/**", "InProgress"), ("tasks/urgent.md", "Completed")]);
        let (status, note) = status_rule(
            &rule,
            &Frontmatter::new(),
            "tasks/urgent.md",
            &schema(),
            Kind::Task,
        );
        assert_eq!(status, Status("InProgress".to_string()));
        assert_eq!(note, None);
        let rule = globs(&[("*.md", "Completed")]);
        assert_eq!(
            status_rule(
                &rule,
                &Frontmatter::new(),
                "sub/a.md",
                &schema(),
                Kind::Task
            )
            .0,
            Status("Initial".to_string()),
            "a glob does not cross a directory"
        );
    }

    #[test]
    fn an_unknown_status_gives_the_default_and_the_note() {
        let fm = frontmatter(&[("state", json!("Nope"))]);
        assert_eq!(
            status_rule(
                &StatusRule::FromField("state".into()),
                &fm,
                "a.md",
                &schema(),
                Kind::Task
            ),
            (Status("Initial".to_string()), Some("unknown_status"))
        );
        assert_eq!(
            status_rule(
                &StatusRule::FromField("state".into()),
                &Frontmatter::new(),
                "a.md",
                &schema(),
                Kind::Task
            ),
            (Status("Initial".to_string()), None)
        );
    }

    // The fields.

    fn from(label: &str) -> FieldFrom {
        FieldFrom {
            from: label.to_string(),
        }
    }

    fn found(value: FieldValue) -> Value {
        match value {
            FieldValue::Found(value) => value,
            other => panic!("the value does not convert: {other:?}"),
        }
    }

    #[test]
    fn a_value_comes_from_the_frontmatter_or_from_a_two_column_table() {
        let fm = frontmatter(&[("owner", json!("Alice"))]);
        assert_eq!(
            found(field_rule(&from("owner"), &FieldType::Text, &fm, &[])),
            json!("Alice")
        );
        // The key of the frontmatter is exact; the step 2 compares with no case.
        assert_eq!(
            field_rule(
                &from("owner"),
                &FieldType::Text,
                &frontmatter(&[("Owner", json!("Alice"))]),
                &[]
            ),
            FieldValue::Missing
        );
        let rows = [("owner".to_string(), "Bob".to_string())];
        assert_eq!(
            found(field_rule(
                &from("owner"),
                &FieldType::Text,
                &Frontmatter::new(),
                &rows
            )),
            json!("Bob")
        );
        assert_eq!(
            field_rule(&from("owner"), &FieldType::Text, &Frontmatter::new(), &[]),
            FieldValue::Missing,
            "a label that the file does not have"
        );
    }

    #[test]
    fn each_type_converts_from_the_frontmatter() {
        let fm = frontmatter(&[
            ("phase", json!(3)),
            ("phase text", json!("4")),
            ("ratio", json!(1.5)),
            ("date", json!("2026-11-28")),
            ("time", json!("2026-11-28T10:00:00Z")),
            ("state", json!("Final")),
            ("home", json!("https://example.com")),
            ("parent", json!("7")),
            ("labels", json!(["a", "b"])),
            ("labels text", json!("one")),
        ]);
        let integer = FieldType::Integer;
        assert_eq!(
            found(field_rule(&from("phase"), &integer, &fm, &[])),
            json!(3)
        );
        assert_eq!(
            found(field_rule(&from("phase text"), &integer, &fm, &[])),
            json!(4)
        );
        assert_eq!(
            found(field_rule(&from("ratio"), &FieldType::Number, &fm, &[])),
            json!(1.5)
        );
        assert_eq!(
            found(field_rule(&from("date"), &FieldType::Date, &fm, &[])),
            json!("2026-11-28")
        );
        assert_eq!(
            found(field_rule(&from("time"), &FieldType::Date, &fm, &[])),
            json!("2026-11-28T10:00:00Z")
        );
        assert_eq!(
            found(field_rule(
                &from("state"),
                &FieldType::Enum {
                    values: vec!["Draft".into(), "Final".into()]
                },
                &fm,
                &[]
            )),
            json!("Final")
        );
        assert_eq!(
            found(field_rule(&from("home"), &FieldType::Url, &fm, &[])),
            json!("https://example.com")
        );
        assert_eq!(
            found(field_rule(&from("parent"), &FieldType::ItemRef, &fm, &[])),
            json!(7)
        );
        let list = FieldType::List(Box::new(FieldType::Text));
        assert_eq!(
            found(field_rule(&from("labels"), &list, &fm, &[])),
            json!(["a", "b"])
        );
        assert_eq!(
            found(field_rule(&from("labels text"), &list, &fm, &[])),
            json!(["one"])
        );
    }

    #[test]
    fn each_type_converts_from_a_table_cell() {
        let fm = Frontmatter::new();
        let rows = [
            ("ratio".to_string(), " 2.5 ".to_string()),
            ("date".to_string(), "2026-11-28".to_string()),
            ("state".to_string(), "Draft".to_string()),
            ("home".to_string(), "http://example.com".to_string()),
            ("parent".to_string(), "12".to_string()),
            ("labels".to_string(), "a, b;c".to_string()),
        ];
        assert_eq!(
            found(field_rule(&from("ratio"), &FieldType::Number, &fm, &rows)),
            json!(2.5)
        );
        assert_eq!(
            found(field_rule(&from("date"), &FieldType::Date, &fm, &rows)),
            json!("2026-11-28")
        );
        assert_eq!(
            found(field_rule(
                &from("state"),
                &FieldType::Enum {
                    values: vec!["Draft".into()]
                },
                &fm,
                &rows
            )),
            json!("Draft")
        );
        assert_eq!(
            found(field_rule(&from("home"), &FieldType::Url, &fm, &rows)),
            json!("http://example.com")
        );
        assert_eq!(
            found(field_rule(&from("parent"), &FieldType::ItemRef, &fm, &rows)),
            json!(12)
        );
        assert_eq!(
            found(field_rule(
                &from("labels"),
                &FieldType::List(Box::new(FieldType::Text)),
                &fm,
                &rows
            )),
            json!(["a", "b", "c"])
        );
    }

    #[test]
    fn a_value_that_does_not_convert_is_skipped_with_the_reason() {
        let fm = frontmatter(&[
            ("phase", json!("three")),
            ("half", json!(2.5)),
            ("date", json!("28 November")),
            ("state", json!("Nope")),
            ("home", json!("ftp://example.com")),
            ("parent", json!("7.5")),
            ("labels", json!([1])),
        ]);
        let cases: [(&str, FieldType); 7] = [
            ("phase", FieldType::Integer),
            ("half", FieldType::ItemRef),
            ("date", FieldType::Date),
            ("state", FieldType::Enum { values: vec![] }),
            ("home", FieldType::Url),
            ("parent", FieldType::ItemRef),
            ("labels", FieldType::List(Box::new(FieldType::Text))),
        ];
        for (label, type_) in cases {
            match field_rule(&from(label), &type_, &fm, &[]) {
                FieldValue::Skipped(reason) => assert!(!reason.is_empty()),
                other => panic!("{label}: {other:?}"),
            }
        }
        assert!(matches!(
            field_rule(
                &from("ratio"),
                &FieldType::Number,
                &Frontmatter::new(),
                &[("ratio".into(), "x".into())]
            ),
            FieldValue::Skipped(_)
        ));
    }

    #[test]
    fn a_missing_key_and_an_empty_value() {
        assert_eq!(
            field_rule(&from("nope"), &FieldType::Text, &Frontmatter::new(), &[]),
            FieldValue::Missing
        );
    }

    #[test]
    fn a_table_with_three_columns_is_not_a_source() {
        let text = "| Field | Extra | Value |\n| --- | --- | --- |\n| owner | x | Alice |\n";
        let rows = crate::markdown::tables::two_column_rows(&parse_blocks(text));
        assert_eq!(
            field_rule(&from("owner"), &FieldType::Text, &Frontmatter::new(), &rows),
            FieldValue::Missing
        );
    }

    #[test]
    fn a_date_has_the_form_of_the_plan() {
        assert!(is_date("2026-11-28"));
        assert!(is_date("2026-11-28T10:00:00Z"));
        assert!(is_date("2026-11-28T10:00:00+02:00"));
        assert!(!is_date("2026-11-28T"));
        assert!(!is_date("2026-11-28 10:00"));
        assert!(!is_date("soon"));
    }
}
