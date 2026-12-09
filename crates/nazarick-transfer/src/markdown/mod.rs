//! The rules of a file of a `markdown` source (FR-42, FR-44).
//!
//! [`parse_markdown_file`] parses one file with the rules of its source: the key, the
//! title, the project, the status, the fields, the blocks and the links. The import makes
//! or updates the item.
//!
//! - [`rules`] has the rule of the title, of the project, of the status and of the fields.
//! - [`tables`] reads the rows of the two-column tables of the body.
//! - [`links`] reads the links of the body that point to a file.
//! - [`align`] aligns the blocks of the file with the blocks of the item for a re-import.

pub mod align;
pub mod links;
pub mod rules;
pub mod tables;

use std::result::Result;

use nazarick_core::blocks::{BlockDraft, parse_blocks, split_frontmatter};
use nazarick_core::config::{Config, ImportKey, LinksRule, ProjectRule, SourceConfig, StatusRule};
use nazarick_core::model::{Gap, Kind, Status};
use nazarick_core::schema::Schema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::frontmatter::Frontmatter;
use crate::full::FileError;
use rules::FieldValue;

/// A file of a `markdown` source after its parse.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedMarkdown {
    /// `<source>/<relative path>` or `<source>/<file name>`.
    pub key: String,
    /// The relative path of the file under `path`, with `/`.
    pub path: String,
    /// The kind of the item: the kind of the source.
    pub kind: Kind,
    /// The title of the item.
    pub title: String,
    /// The project of the item.
    pub project: Option<String>,
    /// The status of the item.
    pub status: Status,
    /// The fields that the rules give, as JSON values of the types of the schema.
    pub fields: Map<String, Value>,
    /// The blocks of the body. The first block has `gap_before = Blank`. No block has a
    /// gate.
    pub blocks: Vec<BlockDraft>,
    /// The targets of the links of the body, as normalized paths under `path`. The list is
    /// empty when the rule of the links is `none`.
    pub links: Vec<String>,
    /// The notes of the parse.
    pub notes: Vec<Note>,
    /// The SHA-256 of the bytes of the file, in lowercase hex.
    pub hash: String,
}

/// A note of the parse of a file: something that the import did not take as the config
/// asks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    /// The code of the note: `title_from_filename`, `unknown_project`, `unknown_status`,
    /// `field_missing` or `field_skipped`.
    pub code: String,
    /// The detail: the key, the label or the value, and the reason.
    pub detail: String,
}

