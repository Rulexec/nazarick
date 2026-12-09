//! The import of the format `nazarick-full` (FR-43, FR-46): a restore from an export.
//!
//! [`read_source`] lists and parses the files of a directory. [`import_full`] puts the items
//! of these files in the database inside the transaction `tx`: it is the part of the import
//! that runs inside the transaction. The use case makes the snapshot and the transaction.
//!
//! A file that is not valid is `failed` with its reason; the other files go on. A dry run
//! computes the result of each file on the same code (the flag `write` of the run is
//! `false`) and writes nothing.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::result::Result as StdResult;

use globset::{GlobBuilder, GlobMatcher};
use nazarick_core::error::{Error, Result};
use nazarick_core::model::{BlockId, GateState, Item, ItemId, Kind, RelationType};
use nazarick_core::schema::Schema;
use nazarick_store::error_map::{SqlResultExt, json};
use nazarick_store::ids;
use nazarick_store::ops;
use nazarick_store::repo::{blocks, gates, index, items, relations};
use nazarick_store::rusqlite::{Transaction, params};
use serde::Serialize;
use serde_json::Value;
use walkdir::WalkDir;

use crate::export::{Manifest, read_manifest};
use crate::full::{Direction, FileError, FullBlock, FullItem, FullRelation, load_item, parse_full};
use crate::report::{FileResult, ReportFile};

/// The name of the format.
pub const FORMAT: &str = "nazarick-full";

/// The glob of the files of a source when the caller gives none.
pub const DEFAULT_GLOB: &str = "**/*.md";

/// The directory of the files of Nazarick inside a source: the import leaves it out.
pub(crate) const NAZARICK_DIR: &str = "_nazarick";

/// The reason of a file that the import skips because its item exists.
pub const EXISTS: &str = "exists";

/// The reason of a file that replaced its item.
pub const REPLACED: &str = "replaced";

/// The warning of a file where a block got a new id.
pub const BLOCK_ID_CHANGED: &str = "block_id_changed";

/// The warning of a relation that the schema does not accept: `relation_skipped: <type>`.
pub const RELATION_SKIPPED: &str = "relation_skipped";

/// The warning of a relation whose link names no file of the manifest, or whose target
/// cannot be kept.
pub const RELATION_TARGET_UNKNOWN: &str = "relation_target_unknown";

/// The options of an import: the flags of the command.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ImportOptions {
    /// `--dry-run`: the run changes nothing.
    pub dry_run: bool,
    /// `--replace`: an item that exists is replaced whole by its file.
    pub replace: bool,
}

/// A file of the source: its path relative to the path of the source, and the item when the
/// file parses.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceFile {
    /// The path of the file, relative to the path of the source.
    pub path: PathBuf,
    /// The item of the file, or the error of its parse.
    pub parsed: StdResult<FullItem, FileError>,
}

/// Builds the matcher of the glob `pattern`.
pub(crate) fn matcher(pattern: &str, field: &str) -> Result<GlobMatcher> {
    GlobBuilder::new(pattern)
        .literal_separator(true)
        .build()
        .map(|glob| glob.compile_matcher())
        .map_err(|error| Error::invalid(field, format!("`{pattern}` is not a glob: {error}")))
}

/// Lists and parses the files of the directory `path`: the files that agree with `glob`
/// ([`DEFAULT_GLOB`] when the caller gives none), without `exclude`, without the directory
/// `_nazarick/`. The result is in the order of the paths. A symbolic link is not a file.
///
/// A file that the parser cannot read gives the error in [`SourceFile::parsed`], and the
/// function succeeds.
pub fn read_source(path: &Path, glob: Option<&str>, exclude: &[String]) -> Result<Vec<SourceFile>> {
    let pattern = matcher(glob.unwrap_or(DEFAULT_GLOB), "glob")?;
    let mut excluded = Vec::with_capacity(exclude.len());
    for glob in exclude {
        excluded.push(matcher(glob, "exclude")?);
    }

    let mut paths: Vec<PathBuf> = Vec::new();
    for entry in WalkDir::new(path)
        .follow_links(false)
        .sort_by_file_name()
        .into_iter()
    {
        let entry = entry.map_err(|error| {
            Error::internal(format!("The import cannot read the source: {error}"))
        })?;
        if !entry.file_type().is_file() {
            continue;
        }
        let Ok(relative) = entry.path().strip_prefix(path) else {
            continue;
        };
        let Some(name) = portable(relative) else {
            continue;
        };
        let out = name.starts_with(&format!("{NAZARICK_DIR}/"))
            || !pattern.is_match(name.as_str())
            || excluded
                .iter()
                .any(|matcher: &GlobMatcher| matcher.is_match(name.as_str()));
        if out {
            continue;
        }
        paths.push(relative.to_path_buf());
    }
    paths.sort();

    let mut files = Vec::with_capacity(paths.len());
    for relative in paths {
        let parsed = parse_file(&path.join(&relative));
        files.push(SourceFile {
            path: relative,
            parsed,
        });
    }
    Ok(files)
}

