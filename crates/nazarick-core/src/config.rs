//! The config of Nazarick: the types, the loader and the validation.
//!
//! The config is one YAML file (FR-8, FR-9). Each struct accepts only its own keys: an unknown
//! key gives an error. Each error of the loader has the form `<file>: <key>: <reason>`, and the
//! key is the full path of the value in the file, for example `kinds.task.statuses[0].name`.
//! The paths of the config expand `~` to the home directory, and a relative path is relative to
//! the directory of the config file.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use serde::de::Error as _;
use serde::de::{DeserializeOwned, Deserializer, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Serialize};
use serde_json::json;
use serde_yaml_ng::{Mapping, Value as Yaml};

use crate::error::{Error, ErrorCode, Result};
use crate::model::{FieldType, Kind, Status};
use crate::schema::{builtin_fields, builtin_statuses, is_pattern, normalize_workspace};

/// The config of one workspace. [`Config::load`] reads it from a YAML file.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// The directory of the data. The default is `~/.local/share/nazarick`.
    /// After [`Config::load`], each path of the config is absolute.
    pub data_dir: PathBuf,
    /// The ports of the daemon.
    pub server: ServerConfig,
    /// The defaults for the values that a project does not set.
    pub defaults: DefaultsConfig,
    /// The projects, by name (FR-9).
    pub projects: BTreeMap<String, ProjectConfig>,
    /// The YAML extras of the kinds (FR-8), by kind. A kind without extras is not in the map.
    pub kinds: BTreeMap<Kind, KindConfig>,
    /// The custom relation types (FR-8).
    pub relation_types: Vec<RelationTypeConfig>,
    /// The parameters of the search.
    pub search: SearchConfig,
    /// The parameters of the LLM endpoint.
    pub llm: LlmConfig,
    /// The parameters of `ask`.
    pub ask: AskConfig,
    /// The snapshots.
    pub snapshots: SnapshotsConfig,
    /// The log.
    pub log: LogConfig,
    /// The import sources.
    pub sources: Vec<SourceConfig>,
    /// The export profiles.
    pub exports: Vec<ExportProfile>,
}

impl Default for Config {
    /// The config with the default value of each key. The paths keep the form with `~`:
    /// [`Config::load`] expands them.
    fn default() -> Config {
        Config {
            data_dir: default_data_dir(),
            server: ServerConfig::default(),
            defaults: DefaultsConfig::default(),
            projects: BTreeMap::new(),
            kinds: BTreeMap::new(),
            relation_types: Vec::new(),
            search: SearchConfig::default(),
            llm: LlmConfig::default(),
            ask: AskConfig::default(),
            snapshots: SnapshotsConfig::default(),
            log: LogConfig::default(),
            sources: Vec::new(),
            exports: Vec::new(),
        }
    }
}

impl Config {
    /// Reads the config from a YAML file, expands each path and validates each value.
    /// A missing file gives an error with the path of the file.
    ///
    /// A relative path of the config file is relative to the current directory of this
    /// process: the load makes it absolute, so that the paths of the config are absolute
    /// whatever the path of the file is.
    pub fn load(path: &Path) -> Result<Config> {
        let file = if path.is_absolute() {
            path.to_path_buf()
        } else {
            let current = std::env::current_dir().map_err(|error| {
                error_at(
                    path,
                    "",
                    format!("the current directory is not known: {error}"),
                )
            })?;
            current.join(path)
        };
        let text = read_file(&file)?;
        let root: Yaml = serde_yaml_ng::from_str(&text)
            .map_err(|error| error_at(&file, "", format!("the file is not valid YAML: {error}")))?;
        let mut config = if root.is_null() {
            Config::default()
        } else {
            if root.as_mapping().is_none() {
                return Err(error_at(
                    &file,
                    "",
                    "the file must be a map with the keys of the config",
                ));
            }
            let raw: ConfigRaw =
                serde_yaml_ng::from_str(&text).map_err(|error| yaml_error(&file, "", error))?;
            Config::from_raw(raw, &file)?
        };
        config.resolve_paths(&file)?;
        check_snapshot_dir(&config.snapshots.dir, &file)?;
        config.validate(&file)?;
        Ok(config)
    }

    /// Checks the rules of the config. An error has the form `<file>: <key>: <reason>`.
    pub fn validate(&self, file: &Path) -> Result<()> {
        if self.server.port == self.server.web_port {
            return Err(error_at(
                file,
                "server.web_port",
                format!("the value is equal to `port` ({})", self.server.port),
            ));
        }
        // The path patterns of `workspaces` that are correct: the normalized pattern and the
        // key of its first value.
        let mut patterns: BTreeMap<String, String> = BTreeMap::new();
        for (name, project) in &self.projects {
            if project.trunk.trim().is_empty() {
                return Err(error_at(
                    file,
                    &format!("projects.{name}.trunk"),
                    "the trunk is empty",
                ));
            }
            for (index, value) in project.root_items.iter().enumerate() {
                let key = format!("projects.{name}.root_items[{index}]");
                if value.trim().is_empty() {
                    return Err(error_at(file, &key, "the value is empty"));
                }
                if project.root_items[..index].contains(value) {
                    return Err(error_at(
                        file,
                        &key,
                        format!("the value `{value}` is not unique"),
                    ));
                }
            }
            for (index, value) in project.workspaces.iter().enumerate() {
                let key = format!("projects.{name}.workspaces[{index}]");
                let stars = value.matches('*').count();
                if stars > 1 {
                    return Err(error_at(file, &key, "the value has more than one `*`"));
                }
                if stars == 1 && !is_pattern(value) {
                    return Err(error_at(
                        file,
                        &key,
                        "the `*` must be the last character of the value",
                    ));
                }
                if !is_pattern(value) {
                    continue;
                }
                let prefix = normalize_workspace(&value[..value.len() - 1]);
                if !prefix.starts_with('/') {
                    return Err(error_at(file, &key, "a pattern must start with `/`"));
                }
                if let Some(first) = patterns.get(&prefix) {
                    return Err(error_at(
                        file,
                        &key,
                        format!("the pattern `{value}` is the same as `{first}`"),
                    ));
                }
                patterns.insert(prefix, key);
            }
        }
        for (kind, extra) in &self.kinds {
            for (index, field) in extra.fields.iter().enumerate() {
                if !is_field_name(&field.name) {
                    return Err(error_at(
                        file,
                        &format!("kinds.{}.fields[{index}].name", kind.as_str()),
                        format!(
                            "the name `{}` does not agree with ^[a-z][a-z0-9_]*$",
                            field.name
                        ),
                    ));
                }
                if matches!(field.type_, FieldType::Enum { ref values } if values.is_empty()) {
                    return Err(error_at(
                        file,
                        &format!("kinds.{}.fields[{index}].values", kind.as_str()),
                        "the type `enum` requires `values`",
                    ));
                }
            }
            for (index, status) in extra.statuses.iter().enumerate() {
                if !is_status_name(status.name.as_str()) {
                    return Err(error_at(
                        file,
                        &format!("kinds.{}.statuses[{index}].name", kind.as_str()),
                        format!(
                            "the name `{}` does not agree with ^[A-Z][A-Za-z]*$",
                            status.name
                        ),
                    ));
                }
            }
        }
        check_unique_names(
            file,
            "sources",
            &self
                .sources
                .iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>(),
        )?;
        check_unique_names(
            file,
            "exports",
            &self
                .exports
                .iter()
                .map(|e| e.name.as_str())
                .collect::<Vec<_>>(),
        )?;
        for (index, source) in self.sources.iter().enumerate() {
            let Some(markdown) = &source.markdown else {
                continue;
            };
            let key = format!("sources[{index}]");
            let kind = markdown.kind;
            for name in markdown.fields.keys() {
                if !self.is_field(kind, name) {
                    return Err(error_at(
                        file,
                        &format!("{key}.fields.{name}"),
                        format!("the kind `{}` has no field `{name}`", kind.as_str()),
                    ));
                }
            }
            if let StatusRule::ByGlob(globs) = &markdown.status {
                for (position, glob) in globs.iter().enumerate() {
                    if !self.is_status(kind, &glob.status) {
                        return Err(error_at(
                            file,
                            &format!("{key}.status[{position}].status"),
                            format!(
                                "the kind `{}` has no status `{}`",
                                kind.as_str(),
                                glob.status.as_str()
                            ),
                        ));
                    }
                }
            }
            if let ProjectRule::Fixed(project) = &markdown.project
                && !self.is_project(project)
            {
                return Err(error_at(
                    file,
                    &format!("{key}.project"),
                    format!("the project `{project}` is not configured"),
                ));
            }
        }
        for (index, export) in self.exports.iter().enumerate() {
            let key = format!("exports[{index}]");
            for (kind, layout) in &export.layout {
                if !is_layout(layout) {
                    return Err(error_at(
                        file,
                        &format!("{key}.layout.{}", kind.as_str()),
                        "the value must be a relative path with no `..`",
                    ));
                }
            }
            check_file_name(file, &format!("{key}.file_name"), &export.file_name)?;
        }
        Ok(())
    }

    /// The directory of the data, resolved.
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// The directory of the snapshots: `snapshots.dir`, or `<data dir>/snapshots`.
    pub fn snapshot_dir(&self) -> &Path {
        &self.snapshots.dir
    }

    /// The number of snapshots to keep.
    pub fn snapshot_keep(&self) -> u32 {
        self.snapshots.keep
    }

    /// The directory of the files of the frontend: `server.web_dir`, or `<data dir>/web`.
    /// After [`Config::load`], the path is absolute.
    pub fn web_dir(&self) -> PathBuf {
        self.server
            .web_dir
            .clone()
            .unwrap_or_else(|| self.data_dir.join("web"))
    }

    /// Sets `data_dir` and puts the snapshot directory under it (`<data dir>/snapshots`).
    ///
    /// A config that a test builds by hand must keep all its files under one directory.
    pub fn with_data_dir(mut self, path: impl Into<PathBuf>) -> Config {
        self.data_dir = path.into();
        self.snapshots.dir = self.data_dir.join("snapshots");
        self
    }

    /// The source with the name, or `None`.
    pub fn source(&self, name: &str) -> Option<&SourceConfig> {
        self.sources.iter().find(|source| source.name == name)
    }

    /// The export profile with the name, or `None`.
    pub fn export_profile(&self, name: &str) -> Option<&ExportProfile> {
        self.exports.iter().find(|export| export.name == name)
    }

    /// `true` when the name is a configured project.
    pub fn is_project(&self, name: &str) -> bool {
        self.projects.contains_key(name)
    }

    /// `true` when `status` is a built-in status of the kind, or a custom status of the config.
    pub fn is_status(&self, kind: Kind, status: &Status) -> bool {
        builtin_statuses(kind).contains(status)
            || self
                .kinds
                .get(&kind)
                .is_some_and(|extra| extra.statuses.iter().any(|s| s.name == status.as_str()))
    }

    /// `true` when `name` is a built-in field of the kind, or a custom field of the config.
    pub fn is_field(&self, kind: Kind, name: &str) -> bool {
        builtin_fields(kind).iter().any(|field| field.name == name)
            || self
                .kinds
                .get(&kind)
                .is_some_and(|extra| extra.fields.iter().any(|f| f.name == name))
    }

    /// Builds the config from the raw values of the YAML file. The sources and the export
    /// profiles need a check by hand, thus they are read here with the path of each key.
    fn from_raw(raw: ConfigRaw, file: &Path) -> Result<Config> {
        let mut kinds = BTreeMap::new();
        for (name, extra) in raw.kinds {
            let Some(kind) = Kind::parse(&name) else {
                return Err(error_at(
                    file,
                    &format!("kinds.{name}"),
                    format!("unknown kind `{name}`"),
                ));
            };
            kinds.insert(kind, extra);
        }
        let mut sources = Vec::new();
        for (index, value) in raw.sources.iter().enumerate() {
            sources.push(parse_source(value, file, index)?);
        }
        let mut exports = Vec::new();
        for (index, export) in raw.exports.into_iter().enumerate() {
            exports.push(ExportProfile::from_raw(export, file, index)?);
        }
        let snapshot_dir = raw
            .snapshots
            .dir
            .unwrap_or_else(|| raw.data_dir.join("snapshots"));
        Ok(Config {
            data_dir: raw.data_dir,
            server: raw.server,
            defaults: raw.defaults,
            projects: raw.projects,
            kinds,
            relation_types: raw.relation_types,
            search: raw.search,
            llm: raw.llm,
            ask: raw.ask,
            snapshots: SnapshotsConfig {
                dir: snapshot_dir,
                keep: raw.snapshots.keep,
            },
            log: raw.log,
            sources,
            exports,
        })
    }

