//! The write use cases of the items: `create_item`, `update_item`, `delete_item` and
//! `undelete_item`.

use std::collections::HashSet;

use nazarick_core::blocks::parse_blocks;
use nazarick_core::config::Config;
use nazarick_core::error::{Error, ErrorCode, Result};
use nazarick_core::model::{
    Block, BlockId, Gap, GateState, Item, ItemId, Kind, Origin, RelationType, Status,
};
use nazarick_core::schema::Schema;
use nazarick_store::ids;
use nazarick_store::ops;
use nazarick_store::repo::{blocks, gates, items, relations, tags};
use nazarick_store::rusqlite::{Connection, Transaction};
use nazarick_store::store::{HistoryEntry, HistoryLog};
use serde_json::{Map, Value};

use super::Current;
use super::UseCases;
use super::auth::check_can_write;
use super::gate_error;
use super::item_full::item_full;
use super::relations::{Target, create_stub, resolve_target};
use super::slug::{check_slug, free_slug, project_taken, slug_taken};
use super::state;
use crate::caller::Caller;
use crate::dto::{
    CreateItemRequest, DeleteItemRequest, InsertPoint, ItemFull, Operation, RelationInput,
    UndeleteItemRequest, UpdateItemRequest,
};
use nazarick_core::slug::slugify;

/// The validated arguments of `create_item`.
struct Arguments {
    /// The kind of the item.
    kind: Kind,
    /// The title, trimmed.
    title: String,
    /// The name of the project, or `None`.
    project: Option<String>,
    /// The status: the argument, or the first status of the kind.
    status: Status,
    /// The slug: the argument, or the slug of the title. It is free.
    slug: String,
    /// The tags.
    tags: Vec<String>,
    /// The values of the fields of the kind.
    fields: Map<String, Value>,
    /// The id of the gate of the new blocks, or `None` for common blocks.
    gate_id: Option<i64>,
}

/// The item of an `update_item` call while its operations apply: the working copy of the
/// item and of its tags. The operations change the copy only; the database gets the
/// changes at the end of the call.
struct Working {
    /// The item after the operations that applied.
    item: Item,
    /// The tags after the operations that applied.
    tags: Vec<String>,
}

/// The values that the operations of one `update_item` call share.
struct Update<'a, 'b, 'c, 'd> {
    /// The transaction of the call.
    tx: &'a Transaction<'b>,
    /// The history log of the transaction.
    log: &'c mut HistoryLog<'d>,
    /// The schema.
    schema: &'a Schema,
    /// The config: the names of the projects, for `set_project`.
    config: &'a Config,
    /// The identity that writes.
    caller: &'a Caller,
    /// The item as the database has it at the start of the call, with its tags.
    original: Item,
    /// The item and its tags after the operations that applied.
    working: Working,
    /// The version of the item that the caller expects. The item has one more at the end
    /// of the call.
    expected_version: i64,
    /// The time of the call.
    now: &'a str,
}

impl UseCases {
    /// Creates an item (FR-22) with version 1, parses `markdown` into blocks, and adds the
    /// relations of `relations`. The result is the item with its page.
    ///
    /// The new blocks get the gate of the caller. The argument `gate` replaces that gate;
    /// the gate must exist and be `open`. A writer with a gate that is not `open` gets
    /// `unauthorized` with the reason `gate_closed`.
    ///
    /// Each argument that is not valid gives `invalid_argument` with the name of the
    /// argument in `details.field`; for `relations`, `details.index` is the index of the
    /// relation in the list. Nothing changes.
    pub fn create_item(&self, caller: &Caller, request: CreateItemRequest) -> Result<ItemFull> {
        // `check_can_write` reads the store, so it runs before the write: the lock of the
        // store is not reentrant.
        check_can_write(self, caller)?;
        self.before_write();
        self.store.write(caller.identity_id(), |tx, log| {
            let now = log.now().to_string();
            // The config in effect at the write is read inside the transaction (see
            // `UseCases::current`).
            let current = self.current();
            let arguments = validate(&current, tx, caller, &request)?;
            let id = insert_item(tx, log, &arguments, &now)?;
            insert_blocks(
                tx,
                log,
                id,
                request.markdown.as_deref().unwrap_or(""),
                arguments.gate_id,
                &caller.origin(),
                &now,
            )?;
            add_relations(
                tx,
                log,
                &current.schema,
                id,
                request.relations.as_deref().unwrap_or(&[]),
                &now,
            )?;
            item_full(tx, id, caller, false)
        })
    }

