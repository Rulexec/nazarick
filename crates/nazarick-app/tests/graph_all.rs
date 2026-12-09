//! The use case `graph_all`, for the page of the graph of the web page: the nodes, the arrows,
//! the four filters, the item that the caller does not see, and the error of the request.

mod common;

use std::collections::BTreeMap;

use common::{App, config, open};
use nazarick_app::caller::Caller;
use nazarick_app::dto::{
    CreateItemRequest, DeleteItemRequest, GraphAllRequest, GraphAllResponse, ItemFull,
    RelationInput, StatusFilter,
};
use nazarick_core::config::{Config, ProjectConfig};
use nazarick_core::error::ErrorCode;
use nazarick_core::model::{ItemId, Kind, RelationType, Status};

/// Creates the item for the human identity.
fn create(app: &App, request: CreateItemRequest) -> ItemFull {
    app.use_cases
        .create_item(&Caller::HUMAN, request)
        .expect("The item is created")
}

/// The type `see-also`.
fn see_also() -> RelationType {
    RelationType("see-also".to_string())
}

/// The type `has-plan`.
fn has_plan() -> RelationType {
    RelationType("has-plan".to_string())
}

/// The item of the kind `kind` with the slug `slug` and the title `title`, with the status
/// `status` when it is `Some`.
fn simple(kind: Kind, slug: &str, title: &str, status: Option<&str>) -> CreateItemRequest {
    CreateItemRequest {
        kind,
        title: title.to_string(),
        project: None,
        status: status.map(|value| Status(value.to_string())),
        slug: Some(slug.to_string()),
        tags: None,
        fields: None,
        markdown: None,
        relations: None,
        gate: None,
    }
}

/// The request with the relations of the types `types` to the items `to`.
fn related(
    mut request: CreateItemRequest,
    relations: Vec<(RelationType, ItemId)>,
) -> CreateItemRequest {
    request.relations = Some(
        relations
            .into_iter()
            .map(|(type_, to)| RelationInput {
                type_,
                to: to.0.to_string(),
            })
            .collect(),
    );
    request
}

/// The request with the project `project`.
fn in_project(mut request: CreateItemRequest, project: &str) -> CreateItemRequest {
    request.project = Some(project.to_string());
    request
}

/// Reads the graph of the whole base for `caller`.
fn graph_all(app: &App, caller: &Caller, request: GraphAllRequest) -> GraphAllResponse {
    app.use_cases
        .graph_all(caller, request)
        .expect("The graph is read")
}

/// The request with no filter: each kind, each status, each project and each type.
fn all() -> GraphAllRequest {
    GraphAllRequest {
        kinds: None,
        status: StatusFilter::All,
        project: None,
        types: None,
    }
}

/// The ids of the nodes, in the order of the answer.
fn ids(answer: &GraphAllResponse) -> Vec<ItemId> {
    answer.nodes.iter().map(|node| node.id).collect()
}

/// The titles of the nodes, in the order of the answer.
fn titles(answer: &GraphAllResponse) -> Vec<&str> {
    answer
        .nodes
        .iter()
        .map(|node| node.title.as_str())
        .collect()
}

/// Deletes the item.
fn delete(app: &App, item: &ItemFull) {
    app.use_cases
        .delete_item(
            &Caller::HUMAN,
            DeleteItemRequest {
                id: item.id,
                expected_version: item.version,
            },
        )
        .expect("The item is deleted");
}

/// The config of the tests of the projects: `open` accepts the reads without an identity, and
/// `secret` refuses them.
fn projects() -> Config {
    let mut projects = BTreeMap::new();
    for (name, anonymous_reads) in [("open", true), ("secret", false)] {
        projects.insert(
            name.to_string(),
            ProjectConfig {
                trunk: "main".to_string(),
                workspaces: vec![format!("ws-{name}")],
                anonymous_reads,
                ..ProjectConfig::default()
            },
        );
    }
    Config {
        projects,
        ..Config::default()
    }
}

