//! The reads of the items: `get_item`, `list_items`, `graph` and the admin `history`.
//!
//! Each use case makes one call to [`nazarick_store::store::Store::read`], and it reads each
//! row inside that call. The caller of a read can be the human or an agent: each caller
//! reads the same rows, except the flags of the blocks, which are the flags of the reader.
//! The caller of a read can be without an identity too ([`Caller::Anonymous`]): it has the
//! flags of the human, and the items of the projects that it does not see are not in the
//! answer ([`Caller::sees`]).

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

use nazarick_core::blocks::{render_blocks, render_with_ids};
use nazarick_core::config::ProjectConfig;
use nazarick_core::error::{Error, ErrorCode, Result};
use nazarick_core::model::{Item, ItemId, Kind, RelationType, Status};
use nazarick_core::schema::Schema;
use nazarick_store::repo::index::BlockMention;
use nazarick_store::repo::items::ItemFilter;
use nazarick_store::repo::relations::Direction;
use nazarick_store::repo::{blocks, history, index, items, relations, tags};
use nazarick_store::rusqlite::Connection;
use serde_json::{Value, json};

use super::UseCases;
use super::item_full::{item_full, item_row};
use crate::block_view::{BlockView, visible_blocks};
use crate::caller::Caller;
use crate::dto::{
    ChildView, ChildrenRequest, ChildrenResponse, Edge, GetItemRequest, GetItemResponse,
    GraphAllRequest, GraphAllResponse, GraphEdge, GraphRequest, GraphResponse, HistoryRequest,
    HistoryResponse, HistoryView, ItemAtVersionRequest, ItemFormat, ItemFull, ItemRow,
    ItemRowsRequest, ListItemsRequest, ListItemsResponse, MissingRoot, RelatedTo, Sort,
    StatusFilter, TreeRootsResponse,
};

/// The default number of rows of `list_items` and of `history` (FR-33).
pub const DEFAULT_LIMIT: u32 = 100;

/// The maximum number of rows of `list_items` and of `history` (FR-33).
pub const MAX_LIMIT: u32 = 1000;

/// The default number of steps of `graph` (FR-35).
pub const DEFAULT_DEPTH: u8 = 1;

/// The maximum number of steps of `graph` (FR-35).
pub const MAX_DEPTH: u8 = 3;

/// The time of the start of the history, for a `since` that is absent. Each time of the
/// database is RFC 3339 text in UTC, thus each time is above this text.
const START_OF_TIME: &str = "0000-01-01T00:00:00.000Z";

impl UseCases {
    /// Reads the item that `request.item` names (FR-34): digits give the id of the item,
    /// and each other string gives its slug, in any kind. `request.project` selects the
    /// project of the slug. Without it, a slug that items in two scopes or more have gives
    /// `invalid_argument` with the candidates in `details.candidates` (see
    /// [`resolve_item`]). An unknown item gives `not_found`.
    ///
    /// The format `blocks` gives the item with the flags of its blocks for `caller`, and with
    /// its history (the newest entry first) when `request.history` is `true`. The format
    /// `markdown` gives the row of the item and the Markdown of its page, with the id of each
    /// block, and the same history when `request.history` is `true`. The format `clean` gives
    /// the same answer with the page with no marker line, and without the blocks that are
    /// phantom for `caller`. A deleted item is readable: the answer has its `deleted_at`.
    ///
    /// An item of a project that the caller does not see (a read without an identity in a
    /// project with `anonymous_reads: false`) gives the error of an unknown item.
    pub fn get_item(&self, caller: &Caller, request: GetItemRequest) -> Result<GetItemResponse> {
        self.store.read(|conn| {
            let item = resolve_item(conn, caller, &request.item, request.project.as_deref())?;
            // The same error as an item that the database does not have.
            if !caller.sees(item.project.as_deref()) {
                return Err(Error::not_found("item", &request.item));
            }
            match request.format {
                ItemFormat::Blocks => Ok(GetItemResponse::Full(item_full(
                    conn,
                    item.id,
                    caller,
                    request.history,
                )?)),
                ItemFormat::Markdown | ItemFormat::Clean => {
                    // The format `clean` leaves out the blocks that are phantom for the caller,
                    // and it writes no marker line. The format `markdown` writes each block.
                    let clean = request.format == ItemFormat::Clean;
                    let page = if clean {
                        visible_blocks(conn, item.id, caller)?
                    } else {
                        blocks::list(conn, item.id)?
                    };
                    // The history is the history of the format `blocks`: the same call, with
                    // the newest entry first.
                    let history = if request.history {
                        Some(
                            history::for_item(conn, item.id)?
                                .into_iter()
                                .map(HistoryView::from_row)
                                .collect(),
                        )
                    } else {
                        None
                    };
                    Ok(GetItemResponse::Markdown {
                        item: item_row(&item),
                        markdown: if clean {
                            render_blocks(&page)
                        } else {
                            render_with_ids(&page)
                        },
                        history,
                    })
                }
            }
        })
    }

