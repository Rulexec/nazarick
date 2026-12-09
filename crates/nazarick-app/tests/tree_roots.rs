//! The use case `tree_roots`, for the tree of the web page: the roots of the projects of the
//! config, the values that name no item, the order of the roots, and the projects that the
//! caller does not see.

mod common;

use std::collections::BTreeMap;

use common::{App, T1, open};
use nazarick_app::caller::Caller;
use nazarick_app::dto::{
    CreateItemRequest, DeleteItemRequest, ItemFull, MissingRoot, TreeRootsResponse,
};
use nazarick_core::config::{Config, ProjectConfig};
use nazarick_core::model::Kind;

/// The config with the projects `one` and `two`. Each project has the roots `roots`, and the
/// reads without an identity are permitted (`open`) or refused (`secret`).
fn config(roots: [(&str, &[&str]); 2], secret: bool) -> Config {
    let mut projects = BTreeMap::new();
    for (name, values) in roots {
        projects.insert(
            name.to_string(),
            ProjectConfig {
                trunk: "main".to_string(),
                workspaces: vec![format!("ws-{name}")],
                anonymous_reads: !secret,
                root_items: values.iter().map(|value| value.to_string()).collect(),
            },
        );
    }
    Config {
        projects,
        ..Config::default()
    }
}

/// The config with no key `root_items`.
fn no_roots() -> Config {
    let mut projects = BTreeMap::new();
    projects.insert(
        "one".to_string(),
        ProjectConfig {
            trunk: "main".to_string(),
            ..ProjectConfig::default()
        },
    );
    Config {
        projects,
        ..Config::default()
    }
}

/// The item of the kind `memory` with the slug `slug` and the page `markdown`.
fn page(slug: &str, markdown: &str) -> CreateItemRequest {
    CreateItemRequest {
        kind: Kind::Memory,
        title: slug.to_string(),
        project: None,
        status: None,
        slug: Some(slug.to_string()),
        tags: None,
        fields: None,
        markdown: Some(markdown.to_string()),
        relations: None,
        gate: None,
    }
}

/// The item of the kind `memory` with the slug `slug` and the page `markdown`, in the
/// project `project`.
fn in_project(slug: &str, project: &str, markdown: &str) -> CreateItemRequest {
    let mut request = page(slug, markdown);
    request.project = Some(project.to_string());
    request
}

/// Creates the item for the human identity.
fn create(app: &App, request: CreateItemRequest) -> ItemFull {
    app.use_cases
        .create_item(&Caller::HUMAN, request)
        .expect("The item is created")
}

/// Reads the roots of the tree for `caller`.
fn roots(app: &App, caller: &Caller) -> TreeRootsResponse {
    app.use_cases
        .tree_roots(caller)
        .expect("The roots are read")
}

/// The ids of the roots, in the order of the answer.
fn ids(answer: &TreeRootsResponse) -> Vec<i64> {
    answer.roots.iter().map(|row| row.id.0).collect()
}

/// The row of `missing` for the value `value` of the project `project`.
fn missing(project: &str, value: &str) -> MissingRoot {
    MissingRoot {
        project: project.to_string(),
        value: value.to_string(),
    }
}

#[test]
fn the_roots_of_two_projects_are_one_list_in_the_order_of_the_change_date() {
    // The project `one` is before the project `two` in the config.
    let app = open(config([("one", &["a"]), ("two", &["b"])], false));
    let a = create(&app, in_project("a", "one", "The page a."));
    app.clock.set(T1);
    let b = create(&app, in_project("b", "two", "The page b."));

    // The item that changed last is first, whatever the project and the id.
    assert_eq!(ids(&roots(&app, &Caller::HUMAN)), [b.id.0, a.id.0]);
}

/// The item of the kind `memory` with the slug `slug`, the title `title` and the page
/// `markdown`, in the project `one`.
fn titled(slug: &str, title: &str) -> CreateItemRequest {
    let mut request = in_project(slug, "one", "A page.");
    request.title = title.to_string();
    request
}

#[test]
fn two_roots_with_the_same_time_are_in_the_order_of_the_titles() {
    let app = open(config(
        [("one", &["zed", "same-one", "same-two"]), ("two", &[])],
        false,
    ));
    let zed = create(&app, titled("zed", "Zed"));
    let same_one = create(&app, titled("same-one", "Same"));
    let same_two = create(&app, titled("same-two", "Same"));

    let answer = roots(&app, &Caller::HUMAN);

    // A capital letter is before a small letter. Two equal titles are in the order of the ids.
    let titles: Vec<&str> = answer.roots.iter().map(|row| row.title.as_str()).collect();
    assert_eq!(titles, ["Same", "Same", "Zed"]);
    assert_eq!(ids(&answer), [same_one.id.0, same_two.id.0, zed.id.0]);
}

