//! The integration tests of `graph` (FR-35, the row "Reads" of the plan of phase 3).

mod common;

#[path = "common/item_writes.rs"]
mod writes;

use common::{App, config, open, two_projects};
use nazarick_app::caller::Caller;
use nazarick_app::dto::{
    CreateItemRequest, Edge, GraphRequest, GraphResponse, ItemFull, RelationInput,
};
use nazarick_core::error::ErrorCode;
use nazarick_core::model::{ItemId, Kind, RelationType};
use nazarick_store::repo::identities::HUMAN_ID;
use nazarick_store::repo::relations;
use writes::create_item;

/// The type of the relations of the chain: `a` is blocked by `b`.
const BLOCKED_BY: &str = "blocked-by";

/// Creates an item for the human identity from the request `request`.
fn create(app: &App, request: CreateItemRequest) -> ItemFull {
    app.use_cases.create_item(&Caller::HUMAN, request).unwrap()
}

/// A request of a new item of the kind `kind` with the slug `slug`.
fn new(kind: Kind, slug: &str) -> CreateItemRequest {
    CreateItemRequest {
        kind,
        title: slug.to_string(),
        project: None,
        status: None,
        slug: Some(slug.to_string()),
        tags: None,
        fields: None,
        markdown: None,
        relations: None,
        gate: None,
    }
}

/// A request of a new task with the slug `slug`.
fn task(slug: &str) -> CreateItemRequest {
    new(Kind::Task, slug)
}

/// The request with one relation of the type `type_` to the item `to`.
fn related(mut request: CreateItemRequest, type_: &str, to: ItemId) -> CreateItemRequest {
    request.relations = Some(vec![RelationInput {
        type_: RelationType(type_.to_string()),
        to: to.to_string(),
    }]);
    request
}

/// A chain `a` blocked by `b`, `b` blocked by `c`, `c` blocked by `d`.
fn chain(app: &App) -> [ItemFull; 4] {
    let d = create(app, task("d"));
    let c = create(app, related(task("c"), BLOCKED_BY, d.id));
    let b = create(app, related(task("b"), BLOCKED_BY, c.id));
    let a = create(app, related(task("a"), BLOCKED_BY, b.id));
    [a, b, c, d]
}

/// The graph of the item `item` with the depth `depth`.
fn graph(app: &App, item: &str, depth: Option<u8>) -> GraphResponse {
    app.use_cases
        .graph(
            &Caller::HUMAN,
            GraphRequest {
                item: item.to_string(),
                depth,
                project: None,
            },
        )
        .unwrap()
}

/// The ids of the items of the response, in the order of the response.
fn ids(response: &GraphResponse) -> Vec<ItemId> {
    response.items.iter().map(|row| row.id).collect()
}

/// The edge of a relation of the type [`BLOCKED_BY`] from `from` to `to`.
fn edge(from: ItemId, to: ItemId) -> Edge {
    Edge {
        from,
        type_: RelationType(BLOCKED_BY.to_string()),
        to,
        dangling: false,
    }
}

#[test]
fn depth_1_gives_the_start_item_and_the_item_at_one_step() {
    let app = open(config());
    let [a, b, c, _] = chain(&app);

    let response = graph(&app, &a.id.to_string(), Some(1));

    assert_eq!(ids(&response), [a.id, b.id]);
    assert_eq!(response.edges, [edge(a.id, b.id)]);
    assert!(!ids(&response).contains(&c.id));
}

#[test]
fn depth_2_gives_the_items_at_two_steps_and_the_two_edges() {
    let app = open(config());
    let [a, b, c, d] = chain(&app);

    let response = graph(&app, "a", Some(2));

    assert_eq!(ids(&response), [a.id, b.id, c.id]);
    assert_eq!(response.edges, [edge(a.id, b.id), edge(b.id, c.id)]);
    assert!(!ids(&response).contains(&d.id));
}

#[test]
fn the_default_depth_is_1() {
    let app = open(config());
    let [a, b, c, _] = chain(&app);

    let response = graph(&app, "a", None);

    assert_eq!(response, graph(&app, "a", Some(1)));
    assert_eq!(ids(&response), [a.id, b.id]);
    assert!(!ids(&response).contains(&c.id));
}