/// Reads and parses one file. A file that is not UTF-8 gives the reason `the file is not
/// UTF-8`.
fn parse_file(path: &Path) -> StdResult<FullItem, FileError> {
    let bytes = std::fs::read(path).map_err(|error| FileError {
        line: None,
        reason: format!("the import cannot read the file: {error}"),
    })?;
    let text = String::from_utf8(bytes).map_err(|_| FileError {
        line: None,
        reason: "the file is not UTF-8".to_string(),
    })?;
    parse_full(&text)
}

/// The path with `/` between its parts, or `None` when a part is a root or a parent.
pub(crate) fn portable(path: &Path) -> Option<String> {
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_str()?.to_string()),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// The target of a Markdown link, relative to the source: the path below the directory of
/// the file, with `/` between its parts. Each `%20` is a space, and each `..` goes up one
/// directory. `None` when the path goes above the source.
fn link_path(dir: &Path, target: &str) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    for component in dir.join(target.replace("%20", " ")).components() {
        match component {
            Component::Normal(part) => parts.push(part.to_str()?.to_string()),
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop()?;
            }
            _ => return None,
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// Reads the manifest of the export in the directory `path`, when it exists. The import
/// uses it to resolve the links of the files.
pub fn read_manifest_of(path: &Path) -> Result<Option<Manifest>> {
    read_manifest(path)
}

/// The reason of the error of a parse, for the report.
pub(crate) fn reason_of(error: &FileError) -> String {
    match error.line {
        Some(line) => format!("line {line}: {}", error.reason),
        None => error.reason.clone(),
    }
}

/// The import of `nazarick-full` inside the transaction `tx` (FR-44 to FR-47).
///
/// The import of a `markdown` source ([`crate::import_markdown`]) shares the helpers of
/// this module: the matcher of the globs, the journal of the history and the reason of an
/// error.
///
/// `manifest` resolves the links: it gives the id of the item of each file of the export
/// ([`read_manifest_of`]). `now` is the time of the run, and `human` is the id of the
/// identity of the entries of the history (the human identity).
///
/// The result is the report of each file, in the order of `files`. A file that is not valid
/// is `failed`; the other files go on. Each file that changes something has one row in
/// `transactions`, with its entries in `history`. With `dry_run`, the function reads the
/// database and writes nothing.
pub fn import_full(
    tx: &Transaction<'_>,
    schema: &Schema,
    files: &[SourceFile],
    manifest: Option<&Manifest>,
    options: &ImportOptions,
    now: &str,
    human: i64,
) -> Result<Vec<ReportFile>> {
    let mut run = Run {
        tx,
        schema,
        manifest,
        options,
        now,
        human,
        write: !options.dry_run,
        gates: HashMap::new(),
        taken: HashSet::new(),
        slugs: HashSet::new(),
        known: Vec::new(),
        seqs: Vec::new(),
    };

    // Steps 1 to 7 and 10: each file, in the order of the paths.
    let mut reports = Vec::with_capacity(files.len());
    let mut changed: Vec<usize> = Vec::new();
    for (index, file) in files.iter().enumerate() {
        let blank = ReportFile {
            path: file.path.clone(),
            result: FileResult::Failed,
            id: None,
            reason: None,
            warnings: Vec::new(),
            notes: Vec::new(),
            unresolved_links: Vec::new(),
        };
        let report = match &file.parsed {
            Err(error) => ReportFile {
                reason: Some(reason_of(error)),
                ..blank
            },
            Ok(item) => run.import_file(item, blank)?,
        };
        let is_changed = matches!(report.result, FileResult::Created | FileResult::Updated);
        if is_changed {
            changed.push(index);
        }
        reports.push(report);
    }

    // Step 8: the relations, after all the files.
    for index in &changed {
        let file = &files[*index];
        let item = file
            .parsed
            .as_ref()
            .expect("the file of a created or updated item parses");
        run.import_relations(&file.path, item, &mut reports[*index])?;
    }
    // The dangling relations to an item of the run become relations.
    if run.write {
        let tx = run.tx;
        for (id, seq) in run.seqs.clone() {
            for (from, type_) in relations::take_dangling(tx, id, now)? {
                record(
                    tx,
                    seq,
                    Entry {
                        item_id: Some(from),
                        block_id: None,
                        operation: ops::RELATION_ADD,
                        before: None,
                        after: Some(entity(RELATION, relation_state(from, &type_, id))),
                    },
                )?;
            }
        }
    }
    Ok(reports)
}

/// The state of one run of the import.
struct Run<'a> {
    /// The transaction of the run.
    tx: &'a Transaction<'a>,
    /// The schema.
    schema: &'a Schema,
    /// The manifest of the export, when the source has one.
    manifest: Option<&'a Manifest>,
    /// The options of the run.
    options: &'a ImportOptions,
    /// The time of the run.
    now: &'a str,
    /// The id of the identity of the entries of the history.
    human: i64,
    /// `false` for a dry run: the run reads the database and writes nothing.
    write: bool,
    /// The gate of each label: the id of the gate, or `None` when the blocks with the label
    /// are common.
    gates: HashMap<String, Option<i64>>,
    /// The ids of the blocks that the run gives to its blocks.
    taken: HashSet<String>,
    /// The project and the slug of each item that the run creates or replaces. A slug is
    /// unique in one scope, in each kind.
    slugs: HashSet<(Option<String>, String)>,
    /// The items that the run created or replaced, with their kind.
    known: Vec<(ItemId, Kind)>,
    /// The `seq` of the transaction row of each file that has one.
    seqs: Vec<(ItemId, i64)>,
}