#[test]
fn each_item_that_is_not_deleted_is_a_node_and_each_relation_between_two_nodes_is_an_arrow() {
    let app = open(config());
    let plan = create(&app, simple(Kind::Plan, "plan", "A plan", None));
    let task = create(
        &app,
        related(
            simple(Kind::Task, "task", "A task", None),
            vec![(has_plan(), plan.id)],
        ),
    );
    let note = create(&app, simple(Kind::Memory, "note", "A note", None));
    let other = create(
        &app,
        related(
            simple(Kind::Memory, "other", "Another note", None),
            vec![(see_also(), note.id)],
        ),
    );

    let answer = graph_all(&app, &Caller::HUMAN, all());

    // The nodes are in the order of the ids, with the row of the item.
    assert_eq!(ids(&answer), [plan.id, task.id, note.id, other.id]);
    assert_eq!(
        titles(&answer),
        ["A plan", "A task", "A note", "Another note"]
    );
    assert_eq!(answer.nodes[1].kind, Kind::Task);
    assert_eq!(answer.nodes[1].slug, "task");
    assert_eq!(answer.nodes[1].status, Status("Initial".to_string()));
    assert!(!answer.nodes[1].deleted);

    // The arrows are in the order of the from item, then of the type, then of the to item.
    // `task` has a smaller id than `other`.
    assert_eq!(answer.edges.len(), 2);
    assert_eq!(answer.edges[0].from, task.id);
    assert_eq!(answer.edges[0].type_, has_plan());
    assert_eq!(answer.edges[0].to, plan.id);
    assert_eq!(answer.edges[1].from, other.id);
    assert_eq!(answer.edges[1].type_, see_also());
    assert_eq!(answer.edges[1].to, note.id);
}

#[test]
fn a_deleted_item_is_not_a_node_and_its_relations_are_not_arrows() {
    let app = open(config());
    let plan = create(&app, simple(Kind::Plan, "plan", "A plan", None));
    let task = create(
        &app,
        related(
            simple(Kind::Task, "task", "A task", None),
            vec![(has_plan(), plan.id)],
        ),
    );
    let note = create(&app, simple(Kind::Memory, "note", "A note", None));
    delete(&app, &plan);

    let answer = graph_all(&app, &Caller::HUMAN, all());

    // The relation to the deleted plan is still in the table `relations`, but its two items
    // are not two nodes: no arrow.
    assert_eq!(ids(&answer), [task.id, note.id]);
    assert!(answer.edges.is_empty());

    // `status=all` and a list of statuses do not bring a deleted item back.
    let request = GraphAllRequest {
        status: StatusFilter::Only(vec![Status("Initial".to_string())]),
        ..all()
    };
    assert_eq!(ids(&graph_all(&app, &Caller::HUMAN, request)), [task.id]);
}