    /// The item `request.item` as it was at its version `request.version` (the base of the
    /// diff of `edit --from`, FR-60). The answer has the form of the format `blocks`; the
    /// flags of its blocks are `false`, its relations are empty, and it has no history.
    /// `request.project` selects the project of the slug, as in `get_item`.
    ///
    /// An unknown item gives `not_found`. A version that the history cannot rebuild exactly
    /// gives `not_found` for the version (see [`crate::recovery::state_at_version`]).
    /// `request.project` selects the project of the slug, as in `get_item`.
    pub fn item_at_version(&self, request: ItemAtVersionRequest) -> Result<ItemFull> {
        self.store.read(|conn| {
            let item = resolve_item(
                conn,
                &Caller::HUMAN,
                &request.item,
                request.project.as_deref(),
            )?;
            let state = crate::recovery::state_at_version(conn, item.id, request.version)?
                .ok_or_else(|| {
                    Error::not_found(
                        "version",
                        format!("{} at version {}", request.item, request.version),
                    )
                })?;
            Ok(ItemFull {
                id: state.item.id,
                kind: state.item.kind,
                slug: state.item.slug,
                title: state.item.title,
                project: state.item.project,
                status: state.item.status,
                tags: state.item.tags,
                fields: state.item.fields,
                source: state.item.source,
                // The entries of the history have the version after the update: the base
                // is the state before it.
                version: request.version,
                created_at: state.item.created_at,
                updated_at: state.item.updated_at,
                deleted_at: state.item.deleted_at,
                // The count of the blocks of that version: the item came from a snapshot of
                // the history, and a snapshot has no count.
                token_count: blocks::page_token_count(&state.blocks) as i64,
                relations: Vec::new(),
                blocks: state
                    .blocks
                    .iter()
                    .map(|block| BlockView {
                        id: block.id.clone(),
                        position: block.position,
                        kind: block.kind,
                        gap_before: block.gap_before,
                        markdown: block.markdown.clone(),
                        gate: block.gate.clone(),
                        origin: block.origin.clone(),
                        phantom: false,
                        phantom_for_you: false,
                        created_at: block.created_at.clone(),
                        updated_at: block.updated_at.clone(),
                    })
                    .collect(),
                history: None,
            })
        })
    }