#[test]
fn a_depth_above_3_is_3() {
    let app = open(config());
    let [a, b, c, d] = chain(&app);

    let response = graph(&app, "a", Some(9));

    assert_eq!(response, graph(&app, "a", Some(3)));
    assert_eq!(ids(&response), [a.id, b.id, c.id, d.id]);
    assert_eq!(
        response.edges,
        [edge(a.id, b.id), edge(b.id, c.id), edge(c.id, d.id)]
    );
    // A depth of 0 gives the start item alone.
    let response = graph(&app, "a", Some(0));
    assert_eq!(ids(&response), [a.id]);
    assert!(response.edges.is_empty());
}

#[test]
fn an_incoming_relation_is_an_edge_and_its_item_is_in_the_items() {
    let app = open(config());
    let [a, b, c, _] = chain(&app);
    let x = create(&app, related(new(Kind::Memory, "x"), "see-also", a.id));

    // `a` points to `b`; `x` points to `a`.
    let response = graph(&app, "a", Some(1));
    assert_eq!(ids(&response), [a.id, b.id, x.id]);
    let see_also = Edge {
        from: x.id,
        type_: RelationType("see-also".to_string()),
        to: a.id,
        dangling: false,
    };
    assert_eq!(response.edges, [edge(a.id, b.id), see_also]);

    // From `b`: `b` points to `c`, and `a` points to `b`.
    let response = graph(&app, "b", Some(1));
    assert_eq!(ids(&response), [b.id, c.id, a.id]);
    assert_eq!(response.edges, [edge(b.id, c.id), edge(a.id, b.id)]);
}

#[test]
fn a_dangling_relation_is_an_edge_without_its_target() {
    let app = open(config());
    let a = create(&app, task("a"));
    let missing = ItemId(424242);
    app.use_cases
        .store
        .write(HUMAN_ID, |tx, _| {
            relations::add_dangling(tx, a.id, &RelationType("see-also".to_string()), missing)
        })
        .unwrap();

    let response = graph(&app, "a", None);

    assert_eq!(ids(&response), [a.id]);
    assert_eq!(
        response.edges,
        [Edge {
            from: a.id,
            type_: RelationType("see-also".to_string()),
            to: missing,
            dangling: true,
        }]
    );
}

#[test]
fn an_unknown_item_is_not_found_and_a_slug_of_two_projects_is_invalid() {
    let app = open(two_projects());
    let a = create(
        &app,
        CreateItemRequest {
            project: Some("nazarick".to_string()),
            ..task("a")
        },
    );

    let error = app
        .use_cases
        .graph(
            &Caller::HUMAN,
            GraphRequest {
                item: "424242".to_string(),
                depth: None,
                project: None,
            },
        )
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = app
        .use_cases
        .graph(
            &Caller::HUMAN,
            GraphRequest {
                item: "nowhere".to_string(),
                depth: None,
                project: None,
            },
        )
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);

    // The same slug in another project: the slug alone is ambiguous, and the candidates are
    // in the details.
    let other = create(
        &app,
        CreateItemRequest {
            project: Some("sample_app".to_string()),
            ..new(Kind::Memory, "a")
        },
    );
    let error = app
        .use_cases
        .graph(
            &Caller::HUMAN,
            GraphRequest {
                item: "a".to_string(),
                depth: None,
                project: None,
            },
        )
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(
        error.details["candidates"],
        serde_json::json!([
            { "id": a.id, "project": "nazarick" },
            { "id": other.id, "project": "sample_app" },
        ])
    );

    // The id of the item gives its graph, and the argument `project` selects the project.
    let response = graph(&app, &a.id.to_string(), None);
    assert_eq!(ids(&response), [a.id]);
    for (project, expected) in [("nazarick", &a), ("sample_app", &other)] {
        let response = app
            .use_cases
            .graph(
                &Caller::HUMAN,
                GraphRequest {
                    item: "a".to_string(),
                    depth: None,
                    project: Some(project.to_string()),
                },
            )
            .unwrap();
        assert_eq!(ids(&response), [expected.id], "{project}");
    }
    let error = app
        .use_cases
        .graph(
            &Caller::HUMAN,
            GraphRequest {
                item: "a".to_string(),
                depth: None,
                project: Some("journal".to_string()),
            },
        )
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
}

// `create_item` is the helper of the other tests of the reads; the items of these tests
// have relations, thus they use `create`.
#[test]
fn an_item_of_the_helper_create_item_has_its_graph_too() {
    let app = open(config());
    let page = create_item(&app, Kind::Memory, "notes", None, "One.");

    let response = graph(&app, "notes", None);

    assert_eq!(ids(&response), [page.id]);
    assert!(response.edges.is_empty());
}
