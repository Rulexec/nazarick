//! The parsing of the query strings of the JSON routes of the web port
//! (`crates/nazarick-server/src/web/api.rs`).
//!
//! Each function reads the keys that it knows from the query string. A key that is absent
//! or empty is not set. A bad value gives an `invalid_argument` error whose `details.field`
//! is the name of the key.

use std::cmp::Ordering;
use std::collections::HashMap;

use nazarick_app::dto::{
    GraphAllRequest, HistoryRequest, ItemRow, ItemRowsRequest, RelatedTo, SearchInput, Sort,
    StatusFilter,
};
use nazarick_app::time_args::parse_time_field;
use nazarick_app::use_cases::UseCases;
use nazarick_core::error::{Error, Result};
use nazarick_core::model::{ItemId, Kind, RelationType, Status};

/// The query string of a request, as axum reads it: each key with its value.
pub(super) type Keys = HashMap<String, String>;

/// The default number of blocks in the answer of `GET /api/search`. The use case clamps
/// the limit to its maximum.
const DEFAULT_SEARCH_LIMIT: u32 = 50;

/// The order of the list of `GET /api/items`: the key `sort` of the query string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ListSort {
    /// The last change first (the default).
    UpdatedDesc,
    /// The count of the tokens of the pages, from the largest to the smallest.
    TokensDesc,
    /// The count of the tokens of the pages, from the smallest to the largest.
    TokensAsc,
}

impl ListSort {
    /// The sort from the value `name` of the key `field`. An empty value gives the default.
    /// Another value gives `invalid_argument` on `field`.
    pub(super) fn parse(field: &str, name: &str) -> Result<Self> {
        match name {
            "updated_desc" => Ok(Self::UpdatedDesc),
            "tokens_desc" => Ok(Self::TokensDesc),
            "tokens_asc" => Ok(Self::TokensAsc),
            _ => Err(Error::invalid(
                field,
                format!("The sort is updated_desc, tokens_desc or tokens_asc, not `{name}`."),
            )),
        }
    }

    /// The order of the request of the use case `list_items` for each kind.
    pub(super) fn request(self) -> Sort {
        match self {
            Self::UpdatedDesc => Sort::UpdatedDesc,
            Self::TokensDesc => Sort::TokensDesc,
            Self::TokensAsc => Sort::TokensAsc,
        }
    }

    /// The order of the rows of the list of all the kinds: each kind gives its rows in the
    /// order of the use case, then the rows of all the kinds are sorted together. Items that
    /// compare equal keep the order of the newest change, then of their ids.
    pub(super) fn compare(self, a: &ItemRow, b: &ItemRow) -> Ordering {
        let by_change = || {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.id.cmp(&b.id))
        };
        match self {
            Self::UpdatedDesc => by_change(),
            Self::TokensDesc => b.token_count.cmp(&a.token_count).then_with(by_change),
            Self::TokensAsc => a.token_count.cmp(&b.token_count).then_with(by_change),
        }
    }
}

/// The filters of the query string of `GET /api/items`: `kind`, `project`, `status`, `sort`
/// and `min_tokens`.
#[derive(Debug, Clone)]
pub(super) struct Filters {
    pub(super) kind: Option<Kind>,
    pub(super) project: Option<String>,
    pub(super) status: StatusChoice,
    pub(super) sort: ListSort,
    pub(super) min_tokens: Option<u32>,
}

/// The filter of the status of the list: `active` (the default), `all` or `archived`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StatusChoice {
    Active,
    All,
    Archived,
}

impl Filters {
    /// Reads the filters from the query string. A filter that is absent or empty is not set.
    /// An unknown kind or status gives `invalid_argument` for the key.
    pub(super) fn parse(query: &Keys) -> Result<Filters> {
        let kind = match text(query, "kind") {
            None => None,
            Some(name) => Some(parse_kind("kind", name)?),
        };
        let status = match text(query, "status") {
            None | Some("active") => StatusChoice::Active,
            Some("all") => StatusChoice::All,
            Some("archived") => StatusChoice::Archived,
            Some(value) => {
                return Err(Error::invalid(
                    "status",
                    format!("The status is active, all or archived, not `{value}`."),
                ));
            }
        };
        let sort = match text(query, "sort") {
            None => ListSort::UpdatedDesc,
            Some(name) => ListSort::parse("sort", name)?,
        };
        Ok(Filters {
            kind,
            project: text(query, "project").map(str::to_string),
            status,
            sort,
            min_tokens: whole(query, "min_tokens")?,
        })
    }