    /// Lists the rows of the items of the kind `request.kind` (FR-33).
    ///
    /// `project` keeps the items of the project. `status` has three forms: `active` keeps the
    /// items with a status that is not terminal and that are not deleted; `all` keeps each
    /// item, the deleted items too; `only` keeps the items with one of the statuses, the
    /// deleted items too. `tags` keeps the items that have each tag. `related_to` keeps the
    /// items with a relation of the type (or of any type) to or from the item: an unknown item
    /// gives an empty list. `limit` is 100 by default and 1000 at most; 0 gives
    /// `invalid_argument`. `sort` is the order of the rows: the last change first by default.
    /// `tokens_desc` and `tokens_asc` are the order of the count of the tokens of the pages.
    /// `min_tokens` keeps the items with a count at or above that number.
    /// The items of a project that the caller does not see are not in the list.
    pub fn list_items(
        &self,
        caller: &Caller,
        request: ListItemsRequest,
    ) -> Result<ListItemsResponse> {
        let limit = clamp_limit(request.limit)?;
        let current = self.current();
        let (statuses, exclude_statuses, not_deleted) =
            status_condition(&current.schema, request.kind, &request.status);
        let mut found = self.store.read(|conn| {
            let candidates = items::list(
                conn,
                ItemFilter {
                    kind: Some(request.kind),
                    project: request.project.clone(),
                    statuses,
                    exclude_statuses,
                    not_deleted,
                    min_token_count: request.min_tokens.map(i64::from),
                    ..ItemFilter::default()
                },
            )?;
            let with_tags = match &request.tags {
                Some(wanted) => Some(
                    tags::item_ids_with_tags(conn, wanted)?
                        .into_iter()
                        .collect::<HashSet<ItemId>>(),
                ),
                None => None,
            };
            let related = match &request.related_to {
                Some(related_to) => Some(related_ids(conn, related_to)?),
                None => None,
            };
            let kept = candidates
                .into_iter()
                .filter(|item| {
                    caller.sees(item.project.as_deref())
                        && with_tags.as_ref().is_none_or(|ids| ids.contains(&item.id))
                        && related.as_ref().is_none_or(|ids| ids.contains(&item.id))
                })
                .collect();
            Ok::<Vec<Item>, Error>(kept)
        })?;
        sort_items(&current.schema, &mut found, request.kind, request.sort);
        found.truncate(limit as usize);
        Ok(ListItemsResponse {
            items: found.iter().map(item_row).collect(),
        })
    }

    /// Reads the graph of the item that `request.item` names (FR-35): the item and the items
    /// that are reachable through the relations in `depth` steps (1 by default, 3 at most),
    /// with the edges. The response has no blocks. `request.project` selects the project of
    /// the slug, as in `get_item`.
    ///
    /// The start item is the first of `items`. Each edge is one time, from its `from` item to
    /// its `to` item. The target of a dangling edge is not in `items`, and the edge has
    /// `dangling: true`.
    ///
    /// The items of a project that the caller does not see are not in the graph: the traversal
    /// does not go through them, and their edges are not in the answer. The start item in such
    /// a project gives the error of an unknown item.
    pub fn graph(&self, caller: &Caller, request: GraphRequest) -> Result<GraphResponse> {
        let depth = clamp_depth(request.depth);
        self.store.read(|conn| {
            let start = resolve_item(conn, caller, &request.item, request.project.as_deref())?;
            if !caller.sees(start.project.as_deref()) {
                return Err(Error::not_found("item", &request.item));
            }
            let mut ids = vec![start.id];
            let mut seen_ids = HashSet::from([start.id]);
            let mut edges = Vec::new();
            let mut seen_edges = HashSet::new();
            for row in
                relations::reachable_where(conn, start.id, depth, &mut |other| {
                    Ok(items::get(conn, other)?
                        .is_none_or(|item| caller.sees(item.project.as_deref())))
                })?
            {
                if seen_edges.insert((row.from, row.type_.clone(), row.to)) {
                    edges.push(Edge {
                        from: row.from,
                        type_: row.type_,
                        to: row.to,
                        dangling: row.dangling,
                    });
                }
                // The items at the two ends of the edge, in the order of the discovery.
                for id in [row.from, row.to] {
                    if seen_ids.insert(id) {
                        ids.push(id);
                    }
                }
            }
            // The start item is the first of `ids`. The database does not have the target of
            // a dangling edge, thus that item is not in the rows.
            let mut rows = Vec::with_capacity(ids.len());
            for id in &ids {
                // The traversal kept the items that the caller sees only. The start item is
                // checked above.
                if let Some(item) = items::get(conn, *id)?
                    && caller.sees(item.project.as_deref())
                {
                    rows.push(item_row(&item));
                }
            }
            Ok(GraphResponse { items: rows, edges })
        })
    }

    /// Reads the children of the item that `request.item` names, for the tree of the web
    /// page. It is not a method of the API: only a handler of the web port calls it.
    ///
    /// A child comes from one of two sources: a relation that starts from the item, of any
    /// type; or an inline code span of a block of the page whose text is the slug of an
    /// item of the project of the page. A code span of a block that is phantom for `caller`
    /// makes no child. A dangling relation, a deleted item, the item itself, and an item of
    /// a project that `caller` does not see make no child. One item is one child, with the
    /// two sources that reach it. The children are in the order of `updated_at` from the
    /// newest to the oldest, then in the order of the titles, then of the ids.
    ///
    /// An unknown item gives `not_found`. A slug that items in two scopes or more have
    /// gives `invalid_argument` with the candidates in `details.candidates`.
    pub fn children(&self, caller: &Caller, request: ChildrenRequest) -> Result<ChildrenResponse> {
        self.store
            .read(|conn| children(conn, caller, &request.item))
    }

