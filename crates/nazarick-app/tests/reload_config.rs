//! `apply_config`: the change of the config in effect and of the schema. The daemon calls it
//! when the human runs `nazarick-ctl reload`.

mod common;

use std::sync::Arc;

use common::{App, T0, config, identity_request, open, with_project};
use nazarick_app::caller::Caller;
use nazarick_app::dto::{CreateItemRequest, DeleteItemRequest, HistoryRequest, RelationInput};
use nazarick_app::use_cases::UseCases;
use nazarick_core::config::{
    Config, FieldConfig, KindConfig, ProjectConfig, RelationTypeConfig, StatusConfig,
};
use nazarick_core::error::ErrorCode;
use nazarick_core::model::{FieldType, Kind, RelationType, Status};
use serde_json::{Value, json};

/// The config of the tests, with the project `demo`, the custom field `area` and the custom
/// status `Review` of the kind `task`, and the custom relation type `depends-on`.
fn full() -> Config {
    let mut config = config();
    config.projects.insert(
        "demo".to_string(),
        ProjectConfig {
            trunk: "main".to_string(),
            ..ProjectConfig::default()
        },
    );
    config.kinds.insert(
        Kind::Task,
        KindConfig {
            fields: vec![FieldConfig {
                name: "area".to_string(),
                type_: FieldType::Text,
                required: false,
            }],
            statuses: vec![StatusConfig {
                name: "Review".to_string(),
                after: Some(Status("PR".to_string())),
                terminal: false,
            }],
        },
    );
    config.relation_types.push(RelationTypeConfig {
        name: "depends-on".to_string(),
        from: vec![Kind::Task],
        to: vec![Kind::Task],
    });
    config
}

/// `full()` with one value removed: `part` is `project`, `status`, `field` or `relation`.
fn without(part: &str) -> Config {
    let mut config = full();
    match part {
        "project" => {
            config.projects.remove("demo");
        }
        "status" => config.kinds.get_mut(&Kind::Task).unwrap().statuses.clear(),
        "field" => config.kinds.get_mut(&Kind::Task).unwrap().fields.clear(),
        "relation" => config.relation_types.clear(),
        other => panic!("unknown part `{other}`"),
    }
    config
}

/// Creates an item of the kind `task` as the human writes it.
fn task(
    app: &App,
    slug: &str,
    project: Option<&str>,
    status: Option<&str>,
    fields: Option<Value>,
    relations: Option<Vec<RelationInput>>,
) -> nazarick_app::dto::ItemFull {
    app.use_cases
        .create_item(
            &Caller::HUMAN,
            CreateItemRequest {
                kind: Kind::Task,
                title: slug.to_string(),
                project: project.map(str::to_string),
                status: status.map(|status| Status(status.to_string())),
                slug: Some(slug.to_string()),
                tags: None,
                fields: fields.map(|value| value.as_object().cloned().expect("an object")),
                markdown: None,
                relations,
                gate: None,
            },
        )
        .unwrap()
}

/// The four lists of `details.in_use` of an error, with the list `part` alone.
fn in_use(error: nazarick_core::error::Error, part: &str) -> Value {
    assert_eq!(error.code, ErrorCode::Conflict, "{error}");
    assert!(
        error
            .message
            .starts_with("The config removes values that the items use."),
        "{}",
        error.message
    );
    let mut empty = json!({ "projects": [], "statuses": [], "fields": [], "relation_types": [] });
    empty[part] = error.details["in_use"][part].clone();
    assert_eq!(error.details["in_use"], empty, "{error}");
    error.details["in_use"][part].clone()
}

#[test]
fn apply_config_makes_a_new_project_known() {
    let app = open(config());
    let request = with_project(identity_request("nova", "ws-other", "main"), "demo");
    let error = app.use_cases.identity(request.clone()).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(error.details["field"], "project");

    let mut with_demo = config();
    with_demo.projects.insert(
        "demo".to_string(),
        ProjectConfig {
            trunk: "main".to_string(),
            ..ProjectConfig::default()
        },
    );
    let previous = app.use_cases.apply_config(with_demo).unwrap();
    assert!(!previous.config.is_project("demo"));

    // `identity` knows the project, and the branch `main` is its trunk.
    let response = app.use_cases.identity(request).unwrap();
    assert_eq!(response.identity.project.as_deref(), Some("demo"));
    assert_eq!(response.identity.gate, None);
    // `describe` gives the project with its trunk.
    let described = app.use_cases.describe().unwrap();
    let demo = described
        .projects
        .iter()
        .find(|project| project.name == "demo")
        .expect("the project `demo` is described");
    assert_eq!(demo.trunk, "main");
}