/// A block of a file with the id and the gate that the run gives it.
struct Prepared {
    /// The block, with its id.
    block: FullBlock,
    /// The id of the gate of the block, or `None` for a common block.
    gate_id: Option<i64>,
    /// The time of the creation of the block.
    created_at: String,
    /// The time of the last change of the block.
    updated_at: String,
}

/// The entity kinds of the history (decision 24 of the grand plan).
const ITEM: &str = "item";
const BLOCK: &str = "block";
const RELATION: &str = "relation";

/// The snapshot of the entity of the kind `kind` with the state `state`.
pub(crate) fn entity(kind: &str, state: Value) -> Value {
    serde_json::json!({ "entity": kind, "state": state })
}

/// The full state of a value of the model.
pub(crate) fn state<T: Serialize>(value: &T) -> Result<Value> {
    serde_json::to_value(value).map_err(|error| json("The import cannot make a snapshot", error))
}

/// The full state of a relation.
fn relation_state(from: ItemId, type_: &RelationType, to: ItemId) -> Value {
    serde_json::json!({ "from": from, "type": type_, "to": to })
}

/// One entry of the history: the change of one entity in one transaction (FR-29).
pub(crate) struct Entry {
    pub(crate) item_id: Option<ItemId>,
    pub(crate) block_id: Option<BlockId>,
    pub(crate) operation: &'static str,
    pub(crate) before: Option<Value>,
    pub(crate) after: Option<Value>,
}

/// The history of one file: its row in `transactions` and its entries in `history`.
pub(crate) struct Journal<'a> {
    /// The transaction of the run.
    tx: &'a Transaction<'a>,
    /// The time of the run.
    now: &'a str,
    /// The id of the identity of the entries.
    human: i64,
    /// The `seq` of the row of the file in `transactions`. The first entry makes the row.
    seq: Option<i64>,
}