    /// Reads the rows of the items that `request.ids` names, for the page `/comments` of the
    /// web page. It is not a method of the API: only a handler of the web port calls it.
    ///
    /// The answer has the row of each id that the database has and that `caller` sees, in the
    /// order of the request. A deleted item is in the answer, with `deleted` set. An id that
    /// the database does not have is absent, and an item of a project that `caller` does not
    /// see is absent: the use case gives no error for them. A second occurrence of an id is
    /// not in the answer. An empty list gives an empty answer.
    ///
    /// More than [`MAX_LIMIT`] ids gives `invalid_argument` on `ids`.
    pub fn item_rows(
        &self,
        caller: &Caller,
        request: ItemRowsRequest,
    ) -> Result<ListItemsResponse> {
        let max = usize::try_from(MAX_LIMIT).expect("the maximum of the rows fits in a usize");
        if request.ids.len() > max {
            return Err(Error::invalid(
                "ids",
                format!("The list has more than {MAX_LIMIT} ids."),
            ));
        }
        self.store
            .read(|conn| item_rows(conn, caller, &request.ids))
    }

    /// Reads the roots of the tree of the web page, for the tree of the sidebar. It is not a
    /// method of the API: only a handler of the web port calls it.
    ///
    /// The roots are the items of `root_items` of each project of the config, in the order of
    /// the names of the projects, then of the values. A value is the digits of an id or a slug.
    /// A slug gives the item of the project of the config. A value that names no item is in
    /// `missing` with its project: an unknown id or slug, a slug that the project does not
    /// have, or a deleted item. An item of a project that `caller` does not see gives no
    /// root and no missing value. One item is one root. The roots are in the
    /// order of `updated_at` from the newest to the oldest, then in the order of the titles,
    /// then of the ids.
    pub fn tree_roots(&self, caller: &Caller) -> Result<TreeRootsResponse> {
        let projects = &self.current().config.projects;
        self.store.read(|conn| tree_roots(conn, caller, projects))
    }

    /// Reads the graph of the whole base, for the page `/graph` of the web page. It is not a
    /// method of the API: only a handler of the web port calls it.
    ///
    /// A node is each item that is not deleted, that agrees with the filters, and that
    /// `caller` sees. The nodes are in the order of the ids. The filters combine:
    ///
    /// - `kinds` keeps the items of these kinds. `None` keeps the eight kinds.
    /// - `status` is the filter of `list_items`: `Active`, `All` or a list of statuses. A
    ///   status of the list keeps the items of each kind that has it.
    /// - `project` keeps the items of the project.
    /// - `types` keeps the relations of these types. A type that the schema does not have
    ///   gives `invalid_argument` with the field `type`: it is the name of the key of the
    ///   query string.
    ///
    /// An arrow is each relation of the table `relations` whose two items are nodes and whose
    /// type agrees with `types`. The arrows are in the order of the from item, the type and
    /// the to item. A relation in `dangling_relations` makes no arrow: the database does not
    /// have its target. When `types` is set, a node stays only when an arrow of the answer
    /// touches it.
    ///
    /// The items of a project that the caller does not see are not in the graph, and no arrow
    /// touches them.
    pub fn graph_all(&self, caller: &Caller, request: GraphAllRequest) -> Result<GraphAllResponse> {
        // The schema in effect, read one time for the full call.
        let schema = &self.current().schema;
        if let Some(types) = &request.types {
            for type_ in types {
                if !schema
                    .relation_types()
                    .iter()
                    .any(|definition| definition.name == type_.as_str())
                {
                    let known: Vec<&str> = schema
                        .relation_types()
                        .iter()
                        .map(|definition| definition.name.as_str())
                        .collect();
                    return Err(Error::invalid(
                        "type",
                        format!(
                            "`{}` is not a relation type: {}.",
                            type_.as_str(),
                            known.join(", ")
                        ),
                    ));
                }
            }
        }
        self.store
            .read(|conn| whole_graph(conn, caller, schema, &request))
    }