#[test]
fn a_value_is_an_id_or_a_slug() {
    let app = open(config([("one", &["index"]), ("two", &[])], false));
    let item = create(&app, in_project("index", "one", "The index."));

    // A slug names the item.
    let answer = roots(&app, &Caller::HUMAN);
    assert_eq!(ids(&answer), [item.id.0]);
    assert!(answer.missing.is_empty());

    // The digits of the id name the item too. The new roots come with a change of the config
    // in effect.
    let mut config = app.use_cases.current().config.clone();
    config
        .projects
        .get_mut("one")
        .expect("The project `one` is in the config")
        .root_items = vec![item.id.0.to_string()];
    app.use_cases.apply_config(config).unwrap();
    let answer = roots(&app, &Caller::HUMAN);
    assert_eq!(ids(&answer), [item.id.0]);
    assert!(answer.missing.is_empty());
}

#[test]
fn an_unknown_id_and_an_unknown_slug_are_missing() {
    let app = open(config(
        [("one", &["no-such-slug"]), ("two", &["99999"])],
        false,
    ));

    let answer = roots(&app, &Caller::HUMAN);

    assert!(answer.roots.is_empty());
    assert_eq!(
        answer.missing,
        [missing("one", "no-such-slug"), missing("two", "99999")]
    );
}

#[test]
fn a_deleted_item_is_missing() {
    let app = open(config([("one", &["gone"]), ("two", &[])], false));
    let gone = create(&app, in_project("gone", "one", "The item that goes."));
    app.use_cases
        .delete_item(
            &Caller::HUMAN,
            DeleteItemRequest {
                id: gone.id,
                expected_version: gone.version,
            },
        )
        .expect("The item is deleted");

    let answer = roots(&app, &Caller::HUMAN);

    assert!(answer.roots.is_empty());
    assert_eq!(answer.missing, [missing("one", "gone")]);
}

/// Puts the value `value` in the roots `root_items` of each project `projects` of the config
/// in effect, with a change of the config (`apply_config`).
fn set_roots(app: &App, projects: &[&str], value: &str) {
    let mut config = app.use_cases.current().config.clone();
    for project in projects {
        config
            .projects
            .get_mut(*project)
            .unwrap_or_else(|| panic!("The project `{project}` is in the config"))
            .root_items = vec![value.to_string()];
    }
    app.use_cases.apply_config(config).unwrap();
}

#[test]
fn a_slug_of_the_config_gives_the_item_of_its_project() {
    let app = open(config([("one", &["shared"]), ("two", &[])], false));
    let in_one = create(
        &app,
        in_project("shared", "one", "The page of the project one."),
    );
    let in_two = create(
        &app,
        in_project("shared", "two", "The page of the project two."),
    );

    // A value of `root_items` of the project `one` gives the item of that project.
    let answer = roots(&app, &Caller::HUMAN);

    assert_eq!(ids(&answer), [in_one.id.0]);
    assert!(answer.missing.is_empty());
    assert_ne!(in_one.id, in_two.id);

    // The item that has no project is not a root of the project `one`.
    let without_project = create(&app, page("loose", "A page with no project."));
    set_roots(&app, &["one"], "loose");
    let answer = roots(&app, &Caller::HUMAN);
    assert!(answer.roots.is_empty());
    assert_eq!(answer.missing, [missing("one", "loose")]);
    assert_ne!(without_project.id, in_one.id);
}

#[test]
fn the_same_id_in_two_projects_is_one_root() {
    let app = open(config([("one", &[]), ("two", &[])], false));
    let item = create(&app, page("index", "The index."));

    // The digits of the id name the item in each project: an id has no scope.
    let digits = item.id.0.to_string();
    set_roots(&app, &["one", "two"], &digits);

    let answer = roots(&app, &Caller::HUMAN);

    assert_eq!(ids(&answer), [item.id.0]);
    assert!(answer.missing.is_empty());
}

#[test]
fn no_root_in_the_config_gives_two_empty_lists() {
    let app = open(no_roots());
    create(&app, page("index", "The index."));

    let answer = roots(&app, &Caller::HUMAN);

    assert!(answer.roots.is_empty());
    assert!(answer.missing.is_empty());
}

#[test]
fn an_item_of_a_project_that_the_caller_does_not_see_is_not_a_root() {
    // The config of the tests has the project `secret`, and the reads without an identity are
    // refused.
    let config = config([("secret", &["hidden"]), ("two", &[])], true);
    let app = open(config.clone());
    let mut hidden = page("hidden", "The hidden item.");
    hidden.project = Some("secret".to_string());
    let hidden = create(&app, hidden);

    // The human sees each project.
    assert_eq!(ids(&roots(&app, &Caller::HUMAN)), [hidden.id.0]);
    // A read without an identity sees no root and no missing value.
    let anonymous = Caller::anonymous(&config);
    let answer = roots(&app, &anonymous);
    assert!(answer.roots.is_empty());
    assert!(answer.missing.is_empty());
}