impl<'a> Journal<'a> {
    /// The journal of one file.
    pub(crate) fn new(tx: &'a Transaction<'a>, now: &'a str, human: i64) -> Journal<'a> {
        Journal {
            tx,
            now,
            human,
            seq: None,
        }
    }

    /// The `seq` of the row of the file in `transactions`, when it has one.
    pub(crate) fn seq(&self) -> Option<i64> {
        self.seq
    }

    /// The journal of one file that has the row `seq` in `transactions` from a step before.
    pub(crate) fn resume(
        tx: &'a Transaction<'a>,
        now: &'a str,
        human: i64,
        seq: Option<i64>,
    ) -> Journal<'a> {
        Journal {
            tx,
            now,
            human,
            seq,
        }
    }

    /// Puts one entry in `history`. The first entry makes the row of the file in
    /// `transactions`, with the time of the run and the human identity.
    pub(crate) fn record(&mut self, entry: Entry) -> Result<()> {
        let Some(seq) = self.seq else {
            self.tx
                .execute(
                    "INSERT INTO transactions (at, identity_id) VALUES (?1, ?2)",
                    params![self.now, self.human],
                )
                .internal()?;
            self.seq = Some(self.tx.last_insert_rowid());
            return record(
                self.tx,
                self.seq.expect("the row of the file exists"),
                entry,
            );
        };
        record(self.tx, seq, entry)
    }
}

/// Puts one entry in `history` with the transaction `seq`. The statement is the statement
/// of `HistoryLog::record` of the store, with the `seq` of a file of the import.
pub(crate) fn record(tx: &Transaction<'_>, seq: i64, entry: Entry) -> Result<()> {
    let encode = |state: &Option<Value>| -> Result<Option<String>> {
        state
            .as_ref()
            .map(|value| {
                serde_json::to_string(value)
                    .map_err(|error| json("The import cannot write an entry of the history", error))
            })
            .transpose()
    };
    let Entry {
        item_id,
        block_id,
        operation,
        before,
        after,
    } = entry;
    tx.execute(
        "INSERT INTO history (seq, item_id, block_id, operation, before, after, ref_seq)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)",
        params![
            seq,
            item_id.map(|id| id.0),
            block_id.map(|id| id.0),
            operation,
            encode(&before)?,
            encode(&after)?,
        ],
    )
    .internal()?;
    Ok(())
}

/// The rank of a direction, to sort the keys of the relations.
fn rank(direction: Direction) -> u8 {
    match direction {
        Direction::Out => 0,
        Direction::In => 1,
    }
}

/// Sorts the keys of the relations: by type, by id of the other item, then by direction.
fn sort_keys(keys: &mut [(String, i64, Direction)]) {
    keys.sort_by(|a, b| (&a.0, a.1, rank(a.2)).cmp(&(&b.0, b.1, rank(b.2))));
}

/// `true` when the fields of the item are equal. The blocks and the relations are compared
/// apart.
fn same_item(current: &FullItem, file: &FullItem) -> bool {
    current.kind == file.kind
        && current.slug == file.slug
        && current.title == file.title
        && current.status == file.status
        && current.project == file.project
        && current.tags == file.tags
        && current.version == file.version
        && current.source == file.source
        && current.fields == file.fields
        && current.created_at == file.created_at
        && current.updated_at == file.updated_at
}

/// The other item of a relation of the item: the to item of an outgoing relation, and the
/// from item of an incoming relation.
fn other_of(row: &relations::RelationRow) -> ItemId {
    match row.direction {
        relations::Direction::Out => row.to,
        relations::Direction::In => row.from,
    }
}