    /// The kinds of the list: one kind, or the eight kinds in the order of FR-2.
    pub(super) fn kinds(&self) -> Vec<Kind> {
        match self.kind {
            Some(kind) => vec![kind],
            None => Kind::ALL.to_vec(),
        }
    }

    /// `true` when the list has the deleted items: only `status=all` shows them.
    pub(super) fn shows_deleted(&self) -> bool {
        self.status == StatusChoice::All
    }

    /// The filter of the use case `list_items` for the kind `kind`.
    pub(super) fn status_filter(&self, use_cases: &UseCases, kind: Kind) -> StatusFilter {
        match self.status {
            StatusChoice::Active => StatusFilter::Active,
            StatusChoice::All => StatusFilter::All,
            StatusChoice::Archived => StatusFilter::Only({
                let current = use_cases.current();
                current
                    .schema
                    .statuses(kind)
                    .iter()
                    .filter(|status| current.schema.is_terminal(kind, status))
                    .cloned()
                    .collect()
            }),
        }
    }
}

/// The search of `GET /api/search`, as the query string gives it. [`search_query`] makes
/// the request of the use case.
#[derive(Debug, Clone)]
struct SearchQuery {
    query: String,
    kinds: Vec<Kind>,
    projects: Option<Vec<String>>,
    status: StatusFilter,
    tags: Option<Vec<String>>,
    mentions: Option<Vec<String>>,
    related_to: Option<RelatedTo>,
    updated_after: Option<String>,
    updated_before: Option<String>,
    limit: u32,
}

impl SearchQuery {
    /// Reads the search from the query string. The rules are in the doc comment of
    /// [`search_query`].
    fn parse(query: &Keys) -> Result<SearchQuery> {
        let related_to = match (integer(query, "related_to")?, text(query, "related_type")) {
            (None, None) => None,
            (Some(id), type_) => Some(RelatedTo {
                id: ItemId(id),
                type_: type_.map(|name| RelationType(name.to_string())),
            }),
            (None, Some(_)) => {
                return Err(Error::invalid(
                    "related_type",
                    "`related_type` comes with `related_to`.",
                ));
            }
        };
        let limit = match whole(query, "limit")? {
            None => DEFAULT_SEARCH_LIMIT,
            Some(limit) => limit,
        };
        Ok(SearchQuery {
            query: text(query, "query").unwrap_or_default().to_string(),
            kinds: match list(query, "kinds")? {
                None => Kind::ALL.to_vec(),
                Some(names) => names
                    .iter()
                    .map(|name| parse_kind("kinds", name))
                    .collect::<Result<Vec<Kind>>>()?,
            },
            projects: list(query, "projects")?,
            status: status_filter(query)?,
            tags: list(query, "tags")?,
            mentions: list(query, "mentions")?,
            related_to,
            updated_after: time(query, "updated_after")?,
            updated_before: time(query, "updated_before")?,
            limit,
        })
    }

    /// The request of the use case `search`.
    fn input(&self) -> SearchInput {
        SearchInput {
            query: self.query.clone(),
            kinds: self.kinds.clone(),
            projects: self.projects.clone(),
            status: self.status.clone(),
            tags: self.tags.clone(),
            mentions: self.mentions.clone(),
            related_to: self.related_to.clone(),
            updated_after: self.updated_after.clone(),
            updated_before: self.updated_before.clone(),
            limit: self.limit,
        }
    }
}

/// The filters of `GET /api/graph`, as the query string gives them. [`graph_query`] makes the
/// request of the use case.
#[derive(Debug, Clone, PartialEq, Eq)]
struct GraphQuery {
    kinds: Option<Vec<Kind>>,
    status: StatusFilter,
    project: Option<String>,
    types: Option<Vec<RelationType>>,
}