    /// Changes the item `request.id` with the operations of `request.ops`, in their order.
    /// All the operations apply together, or none applies (FR-27). The result is the item
    /// with its page.
    ///
    /// The item must have the version `request.expected_version` (FR-26). On a difference
    /// nothing changes and the error is `conflict` with the current version. On equality the
    /// version has one more at the end of the call, also when the call has many operations.
    ///
    /// The new blocks get the gate and the origin of the caller. Each operation that is not
    /// valid gives `invalid_argument` (FR-28) with the index of the operation in
    /// `details.index` and its name in `details.op`. Nothing changes.
    ///
    /// A call with no operation (`ops: []`) is a read: the checks are the same, and the item
    /// does not change. The version, `updated_at`, the history and the transactions stay.
    pub fn update_item(&self, caller: &Caller, request: UpdateItemRequest) -> Result<ItemFull> {
        check_can_write(self, caller)?;
        if request.ops.is_empty() {
            return self.store.read(|conn| {
                let item = live_item(conn, request.id)?;
                if item.version != request.expected_version {
                    return Err(Error::conflict(item.version));
                }
                item_full(conn, request.id, caller, false)
            });
        }
        self.store.write(caller.identity_id(), |tx, log| {
            let now = log.now().to_string();
            let id = request.id;
            let item = live_item(tx, id)?;
            if item.version != request.expected_version {
                return Err(Error::conflict(item.version));
            }
            let tags = tags::of_item(tx, id)?;
            // The config in effect at the write is read inside the transaction (see
            // `UseCases::current`).
            let current = self.current();
            let mut update = Update {
                tx,
                log,
                schema: &current.schema,
                config: &current.config,
                caller,
                original: Item {
                    tags: tags.clone(),
                    ..item.clone()
                },
                working: Working { item, tags },
                expected_version: request.expected_version,
                now: &now,
            };
            for (index, operation) in request.ops.iter().enumerate() {
                update
                    .apply(operation)
                    .map_err(|error| at_operation(index, operation.name(), error))?;
            }
            update.save()?;
            item_full(tx, id, caller, false)
        })
    }

    /// Deletes the item `request.id`: `deleted_at` gets the time of the call, the version
    /// has one more, and `updated_at` changes. The page and the relations of the item stay.
    /// The result is the deleted item.
    ///
    /// The item must have the version `request.expected_version` (FR-26). On a difference
    /// nothing changes and the error is `conflict` with the current version. An item that is
    /// deleted gives `invalid_argument`.
    pub fn delete_item(&self, caller: &Caller, request: DeleteItemRequest) -> Result<ItemFull> {
        check_can_write(self, caller)?;
        self.before_write();
        self.store.write(caller.identity_id(), |tx, log| {
            let now = log.now().to_string();
            let id = request.id;
            let item = live_item(tx, id)?;
            if item.version != request.expected_version {
                return Err(Error::conflict(item.version));
            }
            let before = state::entity(state::ITEM, state::item_state(tx, id)?);
            items::update_versioned(tx, id, request.expected_version, time_change(now.clone()))?;
            items::set_deleted_at(tx, id, Some(now))?;
            let after = state::entity(state::ITEM, state::item_state(tx, id)?);
            log.record(entry(ops::ITEM_DELETE, id, None, Some(before), Some(after)))?;
            item_full(tx, id, caller, false)
        })
    }

    /// Restores the deleted item `request.id`: `deleted_at` becomes `None`, the version has
    /// one more, and `updated_at` changes. The result is the item.
    ///
    /// An item that is not deleted gives `invalid_argument`.
    pub fn undelete_item(&self, caller: &Caller, request: UndeleteItemRequest) -> Result<ItemFull> {
        check_can_write(self, caller)?;
        self.before_write();
        self.store.write(caller.identity_id(), |tx, log| {
            let now = log.now().to_string();
            let id = request.id;
            let item = items::get(tx, id)?.ok_or_else(|| Error::not_found("item", id))?;
            if item.deleted_at.is_none() {
                return Err(Error::invalid(
                    "id",
                    format!("The item {id} is not deleted, so it needs no restore."),
                ));
            }
            let before = state::entity(state::ITEM, state::item_state(tx, id)?);
            items::update_versioned(tx, id, item.version, time_change(now.clone()))?;
            items::set_deleted_at(tx, id, None)?;
            let after = state::entity(state::ITEM, state::item_state(tx, id)?);
            log.record(entry(
                ops::ITEM_UNDELETE,
                id,
                None,
                Some(before),
                Some(after),
            ))?;
            item_full(tx, id, caller, false)
        })
    }
}

