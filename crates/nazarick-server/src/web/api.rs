//! The JSON routes of the web port: `GET /api/...` (FR-61). The ten routes are `describe`,
//! `items`, `items/rows`, `items/{id}`, `items/{id}/children`,
//! `items/{id}/versions/{version}`, `search`, `history`, `tree/roots` and `graph`.
//!
//! The routes are read-only, and the caller is the human identity: a request needs no
//! token. Each handler reads the query string (see [`super::query`]), calls one use case in
//! [`super::blocking`], and gives the JSON of the answer. An error of a use case comes
//! through unchanged: the JSON is `{error: {code, message, details}}` with the HTTP status
//! of its code.
//!
//! Each route accepts `GET` only. A request with another method, or a path under `/api/`
//! that is unknown, gives `404` with the JSON error shape. The frontend never gets the file
//! `index.html` for a path under `/api/`.

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::handler::Handler;
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodRouter, get};
use nazarick_app::caller::Caller;
use nazarick_app::dto::{
    ChildrenRequest, GetItemRequest, GetItemResponse, ItemAtVersionRequest, ItemFormat, ItemFull,
    ItemRow, ListItemsRequest, ListItemsResponse,
};
use nazarick_app::use_cases::UseCases;
use nazarick_core::error::{Error, Result};
use serde::Serialize;

use super::query::{self, Filters, Keys};
use super::{WebState, blocking};

/// The maximum number of items of one kind in `GET /api/items`.
const LIST_LIMIT: u32 = 1000;

/// Makes the router of the JSON routes, to nest under `/api` in [`super::web_router`].
/// The caller gives the state of the handlers.
pub fn api_router(state: WebState) -> Router {
    Router::new()
        .route("/describe", get_only(describe))
        .route("/items", get_only(items))
        .route("/items/rows", get_only(items_by_ids))
        .route("/items/{id}", get_only(item))
        .route("/items/{id}/children", get_only(item_children))
        .route("/items/{id}/versions/{version}", get_only(item_version))
        .route("/search", get_only(search))
        .route("/history", get_only(history))
        .route("/tree/roots", get_only(tree_roots))
        .route("/graph", get_only(graph))
        .fallback(crate::unknown_path)
        .with_state(state)
}

/// A route that accepts `GET` only. A request with another method gives the response of an
/// unknown path.
fn get_only<H, T>(handler: H) -> MethodRouter<WebState>
where
    H: Handler<T, WebState>,
    T: 'static,
{
    get(handler).fallback(crate::unknown_path)
}

/// `GET /api/describe`: what this Nazarick knows.
async fn describe(State(state): State<WebState>) -> Response {
    json(blocking(move || state.use_cases.describe()).await)
}

/// `GET /api/items?kind=&project=&status=&sort=&min_tokens=`: the rows of the items. The
/// order is the key `sort`: the last change first by default, or the count of the tokens of
/// the pages. `min_tokens` keeps the items with a count at or above that number. The deleted
/// items are in the answer only for `status=all`.
async fn items(State(state): State<WebState>, Query(query): Query<Keys>) -> Response {
    let result = match Filters::parse(&query) {
        Ok(filters) => blocking(move || item_rows(&state.use_cases, &filters)).await,
        Err(error) => Err(error),
    };
    json(result.map(|items| ListItemsResponse { items }))
}

/// `GET /api/items/rows?ids=`: the rows of a list of items, for the page `/comments` of the
/// frontend. The key `ids` is the digits of the ids, separated by commas. The path is static:
/// `rows` is never the id of an item. The use case `item_rows` is not a method of the API:
/// only this handler calls it.
async fn items_by_ids(State(state): State<WebState>, Query(query): Query<Keys>) -> Response {
    let result = match query::item_ids_query(&query) {
        Ok(request) => blocking(move || state.use_cases.item_rows(&Caller::HUMAN, request)).await,
        Err(error) => Err(error),
    };
    json(result)
}

/// `GET /api/items/{id}?history=1`: the item with its blocks. The flag `history=1` adds the
/// history of the item, the newest entry first. Without the flag, `history` is `null`.
async fn item(
    State(state): State<WebState>,
    Path(id): Path<String>,
    Query(query): Query<Keys>,
) -> Response {
    let result = match history_flag(&query) {
        Ok(history) => {
            blocking(move || {
                let request = GetItemRequest {
                    item: id,
                    format: ItemFormat::Blocks,
                    history,
                    project: None,
                };
                full(state.use_cases.get_item(&Caller::HUMAN, request))
            })
            .await
        }
        Err(error) => Err(error),
    };
    json(result)
}

/// `GET /api/items/{id}/children`: the item and its children, for the tree of the sidebar
/// of the frontend. The use case `children` is not a method of the API: only this handler
/// calls it. An unknown item gives `not_found` from the use case.
async fn item_children(State(state): State<WebState>, Path(id): Path<String>) -> Response {
    let result = blocking(move || {
        state
            .use_cases
            .children(&Caller::HUMAN, ChildrenRequest { item: id })
    })
    .await;
    json(result)
}

/// `GET /api/items/{id}/versions/{version}`: the item as it was at its version `version`.
/// A version that is not an integer gives `invalid_argument` on `version`. An unknown
/// version gives `not_found` from the use case.
async fn item_version(
    State(state): State<WebState>,
    Path((id, version)): Path<(String, String)>,
) -> Response {
    let result = match version.trim().parse::<i64>() {
        Ok(version) => {
            blocking(move || {
                let request = ItemAtVersionRequest {
                    item: id,
                    version,
                    project: None,
                };
                state.use_cases.item_at_version(request)
            })
            .await
        }
        Err(_) => Err(Error::invalid(
            "version",
            format!("`{version}` is not an integer."),
        )),
    };
    json(result)
}