#[test]
fn a_config_that_removes_a_value_in_use_is_refused() {
    // A project with one item.
    let app = open(full());
    let item = task(&app, "one", Some("demo"), None, None, None);
    let error = app.use_cases.apply_config(without("project")).unwrap_err();
    assert_eq!(
        in_use(error, "projects"),
        json!([{ "name": "demo", "count": 1 }])
    );
    assert!(app.use_cases.current().config.is_project("demo"));

    // The item is deleted: its project counts too.
    app.use_cases
        .delete_item(
            &Caller::HUMAN,
            DeleteItemRequest {
                id: item.id,
                expected_version: item.version,
            },
        )
        .unwrap();
    let error = app.use_cases.apply_config(without("project")).unwrap_err();
    assert_eq!(
        in_use(error, "projects"),
        json!([{ "name": "demo", "count": 1 }])
    );

    // A custom status with one item.
    let app = open(full());
    task(&app, "one", None, Some("Review"), None, None);
    let error = app.use_cases.apply_config(without("status")).unwrap_err();
    assert_eq!(
        in_use(error, "statuses"),
        json!([{ "kind": "task", "name": "Review", "count": 1 }])
    );
    assert!(
        app.use_cases
            .current()
            .config
            .is_status(Kind::Task, &Status("Review".to_string()))
    );

    // A custom field with one item. The item has two fields: one is built in.
    let app = open(full());
    task(
        &app,
        "one",
        None,
        None,
        Some(json!({ "area": "core", "priority": "High" })),
        None,
    );
    let error = app.use_cases.apply_config(without("field")).unwrap_err();
    assert_eq!(
        in_use(error, "fields"),
        json!([{ "kind": "task", "name": "area", "count": 1 }])
    );
    assert!(app.use_cases.current().config.is_field(Kind::Task, "area"));

    // A custom relation type with one relation.
    let app = open(full());
    let target = task(&app, "two", None, None, None, None);
    task(
        &app,
        "one",
        None,
        None,
        None,
        Some(vec![RelationInput {
            type_: RelationType("depends-on".to_string()),
            to: target.id.0.to_string(),
        }]),
    );
    let error = app.use_cases.apply_config(without("relation")).unwrap_err();
    assert_eq!(
        in_use(error, "relation_types"),
        json!([{ "name": "depends-on", "count": 1 }])
    );
    assert!(
        app.use_cases
            .current()
            .schema
            .relation("depends-on")
            .is_some()
    );
}

#[test]
fn a_config_that_does_not_build_its_schema_changes_nothing() {
    let app = open(full());
    let mut bad = full();
    // A custom field with the name of a built-in field is rejected.
    bad.kinds
        .get_mut(&Kind::Task)
        .unwrap()
        .fields
        .push(FieldConfig {
            name: "priority".to_string(),
            type_: FieldType::Text,
            required: false,
        });
    let error = app.use_cases.apply_config(bad).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert!(
        error.message.contains("kinds.task.fields[1].name"),
        "{}",
        error.message
    );
    // The config in effect did not change.
    let current = app.use_cases.current();
    assert_eq!(current.config, full());
    assert!(current.config.is_project("demo"));
}

#[test]
fn apply_config_adds_no_transaction_and_no_entry_in_the_history() {
    let app = open(full());
    task(&app, "one", None, None, None, None);
    let seq = app.use_cases.store.max_seq().unwrap();
    let history = |app: &App| {
        app.use_cases
            .history(HistoryRequest {
                item: None,
                identity: None,
                since: None,
                limit: None,
            })
            .unwrap()
            .entries
            .len()
    };
    let entries = history(&app);

    app.use_cases.apply_config(without("field")).unwrap();
    assert_eq!(app.use_cases.store.max_seq().unwrap(), seq);
    assert_eq!(history(&app), entries);
}

#[test]
fn two_concurrent_calls_see_one_config_in_full() {
    // Config A has the project `demo` and the custom field `area`. Config B has the project
    // `zeta` and the custom field `size`, in place of `demo` and `area`. The status `Review`
    // is in the two configs.
    let config_a = full();
    let mut config_b = full();
    config_b.projects.clear();
    config_b.projects.insert(
        "zeta".to_string(),
        ProjectConfig {
            trunk: "main".to_string(),
            ..ProjectConfig::default()
        },
    );
    config_b.kinds.get_mut(&Kind::Task).unwrap().fields[0].name = "size".to_string();
    let dir = tempfile::tempdir().unwrap();
    let app = Arc::new(
        UseCases::open(
            &dir.path().join("nazarick.db"),
            "ada",
            None,
            config_a.clone(),
            Arc::new(common::MockClock::at(T0)),
        )
        .unwrap(),
    );
    assert_eq!(app.current().config, config_a);

    // One thread replaces the config in turn, while the test creates items that have one
    // value of each config: `demo` with `size`, and `zeta` with `area`. Each config in full
    // refuses the item: a view with the project of one config and the field of the other
    // accepts it.
    let reloader = {
        let app = Arc::clone(&app);
        let (config_a, config_b) = (config_a.clone(), config_b.clone());
        std::thread::spawn(move || {
            for _ in 0..200 {
                app.apply_config(config_a.clone()).unwrap();
                app.apply_config(config_b.clone()).unwrap();
            }
        })
    };
    for index in 0..400 {
        let (project, field) = if index % 2 == 0 {
            ("demo", "size")
        } else {
            ("zeta", "area")
        };
        let slug = format!("item-{index}");
        let request = CreateItemRequest {
            kind: Kind::Task,
            title: slug.clone(),
            project: Some(project.to_string()),
            status: Some(Status("Review".to_string())),
            slug: Some(slug),
            tags: None,
            fields: Some(
                json!({ field: "core" })
                    .as_object()
                    .cloned()
                    .expect("an object"),
            ),
            markdown: None,
            relations: None,
            gate: None,
        };
        let error = match app.create_item(&Caller::HUMAN, request) {
            Ok(_) => panic!("no config in full has `{project}` with the field `{field}`"),
            Err(error) => error,
        };
        assert_eq!(error.code, ErrorCode::InvalidArgument, "{error}");
        let field_of = error.details["field"].as_str().expect("the field");
        assert!(
            field_of == "project" || field_of == format!("fields.{field}"),
            "the call saw one part of each config: {error}"
        );
    }
    reloader.join().unwrap();
    // The thread ends on the config B. No item was created: no value of the config B is in
    // use, thus the config A applies again.
    assert_eq!(app.current().config, config_b);
    app.apply_config(config_a.clone()).unwrap();
    assert_eq!(app.current().config, config_a);
    assert!(app.current().config.is_project("demo"));
}