/// Validates the arguments of `create_item` for the kind of the item. `current` is the config
/// in effect and its schema.
fn validate(
    current: &Current,
    tx: &Transaction<'_>,
    caller: &Caller,
    request: &CreateItemRequest,
) -> Result<Arguments> {
    let kind = request.kind;

    let title = request.title.trim();
    if title.is_empty() {
        return Err(Error::invalid(
            "title",
            "The title must have text that is not a space.",
        ));
    }

    let project = request
        .project
        .as_deref()
        .map(str::trim)
        .filter(|project| !project.is_empty())
        .map(str::to_string);
    if let Some(project) = &project
        && !current.config.is_project(project)
    {
        return Err(Error::invalid(
            "project",
            format!("`{project}` is not a configured project."),
        ));
    }

    let status = match request.status.as_ref() {
        Some(status) => {
            let name = status.as_str().trim();
            if !current
                .schema
                .statuses(kind)
                .iter()
                .any(|status| status.as_str() == name)
            {
                return Err(Error::invalid(
                    "status",
                    format!("`{name}` is not a status of a {}.", kind.as_str()),
                ));
            }
            Status(name.to_string())
        }
        None => current.schema.first_status(kind).clone(),
    };

    let slug = match request.slug.as_deref() {
        Some(slug) => {
            let slug = slug.trim();
            check_slug(slug)?;
            slug.to_string()
        }
        None => slugify(title),
    };
    // A slug is unique in one scope, in each kind. The scope is the project of the new item.
    if items::get_by_slug(tx, &slug, project.as_deref())?.is_some() {
        let suggestion = free_slug(tx, project.as_deref(), &slug)?;
        return Err(slug_taken(&slug, project.as_deref(), suggestion));
    }

    let fields = request.fields.clone().unwrap_or_default();
    current.schema.validate_fields(kind, &fields)?;

    // The gate of the new blocks: the argument replaces the gate of the caller.
    let gate_id = match caller.block_gate(request.gate.as_deref().map(str::trim)) {
        Some(label) => match gates::get_by_label(tx, label)? {
            Some(gate) if gate.state == GateState::Open => Some(gate.id),
            other => {
                let state = other.map(|gate| gate.state);
                let is = state.map_or_else(
                    || "does not exist".to_string(),
                    |state| format!("is {}", state.as_str()),
                );
                return Err(gate_error(
                    "gate",
                    label,
                    state,
                    format!("The gate `{label}` {is}. The gate must exist and be open."),
                ));
            }
        },
        None => None,
    };

    Ok(Arguments {
        kind,
        title: title.to_string(),
        project,
        status,
        slug,
        tags: request.tags.clone().unwrap_or_default(),
        fields,
        gate_id,
    })
}

/// One entry of the history of a change of the item `item_id`.
fn entry(
    operation: &'static str,
    item_id: ItemId,
    block_id: Option<BlockId>,
    before: Option<Value>,
    after: Option<Value>,
) -> HistoryEntry {
    HistoryEntry {
        item_id: Some(item_id),
        block_id,
        operation,
        before,
        after,
        ref_seq: None,
    }
}

/// Inserts the item, sets its tags, and records `item_create`.
fn insert_item(
    tx: &Transaction<'_>,
    log: &mut HistoryLog<'_>,
    arguments: &Arguments,
    now: &str,
) -> Result<ItemId> {
    let item = items::insert(
        tx,
        items::NewItem {
            kind: arguments.kind,
            slug: arguments.slug.clone(),
            title: arguments.title.clone(),
            project: arguments.project.clone(),
            status: arguments.status.clone(),
            fields: arguments.fields.clone(),
            source: None,
            now: now.to_string(),
        },
    )?;
    items::set_tags(tx, item.id, &arguments.tags)?;
    log.record(entry(
        ops::ITEM_CREATE,
        item.id,
        None,
        None,
        Some(state::entity(state::ITEM, state::item_state(tx, item.id)?)),
    ))?;
    Ok(item.id)
}