    /// Expands `~` in each path, and makes each relative path relative to `base`.
    fn resolve_paths(&mut self, file: &Path) -> Result<()> {
        let empty = Path::new("");
        let base = match file.parent() {
            Some(parent) if parent != empty => parent,
            _ => Path::new("."),
        };
        self.data_dir = resolve(&self.data_dir, base, file, "data_dir")?;
        self.snapshots.dir = resolve(&self.snapshots.dir, base, file, "snapshots.dir")?;
        if let Some(web_dir) = &self.server.web_dir {
            self.server.web_dir = Some(resolve(web_dir, base, file, "server.web_dir")?);
        }
        for (index, source) in self.sources.iter_mut().enumerate() {
            source.path = resolve(&source.path, base, file, &format!("sources[{index}].path"))?;
        }
        for (index, export) in self.exports.iter_mut().enumerate() {
            export.to = resolve(&export.to, base, file, &format!("exports[{index}].to"))?;
        }
        Ok(())
    }

    /// Gives one [`ConfigChange`] for each key that differs between `self` and `new`, in the
    /// order of the keys of the config.
    ///
    /// A project, a field, a status, a relation type, a source and an export profile are known
    /// by their name: the key is `projects.<name>.<key>` for one value of a project that
    /// stays, and `projects.<name>` for a project that the file adds or removes. The value of
    /// a key is its form with `{:?}`; `old` or `new` is `None` when the value is absent.
    pub fn changes(&self, new: &Config) -> Vec<ConfigChange> {
        let mut changes = Vec::new();
        scalar(&mut changes, "data_dir", &self.data_dir, &new.data_dir);
        scalar(
            &mut changes,
            "server.port",
            &self.server.port,
            &new.server.port,
        );
        scalar(
            &mut changes,
            "server.web_port",
            &self.server.web_port,
            &new.server.web_port,
        );
        scalar(
            &mut changes,
            "server.web_dir",
            &self.server.web_dir,
            &new.server.web_dir,
        );
        scalar(
            &mut changes,
            "defaults.trunks",
            &self.defaults.trunks,
            &new.defaults.trunks,
        );
        for name in union(self.projects.keys(), new.projects.keys()) {
            let key = format!("projects.{name}");
            match (self.projects.get(name), new.projects.get(name)) {
                (None, Some(project)) => added(&mut changes, &key, project),
                (Some(project), None) => removed(&mut changes, &key, project),
                (Some(old), Some(new)) => {
                    scalar(
                        &mut changes,
                        &format!("{key}.trunk"),
                        &old.trunk,
                        &new.trunk,
                    );
                    scalar(
                        &mut changes,
                        &format!("{key}.workspaces"),
                        &old.workspaces,
                        &new.workspaces,
                    );
                    scalar(
                        &mut changes,
                        &format!("{key}.anonymous_reads"),
                        &old.anonymous_reads,
                        &new.anonymous_reads,
                    );
                    scalar(
                        &mut changes,
                        &format!("{key}.root_items"),
                        &old.root_items,
                        &new.root_items,
                    );
                }
                (None, None) => {}
            }
        }
        for kind in union(self.kinds.keys(), new.kinds.keys()) {
            let key = format!("kinds.{}", kind.as_str());
            match (self.kinds.get(kind), new.kinds.get(kind)) {
                (None, Some(extra)) => {
                    named(&mut changes, &format!("{key}.fields"), &[], &extra.fields);
                    named(
                        &mut changes,
                        &format!("{key}.statuses"),
                        &[],
                        &extra.statuses,
                    );
                }
                (Some(extra), None) => {
                    named(&mut changes, &format!("{key}.fields"), &extra.fields, &[]);
                    named(
                        &mut changes,
                        &format!("{key}.statuses"),
                        &extra.statuses,
                        &[],
                    );
                }
                (Some(old), Some(new)) => {
                    named(
                        &mut changes,
                        &format!("{key}.fields"),
                        &old.fields,
                        &new.fields,
                    );
                    named(
                        &mut changes,
                        &format!("{key}.statuses"),
                        &old.statuses,
                        &new.statuses,
                    );
                }
                (None, None) => {}
            }
        }
        named(
            &mut changes,
            "relation_types",
            &self.relation_types,
            &new.relation_types,
        );
        scalar(
            &mut changes,
            "search.weights.title",
            &self.search.weights.title,
            &new.search.weights.title,
        );
        scalar(
            &mut changes,
            "search.weights.when_to_read",
            &self.search.weights.when_to_read,
            &new.search.weights.when_to_read,
        );
        scalar(
            &mut changes,
            "search.weights.meta",
            &self.search.weights.meta,
            &new.search.weights.meta,
        );
        scalar(
            &mut changes,
            "search.weights.body",
            &self.search.weights.body,
            &new.search.weights.body,
        );
        scalar(
            &mut changes,
            "llm.base_url",
            &self.llm.base_url,
            &new.llm.base_url,
        );
        scalar(&mut changes, "llm.model", &self.llm.model, &new.llm.model);
        scalar(
            &mut changes,
            "llm.api_key_env",
            &self.llm.api_key_env,
            &new.llm.api_key_env,
        );
        scalar(
            &mut changes,
            "llm.timeout",
            &self.llm.timeout,
            &new.llm.timeout,
        );
        scalar(
            &mut changes,
            "llm.max_tokens",
            &self.llm.max_tokens,
            &new.llm.max_tokens,
        );
        scalar(
            &mut changes,
            "ask.whole_page_lines",
            &self.ask.whole_page_lines,
            &new.ask.whole_page_lines,
        );
        scalar(
            &mut changes,
            "ask.max_blocks",
            &self.ask.max_blocks,
            &new.ask.max_blocks,
        );
        scalar(
            &mut changes,
            "snapshots.dir",
            &self.snapshots.dir,
            &new.snapshots.dir,
        );
        scalar(
            &mut changes,
            "snapshots.keep",
            &self.snapshots.keep,
            &new.snapshots.keep,
        );
        scalar(&mut changes, "log.level", &self.log.level, &new.log.level);
        scalar(&mut changes, "log.file", &self.log.file, &new.log.file);
        named(&mut changes, "sources", &self.sources, &new.sources);
        named(&mut changes, "exports", &self.exports, &new.exports);
        changes
    }

    /// Returns this config with the keys of the start ([`START_KEYS`]) at the values of
    /// `start`. The daemon uses it at a reload: the keys of the start keep the values that
    /// the daemon opened when it started.
    pub fn with_start_keys_of(mut self, start: &Config) -> Config {
        self.data_dir = start.data_dir.clone();
        self.server = start.server.clone();
        self.snapshots = start.snapshots.clone();
        self.log.file = start.log.file;
        self
    }
}

/// One key of the config that differs between two configs: `{key, old, new}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigChange {
    /// The key, with the full path of the value in the file, for example
    /// `projects.demo.trunk`.
    pub key: String,
    /// The value in the old config, or `None` when the old config does not have the value.
    pub old: Option<String>,
    /// The value in the new config, or `None` when the new config does not have the value.
    pub new: Option<String>,
}

/// The keys of the start: the daemon opens these values when it starts, and a new value needs
/// a restart of the daemon.
pub const START_KEYS: [&str; 7] = [
    "data_dir",
    "server.port",
    "server.web_port",
    "server.web_dir",
    "snapshots.dir",
    "snapshots.keep",
    "log.file",
];

/// `true` when `key` is a key of the start ([`START_KEYS`]).
pub fn is_start_key(key: &str) -> bool {
    START_KEYS.contains(&key)
}

/// The names of the two sets, in the order of the names, each one time.
fn union<'a, K: Ord>(
    old: impl Iterator<Item = &'a K>,
    new: impl Iterator<Item = &'a K>,
) -> Vec<&'a K> {
    let mut names: Vec<&'a K> = old.chain(new).collect();
    names.sort();
    names.dedup();
    names
}

/// Adds a change for the key `key` when the two values differ.
fn scalar<T: fmt::Debug + PartialEq>(changes: &mut Vec<ConfigChange>, key: &str, old: &T, new: &T) {
    if old != new {
        changes.push(ConfigChange {
            key: key.to_string(),
            old: Some(format!("{old:?}")),
            new: Some(format!("{new:?}")),
        });
    }
}

/// A value of a list of the config that its name identifies.
trait Named {
    /// The name of the value.
    fn name(&self) -> &str;
}

impl Named for FieldConfig {
    fn name(&self) -> &str {
        &self.name
    }
}

impl Named for StatusConfig {
    fn name(&self) -> &str {
        &self.name
    }
}

impl Named for RelationTypeConfig {
    fn name(&self) -> &str {
        &self.name
    }
}

impl Named for SourceConfig {
    fn name(&self) -> &str {
        &self.name
    }
}

impl Named for ExportProfile {
    fn name(&self) -> &str {
        &self.name
    }
}

/// Adds a change for each value of the list `prefix` that the new config adds, removes or
/// changes. A value is known by its name.
fn named<T: Named + fmt::Debug + PartialEq>(
    changes: &mut Vec<ConfigChange>,
    prefix: &str,
    old: &[T],
    new: &[T],
) {
    for value in old {
        let key = format!("{prefix}.{}", value.name());
        match new.iter().find(|other| other.name() == value.name()) {
            None => {
                removed(changes, &key, value);
            }
            Some(other) if other != value => changes.push(ConfigChange {
                key,
                old: Some(format!("{value:?}")),
                new: Some(format!("{other:?}")),
            }),
            Some(_) => {}
        }
    }
    for value in new {
        if !old.iter().any(|other| other.name() == value.name()) {
            added(changes, &format!("{prefix}.{}", value.name()), value);
        }
    }
}

/// Adds the change of the key `key` that the new config adds: `old` is `None`.
fn added<T: fmt::Debug>(changes: &mut Vec<ConfigChange>, key: &str, new: &T) {
    changes.push(ConfigChange {
        key: key.to_string(),
        old: None,
        new: Some(format!("{new:?}")),
    });
}

/// Adds the change of the key `key` that the new config removes: `new` is `None`.
fn removed<T: fmt::Debug>(changes: &mut Vec<ConfigChange>, key: &str, old: &T) {
    changes.push(ConfigChange {
        key: key.to_string(),
        old: Some(format!("{old:?}")),
        new: None,
    });
}

/// The ports of the daemon and the directory of its web page (`server`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ServerConfig {
    /// The port of the REST API and of MCP.
    pub port: u16,
    /// The port of the web page.
    pub web_port: u16,
    /// The directory of the files of the frontend. The default is the directory web of the
    /// data directory.
    pub web_dir: Option<PathBuf>,
}

impl Default for ServerConfig {
    fn default() -> ServerConfig {
        ServerConfig {
            port: 7411,
            web_port: 7412,
            web_dir: None,
        }
    }
}

/// The defaults (`defaults`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DefaultsConfig {
    /// The trunk names for a project that is not configured (FR-9).
    pub trunks: Vec<String>,
}

impl Default for DefaultsConfig {
    fn default() -> DefaultsConfig {
        DefaultsConfig {
            trunks: ["main", "master", "trunk", "develop"]
                .iter()
                .map(|trunk| trunk.to_string())
                .collect(),
        }
    }
}

/// A project (`projects.<name>`, FR-9).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProjectConfig {
    /// The trunk branch of the project. It must not be empty.
    pub trunk: String,
    /// The workspaces of the project: the id of a workspace, or a path pattern. A pattern has
    /// one `*` at the end and starts with `/`, for example `/Users/u/some_project/*`. It agrees
    /// with that directory and with each path below it. An id agrees before a pattern.
    pub workspaces: Vec<String>,
    /// `true` when a read without an identity sees the items of the project. `true` by
    /// default. The human and an agent with a token read the items in the two cases.
    #[serde(default = "default_true")]
    pub anonymous_reads: bool,
    /// The roots of the tree of the web page (`root_items`): the digits of the id of an item,
    /// or its slug. The tree of the sidebar shows each item as a root, with the roots of the
    /// other projects. A slug gives the item of this project (two projects can have the same
    /// slug); the digits of an id give the item in any project, or in no project. A value that
    /// names no item gives one row with an error in the tree. The default is an empty list.
    #[serde(default)]
    pub root_items: Vec<String>,
}

impl Default for ProjectConfig {
    /// The project with no trunk, no workspace, the reads without an identity, and no root.
    fn default() -> ProjectConfig {
        ProjectConfig {
            trunk: String::new(),
            workspaces: Vec::new(),
            anonymous_reads: true,
            root_items: Vec::new(),
        }
    }
}

/// The default of a key that is a boolean and that is on by default.
fn default_true() -> bool {
    true
}

/// The YAML extras of a kind (`kinds.<kind>`, FR-8).
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct KindConfig {
    /// The custom fields.
    pub fields: Vec<FieldConfig>,
    /// The custom statuses.
    pub statuses: Vec<StatusConfig>,
}

/// A custom field of a kind (`kinds.<kind>.fields[i]`, FR-8).
///
/// The YAML form is `{name, type, required, values}`: `type` is `text`, `integer`, `number`,
/// `date`, `enum`, `url` or `item_ref`, and `values` is required for `enum`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldConfig {
    /// The name, in snake_case.
    pub name: String,
    /// The type of the value. The keys `type: enum` and `values` give `Enum { values }`.
    pub type_: FieldType,
    /// `true` when an item of the kind must have a value for the field.
    pub required: bool,
}