impl GraphQuery {
    /// Reads the filters from the query string. The rules are in the doc comment of
    /// [`graph_query`].
    fn parse(query: &Keys) -> Result<GraphQuery> {
        let status = match text(query, "status") {
            None | Some("all") => StatusFilter::All,
            Some("active") => StatusFilter::Active,
            Some(value) => StatusFilter::Only(
                split("status", value)?
                    .iter()
                    .map(|name| Status(name.clone()))
                    .collect(),
            ),
        };
        Ok(GraphQuery {
            kinds: match list(query, "kind")? {
                None => None,
                Some(names) => Some(
                    names
                        .iter()
                        .map(|name| parse_kind("kind", name))
                        .collect::<Result<Vec<Kind>>>()?,
                ),
            },
            status,
            project: text(query, "project").map(str::to_string),
            types: list(query, "type")?.map(|names| names.into_iter().map(RelationType).collect()),
        })
    }

    /// The request of the use case `graph_all`.
    fn request(&self) -> GraphAllRequest {
        GraphAllRequest {
            kinds: self.kinds.clone(),
            status: self.status.clone(),
            project: self.project.clone(),
            types: self.types.clone(),
        }
    }
}

/// The value of the key `name`, without the spaces at its ends. A key that is absent, or
/// whose value is empty, gives `None`.
pub(super) fn text<'a>(query: &'a Keys, name: &str) -> Option<&'a str> {
    query
        .get(name)
        .map(String::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// The value of the key `name` as a list of names separated by commas, without the spaces
/// at their ends. A key that is absent, or whose value is empty, gives `None`. An empty
/// name gives `invalid_argument` with `details.field = name`.
pub(super) fn list(query: &Keys, name: &str) -> Result<Option<Vec<String>>> {
    text(query, name)
        .map(|value| split(name, value))
        .transpose()
}

/// The parts of a list: the names separated by commas, without the spaces at their ends.
/// An empty name gives `invalid_argument` for the field `field`.
fn split(field: &str, value: &str) -> Result<Vec<String>> {
    let names: Vec<&str> = value.split(',').map(str::trim).collect();
    if names.iter().any(|name| name.is_empty()) {
        return Err(Error::invalid(field, "the list has an empty name"));
    }
    Ok(names.iter().map(|name| (*name).to_string()).collect())
}

/// The filter of the status of `GET /api/search`: `active` (the default), `all`, or a list
/// of statuses separated by commas for `StatusFilter::Only`. A status keeps the name of the
/// specification, for example `Initial` or `PR`. A status that is not a status of a kind is
/// an error of the use case.
pub(super) fn status_filter(query: &Keys) -> Result<StatusFilter> {
    match text(query, "status") {
        None | Some("active") => Ok(StatusFilter::Active),
        Some("all") => Ok(StatusFilter::All),
        Some(value) => Ok(StatusFilter::Only(
            split("status", value)?
                .iter()
                .map(|name| Status(name.clone()))
                .collect(),
        )),
    }
}

/// The value of the key `name` as an integer. A key that is absent, or whose value is
/// empty, gives `None`. Another value gives `invalid_argument` on `name`.
pub(super) fn integer(query: &Keys, name: &str) -> Result<Option<i64>> {
    text(query, name)
        .map(|value| {
            value
                .parse::<i64>()
                .map_err(|_| Error::invalid(name, format!("`{value}` is not an integer.")))
        })
        .transpose()
}

/// The value of the key `name` as a whole number. A key that is absent, or whose value is
/// empty, gives `None`. Another value gives `invalid_argument` on `name`.
pub(super) fn whole(query: &Keys, name: &str) -> Result<Option<u32>> {
    text(query, name)
        .map(|value| {
            value
                .parse::<u32>()
                .map_err(|_| Error::invalid(name, format!("`{value}` is not a whole number.")))
        })
        .transpose()
}

/// The value of the key `name` as a time: [`parse_time_field`] gives the RFC 3339 text in
/// UTC. A key that is absent gives `None`.
fn time(query: &Keys, name: &str) -> Result<Option<String>> {
    text(query, name)
        .map(|value| parse_time_field(name, value))
        .transpose()
}

/// The kind of the name `name`. Another name gives `invalid_argument` for the field `field`.
fn parse_kind(field: &str, name: &str) -> Result<Kind> {
    Kind::parse(name).ok_or_else(|| {
        let known: Vec<&str> = Kind::ALL.iter().map(|kind| kind.as_str()).collect();
        Error::invalid(
            field,
            format!("`{name}` is not a kind: {}.", known.join(", ")),
        )
    })
}

/// Reads the search from the query string of `GET /api/search`. The keys are `query`,
/// `kinds`, `projects`, `status`, `tags`, `mentions`, `related_to`, `related_type`,
/// `updated_after`, `updated_before` and `limit`.
///
/// The rules:
///
/// - `kinds` absent gives [`Kind::ALL`]. A name that is not a kind gives `invalid_argument`
///   with the field `kinds`.
/// - `limit` is 50 by default. The use case clamps it to 100.
/// - `related_to` is the id of an item, as an integer. `related_type` is optional and comes
///   with `related_to`.
/// - `updated_after` and `updated_before` are a time (RFC 3339 or a date).
///
/// The use case validates the request: an empty `query` gives its error.
pub(super) fn search_query(query: &Keys) -> Result<SearchInput> {
    Ok(SearchQuery::parse(query)?.input())
}

/// Reads the graph from the query string of `GET /api/graph`, for the page `/graph` of the
/// frontend. The keys are `kind`, `status`, `project` and `type`.
///
/// The rules:
///
/// - `kind` is a list of kinds separated by commas. Absent gives the eight kinds. A name that
///   is not a kind gives `invalid_argument` with the field `kind`.
/// - `status` absent or `all` gives each status. `active` gives the items with a status that
///   is not terminal. A list of statuses keeps the items that have one of them. This route is
///   the only one whose default is each status: the page shows the whole base.
/// - `project` is one name of a project.
/// - `type` is a list of relation types separated by commas. Absent gives each type. A type
///   that the schema does not have gives `invalid_argument` from the use case, with the field
///   `type`.
///
/// The use case validates the request.
pub(super) fn graph_query(query: &Keys) -> Result<GraphAllRequest> {
    Ok(GraphQuery::parse(query)?.request())
}

/// Reads the ids from the query string of `GET /api/items/rows`. The key `ids` is the digits
/// of the ids of the items, separated by commas. An id that is not the digits of a positive
/// integer, and an empty name, give `invalid_argument` on `ids`. A key that is absent gives
/// an empty list. The use case validates the count.
pub(super) fn item_ids_query(query: &Keys) -> Result<ItemRowsRequest> {
    let names = list(query, "ids")?.unwrap_or_default();
    let ids = names
        .iter()
        .map(|name| item_id(name))
        .collect::<Result<Vec<_>>>()?;
    Ok(ItemRowsRequest { ids })
}

/// The id of an item in the key `ids` of `GET /api/items/rows`: the digits of a positive
/// integer. Another value gives `invalid_argument` on `ids`.
fn item_id(value: &str) -> Result<ItemId> {
    value
        .parse::<u64>()
        .ok()
        .filter(|id| *id > 0)
        .and_then(|id| i64::try_from(id).ok())
        .map(ItemId)
        .ok_or_else(|| Error::invalid("ids", format!("`{value}` is not the id of an item.")))
}

/// Reads the history from the query string of `GET /api/history`. The keys are `item` (the
/// id of an item, as an integer), `identity` (a name), `since` (a time: RFC 3339 or a date)
/// and `limit`. The use case validates the request.
pub(super) fn history_query(query: &Keys) -> Result<HistoryRequest> {
    Ok(HistoryRequest {
        item: integer(query, "item")?.map(ItemId),
        identity: text(query, "identity").map(str::to_string),
        since: time(query, "since")?,
        limit: whole(query, "limit")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use nazarick_core::error::ErrorCode;
    use std::fmt;

    /// A query string from the pairs `(key, value)` of its keys.
    fn query(pairs: &[(&str, &str)]) -> Keys {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    /// The field of the `invalid_argument` error of `result`.
    fn field<T: fmt::Debug>(result: Result<T>) -> String {
        let error = result.expect_err("the value is refused");
        assert_eq!(error.code, ErrorCode::InvalidArgument, "{error:?}");
        error.details["field"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    #[test]
    fn text_reads_a_key_without_the_spaces_at_its_ends() {
        let query = query(&[("a", "  x "), ("b", ""), ("c", "   ")]);
        assert_eq!(text(&query, "a"), Some("x"));
        assert_eq!(text(&query, "b"), None);
        assert_eq!(text(&query, "c"), None);
        assert_eq!(text(&query, "d"), None);
    }

    #[test]
    fn list_reads_the_names_separated_by_commas() {
        let query = query(&[("tags", "a, b ,c"), ("empty", "")]);
        assert_eq!(
            list(&query, "tags").unwrap(),
            Some(vec!["a".to_string(), "b".into(), "c".into()])
        );
        assert_eq!(list(&query, "empty").unwrap(), None);
        assert_eq!(list(&query, "absent").unwrap(), None);
    }

    #[test]
    fn list_refuses_an_empty_name_with_the_field() {
        let query = query(&[("tags", "a,,b"), ("projects", "a,")]);
        assert_eq!(field(list(&query, "tags")), "tags");
        assert_eq!(field(list(&query, "projects")), "projects");
    }

    #[test]
    fn item_ids_keep_the_order_of_the_request() {
        let ids = |pairs: &[(&str, &str)]| {
            item_ids_query(&query(pairs))
                .unwrap()
                .ids
                .into_iter()
                .map(|id| id.0)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&[("ids", "3, 1 ,2")]), [3, 1, 2]);
        assert_eq!(ids(&[]), Vec::<i64>::new());
        assert_eq!(ids(&[("ids", "")]), Vec::<i64>::new());
        assert_eq!(field(item_ids_query(&query(&[("ids", "abc")]))), "ids");
        assert_eq!(field(item_ids_query(&query(&[("ids", "0")]))), "ids");
        assert_eq!(field(item_ids_query(&query(&[("ids", "-3")]))), "ids");
        assert_eq!(field(item_ids_query(&query(&[("ids", "1,,2")]))), "ids");
    }

    #[test]
    fn integer_reads_an_integer_and_refuses_another_value() {
        let query = query(&[("n", " 42"), ("bad", "abc"), ("zero", "0"), ("neg", "-3")]);
        assert_eq!(integer(&query, "n").unwrap(), Some(42));
        assert_eq!(integer(&query, "zero").unwrap(), Some(0));
        assert_eq!(integer(&query, "neg").unwrap(), Some(-3));
        assert_eq!(integer(&query, "absent").unwrap(), None);
        assert_eq!(field(integer(&query, "bad")), "bad");
    }

    #[test]
    fn whole_reads_a_whole_number_and_refuses_another_value() {
        let query = query(&[("n", "7"), ("bad", "abc"), ("neg", "-1"), ("big", "3.5")]);
        assert_eq!(whole(&query, "n").unwrap(), Some(7));
        assert_eq!(whole(&query, "absent").unwrap(), None);
        for key in ["bad", "neg", "big"] {
            assert_eq!(field(whole(&query, key)), key);
        }
    }

    #[test]
    fn the_filters_read_the_sort_and_the_minimum_of_tokens() {
        // The last change is the default order; an absent minimum keeps each item.
        let filters = Filters::parse(&query(&[])).unwrap();
        assert_eq!(filters.sort, ListSort::UpdatedDesc);
        assert_eq!(filters.min_tokens, None);
        // An empty key is an absent key.
        let filters = Filters::parse(&query(&[("sort", ""), ("min_tokens", "1200")])).unwrap();
        assert_eq!(filters.sort, ListSort::UpdatedDesc);
        assert_eq!(filters.min_tokens, Some(1200));

        for (name, sort) in [
            ("updated_desc", ListSort::UpdatedDesc),
            ("tokens_desc", ListSort::TokensDesc),
            ("tokens_asc", ListSort::TokensAsc),
        ] {
            let filters = Filters::parse(&query(&[("sort", name)])).unwrap();
            assert_eq!(filters.sort, sort);
        }
        assert_eq!(
            field(Filters::parse(&query(&[("sort", "title_asc")]))),
            "sort"
        );
        assert_eq!(
            field(Filters::parse(&query(&[("min_tokens", "many")]))),
            "min_tokens"
        );
    }

    #[test]
    fn the_compare_of_the_tokens_breaks_a_tie_by_the_last_change_then_the_id() {
        let row = |id: i64, token_count: i64, updated_at: &str| ItemRow {
            id: nazarick_core::model::ItemId(id),
            kind: nazarick_core::model::Kind::Task,
            slug: "s".to_string(),
            title: "T".to_string(),
            project: None,
            status: nazarick_core::model::Status("Initial".to_string()),
            priority: None,
            updated_at: updated_at.to_string(),
            token_count,
            deleted: false,
        };
        let a = row(1, 10, "2026-12-01T10:00:00.000Z");
        let b = row(2, 10, "2026-12-02T10:00:00.000Z");
        let c = row(3, 30, "2026-11-01T10:00:00.000Z");
        // In the descending order the largest count is first; in the ascending order the
        // smallest is first. Two equal counts are in the order of the last change.
        assert_eq!(ListSort::TokensDesc.compare(&c, &a), Ordering::Less);
        assert_eq!(ListSort::TokensDesc.compare(&a, &b), Ordering::Greater);
        assert_eq!(ListSort::TokensAsc.compare(&a, &c), Ordering::Less);
        assert_eq!(ListSort::TokensAsc.compare(&a, &b), Ordering::Greater);
        assert_eq!(ListSort::UpdatedDesc.compare(&a, &c), Ordering::Less);
    }

    #[test]
    fn the_status_of_a_search_is_active_by_default() {
        assert_eq!(status_filter(&query(&[])).unwrap(), StatusFilter::Active);
        assert_eq!(
            status_filter(&query(&[("status", "active")])).unwrap(),
            StatusFilter::Active
        );
        assert_eq!(
            status_filter(&query(&[("status", "all")])).unwrap(),
            StatusFilter::All
        );
        assert_eq!(
            status_filter(&query(&[("status", "Initial, PR")])).unwrap(),
            StatusFilter::Only(vec![Status("Initial".into()), Status("PR".into())])
        );
        assert_eq!(
            field(status_filter(&query(&[("status", "Initial,")]))),
            "status"
        );
    }

    #[test]
    fn a_search_without_kinds_has_the_eight_kinds_and_the_default_limit() {
        let input = search_query(&query(&[("query", "workforce")])).unwrap();
        assert_eq!(input.kinds, Kind::ALL.to_vec());
        assert_eq!(input.query, "workforce");
        assert_eq!(input.limit, DEFAULT_SEARCH_LIMIT);
        assert_eq!(input.status, StatusFilter::Active);
        assert_eq!(input.projects, None);
        assert_eq!(input.related_to, None);
    }

    #[test]
    fn a_search_reads_each_key() {
        let input = search_query(&query(&[
            ("query", " text "),
            ("kinds", "task,plan"),
            ("projects", "nazarick"),
            ("status", "Initial"),
            ("tags", "a,b"),
            ("mentions", "@x"),
            ("related_to", "7"),
            ("related_type", "has-plan"),
            ("updated_after", "2026-11-26"),
            ("updated_before", "2026-11-27T10:00:00Z"),
            ("limit", "20"),
        ]))
        .unwrap();
        assert_eq!(input.query, "text");
        assert_eq!(input.kinds, vec![Kind::Task, Kind::Plan]);
        assert_eq!(input.projects, Some(vec!["nazarick".to_string()]));
        assert_eq!(
            input.status,
            StatusFilter::Only(vec![Status("Initial".into())])
        );
        assert_eq!(input.tags, Some(vec!["a".into(), "b".into()]));
        assert_eq!(input.mentions, Some(vec!["@x".into()]));
        assert_eq!(input.related_to.as_ref().map(|r| r.id), Some(ItemId(7)));
        assert_eq!(
            input.related_to.as_ref().and_then(|r| r.type_.clone()),
            Some(RelationType("has-plan".into()))
        );
        assert_eq!(
            input.updated_after.as_deref(),
            Some("2026-11-26T00:00:00.000Z")
        );
        assert_eq!(
            input.updated_before.as_deref(),
            Some("2026-11-27T10:00:00.000Z")
        );
        assert_eq!(input.limit, 20);
    }

    #[test]
    fn related_to_without_a_type_accepts_each_type_of_relation() {
        let input = search_query(&query(&[("related_to", "7")])).unwrap();
        assert_eq!(
            input.related_to,
            Some(RelatedTo {
                id: ItemId(7),
                type_: None
            })
        );
    }

    #[test]
    fn a_search_refuses_a_bad_value_with_the_field() {
        let cases: [(&str, Keys); 7] = [
            ("kinds", query(&[("kinds", "task,nope")])),
            ("kinds", query(&[("kinds", "task,")])),
            ("limit", query(&[("limit", "abc")])),
            ("limit", query(&[("limit", "-1")])),
            ("related_to", query(&[("related_to", "abc")])),
            ("related_type", query(&[("related_type", "has-plan")])),
            ("updated_after", query(&[("updated_after", "yesterday")])),
        ];
        for (expected, query) in cases {
            assert_eq!(field(search_query(&query)), expected, "{query:?}");
        }
    }

    #[test]
    fn a_history_reads_each_key() {
        let request = history_query(&query(&[
            ("item", "7"),
            ("identity", "ada"),
            ("since", "2026-11-26"),
            ("limit", "5"),
        ]))
        .unwrap();
        assert_eq!(
            request,
            HistoryRequest {
                item: Some(ItemId(7)),
                identity: Some("ada".to_string()),
                since: Some("2026-11-26T00:00:00.000Z".to_string()),
                limit: Some(5),
            }
        );
        assert_eq!(
            history_query(&query(&[])).unwrap(),
            HistoryRequest {
                item: None,
                identity: None,
                since: None,
                limit: None,
            }
        );
    }

    #[test]
    fn a_history_refuses_a_bad_value_with_the_field() {
        let cases: [(&str, Keys); 4] = [
            ("item", query(&[("item", "abc")])),
            ("item", query(&[("item", "memory-index")])),
            ("since", query(&[("since", "nope")])),
            ("limit", query(&[("limit", "x")])),
        ];
        for (expected, query) in cases {
            assert_eq!(field(history_query(&query)), expected, "{query:?}");
        }
    }

    #[test]
    fn a_graph_reads_each_key() {
        let request = graph_query(&query(&[
            ("kind", "task, plan"),
            ("status", "Initial, Draft"),
            ("project", " nazarick "),
            ("type", "see-also, has-plan"),
        ]))
        .unwrap();
        assert_eq!(request.kinds, Some(vec![Kind::Task, Kind::Plan]));
        assert_eq!(
            request.status,
            StatusFilter::Only(vec![Status("Initial".into()), Status("Draft".into())])
        );
        assert_eq!(request.project, Some("nazarick".to_string()));
        assert_eq!(
            request.types,
            Some(vec![
                RelationType("see-also".into()),
                RelationType("has-plan".into())
            ])
        );

        // No key gives each kind, each status, each project and each type. `status=all` and
        // `status=active` are the two simple forms.
        let request = graph_query(&query(&[])).unwrap();
        assert_eq!(request.kinds, None);
        assert_eq!(request.status, StatusFilter::All);
        assert_eq!(request.project, None);
        assert_eq!(request.types, None);
        assert_eq!(
            graph_query(&query(&[("status", "all")])).unwrap().status,
            StatusFilter::All
        );
        assert_eq!(
            graph_query(&query(&[("status", "active")])).unwrap().status,
            StatusFilter::Active
        );
        // The keys that are empty or absent are not set.
        let request =
            graph_query(&query(&[("kind", ""), ("type", "  "), ("project", "")])).unwrap();
        assert_eq!(request.kinds, None);
        assert_eq!(request.types, None);
        assert_eq!(request.project, None);
    }

    #[test]
    fn a_graph_refuses_a_bad_value_with_the_field() {
        let cases: [(&str, Keys); 3] = [
            ("kind", query(&[("kind", "task,nope")])),
            ("kind", query(&[("kind", "task,")])),
            ("status", query(&[("status", "Initial,")])),
        ];
        for (expected, query) in cases {
            assert_eq!(field(graph_query(&query)), expected, "{query:?}");
        }
    }

    #[test]
    fn the_filters_of_the_list_read_the_three_keys() {
        let filters = Filters::parse(&query(&[("kind", "memory"), ("project", " p ")])).unwrap();
        assert_eq!(filters.kind, Some(Kind::Memory));
        assert_eq!(filters.project, Some("p".to_string()));
        assert_eq!(filters.status, StatusChoice::Active);
        assert_eq!(filters.kinds(), vec![Kind::Memory]);

        let filters = Filters::parse(&query(&[("status", "all")])).unwrap();
        assert_eq!(filters.status, StatusChoice::All);
        assert_eq!(filters.kinds(), Kind::ALL.to_vec());
        assert_eq!(
            Filters::parse(&query(&[("status", "archived")]))
                .unwrap()
                .status,
            StatusChoice::Archived
        );
    }

    #[test]
    fn the_filters_of_the_list_refuse_an_unknown_kind_and_status() {
        assert_eq!(field(Filters::parse(&query(&[("kind", "nope")]))), "kind");
        assert_eq!(
            field(Filters::parse(&query(&[("status", "nope")]))),
            "status"
        );
    }
}