/// Parses the Markdown `markdown` into the blocks of the page of the item `item_id`, in the
/// order of the page, and records one `block_insert` for each block. The blocks get the
/// gate `gate_id` and the origin `origin`. The first block has no gap before it.
fn insert_blocks(
    tx: &Transaction<'_>,
    log: &mut HistoryLog<'_>,
    item_id: ItemId,
    markdown: &str,
    gate_id: Option<i64>,
    origin: &Origin,
    now: &str,
) -> Result<()> {
    for (position, draft) in parse_blocks(markdown).into_iter().enumerate() {
        let block = blocks::insert(
            tx,
            blocks::NewBlock {
                id: ids::next_block_id(tx)?,
                item_id,
                position: position as i64,
                kind: draft.kind,
                gap_before: if position == 0 {
                    Gap::Blank
                } else {
                    draft.gap_before
                },
                markdown: draft.markdown,
                gate_id,
                origin: origin.clone(),
                now: now.to_string(),
            },
        )?;
        log.record(entry(
            ops::BLOCK_INSERT,
            item_id,
            Some(block.id.clone()),
            None,
            Some(state::entity(state::BLOCK, state::block_state(tx, &block)?)),
        ))?;
    }
    Ok(())
}

/// Adds each relation of `inputs` to the item `item_id` and records one `relation_add` for
/// each relation that it adds. A target that no item has gives a stub. A relation that the
/// item already has changes nothing. An error has `details.field` = `relations` and
/// `details.index` = the index of the relation in the list.
fn add_relations(
    tx: &Transaction<'_>,
    log: &mut HistoryLog<'_>,
    schema: &Schema,
    item_id: ItemId,
    inputs: &[RelationInput],
    now: &str,
) -> Result<()> {
    let mut existing: HashSet<(RelationType, ItemId)> = relations::outgoing(tx, item_id)?
        .into_iter()
        .map(|row| (row.type_, row.to))
        .collect();
    for (index, input) in inputs.iter().enumerate() {
        let to = resolve_target(tx, schema, item_id, &input.type_, &input.to, true)
            .and_then(|target| match target {
                Target::Found(to) => Ok(to),
                Target::Stub(spec) => create_stub(tx, log, &spec, now),
            })
            .map_err(|error| relation_error(error, index))?;
        // A relation that exists changes nothing.
        if !existing.insert((input.type_.clone(), to)) {
            continue;
        }
        relations::add(tx, item_id, &input.type_, to, now)
            .map_err(|error| relation_error(error, index))?;
        log.record(entry(
            ops::RELATION_ADD,
            item_id,
            None,
            None,
            Some(state::entity(
                state::RELATION,
                state::relation_state(item_id, &input.type_, to),
            )),
        ))?;
    }
    Ok(())
}

/// The error `error` of the relation at the index `index` of the list `relations`: the
/// same code and the same message, with `details.field` = `relations` and
/// `details.index` = `index`.
fn relation_error(error: Error, index: usize) -> Error {
    let mut details = match error.details {
        Value::Object(details) => details,
        _ => Map::new(),
    };
    details.insert("field".to_string(), Value::String("relations".to_string()));
    details.insert("index".to_string(), Value::from(index));
    Error {
        code: error.code,
        message: error.message,
        details: Value::Object(details),
    }
}

/// The item `id` for a write. An unknown id gives `not_found`. A deleted item gives
/// `invalid_argument` with the field `id`.
fn live_item(conn: &Connection, id: ItemId) -> Result<Item> {
    let item = items::get(conn, id)?.ok_or_else(|| Error::not_found("item", id))?;
    if item.deleted_at.is_some() {
        return Err(Error::invalid(
            "id",
            format!("The item {id} is deleted. Restore it with `undelete_item` first."),
        ));
    }
    Ok(item)
}

/// The changes of an item that change no column of the item: the version and the time of
/// the change only.
fn time_change(now: String) -> items::ItemChanges {
    items::ItemChanges {
        slug: None,
        title: None,
        project: None,
        status: None,
        fields: None,
        source: None,
        now,
    }
}