    /// Reads the history of the database (the admin read), the newest entry first.
    ///
    /// The filters combine: `item` keeps the entries of the item (an unknown item gives
    /// `not_found`); `identity` keeps the entries of the transactions of each identity with
    /// that name; `since` keeps the entries from that time. `limit` is 100 by default and 1000
    /// at most.
    pub fn history(&self, request: HistoryRequest) -> Result<HistoryResponse> {
        let limit = clamp_limit(request.limit)?;
        let since = request.since.as_deref().unwrap_or(START_OF_TIME);
        let mut rows = self
            .store
            .read(|conn| match (&request.item, &request.identity) {
                (Some(id), _) => {
                    items::get(conn, *id)?.ok_or_else(|| Error::not_found("item", id))?;
                    let mut rows = history::for_item(conn, *id)?;
                    rows.retain(|row| row.at.as_str() >= since);
                    if let Some(name) = &request.identity {
                        rows.retain(|row| &row.identity.name == name);
                    }
                    Ok(rows)
                }
                (None, Some(name)) => history::by_identity_name(conn, name, since),
                (None, None) => history::since(conn, since),
            })?;
        rows.truncate(limit as usize);
        Ok(HistoryResponse {
            entries: rows.into_iter().map(HistoryView::from_row).collect(),
        })
    }
}

/// The number of rows of a request: the default when `limit` is absent, and the maximum when
/// `limit` is above it. 0 gives `invalid_argument`.
pub fn clamp_limit(limit: Option<u32>) -> Result<u32> {
    match limit {
        None => Ok(DEFAULT_LIMIT),
        Some(0) => Err(Error::invalid("limit", "limit is 0: it is 1 or more")),
        Some(limit) => Ok(limit.min(MAX_LIMIT)),
    }
}

/// The number of steps of a request of `graph`: the default when `depth` is absent, and the
/// maximum when `depth` is above it.
pub fn clamp_depth(depth: Option<u8>) -> u8 {
    depth.unwrap_or(DEFAULT_DEPTH).min(MAX_DEPTH)
}

/// A child in the making: the item, the types of the relations that reach it, and whether a
/// code span of the page names it.
type ChildFound = (Item, Vec<RelationType>, bool);

/// `true` when `item` can be a child of `start` for `caller`: the caller sees its project,
/// it is not deleted, and it is not the item itself.
fn is_child(caller: &Caller, start: &Item, item: &Item) -> bool {
    caller.sees(item.project.as_deref()) && item.deleted_at.is_none() && item.id != start.id
}

/// Puts `item` in `found` when it is not there, then calls `set` on its entry.
fn note_child<F>(found: &mut HashMap<ItemId, ChildFound>, item: Item, set: F)
where
    F: FnOnce(&mut ChildFound),
{
    let id = item.id;
    found.entry(id).or_insert_with(|| (item, Vec::new(), false));
    set(found.get_mut(&id).expect("the child is in the map"));
}

/// The children of the item that `item` names, for `caller` (see [`UseCases::children`]).
fn children(conn: &Connection, caller: &Caller, item: &str) -> Result<ChildrenResponse> {
    let start = resolve_item(conn, caller, item, None)?;
    if !caller.sees(start.project.as_deref()) {
        return Err(Error::not_found("item", item));
    }

    // The source of the relations: each relation that starts from the item.
    let mut found: HashMap<ItemId, ChildFound> = HashMap::new();
    for row in relations::outgoing(conn, start.id)? {
        if row.dangling {
            continue;
        }
        if let Some(child) = items::get(conn, row.to)?
            && is_child(caller, &start, &child)
        {
            let type_ = row.type_;
            note_child(&mut found, child, |entry| entry.1.push(type_));
        }
    }

    // The source of the names: the code spans of the blocks that are not phantom for the
    // caller. The mentions are distinct: one read of the slugs for each text. A slug gives
    // the item of the scope of the page: its project, or the items that have no project.
    let visible: HashSet<_> = visible_blocks(conn, start.id, caller)?
        .into_iter()
        .map(|block| block.id)
        .collect();
    let mut mentions: HashSet<String> = HashSet::new();
    for BlockMention { block_id, mention } in index::block_mentions_of_item(conn, start.id)? {
        if visible.contains(&block_id) {
            mentions.insert(mention);
        }
    }
    let scope = start.project.as_deref();
    for mention in &mentions {
        if let Some(child) = items::get_by_slug(conn, mention, scope)?
            && is_child(caller, &start, &child)
        {
            note_child(&mut found, child, |entry| entry.2 = true);
        }
    }

    let mut children: Vec<ChildView> = found
        .into_values()
        .map(|(item, relations, named)| ChildView {
            item: item_row(&item),
            relations,
            named,
        })
        .collect();
    children.sort_by(|a, b| by_change(&a.item, &b.item));
    Ok(ChildrenResponse {
        item: item_row(&start),
        children,
    })
}

