//! The import of a `markdown` source (FR-42, FR-44, FR-45).
//!
//! [`read_markdown_source`] lists and parses the files of the directory of a source.
//! [`import_markdown`] makes or updates the item of each file inside the transaction `tx`:
//! it is the part of the import that runs inside the transaction. The use case makes the
//! snapshot and the transaction.
//!
//! A file that is not valid is `failed` with its reason; the other files go on. A dry run
//! computes the result of each file on the same code (the flag `write` of the run is
//! `false`) and writes nothing.

use std::collections::{HashMap, HashSet};
use std::result::Result as StdResult;

use globset::GlobMatcher;
use nazarick_core::config::{Config, ImportKey, LinksRule, SourceConfig, SourceFormat};
use nazarick_core::error::{Error, Result};
use nazarick_core::model::{Block, BlockId, Gap, ItemId, Kind, Origin, RelationType};
use nazarick_core::schema::Schema;
use nazarick_core::slug::slugify;
use nazarick_store::error_map::SqlResultExt;
use nazarick_store::ids;
use nazarick_store::ops;
use nazarick_store::repo::{blocks, import_keys, index, items, relations};
use nazarick_store::rusqlite::{Transaction, params};
use walkdir::WalkDir;

use crate::full::FileError;
use crate::import_full::{
    Entry, Journal, NAZARICK_DIR, entity, matcher, portable, reason_of, state,
};
use crate::markdown::{ParsedMarkdown, align::Change, align::align_blocks, parse_markdown_file};
use crate::report::{FileResult, ReportFile, UnresolvedLink};

/// The reason of a file whose bytes are not UTF-8.
pub const UNREADABLE_ENCODING: &str = "unreadable encoding";

/// The reason of the second file of a run that has the key of an earlier file.
pub const DUPLICATE_KEY: &str = "duplicate key";

/// The name of the format in the report of an import of a `markdown` source.
pub const FORMAT: &str = "markdown";

/// The entity kinds of the history (decision 24 of the grand plan).
const ITEM: &str = "item";
const BLOCK: &str = "block";
const RELATION: &str = "relation";

/// A file of the source: its relative path, its key, its hash, and its parse when it
/// parses.
#[derive(Debug, Clone, PartialEq)]
pub struct MarkdownFile {
    /// The path of the file, relative to the path of the source, with `/`.
    pub path: String,
    /// The key of the file in the source.
    pub key: String,
    /// The SHA-256 of the bytes of the file, in lowercase hex.
    pub hash: String,
    /// The parse of the file, or its error.
    pub parsed: StdResult<ParsedMarkdown, FileError>,
}

/// Lists and parses the files of the directory of the `markdown` source `source` (FR-42,
/// FR-44): the files that agree with `glob`, without `exclude`, without the directory
/// `_nazarick/`. The result is in the order of the paths. A symbolic link is not a file.
///
/// A file whose bytes are not UTF-8 gives the error with the reason `unreadable encoding`.
/// A file that the parser cannot read gives the error in [`MarkdownFile::parsed`], and the
/// function succeeds.
pub fn read_markdown_source(
    schema: &Schema,
    config: &Config,
    source: &SourceConfig,
) -> Result<Vec<MarkdownFile>> {
    let pattern = matcher(&source.glob, "glob")?;
    let mut excluded = Vec::with_capacity(source.exclude.len());
    for glob in &source.exclude {
        excluded.push(matcher(glob, "exclude")?);
    }
    let path = &source.path;

    let mut paths: Vec<String> = Vec::new();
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
        if !out {
            paths.push(name);
        }
    }
    paths.sort();

    let mut files = Vec::with_capacity(paths.len());
    for rel_path in paths {
        let bytes = match std::fs::read(path.join(&rel_path)) {
            Ok(bytes) => bytes,
            Err(error) => {
                files.push(MarkdownFile {
                    path: rel_path.clone(),
                    key: key_of(source, &rel_path),
                    hash: String::new(),
                    parsed: Err(FileError {
                        line: None,
                        reason: format!("the import cannot read the file: {error}"),
                    }),
                });
                continue;
            }
        };
        let hash = crate::markdown::hash_of(&bytes);
        let parsed = if std::str::from_utf8(&bytes).is_err() {
            Err(FileError {
                line: None,
                reason: UNREADABLE_ENCODING.to_string(),
            })
        } else {
            parse_markdown_file(schema, config, source, &rel_path, &bytes)
        };
        let key = match &parsed {
            Ok(parsed) => parsed.key.clone(),
            Err(_) => key_of(source, &rel_path),
        };
        files.push(MarkdownFile {
            path: rel_path,
            key,
            hash,
            parsed,
        });
    }
    Ok(files)
}