impl Run<'_> {
    /// Imports one file that parses: the rules 1 to 7 and 10 of the plan.
    fn import_file(&mut self, item: &FullItem, mut report: ReportFile) -> Result<ReportFile> {
        report.id = Some(item.id);
        let id = ItemId(item.id);
        let kind_name = item.kind.as_str();
        // Rule 10: the kind and the status must be in the schema.
        if self.schema.kind_schema(item.kind).is_none() {
            report.reason = Some(format!("kind `{kind_name}` is not a kind of the schema"));
            return Ok(report);
        }
        if !self.schema.statuses(item.kind).contains(&item.status) {
            report.reason = Some(format!(
                "status `{}` is not a status of a {kind_name}",
                item.status.as_str()
            ));
            return Ok(report);
        }
        let existing = items::get(self.tx, id)?;
        if existing.is_some() && !self.options.replace {
            // Rule 2: the id exists and the run does not replace.
            report.result = FileResult::Skipped;
            report.reason = Some(EXISTS.to_string());
            return Ok(report);
        }
        // A slug is unique in one scope (the project of the item, or the items that have
        // no project), in each kind: it must be free there, or on this item.
        let on_other = items::get_by_slug(self.tx, &item.slug, item.project.as_deref())?
            .is_some_and(|other| other.id != id)
            || self
                .slugs
                .contains(&(item.project.clone(), item.slug.clone()));
        if on_other {
            report.reason = Some(format!("the slug `{}` is on another item", item.slug));
            return Ok(report);
        }
        self.slugs.insert((item.project.clone(), item.slug.clone()));
        match existing {
            Some(_) => self.replace(item, report),
            None => self.create(item, report),
        }
    }

    /// Rule 4: the id is free. The item keeps its id, its version, its times, its source
    /// and its status.
    fn create(&mut self, item: &FullItem, mut report: ReportFile) -> Result<ReportFile> {
        let id = ItemId(item.id);
        let prepared = self.prepare_blocks(
            id,
            &item.blocks,
            &item.created_at,
            &item.updated_at,
            &mut report.warnings,
        )?;
        if self.write {
            let fields = serde_json::to_string(&item.fields)
                .map_err(|error| json("The import cannot write the fields of an item", error))?;
            self.tx
                .execute(
                    "INSERT INTO items (id, kind, slug, title, project, status, fields, source,
                                        version, created_at, updated_at, deleted_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, NULL)",
                    params![
                        item.id,
                        item.kind.as_str(),
                        item.slug,
                        item.title,
                        item.project,
                        item.status.as_str(),
                        fields,
                        item.source,
                        item.version,
                        item.created_at,
                        item.updated_at,
                    ],
                )
                .internal()?;
            // The tags, then the mentions of the item in the search index.
            items::set_tags(self.tx, id, &item.tags)?;
            index::index_item_mentions(self.tx, id, &index::code_paths(&item.fields))?;
            let mut journal = Journal::new(self.tx, self.now, self.human);
            let created = self.stored(id)?;
            journal.record(Entry {
                item_id: Some(id),
                block_id: None,
                operation: ops::ITEM_CREATE,
                before: None,
                after: Some(entity(ITEM, state(&created)?)),
            })?;
            self.write_blocks(id, &prepared, &mut journal)?;
            self.keep_seq(id, journal.seq());
        }
        self.known.push((id, item.kind));
        report.result = FileResult::Created;
        Ok(report)
    }

    /// Rule 3: the id exists and the run replaces. No difference gives `unchanged`. A
    /// difference replaces the item whole.
    fn replace(&mut self, item: &FullItem, mut report: ReportFile) -> Result<ReportFile> {
        let id = ItemId(item.id);
        let current = load_item(self.tx, id)?;
        let current_blocks = blocks::list(self.tx, id)?;
        let file_keys = self.relation_keys(&report.path, item);
        let mut current_keys: Vec<(String, i64, Direction)> = current
            .relations
            .iter()
            .map(|relation| (relation.type_.clone(), relation.to, relation.direction))
            .collect();
        sort_keys(&mut current_keys);
        let same =
            same_item(&current, item) && current.blocks == item.blocks && current_keys == file_keys;
        if same {
            report.result = FileResult::Unchanged;
            return Ok(report);
        }
        self.known.push((id, item.kind));
        report.result = FileResult::Updated;
        report.reason = Some(REPLACED.to_string());
        if !self.write {
            return Ok(report);
        }

        let mut journal = Journal::new(self.tx, self.now, self.human);
        // Each current block goes.
        for block in &current_blocks {
            blocks::delete(self.tx, &block.id)?;
            journal.record(Entry {
                item_id: Some(id),
                block_id: Some(block.id.clone()),
                operation: ops::BLOCK_DELETE,
                before: Some(entity(BLOCK, state(block)?)),
                after: None,
            })?;
        }
        // The item gets the values of the file.
        let before = self.stored(id)?;
        let changes = items::ItemChanges {
            slug: changed(item.slug.clone(), &before.slug),
            title: changed(item.title.clone(), &before.title),
            project: Some(item.project.clone()).filter(|value| *value != before.project),
            status: changed(item.status.clone(), &before.status),
            fields: changed(item.fields.clone(), &before.fields),
            source: Some(item.source.clone()).filter(|value| *value != before.source),
            now: self.now.to_string(),
        };
        let fields = [
            (changes.slug.is_some(), ops::SET_SLUG),
            (changes.title.is_some(), ops::SET_TITLE),
            (changes.status.is_some(), ops::SET_STATUS),
            (changes.fields.is_some(), ops::SET_FIELDS),
        ];
        let whole = changes.project.is_some() || changes.source.is_some();
        if fields.iter().any(|(set, _)| *set) || whole {
            items::update_versioned(self.tx, id, before.version, changes)?;
        }
        if item.tags != before.tags {
            items::set_tags(self.tx, id, &item.tags)?;
        }
        let after = self.stored(id)?;
        let mut entries = Vec::new();
        for (set, operation) in fields {
            if set {
                entries.push(operation);
            }
        }
        if item.tags != before.tags {
            entries.push(ops::SET_TAGS);
        }
        if whole {
            entries.push(ops::ITEM_REPLACE);
        }
        for operation in entries {
            journal.record(Entry {
                item_id: Some(id),
                block_id: None,
                operation,
                before: Some(entity(ITEM, state(&before)?)),
                after: Some(entity(ITEM, state(&after)?)),
            })?;
        }
        // The relations that the item has and that the file does not have go.
        for row in relations::both(self.tx, id)? {
            let key = (
                row.type_.0.clone(),
                other_of(&row).0,
                crate_direction(row.direction),
            );
            if file_keys.contains(&key) {
                continue;
            }
            if row.dangling {
                self.tx
                    .execute(
                        "DELETE FROM dangling_relations
                         WHERE from_item = ?1 AND type = ?2 AND to_item = ?3",
                        params![row.from.0, row.type_.as_str(), row.to.0],
                    )
                    .internal()?;
            } else {
                relations::remove(self.tx, row.from, &row.type_, row.to)?;
            }
            journal.record(Entry {
                item_id: Some(id),
                block_id: None,
                operation: ops::RELATION_REMOVE,
                before: Some(entity(
                    RELATION,
                    relation_state(row.from, &row.type_, row.to),
                )),
                after: None,
            })?;
        }
        // The blocks of the file come.
        let prepared = self.prepare_blocks(
            id,
            &item.blocks,
            &item.created_at,
            &item.updated_at,
            &mut report.warnings,
        )?;
        self.write_blocks(id, &prepared, &mut journal)?;
        self.keep_seq(id, journal.seq());
        Ok(report)
    }

    /// The item `id` as the database has it.
    fn stored(&self, id: ItemId) -> Result<Item> {
        items::get(self.tx, id)?
            .ok_or_else(|| Error::internal(format!("The item {id} is missing in the store")))
    }

    /// Keeps the `seq` of the file of the item `id` when the file has one.
    fn keep_seq(&mut self, id: ItemId, seq: Option<i64>) {
        if let Some(seq) = seq {
            self.seqs.push((id, seq));
        }
    }

    /// The keys of the relations of the file: the type, the id of the item at the other
    /// end, and the direction. A link that resolves gives the id of its item. The result is
    /// sorted.
    fn relation_keys(&self, path: &Path, item: &FullItem) -> Vec<(String, i64, Direction)> {
        let mut keys: Vec<(String, i64, Direction)> = item
            .relations
            .iter()
            .filter_map(|relation| {
                self.resolve(path, relation)
                    .map(|to| (relation.type_.clone(), to, relation.direction))
            })
            .collect();
        sort_keys(&mut keys);
        keys
    }

    /// The id of the item at the other end of the relation. A relation by id gives its id.
    /// A link gives the id of the item of the file of the manifest that it names: the name
    /// of a file of a wikilink, or the path below the directory of the file for a Markdown
    /// link.
    fn resolve(&self, path: &Path, relation: &FullRelation) -> Option<i64> {
        let Some(target) = relation.link.as_deref() else {
            return (relation.to != 0).then_some(relation.to);
        };
        let manifest = self.manifest?;
        manifest.id_of_name(target).or_else(|| {
            let dir = path.parent().filter(|dir| !dir.as_os_str().is_empty())?;
            manifest.id_of_path(&link_path(dir, target)?)
        })
    }

    /// Gives each block of the file its id (rule 6) and its gate (rule 5).
    fn prepare_blocks(
        &mut self,
        item_id: ItemId,
        file_blocks: &[FullBlock],
        item_created_at: &str,
        item_updated_at: &str,
        warnings: &mut Vec<String>,
    ) -> Result<Vec<Prepared>> {
        let mut prepared = Vec::with_capacity(file_blocks.len());
        for block in file_blocks {
            let (id, id_changed) = self.block_id(item_id, &block.id)?;
            if id_changed && !warnings.iter().any(|warning| warning == BLOCK_ID_CHANGED) {
                warnings.push(BLOCK_ID_CHANGED.to_string());
            }
            let gate_id = match block.gate.as_deref().filter(|gate| !gate.is_empty()) {
                Some(label) => self.gate_id(label)?,
                None => None,
            };
            // The times of a block that the file does not give are the times of the item.
            prepared.push(Prepared {
                block: FullBlock {
                    id,
                    ..block.clone()
                },
                gate_id,
                created_at: block
                    .created_at
                    .clone()
                    .unwrap_or_else(|| item_created_at.to_string()),
                updated_at: block
                    .updated_at
                    .clone()
                    .unwrap_or_else(|| item_updated_at.to_string()),
            });
        }
        Ok(prepared)
    }

    /// The id of a block of the item `item_id` that wants the id `wanted`: the block keeps
    /// its id, or it gets a new id. The result says whether the id changed. The id changes
    /// when a block of another item has it, when the history has it for another item, or
    /// when a block of this run has it.
    fn block_id(&mut self, item_id: ItemId, wanted: &str) -> Result<(String, bool)> {
        let foreign = blocks::get(self.tx, &BlockId(wanted.to_string()))?
            .is_some_and(|block| block.item_id != item_id);
        let in_history: bool = self
            .tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM history
                 WHERE block_id = ?1 AND COALESCE(item_id, -1) != ?2)",
                params![wanted, item_id.0],
                |row| row.get(0),
            )
            .internal()?;
        if !foreign && !in_history && !self.taken.contains(wanted) {
            self.taken.insert(wanted.to_string());
            return Ok((wanted.to_string(), false));
        }
        loop {
            let id = ids::next_block_id(self.tx)?;
            if !self.taken.contains(id.as_str()) {
                self.taken.insert(id.0.clone());
                return Ok((id.0, true));
            }
        }
    }

    /// The gate of the label `label` (rule 5): the id of the gate when the block has a
    /// gate, or `None` when the block is common. A label that the database does not have
    /// makes a gate `open`. A label of a gate that is not `open` gives a common block.
    fn gate_id(&mut self, label: &str) -> Result<Option<i64>> {
        if let Some(gate_id) = self.gates.get(label) {
            return Ok(*gate_id);
        }
        let gate_id = match gates::get_by_label(self.tx, label)? {
            None => {
                if self.write {
                    gates::insert(self.tx, label, GateState::Open, self.now)
                        .map(|gate| Some(gate.id))?
                } else {
                    Some(0)
                }
            }
            Some(gate) if gate.state == GateState::Open => Some(gate.id),
            Some(_) => None,
        };
        self.gates.insert(label.to_string(), gate_id);
        Ok(gate_id)
    }

    /// Inserts the blocks in the order of the file, and records one `block_insert` for
    /// each. A block keeps the times of the file.
    fn write_blocks(
        &mut self,
        item_id: ItemId,
        prepared: &[Prepared],
        journal: &mut Journal<'_>,
    ) -> Result<()> {
        for (position, each) in prepared.iter().enumerate() {
            let block = &each.block;
            let inserted = blocks::insert(
                self.tx,
                blocks::NewBlock {
                    id: BlockId(block.id.clone()),
                    item_id,
                    position: position as i64,
                    kind: block.kind,
                    gap_before: block.gap_before,
                    markdown: block.markdown.clone(),
                    gate_id: each.gate_id,
                    origin: block.origin.clone(),
                    now: each.created_at.clone(),
                },
            )?;
            let mut stored = inserted;
            if each.updated_at != each.created_at {
                self.tx
                    .execute(
                        "UPDATE blocks SET updated_at = ?1 WHERE id = ?2",
                        params![each.updated_at, stored.id.0],
                    )
                    .internal()?;
                stored.updated_at = each.updated_at.clone();
            }
            journal.record(Entry {
                item_id: Some(item_id),
                block_id: Some(stored.id.clone()),
                operation: ops::BLOCK_INSERT,
                before: None,
                after: Some(entity(BLOCK, state(&stored)?)),
            })?;
        }
        Ok(())
    }

    /// Rule 8: the relations of one file, after all the files. A relation by id, or by a
    /// link that the manifest resolves, goes in `relations` when the target item exists,
    /// and in `dangling_relations` when it does not. A type that the schema does not have,
    /// or kinds that do not agree, gives the warning `relation_skipped`. A link that
    /// resolves to no file gives the warning `relation_target_unknown`.
    fn import_relations(
        &mut self,
        path: &Path,
        item: &FullItem,
        report: &mut ReportFile,
    ) -> Result<()> {
        let id = ItemId(item.id);
        let mut existing: HashSet<(ItemId, RelationType, ItemId)> = relations::both(self.tx, id)?
            .into_iter()
            .filter(|row| !row.dangling)
            .map(|row| (row.from, row.type_, row.to))
            .collect();
        let seq = self
            .seqs
            .iter()
            .find(|(of, _)| *of == id)
            .map(|(_, seq)| *seq);
        for relation in &item.relations {
            let Some(to) = self.resolve(path, relation) else {
                report.warnings.push(RELATION_TARGET_UNKNOWN.to_string());
                continue;
            };
            let to = ItemId(to);
            // The relation goes from `from` to `target`: the file has the item on one side.
            let (from, target) = match relation.direction {
                Direction::Out => (id, to),
                Direction::In => (to, id),
            };
            // The kind of the item at the other end: the store, the files of the run, or the
            // file of this relation.
            let target_item = items::get(self.tx, to)?;
            let target_exists = target_item.is_some();
            let other_kind = target_item.map_or_else(
                || {
                    self.known
                        .iter()
                        .find(|(known, _)| *known == to)
                        .map_or(relation.other.kind, |(_, kind)| *kind)
                },
                |item| item.kind,
            );
            let (from_kind, to_kind) = match relation.direction {
                Direction::Out => (item.kind, other_kind),
                Direction::In => (other_kind, item.kind),
            };
            if !target_exists && relation.direction == Direction::In {
                // The table `dangling_relations` has a foreign key on its from item.
                report.warnings.push(RELATION_TARGET_UNKNOWN.to_string());
                continue;
            }
            if self
                .schema
                .check_relation(&relation.type_, from_kind, to_kind)
                .is_err()
            {
                report
                    .warnings
                    .push(format!("{RELATION_SKIPPED}: {}", relation.type_));
                continue;
            }
            if !self.write {
                continue;
            }
            let type_ = RelationType(relation.type_.clone());
            if target_exists {
                if existing.insert((from, type_.clone(), target)) {
                    relations::add(self.tx, from, &type_, target, self.now)?;
                    if let Some(seq) = seq {
                        record(
                            self.tx,
                            seq,
                            Entry {
                                item_id: Some(from),
                                block_id: None,
                                operation: ops::RELATION_ADD,
                                before: None,
                                after: Some(entity(RELATION, relation_state(from, &type_, target))),
                            },
                        )?;
                    }
                }
            } else {
                relations::add_dangling(self.tx, from, &type_, target)?;
            }
        }
        Ok(())
    }
}

/// `Some(value)` when `value` differs from `current`.
fn changed<T: PartialEq>(value: T, current: &T) -> Option<T> {
    (&value != current).then_some(value)
}

/// The direction of the file format for the direction of a row of the store.
fn crate_direction(direction: relations::Direction) -> Direction {
    match direction {
        relations::Direction::Out => Direction::Out,
        relations::Direction::In => Direction::In,
    }
}