/// The rows of the items of `ids` for `caller` (see [`UseCases::item_rows`]). The count of
/// the ids is checked before the read of the database.
fn item_rows(conn: &Connection, caller: &Caller, ids: &[ItemId]) -> Result<ListItemsResponse> {
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    for id in ids {
        if !seen.insert(*id) {
            continue;
        }
        if let Some(item) = items::get(conn, *id)?
            && caller.sees(item.project.as_deref())
        {
            rows.push(item_row(&item));
        }
    }
    Ok(ListItemsResponse { items: rows })
}

/// The order of the tree of the web page: `updated_at` from the newest to the oldest, then
/// the title, then the id. The use cases `children` and `tree_roots` use it.
fn by_change(a: &ItemRow, b: &ItemRow) -> Ordering {
    b.updated_at
        .cmp(&a.updated_at)
        .then_with(|| a.title.cmp(&b.title))
        .then_with(|| a.id.cmp(&b.id))
}

/// The roots of the tree of the web page for `caller` (see [`UseCases::tree_roots`]).
fn tree_roots(
    conn: &Connection,
    caller: &Caller,
    projects: &BTreeMap<String, ProjectConfig>,
) -> Result<TreeRootsResponse> {
    let mut found: HashMap<ItemId, Item> = HashMap::new();
    let mut missing: Vec<MissingRoot> = Vec::new();
    for (project, config) in projects {
        // A project that the caller does not see gives no root and no missing value.
        if !caller.sees(Some(project)) {
            continue;
        }
        for value in &config.root_items {
            // A slug gives the item of the project of the config. With an id, the project
            // has no effect.
            match resolve_item(conn, caller, value, Some(project)) {
                Ok(item) if item.deleted_at.is_none() => {
                    found.entry(item.id).or_insert(item);
                }
                // A deleted item.
                Ok(_) => missing.push(missing_root(project, value)),
                // An unknown id or slug, or a slug that the project does not have.
                Err(error) if is_no_item(&error) => missing.push(missing_root(project, value)),
                Err(error) => return Err(error),
            }
        }
    }
    let mut roots: Vec<ItemRow> = found.into_values().map(|item| item_row(&item)).collect();
    roots.sort_by(by_change);
    Ok(TreeRootsResponse { roots, missing })
}