/// `GET /api/search?...`: the lexical search, with the keys of [`query::search_query`].
async fn search(State(state): State<WebState>, Query(query): Query<Keys>) -> Response {
    let result = match query::search_query(&query) {
        Ok(input) => blocking(move || state.use_cases.search(&Caller::HUMAN, input)).await,
        Err(error) => Err(error),
    };
    json(result)
}

/// `GET /api/history?...`: the history of the base, the newest entry first, with the keys
/// of [`query::history_query`].
async fn history(State(state): State<WebState>, Query(query): Query<Keys>) -> Response {
    let result = match query::history_query(&query) {
        Ok(request) => blocking(move || state.use_cases.history(request)).await,
        Err(error) => Err(error),
    };
    json(result)
}

/// `GET /api/tree/roots`: the roots of the tree of the sidebar of the frontend, from the key
/// `root_items` of each project of the config, and the values that name no item. The use case
/// `tree_roots` is not a method of the API: only this handler calls it.
async fn tree_roots(State(state): State<WebState>) -> Response {
    json(blocking(move || state.use_cases.tree_roots(&Caller::HUMAN)).await)
}

/// `GET /api/graph?kind=&status=&project=&type=`: the nodes and the arrows for the page `/graph`
/// of the frontend, with the keys of [`query::graph_query`]. The use case `graph_all` is not
/// a method of the API: only this handler calls it.
async fn graph(State(state): State<WebState>, Query(query): Query<Keys>) -> Response {
    let result = match query::graph_query(&query) {
        Ok(request) => blocking(move || state.use_cases.graph_all(&Caller::HUMAN, request)).await,
        Err(error) => Err(error),
    };
    json(result)
}

/// The rows of `GET /api/items`: the use case `list_items` for each kind of the filters,
/// with the order and the minimum of tokens of the query string. The rows of all the kinds
/// are sorted together in that order. Items with the same key keep the order of their ids.
fn item_rows(use_cases: &UseCases, filters: &Filters) -> Result<Vec<ItemRow>> {
    let mut rows: Vec<ItemRow> = Vec::new();
    for kind in filters.kinds() {
        let request = ListItemsRequest {
            kind,
            project: filters.project.clone(),
            status: filters.status_filter(use_cases, kind),
            tags: None,
            related_to: None,
            min_tokens: filters.min_tokens,
            limit: Some(LIST_LIMIT),
            sort: filters.sort.request(),
        };
        rows.extend(
            use_cases
                .list_items(&Caller::HUMAN, request)?
                .items
                .into_iter()
                // Only `status=all` shows the deleted items.
                .filter(|row| filters.shows_deleted() || !row.deleted),
        );
    }
    rows.sort_by(|a, b| filters.sort.compare(a, b));
    Ok(rows)
}

/// The flag `history` of `GET /api/items/{id}`: `true` for `history=1`, and `false` when
/// the key is absent or empty. Another value gives `invalid_argument` on `history`.
fn history_flag(query: &Keys) -> Result<bool> {
    match query::text(query, "history") {
        None => Ok(false),
        Some("1") => Ok(true),
        Some(value) => Err(Error::invalid(
            "history",
            format!("The flag `history` is `1` or absent, not `{value}`."),
        )),
    }
}

/// The item of the answer of `get_item` in the format `blocks`.
fn full(result: Result<GetItemResponse>) -> Result<ItemFull> {
    match result? {
        GetItemResponse::Full(full) => Ok(full),
        GetItemResponse::Markdown { .. } => Err(Error::internal(
            "The use case `get_item` gave the format `markdown`",
        )),
    }
}

/// The response of a handler: `200` with the JSON of the value, or the response of the
/// error.
fn json<T: Serialize>(result: Result<T>) -> Response {
    match result {
        Ok(value) => axum::Json(value).into_response(),
        Err(error) => crate::error::error_response(&error).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use nazarick_app::clock::SystemClock;
    use nazarick_app::use_cases::UseCases;
    use nazarick_core::config::Config;
    use nazarick_core::error::ErrorCode;
    use std::collections::HashMap;
    use std::sync::Arc;
    use tower::ServiceExt;

    /// A state with use cases on a database in a temporary directory. The directory lives
    /// as long as the state.
    fn state() -> (WebState, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let use_cases = UseCases::open(
            &dir.path().join("nazarick.db"),
            "tester",
            None,
            Config::default(),
            Arc::new(SystemClock),
        )
        .unwrap();
        (
            WebState {
                use_cases: Arc::new(use_cases),
            },
            dir,
        )
    }

    /// The keys of a query string, with the one pair `(key, value)`.
    fn keys(key: &str, value: &str) -> Keys {
        HashMap::from([(key.to_string(), value.to_string())])
    }

    #[tokio::test]
    async fn an_unknown_path_under_the_router_gives_404_with_the_json_error_shape() {
        let (state, _dir) = state();
        let response = api_router(state)
            .oneshot(Request::get("/nope").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status().as_u16(), 404);
        let content_type = response
            .headers()
            .get(axum::http::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        assert!(
            content_type.starts_with("application/json"),
            "{content_type}"
        );
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["error"]["code"], "not_found");
    }

    #[tokio::test]
    async fn a_route_accepts_get_only() {
        let (state, _dir) = state();
        let response = api_router(state)
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/search")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status().as_u16(), 404);
    }

    #[test]
    fn the_flag_history_is_1_or_absent() {
        let empty = Keys::new();
        assert!(!history_flag(&empty).unwrap());
        assert!(!history_flag(&keys("history", "")).unwrap());
        assert!(history_flag(&keys("history", " 1 ")).unwrap());
        let error = history_flag(&keys("history", "true")).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert_eq!(error.details["field"], "history");
    }
}