/// A custom status of a kind (`kinds.<kind>.statuses[i]`, FR-8).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatusConfig {
    /// The name. It agrees with `^[A-Z][A-Za-z]*$`.
    pub name: String,
    /// The built-in or the earlier custom status that the new status comes after.
    pub after: Option<Status>,
    /// `true` when the status is terminal.
    #[serde(default)]
    pub terminal: bool,
}

/// A custom relation type (`relation_types[i]`, FR-8).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelationTypeConfig {
    /// The name of the type.
    pub name: String,
    /// The kinds that the relation starts from.
    pub from: Vec<Kind>,
    /// The kinds that the relation points to.
    pub to: Vec<Kind>,
}

/// The parameters of the search (`search`).
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SearchConfig {
    /// The weights of the columns.
    pub weights: WeightsConfig,
}

/// The weights of the columns of the full-text index (`search.weights`).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WeightsConfig {
    /// The weight of the title.
    pub title: f64,
    /// The weight of `when_to_read`.
    pub when_to_read: f64,
    /// The weight of the meta fields.
    pub meta: f64,
    /// The weight of the body.
    pub body: f64,
}

impl Default for WeightsConfig {
    fn default() -> WeightsConfig {
        WeightsConfig {
            title: 5.0,
            when_to_read: 3.0,
            meta: 2.0,
            body: 1.0,
        }
    }
}

/// The parameters of the LLM endpoint (`llm`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LlmConfig {
    /// The base URL of the endpoint, with the version path.
    pub base_url: String,
    /// The name of the model.
    pub model: String,
    /// The name of the environment variable that holds the API key. The config has no secret.
    pub api_key_env: String,
    /// The timeout of a call, in seconds.
    pub timeout: u64,
    /// The maximum number of tokens of the answer.
    pub max_tokens: u32,
}

impl Default for LlmConfig {
    fn default() -> LlmConfig {
        LlmConfig {
            base_url: "https://example.invalid/v1".to_string(),
            model: "small".to_string(),
            api_key_env: "NAZARICK_LLM_KEY".to_string(),
            timeout: 20,
            max_tokens: 2000,
        }
    }
}

/// The parameters of `ask` (`ask`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AskConfig {
    /// The maximum number of lines of a page that `ask` sends whole.
    pub whole_page_lines: usize,
    /// The maximum number of blocks that `ask` sends.
    pub max_blocks: usize,
}

impl Default for AskConfig {
    fn default() -> AskConfig {
        AskConfig {
            whole_page_lines: 60,
            max_blocks: 40,
        }
    }
}

/// The snapshots (`snapshots`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SnapshotsConfig {
    /// The directory of the snapshots. The default is `<data dir>/snapshots`.
    pub dir: PathBuf,
    /// The number of snapshots to keep.
    pub keep: u32,
}

impl Default for SnapshotsConfig {
    fn default() -> SnapshotsConfig {
        SnapshotsConfig {
            dir: default_data_dir().join("snapshots"),
            keep: 30,
        }
    }
}

/// The log (`log`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LogConfig {
    /// The level: `trace`, `debug`, `info`, `warn` or `error`.
    pub level: String,
    /// `true` when the log goes to a file too.
    pub file: bool,
}

impl Default for LogConfig {
    fn default() -> LogConfig {
        LogConfig {
            level: "info".to_string(),
            file: true,
        }
    }
}

/// An import source (`sources[i]`). The keys of a `markdown` source are on the level of the
/// source in YAML, and [`SourceConfig::markdown`] holds their values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceConfig {
    /// The name. It is unique among the sources.
    pub name: String,
    /// The format of the files.
    pub format: SourceFormat,
    /// The directory of the files. After [`Config::load`], the path is absolute.
    pub path: PathBuf,
    /// The glob of the files, relative to `path`. The default is `**/*.md`.
    pub glob: String,
    /// The globs to leave out, relative to `path`.
    pub exclude: Vec<String>,
    /// The rules of the import. The value is `Some` only for the `markdown` format.
    pub markdown: Option<MarkdownSource>,
}

/// The format of the files of a source (`sources[i].format`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SourceFormat {
    /// Markdown files with a frontmatter.
    #[default]
    Markdown,
    /// The files that an export of Nazarick makes.
    NazarickFull,
}

/// The rules of a `markdown` source. In YAML, each key is on the level of the source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownSource {
    /// The kind of the items. The key is required.
    pub kind: Kind,
    /// The key that identifies a file between two imports.
    pub key: ImportKey,
    /// The rule of the title.
    pub title: TitleRule,
    /// The rule of the project.
    pub project: ProjectRule,
    /// The rule of the status.
    pub status: StatusRule,
    /// The fields of the item, by name: the name comes from the frontmatter key `from`.
    pub fields: BTreeMap<String, FieldFrom>,
    /// The rule of the links.
    pub links: LinksRule,
    /// `true` when an item of a file that is gone is archived. The YAML key is `archive-missing`.
    pub archive_missing: bool,
}

/// The key that identifies a file between two imports (`sources[i].key`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ImportKey {
    /// The path of the file.
    #[default]
    Path,
    /// The name of the file, without the extension.
    Filename,
}

/// The rule of the title of an item (`sources[i].title`).
/// The YAML forms are `first-h1`, `filename` and `{from-field: <key>}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TitleRule {
    /// The first heading of level 1.
    FirstH1,
    /// The name of the file.
    Filename,
    /// A field of the frontmatter.
    FromField(String),
}

/// The rule of the project of an item (`sources[i].project`).
/// The YAML forms are empty, `first-folder`, a project name, and `{from-field: <key>}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectRule {
    /// No project.
    None,
    /// The name of the first folder under the path of the source.
    FirstFolder,
    /// A fixed project.
    Fixed(String),
    /// A field of the frontmatter.
    FromField(String),
}

/// The rule of the status of an item (`sources[i].status`).
/// The YAML forms are empty, a list of `{glob, status}`, and `{from-field: <key>}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatusRule {
    /// The first status of the kind.
    Default,
    /// The status comes from the first glob that agrees with the path of the file.
    ByGlob(Vec<StatusGlob>),
    /// A field of the frontmatter.
    FromField(String),
}

/// One glob with its status (`sources[i].status[i]`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatusGlob {
    /// The glob, relative to the path of the source.
    pub glob: String,
    /// The status of an item whose file agrees with the glob.
    pub status: Status,
}

/// The frontmatter key of a field (`sources[i].fields.<name>`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldFrom {
    /// The key in the frontmatter.
    pub from: String,
}

/// The rule of the links (`sources[i].links`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LinksRule {
    /// The links are text only.
    #[default]
    None,
    /// A link to a file of a source becomes a relation.
    Relations,
}

/// An export profile (`exports[i]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportProfile {
    /// The name. It is unique among the export profiles.
    pub name: String,
    /// The flavor of the files.
    pub flavor: Flavor,
    /// The directory of the files. After [`Config::load`], the path is absolute.
    pub to: PathBuf,
    /// The items to export. The YAML key is `where`.
    pub where_: ExportFilter,
    /// The sub-directory of the files of each kind, relative to `to`. The default is the name
    /// of the kind.
    pub layout: BTreeMap<Kind, String>,
    /// The pattern of the name of a file. The placeholders are `{id}`, `{slug}` and `{kind}`.
    /// The default is `{id}-{slug}.md`.
    pub file_name: String,
}

impl ExportProfile {
    /// Builds the profile from the raw values. The keys of `layout` become kinds.
    fn from_raw(raw: ExportRaw, file: &Path, index: usize) -> Result<ExportProfile> {
        let key = format!("exports[{index}]");
        let mut layout = BTreeMap::new();
        for (name, value) in raw.layout {
            let Some(kind) = Kind::parse(&name) else {
                return Err(error_at(
                    file,
                    &format!("{key}.layout.{name}"),
                    format!("unknown kind `{name}`"),
                ));
            };
            layout.insert(kind, value);
        }
        Ok(ExportProfile {
            name: raw.name,
            flavor: raw.flavor,
            to: raw.to,
            where_: raw.where_,
            layout,
            file_name: raw.file_name,
        })
    }
}

/// The flavor of an export (`exports[i].flavor`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Flavor {
    /// The files for Obsidian.
    #[default]
    Obsidian,
    /// The files with no block ids.
    Plain,
}

/// The items to export (`exports[i].where`). An empty list accepts each value.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ExportFilter {
    /// The kinds to export.
    pub kinds: Vec<Kind>,
    /// The projects to export.
    pub projects: Vec<String>,
    /// The import sources to export.
    pub sources: Vec<String>,
    /// The statuses to export.
    pub statuses: Vec<Status>,
}

/// The keys of a source of each format.
const SOURCE_KEYS: [&str; 5] = ["name", "format", "path", "glob", "exclude"];
/// The keys of a source with the `markdown` format.
const MARKDOWN_KEYS: [&str; 8] = [
    "kind",
    "key",
    "title",
    "project",
    "status",
    "fields",
    "links",
    "archive-missing",
];

/// Reads one source. The allowed keys depend on the format, thus the keys are checked here.
fn parse_source(value: &Yaml, file: &Path, index: usize) -> Result<SourceConfig> {
    let key = format!("sources[{index}]");
    let Some(map) = value.as_mapping() else {
        return Err(error_at(file, &key, "the source must be a map"));
    };
    let format: SourceFormat = match read_optional(file, &key, map, "format")? {
        Some(format) => format,
        None => return Err(error_at(file, &format!("{key}.format"), "missing key")),
    };
    let markdown = format == SourceFormat::Markdown;
    for (name, _) in map {
        let Some(name) = name.as_str() else {
            continue;
        };
        let name_key = format!("{key}.{name}");
        if SOURCE_KEYS.contains(&name) {
            continue;
        }
        if MARKDOWN_KEYS.contains(&name) {
            if !markdown {
                return Err(error_at(
                    file,
                    &name_key,
                    "the key is only for a source with the format `markdown`",
                ));
            }
            continue;
        }
        return Err(error_at(file, &name_key, "unknown key"));
    }
    let markdown = if markdown {
        Some(parse_markdown_source(file, &key, map)?)
    } else {
        None
    };
    Ok(SourceConfig {
        name: read_required(file, &key, map, "name")?,
        format,
        path: read_required(file, &key, map, "path")?,
        glob: read_optional(file, &key, map, "glob")?.unwrap_or_else(default_glob),
        exclude: read_optional(file, &key, map, "exclude")?.unwrap_or_default(),
        markdown,
    })
}

/// Reads the keys of a `markdown` source.
fn parse_markdown_source(file: &Path, key: &str, map: &Mapping) -> Result<MarkdownSource> {
    Ok(MarkdownSource {
        kind: read_required(file, key, map, "kind")?,
        key: read_optional(file, key, map, "key")?.unwrap_or_default(),
        title: read_optional(file, key, map, "title")?.unwrap_or(TitleRule::FirstH1),
        project: read_optional(file, key, map, "project")?.unwrap_or(ProjectRule::None),
        status: match map.get("status").filter(|value| !value.is_null()) {
            Some(value) => match value.as_sequence() {
                // Each glob is read alone, thus an error has the key of the glob.
                Some(items) => {
                    let mut globs = Vec::with_capacity(items.len());
                    for (position, item) in items.iter().enumerate() {
                        globs.push(read_at(file, &format!("{key}.status[{position}]"), item)?);
                    }
                    StatusRule::ByGlob(globs)
                }
                None => read_at(file, &format!("{key}.status"), value)?,
            },
            None => StatusRule::Default,
        },
        fields: match map.get("fields").filter(|value| !value.is_null()) {
            // Each entry is read alone, thus an error has the key of the entry.
            Some(value) => {
                let Some(entries) = value.as_mapping() else {
                    return Err(error_at(
                        file,
                        &format!("{key}.fields"),
                        "the value must be a map",
                    ));
                };
                let mut fields = BTreeMap::new();
                for (name, item) in entries {
                    let Some(name) = name.as_str() else {
                        return Err(error_at(
                            file,
                            &format!("{key}.fields"),
                            "each name of a field must be a string",
                        ));
                    };
                    fields.insert(
                        name.to_owned(),
                        read_at(file, &format!("{key}.fields.{name}"), item)?,
                    );
                }
                fields
            }
            None => BTreeMap::new(),
        },
        links: read_optional(file, key, map, "links")?.unwrap_or_default(),
        archive_missing: read_optional(file, key, map, "archive-missing")?.unwrap_or(false),
    })
}

/// The form of a rule of a `markdown` source in YAML.
enum RuleForm {
    /// An empty value.
    Empty,
    /// A string.
    Text(String),
    /// A list.
    List(Vec<Yaml>),
    /// A map with the one key `from-field`.
    FromField(String),
}

/// The visitor that reads a rule: a string, a list, or a map with the one key `from-field`.
struct RuleVisitor;