/// The graph of the whole base for `caller` (see [`UseCases::graph_all`]).
fn whole_graph(
    conn: &Connection,
    caller: &Caller,
    schema: &Schema,
    request: &GraphAllRequest,
) -> Result<GraphAllResponse> {
    // The nodes, kind by kind: the condition of the status depends on the kind.
    let mut nodes: Vec<ItemRow> = Vec::new();
    let mut ids: HashSet<ItemId> = HashSet::new();
    let kinds: &[Kind] = request.kinds.as_deref().unwrap_or(&Kind::ALL);
    for kind in kinds {
        // A deleted item is never a node: `not_deleted` is `true` for each form of the
        // filter of the status, `All` too.
        let (statuses, exclude_statuses, _) = status_condition(schema, *kind, &request.status);
        let found = items::list(
            conn,
            ItemFilter {
                kind: Some(*kind),
                project: request.project.clone(),
                statuses,
                exclude_statuses,
                not_deleted: true,
                ..ItemFilter::default()
            },
        )?;
        for item in found {
            if caller.sees(item.project.as_deref()) {
                ids.insert(item.id);
                nodes.push(item_row(&item));
            }
        }
    }
    // The items of each kind are in the order of their ids: the sort puts all of them in
    // that order.
    nodes.sort_by_key(|row| row.id);

    let types = request.types.as_ref();
    let mut edges: Vec<GraphEdge> = Vec::new();
    let mut touched: HashSet<ItemId> = HashSet::new();
    for row in relations::all(conn)? {
        if ids.contains(&row.from)
            && ids.contains(&row.to)
            && types.is_none_or(|types| types.contains(&row.type_))
        {
            touched.insert(row.from);
            touched.insert(row.to);
            edges.push(GraphEdge {
                from: row.from,
                type_: row.type_,
                to: row.to,
            });
        }
    }
    // A filter on the types keeps the nodes that an arrow of the answer touches.
    if types.is_some() {
        nodes.retain(|node| touched.contains(&node.id));
    }
    Ok(GraphAllResponse { nodes, edges })
}

/// The row of `missing` for the value `value` of the project `project`.
fn missing_root(project: &str, value: &str) -> MissingRoot {
    MissingRoot {
        project: project.to_string(),
        value: value.to_string(),
    }
}

/// `true` when the error of [`resolve_item`] says that the value names no item: `not_found`
/// for an unknown id or slug, and `invalid_argument` for a slug of two scopes or more.
fn is_no_item(error: &Error) -> bool {
    matches!(error.code, ErrorCode::NotFound | ErrorCode::InvalidArgument)
}

/// The text of a candidate in the message of an ambiguous slug: `#15 (project nazarick)`
/// or `#7 (no project)`.
pub(crate) fn candidate_text(item: &Item) -> String {
    match item.project.as_deref() {
        Some(project) => format!("#{} (project {project})", item.id),
        None => format!("#{} (no project)", item.id),
    }
}

/// The item that `item` names, for `caller`: digits give the id of the item, and each
/// other string gives its slug, in any kind.
///
/// With a slug, `project` selects the scope (a project, or the items that have no project):
/// the answer is the item of that project. When no item of that project has the slug, the
/// error is `not_found`. `None` for `project`, or a text with spaces only, gives the item
/// when one item has the slug. When items in two scopes or more have the slug, the error is
/// `invalid_argument` with the list of the candidates in `details.candidates`: `{id,
/// project}` for each item, in the order of the ids. A candidate in a project that `caller`
/// does not see is not in the list. An unknown item gives `not_found`. With an id,
/// `project` has no effect.
pub fn resolve_item(
    conn: &Connection,
    caller: &Caller,
    item: &str,
    project: Option<&str>,
) -> Result<Item> {
    if !item.is_empty() && item.bytes().all(|byte| byte.is_ascii_digit()) {
        let Ok(id) = item.parse::<i64>() else {
            return Err(Error::not_found("item", item));
        };
        let id = ItemId(id);
        return items::get(conn, id)?.ok_or_else(|| Error::not_found("item", id));
    }
    let project = project.map(str::trim).filter(|project| !project.is_empty());
    let candidates: Vec<Item> = items::find_by_slug(conn, item)?
        .into_iter()
        .filter(|candidate| caller.sees(candidate.project.as_deref()))
        .collect();
    if let Some(project) = project {
        return candidates
            .into_iter()
            .find(|candidate| candidate.project.as_deref() == Some(project))
            .ok_or_else(|| {
                Error::new(
                    ErrorCode::NotFound,
                    format!("item not found: {item} in the project {project}"),
                    json!({ "what": "item", "id": item, "project": project }),
                )
            });
    }
    match candidates.as_slice() {
        [item] => Ok(item.clone()),
        [] => Err(Error::not_found("item", item)),
        _ => {
            let list: Vec<String> = candidates.iter().map(candidate_text).collect();
            let candidates: Vec<Value> = candidates
                .iter()
                .map(|candidate| json!({ "id": candidate.id, "project": candidate.project }))
                .collect();
            let mut error = Error::invalid(
                "item",
                format!(
                    "The slug `{item}` is the slug of {} items: {}. Give the argument \
                     `project` to choose one.",
                    candidates.len(),
                    list.join(", ")
                ),
            );
            error.details["candidates"] = Value::Array(candidates);
            Err(error)
        }
    }
}