/// The key of the file at `rel_path` when its parse gives none.
fn key_of(source: &SourceConfig, rel_path: &str) -> String {
    let key = match source.markdown.as_ref().map(|rules| rules.key) {
        Some(ImportKey::Filename) => file_stem(rel_path),
        _ => rel_path.to_string(),
    };
    format!("{}/{}", source.name, key)
}

/// The name of the file without its directories and without its last extension.
fn file_stem(rel_path: &str) -> String {
    let name = rel_path.rsplit('/').next().unwrap_or(rel_path);
    match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem.to_string(),
        _ => name.to_string(),
    }
}

/// The import of a `markdown` source inside the transaction `tx` (FR-45).
///
/// `files` is the result of [`read_markdown_source`] for the source `source`. `now` is the
/// time of the run, and `human` is the id of the identity of the entries of the history.
///
/// The result is the report of each file, in the order of `files`, then one row for each
/// import key of the source whose file the run did not see. A file that is not valid is
/// `failed`; the other files go on. Each file that changes something has one row in
/// `transactions`, with its entries in `history`. With `dry_run`, the function reads the
/// database and writes nothing, and the item of a file that makes a new item has no id:
/// the unresolved links of the file have the item `0`.
#[allow(
    clippy::too_many_arguments,
    reason = "the signature is the one of the plan of phase 6"
)]
pub fn import_markdown(
    tx: &Transaction<'_>,
    schema: &Schema,
    config: &Config,
    source: &SourceConfig,
    files: &[MarkdownFile],
    options: &crate::import_full::ImportOptions,
    now: &str,
    human: i64,
) -> Result<Vec<ReportFile>> {
    let mut run = Run {
        tx,
        schema,
        source,
        now,
        human,
        write: !options.dry_run,
        replace: options.replace,
    };

    // Steps 1 to 6: each file, in the order of the paths.
    let mut reports = Vec::with_capacity(files.len());
    let mut seen: HashSet<String> = HashSet::new();
    let mut targets: HashMap<String, Option<i64>> = HashMap::new();
    let mut seqs: Vec<Option<i64>> = Vec::with_capacity(files.len());
    for file in files {
        let mut report = ReportFile::new(&file.path, FileResult::Failed);
        if !seen.insert(file.key.clone()) {
            report.reason = Some(DUPLICATE_KEY.to_string());
            seqs.push(None);
            reports.push(report);
            continue;
        }
        let report = match &file.parsed {
            Err(error) => {
                report.reason = Some(reason_of(error));
                report
            }
            Ok(parsed) => {
                let (report, seq) = run.import_file(file, parsed, report)?;
                seqs.push(seq);
                targets.insert(parsed.path.clone(), report.id);
                report
            }
        };
        reports.push(report);
    }

    // Step 7: the relations from the links, after all the files.
    if run.links_are_relations() {
        run.add_other_sources(config, &mut targets)?;
        run.import_relations(files, &mut reports, &seqs, &targets)?;
    }

    // Step 8: the import keys of the source whose file the run did not see.
    let missing = run.missing_files(&seen)?;
    reports.extend(missing);
    Ok(reports)
}

/// The state of one run of the import.
struct Run<'a> {
    /// The transaction of the run.
    tx: &'a Transaction<'a>,
    /// The schema.
    schema: &'a Schema,
    /// The source of the run. Its option `markdown` is `Some`.
    source: &'a SourceConfig,
    /// The time of the run.
    now: &'a str,
    /// The id of the identity of the entries of the history.
    human: i64,
    /// `false` for a dry run: the run reads the database and writes nothing.
    write: bool,
    /// `--replace`: a file whose hash is equal is compared with its item again.
    replace: bool,
}