/// Parses one file of a `markdown` source (FR-42, FR-44).
///
/// `source` has its option `markdown`. `rel_path` is the path of the file under the path of
/// the source, with `/`. `bytes` are the bytes of the file. `config` gives the configured
/// projects, and `schema` the statuses and the fields of the kind.
///
/// The body is the file without the frontmatter. An error has the line of its cause: the
/// bytes are not UTF-8, the option `markdown` is `None`, or the frontmatter does not parse.
pub fn parse_markdown_file(
    schema: &Schema,
    config: &Config,
    source: &SourceConfig,
    rel_path: &str,
    bytes: &[u8],
) -> Result<ParsedMarkdown, FileError> {
    let Some(rules) = &source.markdown else {
        return Err(FileError {
            line: None,
            reason: format!(
                "the source `{}` has no rule of a markdown source",
                source.name
            ),
        });
    };
    let text = std::str::from_utf8(bytes).map_err(|_| FileError {
        line: None,
        reason: "the file is not UTF-8".to_string(),
    })?;
    let split = split_frontmatter(text);
    let frontmatter = frontmatter_of(split.yaml)?;
    let kind = rules.kind;
    let stem = file_stem(rel_path);

    let mut blocks = parse_blocks(split.body);
    if let Some(first) = blocks.first_mut() {
        first.gap_before = Gap::Blank;
    }
    let rows = tables::two_column_rows(&blocks);
    let mut notes = Vec::new();
    let mut add_note = |code: &'static str, detail: String| {
        notes.push(Note {
            code: code.to_string(),
            detail,
        });
    };

    let (title, title_note) = rules::title_rule(&rules.title, &blocks, &frontmatter, stem);
    if let Some(code) = title_note {
        add_note(code, format!("the title is the file name `{stem}`"));
    }

    let (project, project_note) =
        rules::project_rule(&rules.project, &frontmatter, rel_path, |name| {
            config.is_project(name)
        });
    if let Some(code) = project_note {
        add_note(
            code,
            format!(
                "the project `{}` is not configured",
                front_text(&frontmatter, &rules.project)
            ),
        );
    }

    let (status, status_note) =
        rules::status_rule(&rules.status, &frontmatter, rel_path, schema, kind);
    if let Some(code) = status_note {
        add_note(
            code,
            format!(
                "the status `{}` is not a status of a {}",
                front_status(&frontmatter, &rules.status),
                kind.as_str()
            ),
        );
    }

    let mut fields = Map::new();
    for (name, from) in &rules.fields {
        let Some(definition) = schema.field(kind, name) else {
            add_note(
                rules::FIELD_SKIPPED,
                format!("`{name}` is not a field of a {}", kind.as_str()),
            );
            continue;
        };
        match rules::field_rule(from, &definition.type_, &frontmatter, &rows) {
            FieldValue::Found(value) => {
                fields.insert(name.clone(), value);
            }
            FieldValue::Missing => add_note(
                rules::FIELD_MISSING,
                format!("`{name}`: the file has no key `{}`", from.from),
            ),
            FieldValue::Skipped(reason) => {
                add_note(rules::FIELD_SKIPPED, format!("`{name}`: {reason}"))
            }
        }
    }

    let links = match rules.links {
        LinksRule::None => Vec::new(),
        LinksRule::Relations => {
            let dir = parent_dir(rel_path);
            links::relative_links(split.body)
                .into_iter()
                .filter_map(|target| links::resolve_link(dir, &target))
                .collect()
        }
    };

    let key = match rules.key {
        ImportKey::Path => format!("{}/{}", source.name, rel_path),
        ImportKey::Filename => format!("{}/{}", source.name, stem),
    };

    Ok(ParsedMarkdown {
        key,
        path: rel_path.to_string(),
        kind,
        title,
        project,
        status,
        fields,
        blocks,
        links,
        notes,
        hash: hash_of(bytes),
    })
}

/// Makes the frontmatter of the YAML block `yaml`. `None` and an empty block give an empty
/// frontmatter. The frontmatter of a plain Markdown file is a map with free keys.
///
/// An error gives the line of the cause in the file: the line of the YAML plus the line
/// that opens the frontmatter.
fn frontmatter_of(yaml: Option<&str>) -> Result<Frontmatter, FileError> {
    let Some(yaml) = yaml.filter(|yaml| !yaml.trim().is_empty()) else {
        return Ok(Frontmatter::new());
    };
    let value: serde_yaml_ng::Value = serde_yaml_ng::from_str(yaml).map_err(|error| FileError {
        line: error.location().map(|location| location.line() + 1),
        reason: format!("frontmatter: {error}"),
    })?;
    if !matches!(value, serde_yaml_ng::Value::Mapping(_)) {
        return Err(FileError {
            line: Some(1),
            reason: "frontmatter: the frontmatter is not a map".to_string(),
        });
    }
    Frontmatter::parse_yaml(yaml).map_err(|reason| FileError {
        line: Some(1),
        reason: format!("frontmatter: {reason}"),
    })
}

/// The text that the frontmatter gives for the project, for the detail of a note.
fn front_text(frontmatter: &Frontmatter, rule: &ProjectRule) -> String {
    match rule {
        ProjectRule::FromField(key) => front_text_of(frontmatter.get(key)),
        _ => String::new(),
    }
}

/// The text that the frontmatter gives for the status, for the detail of a note.
fn front_status(frontmatter: &Frontmatter, rule: &StatusRule) -> String {
    match rule {
        StatusRule::FromField(key) => front_text_of(frontmatter.get(key)),
        _ => String::new(),
    }
}

/// The text of a value of the frontmatter, without the quotes of JSON.
fn front_text_of(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
        None => String::new(),
    }
}

/// The SHA-256 of the bytes, in lowercase hex.
pub fn hash_of(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The name of the file without its last extension.
fn file_stem(rel_path: &str) -> &str {
    let name = rel_path.rsplit('/').next().unwrap_or(rel_path);
    match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => name,
    }
}