/// The conditions of the status filter `status` for the items of the kind `kind`: the statuses
/// that the items have, the statuses that they do not have, and whether the deleted items are
/// left out.
fn status_condition(
    schema: &Schema,
    kind: Kind,
    status: &StatusFilter,
) -> (Option<Vec<Status>>, Option<Vec<Status>>, bool) {
    match status {
        StatusFilter::Active => {
            let terminal: Vec<Status> = schema
                .statuses(kind)
                .iter()
                .filter(|status| schema.is_terminal(kind, status))
                .cloned()
                .collect();
            (None, Some(terminal), true)
        }
        StatusFilter::All => (None, None, false),
        StatusFilter::Only(statuses) => (Some(statuses.clone()), None, false),
    }
}

/// The ids of the items that have a relation with the item `related_to.id`, of the type
/// `related_to.type_` when it is present and of any type else, on its two sides.
fn related_ids(conn: &Connection, related_to: &RelatedTo) -> Result<HashSet<ItemId>> {
    let type_ = related_to.type_.as_ref();
    Ok(relations::both(conn, related_to.id)?
        .into_iter()
        .filter(|row| type_.is_none_or(|type_| type_ == &row.type_))
        .map(|row| match row.direction {
            Direction::Out => row.to,
            Direction::In => row.from,
        })
        .collect())
}

/// Sorts the items by `sort`. `Status` is the order of the statuses of the kind, then the last
/// change is first. `TokensDesc` and `TokensAsc` are the order of the count of the tokens of
/// the pages (the items with the same count are in the order of their ids). The compare of
/// the titles is the compare of the text.
fn sort_items(schema: &Schema, items: &mut [Item], kind: Kind, sort: Sort) {
    match sort {
        Sort::UpdatedDesc => items.sort_by(|a, b| b.updated_at.cmp(&a.updated_at)),
        Sort::UpdatedAsc => items.sort_by(|a, b| a.updated_at.cmp(&b.updated_at)),
        Sort::TitleAsc => items.sort_by(|a, b| a.title.cmp(&b.title)),
        Sort::TitleDesc => items.sort_by(|a, b| b.title.cmp(&a.title)),
        Sort::TokensDesc => items.sort_by(|a, b| {
            b.token_count
                .cmp(&a.token_count)
                .then_with(|| a.id.cmp(&b.id))
        }),
        Sort::TokensAsc => items.sort_by(|a, b| {
            a.token_count
                .cmp(&b.token_count)
                .then_with(|| a.id.cmp(&b.id))
        }),
        Sort::Status => items.sort_by(|a, b| {
            status_rank(schema, kind, &a.status)
                .cmp(&status_rank(schema, kind, &b.status))
                .then_with(|| b.updated_at.cmp(&a.updated_at))
        }),
    }
}

/// The position of the status `status` in the statuses of the kind `kind`. A status that the
/// kind does not have is last.
fn status_rank(schema: &Schema, kind: Kind, status: &Status) -> usize {
    schema
        .statuses(kind)
        .iter()
        .position(|candidate| candidate == status)
        .unwrap_or(usize::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nazarick_core::error::ErrorCode;

    #[test]
    fn the_limit_is_100_by_default_and_1000_at_most() {
        assert_eq!(clamp_limit(None).unwrap(), 100);
        assert_eq!(clamp_limit(Some(1)).unwrap(), 1);
        assert_eq!(clamp_limit(Some(1000)).unwrap(), 1000);
        assert_eq!(clamp_limit(Some(5000)).unwrap(), 1000);
    }

    #[test]
    fn a_limit_of_0_is_an_invalid_argument() {
        let error = clamp_limit(Some(0)).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
    }

    #[test]
    fn the_depth_is_1_by_default_and_3_at_most() {
        assert_eq!(clamp_depth(None), 1);
        assert_eq!(clamp_depth(Some(0)), 0);
        assert_eq!(clamp_depth(Some(2)), 2);
        assert_eq!(clamp_depth(Some(9)), 3);
    }
}