#[test]
fn the_filters_keep_the_nodes_that_agree_and_the_arrows_between_them() {
    let app = open(config());
    let plan = create(&app, simple(Kind::Plan, "plan", "A plan", None));
    let task = create(
        &app,
        related(
            simple(Kind::Task, "task", "A task", None),
            vec![(has_plan(), plan.id)],
        ),
    );
    let note = create(
        &app,
        in_project(simple(Kind::Memory, "note", "A note", None), "nazarick"),
    );
    let archived = create(
        &app,
        simple(Kind::Plan, "archived", "An old plan", Some("Archived")),
    );
    let done = create(
        &app,
        simple(Kind::Task, "done", "A done task", Some("Completed")),
    );

    // The kinds: the plan goes, and the arrow `has-plan` goes with it. The order stays that
    // of the ids, in each kind.
    let request = GraphAllRequest {
        kinds: Some(vec![Kind::Plan, Kind::Task]),
        ..all()
    };
    let answer = graph_all(&app, &Caller::HUMAN, request);
    assert_eq!(ids(&answer), [plan.id, task.id, archived.id, done.id]);
    assert_eq!(answer.edges.len(), 1);

    let request = GraphAllRequest {
        kinds: Some(vec![Kind::Task]),
        ..all()
    };
    let answer = graph_all(&app, &Caller::HUMAN, request);
    assert_eq!(ids(&answer), [task.id, done.id]);
    assert!(answer.edges.is_empty());

    // `active` leaves out the statuses that are terminal.
    let request = GraphAllRequest {
        status: StatusFilter::Active,
        ..all()
    };
    let answer = graph_all(&app, &Caller::HUMAN, request);
    assert_eq!(ids(&answer), [plan.id, task.id, note.id]);
    assert_eq!(answer.edges.len(), 1);

    // A list of statuses keeps the items that have one of them, in each kind.
    let request = GraphAllRequest {
        status: StatusFilter::Only(vec![Status("Archived".to_string())]),
        ..all()
    };
    assert_eq!(
        ids(&graph_all(&app, &Caller::HUMAN, request)),
        [archived.id]
    );

    // The project.
    let request = GraphAllRequest {
        project: Some("nazarick".to_string()),
        ..all()
    };
    let answer = graph_all(&app, &Caller::HUMAN, request);
    assert_eq!(ids(&answer), [note.id]);
    assert!(answer.edges.is_empty());

    // The types: the arrows of the type, and the nodes that they touch only.
    let request = GraphAllRequest {
        types: Some(vec![see_also()]),
        ..all()
    };
    let answer = graph_all(&app, &Caller::HUMAN, request);
    assert!(answer.nodes.is_empty());
    assert!(answer.edges.is_empty());

    let request = GraphAllRequest {
        types: Some(vec![has_plan(), see_also()]),
        ..all()
    };
    let answer = graph_all(&app, &Caller::HUMAN, request);
    assert_eq!(ids(&answer), [plan.id, task.id]);
    assert_eq!(answer.edges.len(), 1);

    // The filters combine.
    let request = GraphAllRequest {
        kinds: Some(vec![Kind::Task]),
        status: StatusFilter::Active,
        project: None,
        types: Some(vec![has_plan()]),
    };
    // The plan is not a node: the arrow has one item only, thus no arrow and no node.
    let answer = graph_all(&app, &Caller::HUMAN, request);
    assert!(answer.nodes.is_empty());
    assert!(answer.edges.is_empty());
}

#[test]
fn a_type_that_the_schema_does_not_have_gives_invalid_argument() {
    let app = open(config());
    create(&app, simple(Kind::Memory, "note", "A note", None));

    let request = GraphAllRequest {
        types: Some(vec![see_also(), RelationType("nope".to_string())]),
        ..all()
    };
    let error = app
        .use_cases
        .graph_all(&Caller::HUMAN, request)
        .expect_err("The type is refused");
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(error.details["field"], "type");
    let message = error.message.to_string();
    assert!(
        message.contains("`nope` is not a relation type"),
        "{message}"
    );
    assert!(message.contains("see-also"), "{message}");
}

#[test]
fn an_item_of_a_project_that_refuses_the_reads_without_an_identity_is_not_a_node() {
    let config = projects();
    let app = open(config.clone());
    let public = create(
        &app,
        in_project(
            simple(Kind::Memory, "public", "A public note", None),
            "open",
        ),
    );
    let secret = create(
        &app,
        related(
            in_project(
                simple(Kind::Memory, "secret", "A secret note", None),
                "secret",
            ),
            vec![(see_also(), public.id)],
        ),
    );
    let free = create(
        &app,
        simple(Kind::Memory, "free", "A note with no project", None),
    );

    // The human sees each project.
    let answer = graph_all(&app, &Caller::HUMAN, all());
    assert_eq!(ids(&answer), [public.id, secret.id, free.id]);
    assert_eq!(answer.edges.len(), 1);

    // A read without an identity does not see the item of `secret`: no node, and the arrow
    // that starts from it is not in the answer.
    let answer = graph_all(&app, &Caller::anonymous(&config), all());
    assert_eq!(ids(&answer), [public.id, free.id]);
    assert!(answer.edges.is_empty());

    // With a filter on the types, the node that lost its arrow goes too.
    let request = GraphAllRequest {
        types: Some(vec![see_also()]),
        ..all()
    };
    let answer = graph_all(&app, &Caller::anonymous(&config), request);
    assert!(answer.nodes.is_empty());
}