impl<'de> Visitor<'de> for RuleVisitor {
    type Value = RuleForm;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a string, a list, or a map with the one key `from-field`")
    }

    fn visit_unit<E>(self) -> std::result::Result<RuleForm, E>
    where
        E: serde::de::Error,
    {
        Ok(RuleForm::Empty)
    }

    fn visit_str<E>(self, value: &str) -> std::result::Result<RuleForm, E>
    where
        E: serde::de::Error,
    {
        Ok(RuleForm::Text(value.to_owned()))
    }

    fn visit_seq<A>(self, mut sequence: A) -> std::result::Result<RuleForm, A::Error>
    where
        A: SeqAccess<'de>,
    {
        let mut items = Vec::new();
        while let Some(item) = sequence.next_element::<Yaml>()? {
            items.push(item);
        }
        Ok(RuleForm::List(items))
    }

    fn visit_map<A>(self, mut map: A) -> std::result::Result<RuleForm, A::Error>
    where
        A: MapAccess<'de>,
    {
        let Some(name) = map.next_key::<String>()? else {
            return Err(A::Error::custom("the map has no key"));
        };
        if name != "from-field" {
            return Err(A::Error::custom(format!(
                "unknown key `{name}` in the rule, expected `from-field`"
            )));
        }
        let field = map.next_value::<String>()?;
        if map.next_entry::<Yaml, Yaml>()?.is_some() {
            return Err(A::Error::custom(
                "the rule must have the one key `from-field`",
            ));
        }
        Ok(RuleForm::FromField(field))
    }
}

impl<'de> Deserialize<'de> for TitleRule {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        match deserializer.deserialize_any(RuleVisitor)? {
            RuleForm::Text(name) => match name.as_str() {
                "first-h1" => Ok(TitleRule::FirstH1),
                "filename" => Ok(TitleRule::Filename),
                other => Err(D::Error::custom(format!(
                    "unknown rule `{other}`, expected `first-h1`, `filename` or a map with the key `from-field`"
                ))),
            },
            RuleForm::FromField(field) => Ok(TitleRule::FromField(field)),
            RuleForm::Empty => Err(D::Error::custom("the rule is empty")),
            RuleForm::List(_) => Err(D::Error::custom(
                "a list is not allowed: the rule is a string or a map with the key `from-field`",
            )),
        }
    }
}

impl<'de> Deserialize<'de> for ProjectRule {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        match deserializer.deserialize_any(RuleVisitor)? {
            RuleForm::Empty => Ok(ProjectRule::None),
            RuleForm::Text(name) if name == "first-folder" => Ok(ProjectRule::FirstFolder),
            RuleForm::Text(name) => Ok(ProjectRule::Fixed(name)),
            RuleForm::FromField(field) => Ok(ProjectRule::FromField(field)),
            RuleForm::List(_) => Err(D::Error::custom(
                "a list is not allowed: the rule is empty, a string, or a map with the key `from-field`",
            )),
        }
    }
}

impl<'de> Deserialize<'de> for StatusRule {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        match deserializer.deserialize_any(RuleVisitor)? {
            RuleForm::Empty => Ok(StatusRule::Default),
            RuleForm::FromField(field) => Ok(StatusRule::FromField(field)),
            RuleForm::Text(_) => Err(D::Error::custom(
                "a string is not allowed: the rule is empty, a list of `{glob, status}`, or a map with the key `from-field`",
            )),
            RuleForm::List(items) => {
                let mut globs = Vec::with_capacity(items.len());
                for item in items {
                    let glob = serde_yaml_ng::from_value::<StatusGlob>(item)
                        .map_err(|error| D::Error::custom(error.to_string()))?;
                    globs.push(glob);
                }
                Ok(StatusRule::ByGlob(globs))
            }
        }
    }
}

impl<'de> Deserialize<'de> for FieldConfig {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = FieldRaw::deserialize(deserializer)?;
        Ok(FieldConfig {
            name: raw.name,
            type_: raw.type_.field_type(raw.values),
            required: raw.required,
        })
    }
}

/// The name of the type of a field in YAML (FR-8).
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum FieldTypeTag {
    Text,
    Integer,
    Number,
    Date,
    Enum,
    Url,
    ItemRef,
}

impl FieldTypeTag {
    /// The type, with the values of the form `enum`.
    fn field_type(self, values: Vec<String>) -> FieldType {
        match self {
            FieldTypeTag::Text => FieldType::Text,
            FieldTypeTag::Integer => FieldType::Integer,
            FieldTypeTag::Number => FieldType::Number,
            FieldTypeTag::Date => FieldType::Date,
            FieldTypeTag::Enum => FieldType::Enum { values },
            FieldTypeTag::Url => FieldType::Url,
            FieldTypeTag::ItemRef => FieldType::ItemRef,
        }
    }
}

/// The YAML form of a field of a kind.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FieldRaw {
    name: String,
    #[serde(rename = "type")]
    type_: FieldTypeTag,
    #[serde(default)]
    required: bool,
    #[serde(default)]
    values: Vec<String>,
}

/// The YAML form of the config. The sources and the export profiles need a check by hand.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigRaw {
    #[serde(default = "default_data_dir")]
    data_dir: PathBuf,
    #[serde(default)]
    server: ServerConfig,
    #[serde(default)]
    defaults: DefaultsConfig,
    #[serde(default)]
    projects: BTreeMap<String, ProjectConfig>,
    #[serde(default)]
    kinds: BTreeMap<String, KindConfig>,
    #[serde(default)]
    relation_types: Vec<RelationTypeConfig>,
    #[serde(default)]
    search: SearchConfig,
    #[serde(default)]
    llm: LlmConfig,
    #[serde(default)]
    ask: AskConfig,
    #[serde(default)]
    snapshots: SnapshotsRaw,
    #[serde(default)]
    log: LogConfig,
    #[serde(default)]
    sources: Vec<Yaml>,
    #[serde(default)]
    exports: Vec<ExportRaw>,
}

/// The YAML form of `snapshots`: the directory is absent when the config does not set it.
#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct SnapshotsRaw {
    dir: Option<PathBuf>,
    keep: u32,
}

impl Default for SnapshotsRaw {
    fn default() -> SnapshotsRaw {
        SnapshotsRaw {
            dir: None,
            keep: SnapshotsConfig::default().keep,
        }
    }
}

/// The YAML form of an export profile. The keys of `layout` are checked by hand.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportRaw {
    name: String,
    flavor: Flavor,
    to: PathBuf,
    #[serde(default, rename = "where")]
    where_: ExportFilter,
    #[serde(default)]
    layout: BTreeMap<String, String>,
    #[serde(default = "default_file_name")]
    file_name: String,
}

/// The default directory of the data, in the form with `~`.
fn default_data_dir() -> PathBuf {
    PathBuf::from("~/.local/share/nazarick")
}

/// The default glob of a source.
fn default_glob() -> String {
    "**/*.md".to_string()
}

/// The default pattern of the name of an exported file.
fn default_file_name() -> String {
    "{id}-{slug}.md".to_string()
}

/// The home directory of the user, or `None` when it is not known.
fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
}

/// Expands `~` at the start of the path, and makes the path relative to `base` when it is
/// relative.
fn resolve(path: &Path, base: &Path, file: &Path, key: &str) -> Result<PathBuf> {
    let text = path.to_string_lossy();
    if text == "~" {
        return home_dir().ok_or_else(|| error_at(file, key, "the home directory is not known"));
    }
    if let Some(rest) = text.strip_prefix("~/") {
        let home =
            home_dir().ok_or_else(|| error_at(file, key, "the home directory is not known"))?;
        return Ok(home.join(rest));
    }
    if path.is_absolute() {
        return Ok(path.to_path_buf());
    }
    Ok(base.join(path))
}

/// Checks that the directory of the snapshots is absolute after the resolution of the paths.
/// The load makes the path of the config file absolute, so the resolution always gives an
/// absolute path: this check is a guard, because the daemon and the snapshots need a
/// directory that does not depend on the current directory of a process.
fn check_snapshot_dir(dir: &Path, file: &Path) -> Result<()> {
    if dir.is_absolute() {
        return Ok(());
    }
    Err(error_at(
        file,
        "snapshots.dir",
        "snapshots.dir must be an absolute path",
    ))
}

/// Reads the config file. A missing file gives an error with the path.
fn read_file(path: &Path) -> Result<String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Err(error_at(path, "", "the config file is not found"))
        }
        Err(error) => Err(error_at(
            path,
            "",
            format!("the config file is not readable: {error}"),
        )),
    }
}

/// Makes an error of the config: `<file>: <key>: <reason>`.
fn error_at(file: &Path, key: &str, reason: impl fmt::Display) -> Error {
    let file = file.display().to_string();
    let details = if key.is_empty() {
        json!({ "file": file })
    } else {
        json!({ "file": file, "key": key })
    };
    let message = if key.is_empty() {
        format!("{file}: {reason}")
    } else {
        format!("{file}: {key}: {reason}")
    };
    Error::new(ErrorCode::InvalidArgument, message, details)
}

/// Joins two parts of the path of a key.
fn join(prefix: &str, key: &str) -> String {
    if prefix.is_empty() {
        key.to_string()
    } else if key.is_empty() {
        prefix.to_string()
    } else {
        format!("{prefix}.{key}")
    }
}

/// Converts an error of the YAML parser into an error of the config. `prefix` is the path of
/// the value that the parser read. The parser adds its own path to the message when it has
/// one. The name of a missing key and of an unknown key is in the message: the key of the
/// error becomes the path of that key.
fn yaml_error(file: &Path, prefix: &str, error: serde_yaml_ng::Error) -> Error {
    let mut text = error.to_string();
    if let Some(place) = error.location() {
        let end = format!(" at line {} column {}", place.line(), place.column());
        if let Some(rest) = text.strip_suffix(&end) {
            text = rest.to_owned();
        }
    }
    let (path, reason) = match text.split_once(": ") {
        Some((path, reason)) if is_key_path(path) => (path, reason),
        _ => ("", text.as_str()),
    };
    let key = join(prefix, path);
    for (start, replacement) in [
        ("missing field `", "missing key"),
        ("unknown field `", "unknown key"),
    ] {
        if let Some(rest) = reason.strip_prefix(start)
            && let Some(name) = rest.split('`').next()
        {
            return error_at(file, &join(&key, name), replacement);
        }
    }
    error_at(file, &key, reason)
}

/// `true` when the text has the form of the path of a key, for example `kinds.task.statuses[0]`.
fn is_key_path(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '.' | '[' | ']' | '_' | '-'))
}

/// Reads one value of the config as `T`.
fn read_at<T>(file: &Path, key: &str, value: &Yaml) -> Result<T>
where
    T: DeserializeOwned,
{
    serde_yaml_ng::from_value(value.clone()).map_err(|error| yaml_error(file, key, error))
}

/// Reads the value of a required key of a map. An empty value is the same as an absent key.
fn read_required<T>(file: &Path, key: &str, map: &Mapping, name: &str) -> Result<T>
where
    T: DeserializeOwned,
{
    match map.get(name).filter(|value| !value.is_null()) {
        Some(value) => read_at(file, &join(key, name), value),
        None => Err(error_at(file, &join(key, name), "missing key")),
    }
}

/// Reads the value of an optional key of a map. An empty value is the same as an absent key.
fn read_optional<T>(file: &Path, key: &str, map: &Mapping, name: &str) -> Result<Option<T>>
where
    T: DeserializeOwned,
{
    match map.get(name).filter(|value| !value.is_null()) {
        Some(value) => read_at(file, &join(key, name), value).map(Some),
        None => Ok(None),
    }
}

/// `true` when the name agrees with `^[A-Z][A-Za-z]*$`.
fn is_status_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|first| first.is_ascii_uppercase())
        && chars.all(|c| c.is_ascii_alphabetic())
}

/// `true` when the name agrees with `^[a-z][a-z0-9_]*$`.
fn is_field_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|first| first.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// `true` when the value is a relative path with no `..`.
fn is_layout(value: &str) -> bool {
    let path = Path::new(value);
    !path.is_absolute()
        && path
            .components()
            .all(|component| component != std::path::Component::ParentDir)
}

/// Checks the pattern of the name of an exported file: the placeholders are `{id}`, `{slug}`
/// and `{kind}`, and the name ends with `.md` and has no slash.
fn check_file_name(file: &Path, key: &str, name: &str) -> Result<()> {
    if name.contains('/') || name.contains('\\') {
        return Err(error_at(file, key, "the value must have no slash"));
    }
    if !name.ends_with(".md") {
        return Err(error_at(file, key, "the value must end with `.md`"));
    }
    let mut placeholder = String::new();
    let mut inside = false;
    for ch in name.chars() {
        match ch {
            '{' if inside => {
                return Err(error_at(file, key, "a placeholder has `{` inside"));
            }
            '{' => {
                inside = true;
                placeholder.clear();
            }
            '}' if inside => {
                if !matches!(placeholder.as_str(), "id" | "slug" | "kind") {
                    return Err(error_at(
                        file,
                        key,
                        format!(
                            "the placeholder `{{{placeholder}}}` is not known, expected `{{id}}`, `{{slug}}` or `{{kind}}`"
                        ),
                    ));
                }
                inside = false;
            }
            '}' => return Err(error_at(file, key, "a `}` has no `{`")),
            ch if inside => placeholder.push(ch),
            _ => {}
        }
    }
    if inside {
        return Err(error_at(file, key, "a `{` has no `}`"));
    }
    Ok(())
}