/// The error `error` of the operation with the name `name` at the index `index` of `ops`.
/// A validation error (`invalid_argument` or `not_found`) keeps its details and gets
/// `details.index` = `index` and `details.op` = `name` (FR-28). The other errors do not
/// change.
fn at_operation(index: usize, name: &str, error: Error) -> Error {
    if !matches!(error.code, ErrorCode::InvalidArgument | ErrorCode::NotFound) {
        return error;
    }
    let mut details = match error.details {
        Value::Object(details) => details,
        _ => Map::new(),
    };
    details.insert("index".to_string(), Value::from(index));
    details.insert("op".to_string(), Value::String(name.to_string()));
    Error {
        code: error.code,
        message: error.message,
        details: Value::Object(details),
    }
}

/// The error of an argument `field` that names the gate `label`: the gate must exist and be
/// `open`. `state` is the state of the gate, or `None` when the gate does not exist.
fn not_open_gate(field: &str, label: &str, state: Option<GateState>) -> Error {
    let is = state.map_or_else(
        || "does not exist".to_string(),
        |state| format!("is {}", state.as_str()),
    );
    gate_error(
        field,
        label,
        state,
        format!("The gate `{label}` {is}. The gate must exist and be open."),
    )
}

/// The snapshot of the block `block` for the history.
fn block_snapshot(tx: &Transaction<'_>, block: &Block) -> Result<Value> {
    Ok(state::entity(state::BLOCK, state::block_state(tx, block)?))
}

impl<'a, 'b, 'c, 'd> Update<'a, 'b, 'c, 'd> {
    /// Applies the operation `operation`.
    fn apply(&mut self, operation: &Operation) -> Result<()> {
        match operation {
            Operation::ReplaceBlock { block_id, markdown } => {
                self.replace_block(block_id, markdown)
            }
            Operation::InsertBlocks { after, markdown } => self.insert_blocks(after, markdown),
            Operation::DeleteBlock { block_id } => self.delete_block(block_id),
            Operation::SetBlockGate { block_id, gate } => self.set_block_gate(block_id, gate),
            Operation::SetTitle { title } => self.set_title(title),
            Operation::SetSlug { slug } => self.set_slug(slug),
            Operation::SetProject { project } => self.set_project(project),
            Operation::SetStatus { status } => self.set_status(status),
            Operation::SetFields { fields } => self.set_fields(fields),
            Operation::SetTags { tags } => self.set_tags(tags),
            Operation::AddRelation { type_, to } => self.add_relation(type_, to),
            Operation::RemoveRelation { type_, to } => self.remove_relation(type_, to),
        }
    }

    /// Writes the working copy to the database: one change with only the fields that
    /// changed, and the tags when they changed. The version has one more.
    fn save(&self) -> Result<()> {
        let id = self.working.item.id;
        let item = &self.working.item;
        let original = &self.original;
        let mut changes = time_change(self.now.to_string());
        changes.slug = (item.slug != original.slug).then(|| item.slug.clone());
        changes.title = (item.title != original.title).then(|| item.title.clone());
        // `None` is no change and `Some(None)` is no project: the difference of the two
        // options gives the new state.
        changes.project = (item.project != original.project).then(|| item.project.clone());
        changes.status = (item.status != original.status).then(|| item.status.clone());
        changes.fields = (item.fields != original.fields).then(|| item.fields.clone());
        items::update_versioned(self.tx, id, self.expected_version, changes)?;
        if self.working.tags != self.original.tags {
            items::set_tags(self.tx, id, &self.working.tags)?;
        }
        Ok(())
    }

    /// The block `block_id` of the item. A block that the database does not have, or a
    /// block of another item, gives `invalid_argument` with the field `block_id`.
    fn block_of_item(&self, block_id: &BlockId) -> Result<Block> {
        match blocks::get(self.tx, block_id)? {
            Some(block) if block.item_id == self.working.item.id => Ok(block),
            _ => Err(Error::invalid(
                "block_id",
                format!(
                    "The block {block_id} is not a block of the item {}.",
                    self.working.item.id
                ),
            )),
        }
    }

    /// The id of the gate with the label `label`, or `None` when the database does not
    /// have the gate.
    fn gate_id(&self, label: &str) -> Result<Option<i64>> {
        Ok(gates::get_by_label(self.tx, label)?.map(|gate| gate.id))
    }