/// The directory of the relative path, or `""` when the file is at the root.
fn parent_dir(rel_path: &str) -> &str {
    rel_path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nazarick_core::config::{
        FieldConfig, FieldFrom, KindConfig, MarkdownSource, ProjectConfig, StatusGlob,
    };
    use nazarick_core::model::{BlockKind, FieldType, Gap};

    /// A config with the project `nazarick` and the source `plans`. The title comes from
    /// the frontmatter key `name`, the project from the frontmatter key `project`, the
    /// status from a glob, the fields from the keys `phase` and `owner`, and the links are
    /// relations.
    fn config() -> Config {
        let mut config = Config::default();
        config.projects.insert(
            "nazarick".to_string(),
            ProjectConfig {
                trunk: "main".to_string(),
                workspaces: Vec::new(),
                ..ProjectConfig::default()
            },
        );
        let mut fields = std::collections::BTreeMap::new();
        fields.insert(
            "phase".to_string(),
            FieldFrom {
                from: "phase".to_string(),
            },
        );
        fields.insert(
            "owner".to_string(),
            FieldFrom {
                from: "owner".to_string(),
            },
        );
        config.kinds.insert(
            Kind::Plan,
            KindConfig {
                fields: vec![FieldConfig {
                    name: "owner".to_string(),
                    type_: FieldType::Text,
                    required: false,
                }],
                statuses: Vec::new(),
            },
        );
        config.sources.push(SourceConfig {
            name: "plans".to_string(),
            format: nazarick_core::config::SourceFormat::Markdown,
            path: std::path::PathBuf::from("/sources/plans"),
            glob: "**/*.md".to_string(),
            exclude: Vec::new(),
            markdown: Some(MarkdownSource {
                kind: Kind::Plan,
                key: ImportKey::Path,
                title: nazarick_core::config::TitleRule::FromField("name".to_string()),
                project: ProjectRule::FromField("project".to_string()),
                status: StatusRule::ByGlob(vec![StatusGlob {
                    glob: "archive/**".to_string(),
                    status: Status("Archived".to_string()),
                }]),
                fields,
                links: LinksRule::Relations,
                archive_missing: false,
            }),
        });
        config
    }

    fn source(config: &Config) -> &SourceConfig {
        &config.sources[0]
    }

    fn parse(config: &Config, rel_path: &str, text: &str) -> ParsedMarkdown {
        let schema = Schema::build(config).expect("the config gives a schema");
        parse_markdown_file(&schema, config, source(config), rel_path, text.as_bytes())
            .expect("the file parses")
    }

    fn codes(parsed: &ParsedMarkdown) -> Vec<&str> {
        parsed.notes.iter().map(|note| note.code.as_str()).collect()
    }

    const FILE: &str = "---\nname: Add the import\nproject: nazarick\nphase: 3\nowner: Alice\n---\n# Add the import\n\nThe body.\n\n[the task](../tasks/one.md)\n";

    #[test]
    fn a_file_gives_its_item_its_blocks_and_its_links() {
        let parsed = parse(&config(), "plans/alpha.md", FILE);
        assert_eq!(parsed.key, "plans/plans/alpha.md");
        assert_eq!(parsed.path, "plans/alpha.md");
        assert_eq!(parsed.kind, Kind::Plan);
        assert_eq!(parsed.title, "Add the import");
        assert_eq!(parsed.project.as_deref(), Some("nazarick"));
        assert_eq!(parsed.status, Status("Draft".to_string()));
        assert_eq!(parsed.fields["phase"], Value::from(3));
        assert!(parsed.notes.is_empty(), "{:?}", parsed.notes);
        assert_eq!(parsed.links, ["tasks/one.md"]);
        assert_eq!(parsed.blocks.len(), 3);
        assert_eq!(parsed.blocks[0].kind, BlockKind::Heading);
        assert_eq!(parsed.blocks[0].gap_before, Gap::Blank);
        assert_eq!(parsed.blocks[1].gap_before, Gap::Blank);
        assert_eq!(parsed.hash, hash_of(FILE.as_bytes()));
        assert_eq!(parsed.hash.len(), 64);
    }

    #[test]
    fn the_notes_name_what_the_rules_did_not_take() {
        let text = "---\nproject: other\nphase: three\nowner: 42\n---\nBody only.\n";
        let parsed = parse(&config(), "archive/old.md", text);
        assert_eq!(parsed.title, "old", "no key `name`: the file name stem");
        assert_eq!(parsed.project, None);
        assert_eq!(
            parsed.status,
            Status("Archived".to_string()),
            "the glob gives the status"
        );
        assert!(parsed.fields.is_empty(), "{:?}", parsed.fields);
        assert_eq!(
            codes(&parsed),
            [
                "title_from_filename",
                "unknown_project",
                "field_skipped",
                "field_skipped"
            ],
            "{:?}",
            parsed.notes
        );
        let text = "---\nname: With a table\n---\nBody.\n\n| Key | Value |\n| --- | --- |\n| owner | Alice |\n";
        let parsed = parse(&config(), "alpha.md", text);
        assert_eq!(parsed.fields["owner"], Value::String("Alice".to_string()));
        assert_eq!(codes(&parsed), ["field_missing"]);
        assert!(
            parsed.notes[0].detail.contains("phase"),
            "{:?}",
            parsed.notes
        );
    }

    #[test]
    fn an_unknown_status_from_the_frontmatter_gives_the_default_and_the_note() {
        let mut config = config();
        config.sources[0].markdown.as_mut().unwrap().status =
            StatusRule::FromField("status".to_string());
        let text = "---\nstatus: Later\n---\nBody.\n";
        let parsed = parse(&config, "alpha.md", text);
        assert_eq!(parsed.status, Status("Draft".to_string()));
        assert_eq!(
            codes(&parsed),
            [
                "title_from_filename",
                "unknown_status",
                "field_missing",
                "field_missing"
            ]
        );
    }

    #[test]
    fn the_key_has_the_form_of_the_rule() {
        let mut config = config();
        config.sources[0].markdown.as_mut().unwrap().key = ImportKey::Filename;
        let parsed = parse(&config, "sub/alpha.md", "Body.\n");
        assert_eq!(parsed.key, "plans/alpha");
    }

    #[test]
    fn a_link_is_resolved_against_the_directory_of_the_file() {
        let text = "[a](./one.md) [b](../tasks/two.md#x) [c](../../../out.md) [d](https://x.y)\n";
        let parsed = parse(&config(), "plans/sub/alpha.md", text);
        assert_eq!(parsed.links, ["plans/sub/one.md", "plans/tasks/two.md"]);
        let mut config = config();
        config.sources[0].markdown.as_mut().unwrap().links = LinksRule::None;
        assert!(parse(&config, "alpha.md", text).links.is_empty());
    }

    #[test]
    fn an_empty_frontmatter_and_no_frontmatter_give_no_note() {
        for text in ["---\n---\nBody.\n", "---\n\n---\nBody.\n", "Body.\n"] {
            let parsed = parse(&config(), "alpha.md", text);
            assert_eq!(parsed.title, "alpha");
            assert_eq!(
                codes(&parsed),
                ["title_from_filename", "field_missing", "field_missing"]
            );
        }
    }

    #[test]
    fn a_frontmatter_that_does_not_parse_gives_the_line() {
        let schema = Schema::build(&config()).unwrap();
        let error = parse_markdown_file(
            &schema,
            &config(),
            source(&config()),
            "alpha.md",
            b"---\nname: [a, b\nphase: 3\n---\nBody.\n",
        )
        .expect_err("the frontmatter does not parse");
        assert!(error.reason.starts_with("frontmatter:"), "{}", error.reason);
        assert!(
            error.line.unwrap() >= 2,
            "the line of the cause: {:?}",
            error.line
        );
        let error = parse_markdown_file(&schema, &config(), source(&config()), "a.md", b"\xff\xfe")
            .expect_err("the bytes are not UTF-8");
        assert_eq!(error.line, None);
    }

    #[test]
    fn the_hash_is_the_sha_256_of_the_bytes() {
        assert_eq!(
            hash_of(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(file_stem("plans/alpha.md"), "alpha");
        assert_eq!(file_stem(".hidden"), ".hidden");
        assert_eq!(parent_dir("plans/sub/alpha.md"), "plans/sub");
        assert_eq!(parent_dir("alpha.md"), "");
    }
}