/// Checks that each name is unique in its list. An error has the key `sources[i].name` or
/// `exports[i].name` of the second value.
fn check_unique_names(file: &Path, list: &str, names: &[&str]) -> Result<()> {
    for (index, name) in names.iter().enumerate() {
        if names[..index].contains(name) {
            return Err(error_at(
                file,
                &format!("{list}[{index}].name"),
                format!("the name `{name}` is not unique"),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A temporary directory for one test. It is under `target/` of the workspace, thus a test
    /// changes nothing outside the repository.
    struct TestDir(PathBuf);

    impl TestDir {
        fn new(name: &str) -> TestDir {
            let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/tmp/config-tests")
                .join(format!("{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("the directory of the test");
            TestDir(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }

        /// Writes the text to `config.yaml` in the directory and loads it.
        fn load(&self, text: &str) -> Result<Config> {
            let path = self.0.join("config.yaml");
            std::fs::write(&path, text).expect("the config file of the test");
            Config::load(&path)
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn example_path() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config/nazarick.example.yaml")
    }

    /// Loads the text and checks the message of the error: `<file>: <expected>`.
    fn assert_error(dir: &TestDir, text: &str, expected: &str) {
        let file = dir.path().join("config.yaml");
        match dir.load(text) {
            Ok(_) => panic!("the config must give this error: {expected}"),
            Err(error) => assert_eq!(error.message, format!("{}: {expected}", file.display())),
        }
    }

    /// Loads a config with one `markdown` source of the kind `task`. `head` adds keys before
    /// `sources`. `keys` adds keys to the source, with an indentation of 4 spaces.
    fn load_with_source(dir: &TestDir, head: &str, keys: &str) -> Result<Config> {
        let text = format!(
            "data_dir: data\n{head}\nsources:\n  - name: work\n    format: markdown\n    path: notes\n    kind: task\n{keys}\n"
        );
        dir.load(&text)
    }

    /// Loads a config with one export profile. `keys` adds keys to the profile, with an
    /// indentation of 4 spaces.
    fn load_with_export(dir: &TestDir, keys: &str) -> Result<Config> {
        let text = format!(
            "data_dir: data\nexports:\n  - name: obsidian\n    flavor: obsidian\n    to: notes\n{keys}\n"
        );
        dir.load(&text)
    }

    /// The lines of one commented block of the example file: from the line `# {first}` to the
    /// end of the comment, without `# ` at the start of each line.
    fn commented_block(example: &str, first: &str) -> String {
        let lines: Vec<&str> = example.lines().collect();
        let start = lines
            .iter()
            .position(|line| *line == format!("# {first}"))
            .expect("the block is in the example file");
        let mut block = String::new();
        for line in &lines[start..] {
            let Some(rest) = line.strip_prefix("# ") else {
                break;
            };
            block.push_str(rest);
            block.push('\n');
        }
        assert!(block.len() > first.len() + 1, "the block has lines");
        block
    }

    #[test]
    fn the_example_file_loads() {
        let Some(home) = home_dir() else {
            eprintln!("HOME is not set: the test does nothing");
            return;
        };
        let config = Config::load(&example_path()).expect("the example config loads");
        assert_eq!(config.data_dir(), home.join(".local/share/nazarick"));
        assert_eq!(
            config.snapshot_dir(),
            home.join(".local/share/nazarick/snapshots")
        );
        assert_eq!(config.snapshot_keep(), 30);
        assert_eq!(
            config.server,
            ServerConfig {
                port: 7411,
                web_port: 7412,
                web_dir: Some(home.join(".local/share/nazarick/web")),
            }
        );
        assert_eq!(config.web_dir(), home.join(".local/share/nazarick/web"));
        assert_eq!(
            config.defaults.trunks,
            ["main", "master", "trunk", "develop"]
        );
        assert_eq!(config.projects["demo_web_app"].trunk, "main");
        assert_eq!(
            config.projects["demo_web_app"].workspaces,
            ["ws-one", "ws-two"]
        );
        assert!(config.is_project("demo_web_app"));
        assert!(!config.is_project("other"));
        let task = &config.kinds[&Kind::Task];
        assert_eq!(
            task.fields,
            [FieldConfig {
                name: "area".to_string(),
                type_: FieldType::Text,
                required: false
            }]
        );
        assert_eq!(
            task.statuses,
            [StatusConfig {
                name: "Review".to_string(),
                after: Some(Status("PR".to_string())),
                terminal: false
            }]
        );
        assert_eq!(config.kinds.len(), 1);
        assert_eq!(
            config.relation_types,
            [RelationTypeConfig {
                name: "depends-on".to_string(),
                from: vec![Kind::Task],
                to: vec![Kind::Task]
            }]
        );
        assert_eq!(config.search.weights.title, 5.0);
        assert_eq!(config.search.weights.body, 1.0);
        assert_eq!(config.llm.timeout, 20);
        assert_eq!(config.llm.max_tokens, 2000);
        assert_eq!(config.ask.whole_page_lines, 60);
        assert_eq!(config.ask.max_blocks, 40);
        assert_eq!(config.log.level, "info");
        assert!(config.log.file);
        assert!(config.sources.is_empty());
        assert!(config.exports.is_empty());
    }

    #[test]
    fn the_commented_examples_of_a_source_and_of_an_export_load() {
        if home_dir().is_none() {
            eprintln!("HOME is not set: the test does nothing");
            return;
        }
        let example = std::fs::read_to_string(example_path()).expect("the example file");
        let dir = TestDir::new("commented-examples");
        let text = format!(
            "projects: {{ demo: {{ trunk: main, workspaces: [ws-demo] }} }}\n{}\n{}",
            commented_block(&example, "sources:"),
            commented_block(&example, "exports:")
        );
        let config = dir.load(&text).expect("the commented examples are valid");

        assert_eq!(config.sources.len(), 4);
        let work = config.source("work").expect("the source `work`");
        assert_eq!(work.format, SourceFormat::Markdown);
        assert_eq!(work.glob, "**/*.md");
        assert_eq!(work.exclude, ["templates/**"]);
        let rules = work.markdown.as_ref().expect("the rules of the source");
        assert_eq!(rules.kind, Kind::Task);
        assert_eq!(rules.key, ImportKey::Path);
        assert_eq!(rules.title, TitleRule::FirstH1);
        assert_eq!(rules.project, ProjectRule::FirstFolder);
        assert_eq!(
            rules.status,
            StatusRule::ByGlob(vec![StatusGlob {
                glob: "done/**".to_string(),
                status: Status("Completed".to_string())
            }])
        );
        assert_eq!(
            rules.fields,
            BTreeMap::from([(
                "priority".to_string(),
                FieldFrom {
                    from: "priority".to_string()
                }
            )])
        );
        assert_eq!(rules.links, LinksRule::Relations);
        assert!(!rules.archive_missing);
        let vault = config.source("vault").expect("the source `vault`");
        assert_eq!(vault.format, SourceFormat::NazarickFull);
        assert!(vault.markdown.is_none());

        // The sources `notes` and `plans`: the shortest forms of a source `markdown`.
        let notes = config.source("notes").expect("the source `notes`");
        let rules = notes.markdown.as_ref().expect("the rules of the source");
        assert_eq!(rules.kind, Kind::Memory);
        assert_eq!(rules.title, TitleRule::FromField("title".to_string()));
        assert_eq!(
            rules.fields,
            BTreeMap::from([(
                "when_to_read".to_string(),
                FieldFrom {
                    from: "when_to_read".to_string()
                }
            )])
        );
        assert!(rules.archive_missing);
        assert_eq!(rules.links, LinksRule::None);
        let plans = config.source("plans").expect("the source `plans`");
        assert_eq!(plans.exclude, ["drafts/**"]);
        let rules = plans.markdown.as_ref().expect("the rules of the source");
        assert_eq!(rules.kind, Kind::Plan);
        assert_eq!(rules.title, TitleRule::FirstH1);
        assert_eq!(
            rules.status,
            StatusRule::ByGlob(vec![StatusGlob {
                glob: "archive/**".to_string(),
                status: Status("Archived".to_string())
            }])
        );
        assert_eq!(rules.fields.keys().collect::<Vec<_>>(), ["phase"]);

        let export = config.export_profile("obsidian").expect("the profile");
        assert_eq!(export.flavor, Flavor::Obsidian);
        assert_eq!(
            export.where_,
            ExportFilter {
                kinds: vec![Kind::Task, Kind::Plan],
                projects: vec!["demo_web_app".to_string()],
                sources: vec!["work".to_string()],
                statuses: vec![Status("Initial".to_string()), Status("PR".to_string())],
            }
        );
        assert_eq!(
            export.layout,
            BTreeMap::from([
                (Kind::Task, "tasks".to_string()),
                (Kind::Plan, "plans".to_string())
            ])
        );
        assert_eq!(export.file_name, "{id}-{slug}.md");
    }

    #[test]
    fn an_unknown_key_gives_the_file_and_the_key() {
        let dir = TestDir::new("unknown-key");
        assert_error(
            &dir,
            "data_dir: /tmp/nazarick-test\nprot: 1\n",
            "prot: unknown key",
        );
        assert_error(
            &dir,
            "server: { port: 7411, prot: 2 }\n",
            "server.prot: unknown key",
        );
        assert_error(
            &dir,
            "kinds:\n  task:\n    statuses: [{ name: Review, after: PR, terminal: false, extr: 1 }]\n",
            "kinds.task.statuses[0].extr: unknown key",
        );
        assert_error(
            &dir,
            "kinds:\n  task:\n    fields: [{ name: area, type: txt }]\n",
            "kinds.task.fields[0].type: unknown variant `txt`, expected one of `text`, `integer`, `number`, `date`, `enum`, `url`, `item_ref`",
        );
        assert_error(
            &dir,
            "kinds:\n  task:\n    fields: [{ name: area, typ: text }]\n",
            "kinds.task.fields[0].typ: unknown key",
        );
        assert_error(
            &dir,
            "llm: { model: m, timeout: 3, timeut: 4 }\n",
            "llm.timeut: unknown key",
        );
        assert_error(
            &dir,
            "defaults: { trunks: [main], trunk: [main] }\n",
            "defaults.trunk: unknown key",
        );
        assert_error(
            &dir,
            "relation_types: [{ name: a, from: [task], to: [task], via: x }]\n",
            "relation_types[0].via: unknown key",
        );
        assert_error(
            &dir,
            "ask: { whole_page_lines: 10, max_blocks: 5, max_lines: 3 }\n",
            "ask.max_lines: unknown key",
        );
        assert_error(
            &dir,
            "snapshots: { keep: 3, dir: /tmp/x, keeep: 2 }\n",
            "snapshots.keeep: unknown key",
        );
        assert_error(
            &dir,
            "log: { level: info, file: true, files: true }\n",
            "log.files: unknown key",
        );
        assert_error(
            &dir,
            "projects:\n  demo: { trunk: main, workspaces: [ws], workspace: [ws] }\n",
            "projects.demo.workspace: unknown key",
        );
        assert_error(
            &dir,
            "search:\n  weights: { title: 1.0, titel: 2.0 }\n",
            "search.weights.titel: unknown key",
        );
    }

    #[test]
    fn an_unknown_key_of_a_source_gives_the_key_of_the_source() {
        let dir = TestDir::new("unknown-source-key");
        assert_error(
            &dir,
            "sources:\n  - { name: work, format: markdown, path: /tmp/notes, kind: task, titel: first-h1 }\n",
            "sources[0].titel: unknown key",
        );
        assert_error(
            &dir,
            "sources:\n  - { name: work, format: nazarick-full, path: /tmp/notes, title: first-h1 }\n",
            "sources[0].title: the key is only for a source with the format `markdown`",
        );
        assert_error(
            &dir,
            "sources:\n  - { name: work, format: nazarick-full, path: /tmp/notes, kind: task }\n",
            "sources[0].kind: the key is only for a source with the format `markdown`",
        );
        assert_error(
            &dir,
            "sources:\n  - { name: work, format: nazarick-full, path: /tmp/notes, glob: '*.md', glog: '*.txt' }\n",
            "sources[0].glog: unknown key",
        );
        assert_error(
            &dir,
            "exports:\n  - { name: e, flavor: plain, to: /tmp/out, filename: '{id}.md' }\n",
            "exports[0].filename: unknown key",
        );
        assert_error(
            &dir,
            "exports:\n  - { name: e, flavor: plain, to: /tmp/out, where: { kinds: [task], kind: [task] } }\n",
            "exports[0].where.kind: unknown key",
        );
        assert_error(
            &dir,
            "sources:\n  - { name: work, format: markdown, path: /tmp/notes, kind: task, status: [{ glob: 'a', status: PR, globb: 'b' }] }\n",
            "sources[0].status[0].globb: unknown key",
        );
        assert_error(
            &dir,
            "sources:\n  - { name: work, format: markdown, path: /tmp/notes, kind: task, fields: { area: { from: area, frm: x } } }\n",
            "sources[0].fields.area.frm: unknown key",
        );
    }

    #[test]
    fn a_missing_file_gives_the_path() {
        let dir = TestDir::new("missing-file");
        let path = dir.path().join("missing").join("config.yaml");
        let error = Config::load(&path).expect_err("the file is missing");
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert_eq!(
            error.message,
            format!("{}: the config file is not found", path.display())
        );
    }

    #[test]
    fn a_file_that_is_not_a_config_gives_an_error_with_the_path() {
        let dir = TestDir::new("bad-file");
        let file = dir.path().join("config.yaml");
        let error = dir
            .load("data_dir: [a\n")
            .expect_err("the file is not valid YAML");
        assert!(
            error
                .message
                .starts_with(&format!("{}: the file is not valid YAML: ", file.display())),
            "the message is: {}",
            error.message
        );
        assert_error(
            &dir,
            "- a\n- b\n",
            "the file must be a map with the keys of the config",
        );
        assert_error(
            &dir,
            "data_dir\n",
            "the file must be a map with the keys of the config",
        );
    }

    #[test]
    fn an_empty_file_gives_the_default_config() {
        let Some(home) = home_dir() else {
            eprintln!("HOME is not set: the test does nothing");
            return;
        };
        let dir = TestDir::new("empty-file");
        let config = dir.load("").expect("an empty file is the default config");
        let default = Config {
            data_dir: home.join(".local/share/nazarick"),
            snapshots: SnapshotsConfig {
                dir: home.join(".local/share/nazarick/snapshots"),
                ..SnapshotsConfig::default()
            },
            ..Config::default()
        };
        assert_eq!(config, default);
        assert!(dir.load("# a comment only\n").is_ok());
    }

    #[test]
    fn a_tilde_expands_to_the_home_directory() {
        let Some(home) = home_dir() else {
            eprintln!("HOME is not set: the test does nothing");
            return;
        };
        let dir = TestDir::new("tilde");
        let config = dir
            .load("data_dir: ~/nazarick-config-test-data\nsnapshots: { dir: ~/nazarick-config-test-snapshots, keep: 3 }\n")
            .expect("the config loads");
        assert_eq!(config.data_dir(), home.join("nazarick-config-test-data"));
        assert_eq!(
            config.snapshot_dir(),
            home.join("nazarick-config-test-snapshots")
        );
        assert_eq!(config.snapshot_keep(), 3);

        let config = dir
            .load("data_dir: ~\n")
            .expect("`~` alone is the home directory");
        assert_eq!(config.data_dir(), &home);
    }

    #[test]
    fn the_directory_of_the_frontend_is_web_under_the_data_dir_by_default() {
        let dir = TestDir::new("web-dir-default");
        let config = dir.load("data_dir: data\n").expect("the config loads");
        assert_eq!(config.server.web_dir, None);
        assert_eq!(config.web_dir(), dir.path().join("data").join("web"));

        // An empty value is the same as an absent key.
        let config = dir
            .load("data_dir: data\nserver:\n  web_dir:\n")
            .expect("the config loads");
        assert_eq!(config.server.web_dir, None);
        assert_eq!(config.web_dir(), dir.path().join("data").join("web"));
    }

    #[test]
    fn the_directory_of_the_frontend_expands_a_tilde_and_resolves_a_relative_path() {
        let Some(home) = home_dir() else {
            eprintln!("HOME is not set: the test does nothing");
            return;
        };
        let dir = TestDir::new("web-dir-paths");
        let config = dir
            .load("data_dir: data\nserver:\n  web_dir: ~/projects/nazarick/web/dist\n")
            .expect("the config loads");
        assert_eq!(config.web_dir(), home.join("projects/nazarick/web/dist"));

        let config = dir
            .load("data_dir: data\nserver:\n  web_dir: web/dist\n")
            .expect("the config loads");
        assert_eq!(config.web_dir(), dir.path().join("web").join("dist"));

        let config = dir
            .load("data_dir: data\nserver:\n  web_dir: /tmp/nazarick-web\n")
            .expect("an absolute path stays as it is");
        assert_eq!(config.web_dir(), Path::new("/tmp/nazarick-web"));
    }

    #[test]
    fn a_relative_path_is_relative_to_the_directory_of_the_config_file() {
        let dir = TestDir::new("relative-path");
        let config = dir
            .load("data_dir: data\nsources:\n  - { name: work, format: markdown, path: ../notes, kind: task }\nexports:\n  - { name: e, flavor: plain, to: out }\n")
            .expect("the config loads");
        assert_eq!(config.data_dir(), &dir.path().join("data"));
        assert_eq!(
            config.snapshot_dir(),
            &dir.path().join("data").join("snapshots")
        );
        assert_eq!(config.sources[0].path, dir.path().join("../notes"));
        assert_eq!(config.exports[0].to, dir.path().join("out"));

        let config = dir
            .load("data_dir: /tmp/nazarick-absolute\n")
            .expect("an absolute path stays as it is");
        assert_eq!(config.data_dir(), Path::new("/tmp/nazarick-absolute"));
    }

    #[test]
    fn the_directory_of_the_snapshots_is_absolute_after_the_load() {
        // A relative directory gives the error of the config.
        let dir = TestDir::new("snapshot-dir");
        let error = check_snapshot_dir(Path::new("data/snapshots"), &dir.path().join("c.yaml"))
            .expect_err("a relative directory");
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert_eq!(
            error.message,
            format!(
                "{}: snapshots.dir: snapshots.dir must be an absolute path",
                dir.path().join("c.yaml").display()
            )
        );
        assert_eq!(error.details["key"], json!("snapshots.dir"));
        // An absolute directory loads, and a directory relative to the file of the config
        // becomes absolute.
        check_snapshot_dir(&dir.path().join("snapshots"), dir.path()).unwrap();
        let config = dir
            .load("data_dir: /tmp/nazarick-absolute\nsnapshots: { dir: snaps }\n")
            .expect("the config loads");
        assert_eq!(config.snapshot_dir(), &dir.path().join("snaps"));
        assert!(config.snapshot_dir().is_absolute());
    }

    /// A relative path from `from` to `to`, with `..` for the way up. The two paths must be
    /// on the same root.
    fn relative_path(from: &Path, to: &Path) -> PathBuf {
        let from: Vec<_> = from.components().collect();
        let to: Vec<_> = to.components().collect();
        let common = from
            .iter()
            .zip(to.iter())
            .take_while(|(a, b)| a == b)
            .count();
        let mut relative = PathBuf::new();
        for _ in common..from.len() {
            relative.push("..");
        }
        for part in &to[common..] {
            relative.push(part.as_os_str());
        }
        relative
    }

    #[test]
    fn a_config_loaded_through_a_relative_path_has_absolute_paths() {
        // The current directory does not change: the test computes a relative path from it
        // to the config file, and the load makes the paths of the config absolute.
        let dir = TestDir::new("relative-load");
        let file = dir.path().join("config.yaml");
        std::fs::write(&file, "data_dir: data\n").expect("the config file of the test");
        let cwd = std::fs::canonicalize(std::env::current_dir().expect("the current directory"))
            .expect("the current directory is readable");
        let file = std::fs::canonicalize(&file).expect("the config file is readable");
        if cwd.components().next() != file.components().next() {
            println!(
                "skip: the current directory {} and the config file {} are not on the same root",
                cwd.display(),
                file.display()
            );
            return;
        }
        let relative = relative_path(&cwd, &file);
        assert!(relative.is_relative(), "{}", relative.display());
        let config = Config::load(&relative).expect("the config loads through a relative path");
        assert!(
            config.data_dir().is_absolute(),
            "{}",
            config.data_dir().display()
        );
        assert!(
            config.snapshot_dir().is_absolute(),
            "{}",
            config.snapshot_dir().display()
        );
    }

    #[test]
    fn the_port_and_the_web_port_are_different() {
        let dir = TestDir::new("ports");
        assert_error(
            &dir,
            "server: { port: 7411, web_port: 7411 }\n",
            "server.web_port: the value is equal to `port` (7411)",
        );
        assert!(dir.load("server: { port: 7411, web_port: 7413 }\n").is_ok());
    }

    #[test]
    fn a_project_has_a_trunk_that_is_not_empty() {
        let dir = TestDir::new("trunk");
        assert_error(
            &dir,
            "projects: { demo: { workspaces: [ws-demo] } }\n",
            "projects.demo.trunk: the trunk is empty",
        );
        assert_error(
            &dir,
            "projects: { demo: { trunk: '  ', workspaces: [ws-demo] } }\n",
            "projects.demo.trunk: the trunk is empty",
        );
        let config = dir
            .load("projects: { demo: { trunk: develop } }\n")
            .expect("a trunk is set");
        assert_eq!(config.projects["demo"].trunk, "develop");
    }

    #[test]
    fn the_workspaces_are_ids_or_path_patterns() {
        let dir = TestDir::new("workspaces");
        assert_error(
            &dir,
            "projects: { demo: { trunk: main, workspaces: [ws, '/a/*/b'] } }\n",
            "projects.demo.workspaces[1]: the `*` must be the last character of the value",
        );
        assert_error(
            &dir,
            "projects: { demo: { trunk: main, workspaces: [ws, '/a/**'] } }\n",
            "projects.demo.workspaces[1]: the value has more than one `*`",
        );
        assert_error(
            &dir,
            "projects: { demo: { trunk: main, workspaces: ['ws-*'] } }\n",
            "projects.demo.workspaces[0]: a pattern must start with `/`",
        );
        assert_error(
            &dir,
            "projects: { demo: { trunk: main, workspaces: ['~/projects/x/*'] } }\n",
            "projects.demo.workspaces[0]: a pattern must start with `/`",
        );
        // The two patterns are the same after the normalization.
        assert_error(
            &dir,
            "projects: { a: { trunk: main, workspaces: ['/p/*'] }, \
             b: { trunk: main, workspaces: ['/q/*', '/p/x/../*'] } }\n",
            "projects.b.workspaces[1]: the pattern `/p/x/../*` is the same as \
             `projects.a.workspaces[0]`",
        );
        assert_error(
            &dir,
            "projects: { demo: { trunk: main, workspaces: ['/p/*', '/p/*'] } }\n",
            "projects.demo.workspaces[1]: the pattern `/p/*` is the same as \
             `projects.demo.workspaces[0]`",
        );
        // A config with an id and a pattern is correct, and keeps its values as they are.
        let config = dir
            .load(
                "projects: { demo: { trunk: main, workspaces: [ws-one, \
                 /Users/u/some_project/*] } }\n",
            )
            .expect("an id and a pattern are correct");
        assert_eq!(
            config.projects["demo"].workspaces,
            ["ws-one", "/Users/u/some_project/*"]
        );
    }

    #[test]
    fn the_reads_without_an_identity_are_permitted_by_default() {
        let dir = TestDir::new("anonymous-reads");
        // The key is absent: the default is `true`.
        let config = dir
            .load("projects: { open: { trunk: main }, secret: { trunk: main, anonymous_reads: false } }\n")
            .expect("the two keys are correct");
        assert!(config.projects["open"].anonymous_reads);
        assert!(!config.projects["secret"].anonymous_reads);
        assert!(ProjectConfig::default().anonymous_reads);
        // A value that is not a boolean gives the key.
        assert_error(
            &dir,
            "projects: { demo: { trunk: main, anonymous_reads: no } }\n",
            "projects.demo.anonymous_reads: invalid type: string \"no\", expected a boolean",
        );
    }

    #[test]
    fn a_project_has_root_items() {
        let dir = TestDir::new("root-items");
        assert!(ProjectConfig::default().root_items.is_empty());
        let config = dir
            .load("projects: { demo: { trunk: main, root_items: [8, memory-index] } }\n")
            .expect("the key parses with an id and a slug");
        assert_eq!(config.projects["demo"].root_items, ["8", "memory-index"]);
        // The key is absent: the default is an empty list.
        let config = dir
            .load("projects: { demo: { trunk: main } }\n")
            .expect("the key is optional");
        assert!(config.projects["demo"].root_items.is_empty());
    }

    #[test]
    fn an_empty_value_of_root_items_gives_the_key() {
        let dir = TestDir::new("root-items-empty");
        assert_error(
            &dir,
            "projects: { demo: { trunk: main, root_items: [8, '  '] } }\n",
            "projects.demo.root_items[1]: the value is empty",
        );
    }

    #[test]
    fn a_value_of_root_items_is_unique_in_its_project() {
        let dir = TestDir::new("root-items-unique");
        // The same value in two projects loads.
        assert!(dir
            .load("projects: { a: { trunk: main, root_items: [8] }, b: { trunk: main, root_items: [8] } }\n")
            .is_ok());
        assert_error(
            &dir,
            "projects: { demo: { trunk: main, root_items: [8, memory-index, 8] } }\n",
            "projects.demo.root_items[2]: the value `8` is not unique",
        );
    }

    #[test]
    fn a_string_in_place_of_the_list_of_root_items_gives_the_type_error() {
        let dir = TestDir::new("root-items-type");
        assert_error(
            &dir,
            "projects: { demo: { trunk: main, root_items: 8 } }\n",
            "projects.demo.root_items: invalid type: integer `8`, expected a sequence",
        );
    }

    #[test]
    fn the_singular_key_root_item_is_an_unknown_key() {
        let dir = TestDir::new("root-item-singular");
        assert_error(
            &dir,
            "projects: { demo: { trunk: main, root_item: [8] } }\n",
            "projects.demo.root_item: unknown key",
        );
    }

    #[test]
    fn the_names_of_the_sources_are_unique() {
        let dir = TestDir::new("source-names");
        assert_error(
            &dir,
            "sources:\n  - { name: work, format: markdown, path: /tmp/a, kind: task }\n  - { name: other, format: nazarick-full, path: /tmp/b }\n  - { name: work, format: nazarick-full, path: /tmp/c }\n",
            "sources[2].name: the name `work` is not unique",
        );
    }

    #[test]
    fn the_names_of_the_export_profiles_are_unique() {
        let dir = TestDir::new("export-names");
        assert_error(
            &dir,
            "exports:\n  - { name: notes, flavor: plain, to: /tmp/a }\n  - { name: notes, flavor: obsidian, to: /tmp/b }\n",
            "exports[1].name: the name `notes` is not unique",
        );
    }

    #[test]
    fn a_status_name_starts_with_an_uppercase_letter_and_has_letters_only() {
        let dir = TestDir::new("status-name");
        let load = |name: &str| {
            dir.load(&format!(
                "kinds:\n  task:\n    statuses: [{{ name: {name}, after: PR }}]\n"
            ))
        };
        for name in ["review", "In Progress", "R2", "Closed2", "", "День"] {
            let file = dir.path().join("config.yaml");
            let error = load(name).expect_err("the name must give an error");
            assert_eq!(
                error.message,
                format!(
                    "{}: kinds.task.statuses[0].name: the name `{name}` does not agree with ^[A-Z][A-Za-z]*$",
                    file.display()
                )
            );
        }
        for name in ["Review", "R", "WaitingForReview", "PR", "REVIEW", "Pr"] {
            assert!(load(name).is_ok(), "the name `{name}` is valid");
        }
    }

    #[test]
    fn a_field_name_is_a_snake_case_name() {
        let dir = TestDir::new("field-name");
        let load = |name: &str| {
            dir.load(&format!(
                "kinds:\n  task:\n    fields: [{{ name: {name}, type: text }}]\n"
            ))
        };
        for name in ["Area", "2area", "area-2", "area 2"] {
            let file = dir.path().join("config.yaml");
            let error = load(name).expect_err("the name must give an error");
            assert_eq!(
                error.message,
                format!(
                    "{}: kinds.task.fields[0].name: the name `{name}` does not agree with ^[a-z][a-z0-9_]*$",
                    file.display()
                )
            );
        }
        for name in ["area", "area_2", "a"] {
            assert!(load(name).is_ok(), "the name `{name}` is valid");
        }
    }

    #[test]
    fn an_enum_field_has_values() {
        let dir = TestDir::new("enum-values");
        assert_error(
            &dir,
            "kinds:\n  task:\n    fields: [{ name: level, type: enum }]\n",
            "kinds.task.fields[0].values: the type `enum` requires `values`",
        );
        assert_error(
            &dir,
            "kinds:\n  task:\n    fields: [{ name: level, type: enum, values: [] }]\n",
            "kinds.task.fields[0].values: the type `enum` requires `values`",
        );
        let config = dir
            .load("kinds:\n  task:\n    fields: [{ name: level, type: enum, values: [Low, High], required: true }]\n")
            .expect("an enum field has values");
        assert_eq!(
            config.kinds[&Kind::Task].fields[0],
            FieldConfig {
                name: "level".to_string(),
                type_: FieldType::Enum {
                    values: vec!["Low".to_string(), "High".to_string()]
                },
                required: true
            }
        );
    }

    #[test]
    fn a_kind_of_the_config_is_a_known_kind() {
        let dir = TestDir::new("unknown-kind");
        assert_error(
            &dir,
            "kinds:\n  jobs: {}\n",
            "kinds.jobs: unknown kind `jobs`",
        );
        assert_error(
            &dir,
            "kinds:\n  Task: {}\n",
            "kinds.Task: unknown kind `Task`",
        );
        assert_error(
            &dir,
            "exports:\n  - { name: e, flavor: plain, to: /tmp/out, layout: { task: tasks, jobs: jobs } }\n",
            "exports[0].layout.jobs: unknown kind `jobs`",
        );
    }

    #[test]
    fn a_field_of_a_markdown_source_is_a_field_of_the_kind() {
        let dir = TestDir::new("source-field");
        let head = "kinds:\n  task:\n    fields: [{ name: area, type: text }]\n";
        let load = |name: &str| {
            load_with_source(
                &dir,
                head,
                &format!("    fields:\n      {name}: {{ from: value }}\n"),
            )
        };
        let file = dir.path().join("config.yaml");
        let error = load("colour").expect_err("the field is not a field of `task`");
        assert_eq!(
            error.message,
            format!(
                "{}: sources[0].fields.colour: the kind `task` has no field `colour`",
                file.display()
            )
        );
        for name in ["priority", "area"] {
            assert!(load(name).is_ok(), "`{name}` is a field of `task`");
        }
    }

    #[test]
    fn the_status_of_a_glob_is_a_status_of_the_kind() {
        let dir = TestDir::new("source-status");
        let head = "kinds:\n  task:\n    statuses: [{ name: Review, after: PR }]\n";
        let load = |status: &str| {
            load_with_source(
                &dir,
                head,
                &format!(
                    "    status:\n      - {{ glob: 'done/**', status: Completed }}\n      - {{ glob: 'review/**', status: {status} }}\n"
                ),
            )
        };
        let file = dir.path().join("config.yaml");
        let error = load("Closed").expect_err("the status is not a status of `task`");
        assert_eq!(
            error.message,
            format!(
                "{}: sources[0].status[1].status: the kind `task` has no status `Closed`",
                file.display()
            )
        );
        for status in ["PR", "Review", "Completed"] {
            assert!(load(status).is_ok(), "`{status}` is a status of `task`");
        }
    }

    #[test]
    fn a_fixed_project_of_a_source_is_a_configured_project() {
        let dir = TestDir::new("source-project");
        let head = "projects:\n  demo: { trunk: main }\n";
        let file = dir.path().join("config.yaml");
        let error = load_with_source(&dir, head, "    project: other\n")
            .expect_err("the project is not configured");
        assert_eq!(
            error.message,
            format!(
                "{}: sources[0].project: the project `other` is not configured",
                file.display()
            )
        );
        assert!(load_with_source(&dir, head, "    project: demo\n").is_ok());
    }

    #[test]
    fn a_layout_value_is_a_relative_path_with_no_parent() {
        let dir = TestDir::new("layout");
        for layout in ["../tasks", "tasks/../../done", "/tmp/tasks", ".."] {
            let file = dir.path().join("config.yaml");
            let error = load_with_export(&dir, &format!("    layout: {{ plan: {layout} }}\n"))
                .expect_err("the layout value must give an error");
            assert_eq!(
                error.message,
                format!(
                    "{}: exports[0].layout.plan: the value must be a relative path with no `..`",
                    file.display()
                )
            );
        }
        let config = load_with_export(&dir, "    layout: { task: tasks, plan: plans/done }\n")
            .expect("the layout values are valid");
        assert_eq!(config.exports[0].layout[&Kind::Task], "tasks");
    }

    #[test]
    fn a_file_name_has_no_slash() {
        let dir = TestDir::new("file-name-slash");
        assert_error(
            &dir,
            "exports:\n  - { name: e, flavor: plain, to: /tmp/out, file_name: 'tasks/{id}.md' }\n",
            "exports[0].file_name: the value must have no slash",
        );
        assert_error(
            &dir,
            "exports:\n  - { name: e, flavor: plain, to: /tmp/out, file_name: 'a\\\\b.md' }\n",
            "exports[0].file_name: the value must have no slash",
        );
    }

    #[test]
    fn a_file_name_ends_with_md() {
        let dir = TestDir::new("file-name-md");
        assert_error(
            &dir,
            "exports:\n  - { name: e, flavor: plain, to: /tmp/out, file_name: '{id}' }\n",
            "exports[0].file_name: the value must end with `.md`",
        );
        assert_error(
            &dir,
            "exports:\n  - { name: e, flavor: plain, to: /tmp/out, file_name: '{id}.markdown' }\n",
            "exports[0].file_name: the value must end with `.md`",
        );
    }

    #[test]
    fn a_file_name_has_only_the_placeholders_id_slug_and_kind() {
        let dir = TestDir::new("file-name-placeholders");
        let load =
            |file_name: &str| load_with_export(&dir, &format!("    file_name: '{file_name}'\n"));
        let file = dir.path().join("config.yaml");
        for (file_name, reason) in [
            (
                "{name}.md",
                "the placeholder `{name}` is not known, expected `{id}`, `{slug}` or `{kind}`",
            ),
            ("{id.md", "a `{` has no `}`"),
            ("{id{2}.md", "a placeholder has `{` inside"),
            ("id}.md", "a `}` has no `{`"),
            (
                "{}.md",
                "the placeholder `{}` is not known, expected `{id}`, `{slug}` or `{kind}`",
            ),
        ] {
            let error = load(file_name).expect_err("the file name must give an error");
            assert_eq!(
                error.message,
                format!("{}: exports[0].file_name: {reason}", file.display()),
                "for `{file_name}`"
            );
        }
        for file_name in [
            "{id}.md",
            "{kind}-{id}-{slug}.md",
            "task-{slug}.md",
            ".md",
            "{id}{slug}{kind}.md",
        ] {
            let config = load(file_name).expect("the file name is valid");
            assert_eq!(config.exports[0].file_name, file_name);
        }
    }

    #[test]
    fn the_default_file_name_and_layout_of_an_export() {
        let dir = TestDir::new("export-defaults");
        let config = load_with_export(&dir, "").expect("the profile loads");
        assert_eq!(config.exports[0].file_name, "{id}-{slug}.md");
        assert!(config.exports[0].layout.is_empty());
        assert_eq!(config.exports[0].where_, ExportFilter::default());
        assert_eq!(config.exports[0].flavor, Flavor::Obsidian);
    }

    #[test]
    fn each_form_of_the_title_rule_parses() {
        let dir = TestDir::new("title-rule");
        for (text, rule) in [
            ("", TitleRule::FirstH1),
            ("    title: first-h1\n", TitleRule::FirstH1),
            ("    title: filename\n", TitleRule::Filename),
            (
                "    title: { from-field: name }\n",
                TitleRule::FromField("name".to_string()),
            ),
            ("    title:\n", TitleRule::FirstH1),
        ] {
            let config = load_with_source(&dir, "", text).expect("the rule parses");
            assert_eq!(config.sources[0].markdown.as_ref().unwrap().title, rule);
        }
        for (text, reason) in [
            (
                "    title: first-h2\n",
                "unknown rule `first-h2`, expected `first-h1`, `filename` or a map with the key `from-field`",
            ),
            (
                "    title: { from: name }\n",
                "unknown key `from` in the rule, expected `from-field`",
            ),
            (
                "    title: { from-field: name, other: x }\n",
                "the rule must have the one key `from-field`",
            ),
            (
                "    title: [a, b]\n",
                "a list is not allowed: the rule is a string or a map with the key `from-field`",
            ),
        ] {
            assert_error(
                &dir,
                &format!(
                    "data_dir: data\nsources:\n  - name: work\n    format: markdown\n    path: notes\n    kind: task\n{text}"
                ),
                &format!("sources[0].title: {reason}"),
            );
        }
    }

    #[test]
    fn each_form_of_the_project_rule_parses() {
        let dir = TestDir::new("project-rule");
        let head = "projects:\n  demo: { trunk: main }\n";
        for (text, rule) in [
            ("", ProjectRule::None),
            ("    project:\n", ProjectRule::None),
            ("    project: first-folder\n", ProjectRule::FirstFolder),
            (
                "    project: demo\n",
                ProjectRule::Fixed("demo".to_string()),
            ),
            (
                "    project: { from-field: proj }\n",
                ProjectRule::FromField("proj".to_string()),
            ),
        ] {
            let config = load_with_source(&dir, head, text).expect("the rule parses");
            assert_eq!(config.sources[0].markdown.as_ref().unwrap().project, rule);
        }
        assert_error(
            &dir,
            "data_dir: data\nsources:\n  - name: work\n    format: markdown\n    path: notes\n    kind: task\n    project: [a]\n",
            "sources[0].project: a list is not allowed: the rule is empty, a string, or a map with the key `from-field`",
        );
    }

    #[test]
    fn each_form_of_the_status_rule_parses() {
        let dir = TestDir::new("status-rule");
        let glob = |status: &str| StatusGlob {
            glob: "done/**".to_string(),
            status: Status(status.to_string()),
        };
        for (text, rule) in [
            ("", StatusRule::Default),
            ("    status:\n", StatusRule::Default),
            ("    status: []\n", StatusRule::ByGlob(Vec::new())),
            (
                "    status:\n      - { glob: 'done/**', status: Completed }\n",
                StatusRule::ByGlob(vec![glob("Completed")]),
            ),
            (
                "    status: { from-field: state }\n",
                StatusRule::FromField("state".to_string()),
            ),
        ] {
            let config = load_with_source(&dir, "", text).expect("the rule parses");
            assert_eq!(config.sources[0].markdown.as_ref().unwrap().status, rule);
        }
        assert_error(
            &dir,
            "data_dir: data\nsources:\n  - name: work\n    format: markdown\n    path: notes\n    kind: task\n    status: Completed\n",
            "sources[0].status: a string is not allowed: the rule is empty, a list of `{glob, status}`, or a map with the key `from-field`",
        );
        assert_error(
            &dir,
            "data_dir: data\nsources:\n  - name: work\n    format: markdown\n    path: notes\n    kind: task\n    status: [{ glob: 'a', stat: PR }]\n",
            "sources[0].status[0].stat: unknown key",
        );
    }

    #[test]
    fn the_other_keys_of_a_markdown_source_parse() {
        let dir = TestDir::new("markdown-keys");
        let head = "kinds:\n  task:\n    fields: [{ name: area, type: text }]\n";
        let config = load_with_source(
            &dir,
            head,
            "    key: filename\n    fields:\n      priority: { from: priority }\n      area: { from: zone }\n    links: relations\n    archive-missing: true\n",
        )
        .expect("the keys parse");
        let rules = config.sources[0].markdown.as_ref().unwrap();
        assert_eq!(rules.key, ImportKey::Filename);
        assert_eq!(
            rules.fields,
            BTreeMap::from([
                (
                    "priority".to_string(),
                    FieldFrom {
                        from: "priority".to_string()
                    }
                ),
                (
                    "area".to_string(),
                    FieldFrom {
                        from: "zone".to_string()
                    }
                )
            ])
        );
        assert_eq!(rules.links, LinksRule::Relations);
        assert!(rules.archive_missing);

        let config = load_with_source(&dir, "", "").expect("the defaults of the keys");
        let rules = config.sources[0].markdown.as_ref().unwrap();
        assert_eq!(rules.key, ImportKey::Path);
        assert!(rules.fields.is_empty());
        assert_eq!(rules.links, LinksRule::None);
        assert!(!rules.archive_missing);
        assert_eq!(config.sources[0].glob, "**/*.md");
        assert!(config.sources[0].exclude.is_empty());
    }

    #[test]
    fn a_markdown_source_without_kind_gives_the_key_of_the_kind() {
        let dir = TestDir::new("no-kind");
        assert_error(
            &dir,
            "sources:\n  - { name: work, format: markdown, path: /tmp/notes, title: first-h1 }\n",
            "sources[0].kind: missing key",
        );
        assert_error(
            &dir,
            "sources:\n  - { name: work, format: markdown, path: /tmp/notes, kind: }\n",
            "sources[0].kind: missing key",
        );
        assert_error(
            &dir,
            "sources:\n  - { name: work, format: markdown, path: /tmp/notes, kind: job }\n",
            "sources[0].kind: unknown variant `job`, expected one of `task`, `plan`, `ticket`, `branch`, `pr`, `memory`, `skill`, `doc`",
        );
    }

    #[test]
    fn a_missing_required_key_gives_the_key() {
        let dir = TestDir::new("missing-key");
        assert_error(
            &dir,
            "sources:\n  - { format: markdown, path: /tmp/notes, kind: task }\n",
            "sources[0].name: missing key",
        );
        assert_error(
            &dir,
            "sources:\n  - { name: work, path: /tmp/notes, kind: task }\n",
            "sources[0].format: missing key",
        );
        assert_error(
            &dir,
            "exports:\n  - { name: e, to: /tmp/out }\n",
            "exports[0].flavor: missing key",
        );
        assert_error(
            &dir,
            "exports:\n  - { name: e, flavor: fancy, to: /tmp/out }\n",
            "exports[0].flavor: unknown variant `fancy`, expected `obsidian` or `plain`",
        );
        assert_error(
            &dir,
            "relation_types:\n  - { name: a, to: [task] }\n",
            "relation_types[0].from: missing key",
        );
        assert_error(
            &dir,
            "kinds:\n  task:\n    statuses: [{ after: PR }]\n",
            "kinds.task.statuses[0].name: missing key",
        );
        assert_error(
            &dir,
            "sources:\n  - { name: work, format: nazarick-full }\n",
            "sources[0].path: missing key",
        );
    }

    #[test]
    fn a_value_of_a_wrong_type_gives_the_key() {
        let dir = TestDir::new("wrong-type");
        assert_error(
            &dir,
            "server: { port: abc }\n",
            "server.port: invalid type: string \"abc\", expected u16",
        );
        assert_error(
            &dir,
            "ask: { max_blocks: many }\n",
            "ask.max_blocks: invalid type: string \"many\", expected usize",
        );
        assert_error(
            &dir,
            "projects: [a]\n",
            "projects: invalid type: sequence, expected a map",
        );
        assert_error(
            &dir,
            "sources:\n  - work\n",
            "sources[0]: the source must be a map",
        );
        assert_error(
            &dir,
            "sources:\n  - { name: work, format: markdown, path: /tmp/notes, kind: task, exclude: '*.md' }\n",
            "sources[0].exclude: invalid type: string \"*.md\", expected a sequence",
        );
    }

    #[test]
    fn the_helpers_find_a_source_and_an_export_profile() {
        let dir = TestDir::new("helpers");
        let config = dir
            .load(
                "sources:\n  - { name: work, format: nazarick-full, path: /tmp/notes, exclude: [a] }\nexports:\n  - { name: e, flavor: plain, to: /tmp/out }\n",
            )
            .expect("the config loads");
        assert!(config.source("work").is_some());
        assert!(config.source("other").is_none());
        assert!(config.export_profile("e").is_some());
        assert!(config.export_profile("work").is_none());
        assert_eq!(config.sources[0].exclude, ["a"]);
        assert_eq!(config.exports[0].flavor, Flavor::Plain);
    }

    #[test]
    fn the_default_config_is_valid() {
        let config = Config::default();
        assert!(config.validate(Path::new("config.yaml")).is_ok());
        assert_eq!(config.data_dir(), Path::new("~/.local/share/nazarick"));
        assert_eq!(
            config.snapshot_dir(),
            Path::new("~/.local/share/nazarick/snapshots")
        );
        assert_eq!(config.snapshot_keep(), 30);
    }

    #[test]
    fn with_data_dir_sets_the_data_dir_and_puts_the_snapshots_under_it() {
        let path = Path::new("/one/data/dir");
        let config = Config::default().with_data_dir(path);

        assert_eq!(config.data_dir(), path);
        assert_eq!(config.snapshot_dir(), Path::new("/one/data/dir/snapshots"));
        // The call changes the two paths only.
        let default = Config::default();
        assert_eq!(config.snapshot_keep(), default.snapshot_keep());
        assert_eq!(config.server, default.server);
        assert_eq!(config.log, default.log);
    }

    /// A config with a project, a custom status and a source, for the tests of `changes`.
    fn config_with_values() -> Config {
        let mut config = Config::default();
        config.projects.insert(
            "alpha".to_string(),
            ProjectConfig {
                trunk: "main".to_string(),
                ..ProjectConfig::default()
            },
        );
        config.kinds.insert(
            Kind::Task,
            KindConfig {
                fields: Vec::new(),
                statuses: vec![StatusConfig {
                    name: "Review".to_string(),
                    after: Some(Status("PR".to_string())),
                    terminal: false,
                }],
            },
        );
        config.sources.push(SourceConfig {
            name: "notes".to_string(),
            format: SourceFormat::Markdown,
            path: PathBuf::from("/tmp/notes"),
            glob: default_glob(),
            exclude: Vec::new(),
            markdown: None,
        });
        config
    }

    #[test]
    fn changes_gives_nothing_for_two_equal_configs() {
        assert!(Config::default().changes(&Config::default()).is_empty());
        let config = config_with_values();
        assert!(config.changes(&config).is_empty());
    }

    #[test]
    fn changes_lists_each_key_that_differs_in_the_order_of_the_config() {
        let old = config_with_values();
        let mut new = old.clone();
        new.search.weights.title = 6.0;
        new.projects.insert(
            "beta".to_string(),
            ProjectConfig {
                trunk: "trunk".to_string(),
                ..ProjectConfig::default()
            },
        );
        new.projects.get_mut("alpha").unwrap().trunk = "trunk".to_string();
        new.kinds
            .get_mut(&Kind::Task)
            .unwrap()
            .fields
            .push(FieldConfig {
                name: "area".to_string(),
                type_: FieldType::Text,
                required: false,
            });
        new.kinds.get_mut(&Kind::Task).unwrap().statuses.clear();
        new.sources.clear();

        let changes = old.changes(&new);
        let keys: Vec<&str> = changes.iter().map(|change| change.key.as_str()).collect();
        assert_eq!(
            keys,
            [
                "projects.alpha.trunk",
                "projects.beta",
                "kinds.task.fields.area",
                "kinds.task.statuses.Review",
                "search.weights.title",
                "sources.notes",
            ]
        );
        let beta = "ProjectConfig { trunk: \"trunk\", workspaces: [], anonymous_reads: true, root_items: [] }";
        assert_eq!(changes[1].old, None);
        assert_eq!(changes[1].new.as_deref(), Some(beta));
        assert_eq!(
            changes[3].old.as_deref(),
            Some("StatusConfig { name: \"Review\", after: Some(Status(\"PR\")), terminal: false }")
        );
        assert_eq!(changes[3].new, None);
        assert_eq!(changes[4].old.as_deref(), Some("5.0"));
        assert_eq!(changes[4].new.as_deref(), Some("6.0"));
        // The reverse comparison swaps the two values.
        let back = new.changes(&old);
        assert_eq!(back[1].old.as_deref(), Some(beta));
        assert_eq!(back[1].new, None);
    }

    #[test]
    fn start_keys_are_the_keys_that_a_restart_applies() {
        for key in START_KEYS {
            assert!(is_start_key(key), "{key}");
        }
        for key in ["log.level", "projects.a.trunk", "llm.model", "server"] {
            assert!(!is_start_key(key), "{key}");
        }
        assert_eq!(START_KEYS.len(), 7);
    }

    #[test]
    fn with_start_keys_of_keeps_the_values_of_the_start() {
        let start = Config {
            data_dir: PathBuf::from("/start/data"),
            server: ServerConfig {
                port: 7000,
                web_port: 7001,
                ..ServerConfig::default()
            },
            snapshots: SnapshotsConfig {
                keep: 5,
                ..SnapshotsConfig::default()
            },
            log: LogConfig {
                file: true,
                level: "debug".to_string(),
            },
            ..Config::default()
        };
        let mut file = Config {
            data_dir: PathBuf::from("/file/data"),
            server: ServerConfig {
                port: 8000,
                web_port: 8001,
                ..ServerConfig::default()
            },
            snapshots: SnapshotsConfig {
                keep: 12,
                ..SnapshotsConfig::default()
            },
            log: LogConfig {
                file: false,
                level: "warn".to_string(),
            },
            ask: AskConfig {
                max_blocks: 20,
                ..AskConfig::default()
            },
            ..Config::default()
        };
        file.projects
            .insert("demo".to_string(), ProjectConfig::default());

        let applied = file.clone().with_start_keys_of(&start);

        assert_eq!(applied.data_dir, PathBuf::from("/start/data"));
        assert_eq!(applied.server, start.server);
        assert_eq!(applied.snapshots, start.snapshots);
        assert!(applied.log.file);
        assert_eq!(applied.log.level, "warn");
        assert!(applied.is_project("demo"));
        assert_eq!(applied.ask.max_blocks, 20);
        // A reload that keeps the keys of the start gives no change of these keys.
        let same_file = file.clone().with_start_keys_of(&start);
        assert!(applied.changes(&same_file).is_empty());
        let restart: Vec<String> = start
            .changes(&file)
            .into_iter()
            .filter(|change| is_start_key(&change.key))
            .map(|change| change.key)
            .collect();
        assert_eq!(
            restart,
            [
                "data_dir",
                "server.port",
                "server.web_port",
                "snapshots.keep",
                "log.file",
            ]
        );
    }
}