    /// `replace_block`: the text `markdown` replaces the block `block_id`. The first new
    /// block keeps the id, the position and the gap of the old block. It gets the gate of
    /// the caller when the caller has one; else it keeps its gate. The other new blocks
    /// follow it with the same gate. The origin of each new block is the origin of the
    /// caller. The text must parse to one block or more.
    fn replace_block(&mut self, block_id: &BlockId, markdown: &str) -> Result<()> {
        let old = self.block_of_item(block_id)?;
        let mut drafts = parse_blocks(markdown).into_iter();
        let first = drafts.next().ok_or_else(|| {
            Error::invalid(
                "markdown",
                "`replace_block` needs text that parses to one block or more. To delete the block, use `delete_block`.",
            )
        })?;
        let gate_label = self
            .caller
            .block_gate(old.gate.as_deref())
            .map(str::to_string);
        let gate_id = match gate_label.as_deref() {
            Some(label) => self.gate_id(label)?,
            None => None,
        };
        let origin = self.caller.origin();
        let item_id = self.working.item.id;
        blocks::replace(
            self.tx,
            block_id,
            blocks::BlockChanges {
                markdown: Some(first.markdown),
                kind: Some(first.kind),
                gap_before: None,
                gate_id: Some(gate_id),
                origin: Some(origin.clone()),
                now: self.now.to_string(),
            },
        )?;
        let new = self.block_of_item(block_id)?;
        self.log.record(entry(
            ops::BLOCK_REPLACE,
            item_id,
            Some(new.id.clone()),
            Some(block_snapshot(self.tx, &old)?),
            Some(block_snapshot(self.tx, &new)?),
        ))?;
        for (offset, draft) in drafts.enumerate() {
            let block = blocks::insert(
                self.tx,
                blocks::NewBlock {
                    id: ids::next_block_id(self.tx)?,
                    item_id,
                    position: old.position + 1 + offset as i64,
                    kind: draft.kind,
                    gap_before: draft.gap_before,
                    markdown: draft.markdown,
                    gate_id,
                    origin: origin.clone(),
                    now: self.now.to_string(),
                },
            )?;
            self.log.record(entry(
                ops::BLOCK_INSERT,
                item_id,
                Some(block.id.clone()),
                None,
                Some(block_snapshot(self.tx, &block)?),
            ))?;
        }
        Ok(())
    }

    /// `insert_blocks`: the blocks of the text `markdown` go into the page at the point
    /// `after`. The first new block takes the gap of the block that follows the insertion
    /// point; when no block follows, its gap is `Blank`. The other blocks keep the gap of
    /// the parser. The new blocks get the gate and the origin of the caller. The text must
    /// parse to one block or more.
    fn insert_blocks(&mut self, after: &InsertPoint, markdown: &str) -> Result<()> {
        let drafts = parse_blocks(markdown);
        if drafts.is_empty() {
            return Err(Error::invalid(
                "markdown",
                "`insert_blocks` needs text that parses to one block or more.",
            ));
        }
        let item_id = self.working.item.id;
        let page = blocks::list(self.tx, item_id)?;
        let position = match after {
            InsertPoint::Start => 0,
            InsertPoint::End => page.len() as i64,
            InsertPoint::After(block_id) => {
                let index = page
                    .iter()
                    .position(|block| &block.id == block_id)
                    .ok_or_else(|| {
                        Error::invalid(
                            "after",
                            format!("The block {block_id} is not a block of the item {item_id}."),
                        )
                    })?;
                index as i64 + 1
            }
        };
        let gate_id = match self.caller.gate() {
            Some(label) => self.gate_id(label)?,
            None => None,
        };
        let origin = self.caller.origin();
        for (offset, draft) in drafts.into_iter().enumerate() {
            let gap_before = if offset == 0 {
                page.get(position as usize)
                    .map_or(Gap::Blank, |next| next.gap_before)
            } else {
                draft.gap_before
            };
            let block = blocks::insert(
                self.tx,
                blocks::NewBlock {
                    id: ids::next_block_id(self.tx)?,
                    item_id,
                    position: position + offset as i64,
                    kind: draft.kind,
                    gap_before,
                    markdown: draft.markdown,
                    gate_id,
                    origin: origin.clone(),
                    now: self.now.to_string(),
                },
            )?;
            self.log.record(entry(
                ops::BLOCK_INSERT,
                item_id,
                Some(block.id.clone()),
                None,
                Some(block_snapshot(self.tx, &block)?),
            ))?;
        }
        Ok(())
    }