impl Run<'_> {
    /// The rules of the source.
    fn rules(&self) -> &nazarick_core::config::MarkdownSource {
        self.source
            .markdown
            .as_ref()
            .expect("the source has the format `markdown`")
    }

    /// `true` when the rule of the links makes a relation for each link.
    fn links_are_relations(&self) -> bool {
        self.source
            .markdown
            .as_ref()
            .is_some_and(|rules| rules.links == LinksRule::Relations)
    }

    /// The origin of the blocks that this import writes.
    fn origin(&self) -> Origin {
        Origin::Import {
            source: self.source.name.clone(),
        }
    }

    /// `true` when the block comes from this import: no gate, and the origin of this
    /// source. The other blocks are protected (FR-45).
    fn is_file_block(&self, block: &Block) -> bool {
        block.gate.is_none() && block.origin == self.origin()
    }

    /// Imports one file that parses. The result is the report and the `seq` of the row of
    /// the file in `transactions`.
    fn import_file(
        &mut self,
        file: &MarkdownFile,
        parsed: &ParsedMarkdown,
        mut report: ReportFile,
    ) -> Result<(ReportFile, Option<i64>)> {
        report.notes = parsed.notes.clone();
        let row = import_keys::get(self.tx, &self.source.name, &file.key)?;
        // Step 3: the row exists, the hash is equal, the item is not deleted, and the run
        // does not replace. An item that the archive deleted comes back with its file.
        if let Some(row) = &row
            && !self.replace
            && row.hash.as_deref() == Some(file.hash.as_str())
            && items::get(self.tx, row.item_id)?.is_some_and(|item| item.deleted_at.is_none())
        {
            report.result = FileResult::Unchanged;
            report.id = Some(row.item_id.0);
            return Ok((report, None));
        }
        let (result, seq) = match row {
            // Step 4: no item has the key.
            None => self.create(file, parsed, &mut report)?,
            // Step 5: an item has the key.
            Some(row) => self.update(file, parsed, row.item_id, &mut report)?,
        };
        if self.write {
            import_keys::put(
                self.tx,
                &self.source.name,
                &file.key,
                ItemId(report.id.unwrap_or(0)),
                Some(&file.hash),
            )?;
        }
        report.result = result;
        Ok((report, seq))
    }

    /// Step 4: no item has the key. The item gets the values of the file, the slug of its
    /// title, and the blocks of the file.
    fn create(
        &mut self,
        _file: &MarkdownFile,
        parsed: &ParsedMarkdown,
        report: &mut ReportFile,
    ) -> Result<(FileResult, Option<i64>)> {
        if !self.write {
            return Ok((FileResult::Created, None));
        }
        // The kind and the status must be in the schema (rule 10 of the plan of phase 5).
        let kind_name = parsed.kind.as_str();
        if self.schema.kind_schema(parsed.kind).is_none() {
            report.reason = Some(format!("kind `{kind_name}` is not a kind of the schema"));
            return Ok((FileResult::Failed, None));
        }
        if !self.schema.statuses(parsed.kind).contains(&parsed.status) {
            report.reason = Some(format!(
                "status `{}` is not a status of a {kind_name}",
                parsed.status.as_str()
            ));
            return Ok((FileResult::Failed, None));
        }
        let slug = self.free_slug(parsed.project.as_deref(), &slugify(&parsed.title))?;
        let item = items::insert(
            self.tx,
            items::NewItem {
                kind: parsed.kind,
                slug,
                title: parsed.title.clone(),
                project: parsed.project.clone(),
                status: parsed.status.clone(),
                fields: parsed.fields.clone(),
                source: Some(self.source.name.clone()),
                now: self.now.to_string(),
            },
        )?;
        let id = item.id;
        let mut journal = Journal::new(self.tx, self.now, self.human);
        journal.record(Entry {
            item_id: Some(id),
            block_id: None,
            operation: ops::ITEM_CREATE,
            before: None,
            after: Some(entity(ITEM, state(&item)?)),
        })?;
        // The blocks in the order of the file. The insert of a block builds its index.
        let origin = self.origin();
        for (position, draft) in parsed.blocks.iter().enumerate() {
            let block = blocks::insert(
                self.tx,
                blocks::NewBlock {
                    id: ids::next_block_id(self.tx)?,
                    item_id: id,
                    position: position as i64,
                    kind: draft.kind,
                    gap_before: draft.gap_before,
                    markdown: draft.markdown.clone(),
                    gate_id: None,
                    origin: origin.clone(),
                    now: self.now.to_string(),
                },
            )?;
            journal.record(Entry {
                item_id: Some(id),
                block_id: Some(block.id.clone()),
                operation: ops::BLOCK_INSERT,
                before: None,
                after: Some(entity(BLOCK, state(&block)?)),
            })?;
        }
        report.id = Some(id.0);
        Ok((FileResult::Created, journal.seq()))
    }

    /// The slug `slug` when no item of the scope `project` has it, else the slug with the
    /// suffix `-2`, `-3`, and so on. `None` for `project` is the scope of the items that
    /// have no project. A deleted item keeps its slug. This is the rule of `free_slug` of
    /// the use cases (`nazarick-app`).
    fn free_slug(&self, project: Option<&str>, slug: &str) -> Result<String> {
        if items::get_by_slug(self.tx, slug, project)?.is_none() {
            return Ok(slug.to_string());
        }
        let mut number = 2;
        loop {
            let candidate = format!("{slug}-{number}");
            if items::get_by_slug(self.tx, &candidate, project)?.is_none() {
                return Ok(candidate);
            }
            number += 1;
        }
    }

    /// Step 5: an item has the key. The values of the file replace the values that differ,
    /// and the blocks of the file replace the blocks of this import.
    fn update(
        &mut self,
        _file: &MarkdownFile,
        parsed: &ParsedMarkdown,
        id: ItemId,
        report: &mut ReportFile,
    ) -> Result<(FileResult, Option<i64>)> {
        let Some(before) = items::get(self.tx, id)? else {
            // The item is gone: the key names no item.
            report.reason = Some("the item of the key is missing in the store".to_string());
            return Ok((FileResult::Failed, None));
        };
        report.id = Some(id.0);
        let page = blocks::list(self.tx, id)?;
        let (file_blocks, protected): (Vec<&Block>, Vec<&Block>) =
            page.iter().partition(|block| self.is_file_block(block));
        let stored: Vec<Block> = file_blocks.into_iter().cloned().collect();
        let changes = align_blocks(&parsed.blocks, &stored);

        // The differences of the item.
        let title = changed(parsed.title.clone(), &before.title);
        let project = changed(parsed.project.clone(), &before.project);
        let status = changed(parsed.status.clone(), &before.status);
        let fields = changed(parsed.fields.clone(), &before.fields);
        let item_differs =
            title.is_some() || project.is_some() || status.is_some() || fields.is_some();
        let entries: [(&str, bool); 4] = [
            (ops::SET_TITLE, title.is_some()),
            // The history has no operation for the project alone.
            (ops::ITEM_REPLACE, project.is_some()),
            (ops::SET_STATUS, status.is_some()),
            (ops::SET_FIELDS, fields.is_some()),
        ];
        // A deleted item comes back: the item is undeleted, thus the result is `updated`.
        let differs = item_differs || !changes.is_empty() || before.deleted_at.is_some();
        if !differs {
            return Ok((FileResult::Unchanged, None));
        }
        // The file moves the item to another scope where another item has its slug: the
        // file fails, and the item does not change.
        if let Some(Some(project)) = project.as_ref()
            && let Some(other) = items::get_by_slug(self.tx, &before.slug, Some(project.as_str()))?
            && other.id != id
        {
            report.reason = Some(format!("the slug `{}` is on another item", before.slug));
            return Ok((FileResult::Failed, None));
        }
        if !self.write {
            return Ok((FileResult::Updated, None));
        }

        let mut journal = Journal::new(self.tx, self.now, self.human);
        // A deleted item comes back.
        if before.deleted_at.is_some() {
            items::set_deleted_at(self.tx, id, None)?;
            journal.record(Entry {
                item_id: Some(id),
                block_id: None,
                operation: ops::ITEM_UNDELETE,
                before: Some(entity(ITEM, state(&before)?)),
                after: Some(entity(ITEM, state(&self.stored(id)?)?)),
            })?;
        }
        // The item gets each value that differs. One update, thus version plus one.
        if item_differs {
            items::update_versioned(
                self.tx,
                id,
                before.version,
                items::ItemChanges {
                    slug: None,
                    title,
                    project,
                    status,
                    fields,
                    source: None,
                    now: self.now.to_string(),
                },
            )?;
        } else if !changes.is_empty() {
            // The blocks differ: the version goes up too.
            items::update_versioned(
                self.tx,
                id,
                before.version,
                items::ItemChanges {
                    slug: None,
                    title: None,
                    project: None,
                    status: None,
                    fields: None,
                    source: None,
                    now: self.now.to_string(),
                },
            )?;
        }
        let after = self.stored(id)?;
        if item_differs {
            for (operation, set) in entries {
                if set {
                    journal.record(Entry {
                        item_id: Some(id),
                        block_id: None,
                        operation,
                        before: Some(entity(ITEM, state(&before)?)),
                        after: Some(entity(ITEM, state(&after)?)),
                    })?;
                }
            }
        }

        // The changes of the blocks. `placed` gives the id of the block at each rank of a
        // change.
        let old_first = blocks::first(self.tx, id)?;
        let mut placed: HashMap<i64, BlockId> = HashMap::new();
        for change in &changes {
            match change {
                Change::Replace { old, at, new } => {
                    let old_block = stored
                        .iter()
                        .find(|block| &block.id == old)
                        .expect("the alignment names a stored block");
                    blocks::replace(
                        self.tx,
                        old,
                        blocks::BlockChanges {
                            markdown: Some(new.markdown.clone()),
                            kind: Some(new.kind),
                            gap_before: None,
                            gate_id: None,
                            origin: None,
                            now: self.now.to_string(),
                        },
                    )?;
                    placed.insert(*at, old.clone());
                    let new_block = self.block(old)?;
                    journal.record(Entry {
                        item_id: Some(id),
                        block_id: Some(old.clone()),
                        operation: ops::BLOCK_REPLACE,
                        before: Some(entity(BLOCK, state(old_block)?)),
                        after: Some(entity(BLOCK, state(&new_block)?)),
                    })?;
                }
                Change::Insert { at, new } => {
                    // The block goes to the end of the page; the renumbering puts it at
                    // its rank.
                    let count = blocks::list(self.tx, id)?.len() as i64;
                    let block = blocks::insert(
                        self.tx,
                        blocks::NewBlock {
                            id: ids::next_block_id(self.tx)?,
                            item_id: id,
                            position: count,
                            kind: new.kind,
                            gap_before: new.gap_before,
                            markdown: new.markdown.clone(),
                            gate_id: None,
                            origin: self.origin(),
                            now: self.now.to_string(),
                        },
                    )?;
                    placed.insert(*at, block.id.clone());
                    journal.record(Entry {
                        item_id: Some(id),
                        block_id: Some(block.id.clone()),
                        operation: ops::BLOCK_INSERT,
                        before: None,
                        after: Some(entity(BLOCK, state(&block)?)),
                    })?;
                }
                Change::Delete { old } => {
                    let old_block = self.block(old)?;
                    blocks::delete(self.tx, old)?;
                    journal.record(Entry {
                        item_id: Some(id),
                        block_id: Some(old.clone()),
                        operation: ops::BLOCK_DELETE,
                        before: Some(entity(BLOCK, state(&old_block)?)),
                        after: None,
                    })?;
                }
            }
        }

        // The page is numbered again: the blocks of the file in the order of the file,
        // then the protected blocks in their previous order.
        if !changes.is_empty() {
            let changed_ids: HashSet<&BlockId> = changes
                .iter()
                .filter_map(|change| match change {
                    Change::Replace { old, .. } | Change::Delete { old } => Some(old),
                    Change::Insert { .. } => None,
                })
                .collect();
            let mut rest = stored
                .iter()
                .filter(|block| !changed_ids.contains(&block.id))
                .map(|block| block.id.clone());
            let mut order = Vec::with_capacity(parsed.blocks.len() + protected.len());
            for at in 0..parsed.blocks.len() as i64 {
                match placed.get(&at) {
                    Some(id) => order.push(id.clone()),
                    None => order.push(
                        rest.next()
                            .expect("each block of the file has a rank or a match"),
                    ),
                }
            }
            order.extend(protected.iter().map(|block| block.id.clone()));
            self.renumber(id, &order, old_first.as_ref(), &after, parsed.blocks.len())?;
        }
        let result = if differs {
            FileResult::Updated
        } else {
            FileResult::Unchanged
        };
        Ok((result, journal.seq()))
    }

    /// The item `id` as the database has it.
    fn stored(&self, id: ItemId) -> Result<nazarick_core::model::Item> {
        items::get(self.tx, id)?
            .ok_or_else(|| Error::internal(format!("The item {id} is missing in the store")))
    }

    /// The block `id` as the database has it.
    fn block(&self, id: &BlockId) -> Result<Block> {
        blocks::get(self.tx, id)?
            .ok_or_else(|| Error::internal(format!("The block {id} is missing in the store")))
    }

    /// The gap of the first protected block: `Blank` when a block of the file is before it.
    fn gap_of_first_protected(order: &[BlockId], file_len: usize) -> Option<(BlockId, Gap)> {
        (file_len > 0 && file_len < order.len()).then(|| (order[file_len].clone(), Gap::Blank))
    }

    /// Puts the blocks of the page of the item `id` in the order `order`, from the position
    /// 0. `old_first` is the first block of the page before the change. The index row of
    /// the first block of the page has the title and the meta fields of the item: it gives
    /// them to the new first block when the first block changed.
    fn renumber(
        &self,
        id: ItemId,
        order: &[BlockId],
        old_first: Option<&Block>,
        item: &nazarick_core::model::Item,
        file_len: usize,
    ) -> Result<()> {
        // The positions go up first: two blocks never share a position on the page.
        self.tx
            .execute(
                "UPDATE blocks SET position = position + 1000000 WHERE item_id = ?1",
                params![id.0],
            )
            .internal()?;
        for (position, block_id) in order.iter().enumerate() {
            self.tx
                .execute(
                    "UPDATE blocks SET position = ?1 WHERE id = ?2 AND item_id = ?3",
                    params![position as i64, block_id.0, id.0],
                )
                .internal()?;
        }
        if let Some(new_first) = blocks::first(self.tx, id)?
            && old_first.is_none_or(|old| old.id != new_first.id)
        {
            index::reindex_item(self.tx, item, &item.tags, rowid(self.tx, &new_first.id)?)?;
            if let Some(old) = old_first {
                index::clear_title_and_meta(self.tx, rowid(self.tx, &old.id)?)?;
            }
        }
        // The gap of the first protected block does not change the time of the block.
        if let Some((block_id, gap)) = Self::gap_of_first_protected(order, file_len) {
            self.tx
                .execute(
                    "UPDATE blocks SET gap_before = ?1 WHERE id = ?2 AND item_id = ?3",
                    params![gap.as_str(), block_id.0, id.0],
                )
                .internal()?;
        }
        // The new order and the new gap change the page: the count of its tokens follows.
        blocks::refresh_token_count(self.tx, id)
    }

    /// Puts in `targets` the path of each key of the other `markdown` sources with
    /// `key: path`: the key is `<source>/<relative path>`.
    fn add_other_sources(
        &self,
        config: &Config,
        targets: &mut HashMap<String, Option<i64>>,
    ) -> Result<()> {
        for other in &config.sources {
            let is_other = other.name != self.source.name
                && other.format == SourceFormat::Markdown
                && other
                    .markdown
                    .as_ref()
                    .is_some_and(|rules| rules.key == ImportKey::Path);
            if !is_other {
                continue;
            }
            let prefix = format!("{}/", other.name);
            for row in import_keys::all_of(self.tx, &other.name)? {
                if let Some(path) = row.key.strip_prefix(&prefix) {
                    targets
                        .entry(path.to_string())
                        .or_insert(Some(row.item_id.0));
                }
            }
        }
        Ok(())
    }

    /// The relations from the links of the files (step 7). A target that resolves gives a
    /// relation; a relation that the item has stays as it is. A target that does not
    /// resolve goes to `unresolved_links` of the file.
    fn import_relations(
        &mut self,
        files: &[MarkdownFile],
        reports: &mut [ReportFile],
        seqs: &[Option<i64>],
        targets: &HashMap<String, Option<i64>>,
    ) -> Result<()> {
        // The links of each file, and the relations to add: (file, from, type, to).
        let mut unresolved: Vec<(usize, i64, String)> = Vec::new();
        let mut additions: Vec<(usize, ItemId, RelationType, ItemId)> = Vec::new();
        for (index, file) in files.iter().enumerate() {
            let Ok(parsed) = &file.parsed else {
                continue;
            };
            // A dry run makes no item, thus a file that the run would create has no id:
            // it reports its unresolved links with the item 0. A file that fails makes no
            // item, in a dry run as in a real run.
            let from = match reports[index].id {
                Some(from) => from,
                None if !self.write && reports[index].result == FileResult::Created => 0,
                None => continue,
            };
            let mut seen: HashSet<&str> = HashSet::new();
            for target in &parsed.links {
                if !seen.insert(target) {
                    continue;
                }
                let Some(Some(to)) = targets.get(target) else {
                    // A dry run: the item of a target of the run is not made.
                    if !targets.contains_key(target) {
                        unresolved.push((index, from, target.clone()));
                    }
                    continue;
                };
                let to = ItemId(*to);
                let Some(target_item) = items::get(self.tx, to)? else {
                    unresolved.push((index, from, target.clone()));
                    continue;
                };
                // A link to the item itself gives no relation.
                if to == ItemId(from) {
                    continue;
                }
                let type_ = if parsed.kind == Kind::Task && target_item.kind == Kind::Plan {
                    "has-plan"
                } else {
                    "see-also"
                };
                additions.push((index, ItemId(from), RelationType(type_.to_string()), to));
            }
        }
        // The relations that the items do not have are new.
        let mut new: Vec<(usize, ItemId, RelationType, ItemId)> = Vec::new();
        for (index, from, type_, to) in additions {
            if !self.has_relation(from, &type_, to)? {
                new.push((index, from, type_, to));
            }
        }
        for (index, from, target) in unresolved {
            reports[index]
                .unresolved_links
                .push(UnresolvedLink { item: from, target });
        }
        if !self.write {
            return Ok(());
        }
        for (index, from, type_, to) in new {
            relations::add(self.tx, from, &type_, to, self.now)?;
            let mut journal = Journal::resume(self.tx, self.now, self.human, seqs[index]);
            journal.record(Entry {
                item_id: Some(from),
                block_id: None,
                operation: ops::RELATION_ADD,
                before: None,
                after: Some(entity(
                    RELATION,
                    serde_json::json!({ "from": from, "type": type_, "to": to }),
                )),
            })?;
        }
        Ok(())
    }

    /// `true` when the relation from `from` to `to` with the type `type_` is in the table
    /// `relations`.
    fn has_relation(&self, from: ItemId, type_: &RelationType, to: ItemId) -> Result<bool> {
        self.tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM relations
                 WHERE from_item = ?1 AND type = ?2 AND to_item = ?3)",
                params![from.0, type_.as_str(), to.0],
                |row| row.get(0),
            )
            .internal()
    }

    /// Step 8: each import key of this source whose file the run did not see. With
    /// `archive_missing`, the item gets `deleted_at` and the result is `Archived`; without
    /// it, the result is `Missing`. The item stays.
    fn missing_files(&mut self, seen: &HashSet<String>) -> Result<Vec<ReportFile>> {
        let prefix = format!("{}/", self.source.name);
        let archive = self.rules().archive_missing;
        let mut reports = Vec::new();
        for row in import_keys::all_of(self.tx, &self.source.name)? {
            if seen.contains(&row.key) {
                continue;
            }
            let path = row.key.strip_prefix(&prefix).unwrap_or(&row.key);
            let mut report = ReportFile::new(path, FileResult::Missing);
            if let Some(item) = items::get(self.tx, row.item_id)? {
                report.id = Some(item.id.0);
                if archive {
                    report.result = FileResult::Archived;
                    if self.write && item.deleted_at.is_none() {
                        items::set_deleted_at(self.tx, item.id, Some(self.now.to_string()))?;
                        let mut journal = Journal::new(self.tx, self.now, self.human);
                        journal.record(Entry {
                            item_id: Some(item.id),
                            block_id: None,
                            operation: ops::ITEM_DELETE,
                            before: Some(entity(ITEM, state(&item)?)),
                            after: Some(entity(ITEM, state(&self.stored(item.id)?)?)),
                        })?;
                    }
                }
            }
            reports.push(report);
        }
        Ok(reports)
    }
}

/// The rowid of the block `id`: the rowid of its index rows.
fn rowid(tx: &Transaction<'_>, id: &BlockId) -> Result<i64> {
    tx.query_row(
        "SELECT rowid FROM blocks WHERE id = ?1",
        params![id.0],
        |row| row.get(0),
    )
    .internal()
}

/// `Some(value)` when `value` differs from `current`.
fn changed<T: PartialEq>(value: T, current: &T) -> Option<T> {
    (&value != current).then_some(value)
}