    /// `delete_block`: the block `block_id` leaves the page.
    fn delete_block(&mut self, block_id: &BlockId) -> Result<()> {
        let block = self.block_of_item(block_id)?;
        blocks::delete(self.tx, block_id)?;
        self.log.record(entry(
            ops::BLOCK_DELETE,
            block.item_id,
            Some(block.id.clone()),
            Some(block_snapshot(self.tx, &block)?),
            None,
        ))?;
        Ok(())
    }

    /// `set_block_gate`: the block `block_id` gets the gate `gate`. An empty text clears
    /// the gate. The gate must exist and be `open`.
    fn set_block_gate(&mut self, block_id: &BlockId, gate: &str) -> Result<()> {
        let old = self.block_of_item(block_id)?;
        let label = gate.trim();
        let gate_id = if label.is_empty() {
            None
        } else {
            match gates::get_by_label(self.tx, label)? {
                Some(gate) if gate.state == GateState::Open => Some(gate.id),
                other => return Err(not_open_gate("gate", label, other.map(|gate| gate.state))),
            }
        };
        blocks::replace(
            self.tx,
            block_id,
            blocks::BlockChanges {
                markdown: None,
                kind: None,
                gap_before: None,
                // The call changes `updated_at` of the block, thus it is a `replace`.
                gate_id: Some(gate_id),
                origin: None,
                now: self.now.to_string(),
            },
        )?;
        let new = self.block_of_item(block_id)?;
        self.log.record(entry(
            ops::BLOCK_SET_GATE,
            new.item_id,
            Some(new.id.clone()),
            Some(block_snapshot(self.tx, &old)?),
            Some(block_snapshot(self.tx, &new)?),
        ))?;
        Ok(())
    }

    /// `set_title`: the new title of the item. It must have text that is not a space.
    fn set_title(&mut self, title: &str) -> Result<()> {
        let title = title.trim();
        if title.is_empty() {
            return Err(Error::invalid(
                "title",
                "The title must have text that is not a space.",
            ));
        }
        self.change_item(ops::SET_TITLE, |working| {
            working.item.title = title.to_string();
            Ok(())
        })
    }

    /// `set_slug`: the new slug of the item. It must be a slug, and no other item of the
    /// scope of the item (its project, or the items that have no project) must have it, in
    /// any kind.
    fn set_slug(&mut self, slug: &str) -> Result<()> {
        let slug = slug.trim();
        check_slug(slug)?;
        let scope = self.working.item.project.as_deref();
        if let Some(other) = items::get_by_slug(self.tx, slug, scope)?
            && other.id != self.working.item.id
        {
            return Err(slug_taken(slug, scope, free_slug(self.tx, scope, slug)?));
        }
        self.change_item(ops::SET_SLUG, |working| {
            working.item.slug = slug.to_string();
            Ok(())
        })
    }

    /// `set_project`: the new project of the item. It must be a configured project, as in
    /// `create_item`. An empty text removes the project. Another item of the new scope must
    /// not have the slug of the item, in any kind: the error is `invalid_argument` with the
    /// field `project`.
    fn set_project(&mut self, project: &str) -> Result<()> {
        let project = project.trim();
        let project = if project.is_empty() {
            None
        } else if !self.config.is_project(project) {
            return Err(Error::invalid(
                "project",
                format!("`{project}` is not a configured project."),
            ));
        } else {
            Some(project.to_string())
        };
        if let Some(other) =
            items::get_by_slug(self.tx, &self.working.item.slug, project.as_deref())?
            && other.id != self.working.item.id
        {
            return Err(project_taken(
                &self.working.item.slug,
                project.as_deref(),
                other.id,
            ));
        }
        self.change_item(ops::SET_PROJECT, |working| {
            working.item.project = project.clone();
            Ok(())
        })
    }

    /// `set_status`: the new status of the item. It must be a status of the kind, and the
    /// change must agree with the transitions of the kind.
    fn set_status(&mut self, status: &Status) -> Result<()> {
        let kind = self.working.item.kind;
        let name = status.as_str().trim();
        if !self
            .schema
            .statuses(kind)
            .iter()
            .any(|status| status.as_str() == name)
        {
            return Err(Error::invalid(
                "status",
                format!("`{name}` is not a status of a {}.", kind.as_str()),
            ));
        }
        let status = Status(name.to_string());
        self.schema
            .check_transition(kind, &self.working.item.status, &status)?;
        self.change_item(ops::SET_STATUS, |working| {
            working.item.status = status;
            Ok(())
        })
    }

    /// `set_fields`: the map `changes` merges into the fields of the item. A value `null`
    /// removes the field. The full map must agree with the fields of the kind.
    fn set_fields(&mut self, changes: &Map<String, Value>) -> Result<()> {
        let mut fields = self.working.item.fields.clone();
        for (name, value) in changes {
            if value.is_null() {
                fields.remove(name);
            } else {
                fields.insert(name.clone(), value.clone());
            }
        }
        self.schema
            .validate_fields(self.working.item.kind, &fields)?;
        self.change_item(ops::SET_FIELDS, |working| {
            working.item.fields = fields;
            Ok(())
        })
    }

    /// `set_tags`: the new tags of the item.
    fn set_tags(&mut self, tags: &[String]) -> Result<()> {
        self.change_item(ops::SET_TAGS, |working| {
            working.tags = tags.to_vec();
            Ok(())
        })
    }

    /// `add_relation`: a relation of the type `type_` from the item to the target `to`. A
    /// target that no item has gives a stub. A relation that the item already has changes
    /// nothing.
    fn add_relation(&mut self, type_: &RelationType, to: &str) -> Result<()> {
        let item_id = self.working.item.id;
        let target = match resolve_target(self.tx, self.schema, item_id, type_, to, true)? {
            Target::Found(to) => to,
            Target::Stub(spec) => create_stub(self.tx, self.log, &spec, self.now)?,
        };
        if self.has_relation(type_, target)? {
            return Ok(());
        }
        relations::add(self.tx, item_id, type_, target, self.now)?;
        self.log.record(entry(
            ops::RELATION_ADD,
            item_id,
            None,
            None,
            Some(state::entity(
                state::RELATION,
                state::relation_state(item_id, type_, target),
            )),
        ))?;
        Ok(())
    }

    /// `remove_relation`: the relation of the type `type_` from the item to the item `to`
    /// leaves. The item must have the relation.
    fn remove_relation(&mut self, type_: &RelationType, to: &str) -> Result<()> {
        let item_id = self.working.item.id;
        let target = match resolve_target(self.tx, self.schema, item_id, type_, to, false)? {
            Target::Found(to) => to,
            Target::Stub(_) => return Err(self.no_relation(type_, to)),
        };
        if !self.has_relation(type_, target)? {
            return Err(self.no_relation(type_, to));
        }
        relations::remove(self.tx, item_id, type_, target)?;
        self.log.record(entry(
            ops::RELATION_REMOVE,
            item_id,
            None,
            Some(state::entity(
                state::RELATION,
                state::relation_state(item_id, type_, target),
            )),
            None,
        ))?;
        Ok(())
    }

    /// `true` when the item has the relation of the type `type_` to the item `to`.
    fn has_relation(&self, type_: &RelationType, to: ItemId) -> Result<bool> {
        Ok(relations::outgoing(self.tx, self.working.item.id)?
            .iter()
            .any(|row| &row.type_ == type_ && row.to == to))
    }

    /// The error of a relation of the type `type_` to the target `to` that the item does
    /// not have.
    fn no_relation(&self, type_: &RelationType, to: &str) -> Error {
        Error::invalid(
            "to",
            format!(
                "The item {} has no relation `{}` to `{to}`.",
                self.working.item.id,
                type_.as_str()
            ),
        )
    }

    /// Runs the change `change` of the item on the working copy, and records one entry
    /// `operation` with the item before the change and the item after it.
    fn change_item(
        &mut self,
        operation: &'static str,
        change: impl FnOnce(&mut Working) -> Result<()>,
    ) -> Result<()> {
        let before = self.snapshot();
        change(&mut self.working)?;
        let after = self.snapshot();
        self.log.record(entry(
            operation,
            self.working.item.id,
            None,
            Some(before),
            Some(after),
        ))
    }

    /// The snapshot of the working copy for the history: the entity `item` with the state
    /// of the item. The state has the version and the time of the end of the call.
    fn snapshot(&self) -> Value {
        let mut item = self.working.item.clone();
        item.version = self.expected_version + 1;
        item.updated_at = self.now.to_string();
        state::entity(state::ITEM, state::item_snapshot(&item, &self.working.tags))
    }
}
