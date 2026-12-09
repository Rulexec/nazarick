//! The integration tests of `load_skill`: the page of an item of the kind `skill` with no
//! marker line, and without the blocks that are phantom for the caller.

mod common;

#[path = "common/item_writes.rs"]
mod writes;

use std::sync::Arc;

use common::{App, config, open};
use nazarick_app::api::{Api, Auth, DirectApi};
use nazarick_app::caller::Caller;
use nazarick_app::dto::{CreateItemRequest, InsertPoint, ItemFull, LoadSkillRequest};
use nazarick_core::config::{Config, ProjectConfig};
use nazarick_core::error::{Error, ErrorCode};
use nazarick_core::model::Kind;
use serde_json::json;
use writes::{agent, delete, history_of, insert, update};

/// A page with a heading, a paragraph and a table with one row. The text is the page as
/// `load_skill` gives it: each block with its gap, and one line break at the end.
const PAGE: &str =
    "# Mitts\n\nUse it when the user asks for mittens.\n\n| a | b |\n|---|---|\n| 1 | 2 |\n";

/// The page of a heading and a paragraph.
const GUIDE: &str = "# Guide\n\nRead this first.\n";

/// Creates an item of the kind `kind` with the slug `slug`, the title `slug` and the page
/// `markdown`, for the caller `caller`. Its project is `project`.
fn create_as(
    app: &App,
    caller: &Caller,
    kind: Kind,
    slug: &str,
    project: Option<&str>,
    markdown: &str,
) -> ItemFull {
    app.use_cases
        .create_item(
            caller,
            CreateItemRequest {
                kind,
                title: slug.to_string(),
                project: project.map(str::to_string),
                status: None,
                slug: Some(slug.to_string()),
                tags: None,
                fields: None,
                markdown: Some(markdown.to_string()),
                relations: None,
                gate: None,
            },
        )
        .unwrap()
}

/// A skill with the slug `slug`, the project `project` and the page `markdown`. The human
/// wrote it.
fn skill(app: &App, slug: &str, project: Option<&str>, markdown: &str) -> ItemFull {
    create_as(app, &Caller::HUMAN, Kind::Skill, slug, project, markdown)
}

/// The request of `load_skill` for the slug `slug`, with no project.
fn request(slug: &str) -> LoadSkillRequest {
    LoadSkillRequest {
        skill: slug.to_string(),
        project: None,
    }
}

/// The request of `load_skill` for the slug `slug` in the project `project`.
fn in_project(slug: &str, project: &str) -> LoadSkillRequest {
    LoadSkillRequest {
        skill: slug.to_string(),
        project: Some(project.to_string()),
    }
}

/// Asserts that `error` is the error of a skill that is not there for the caller.
fn not_found(error: Error, slug: &str) {
    assert_eq!(error.code, ErrorCode::NotFound, "{error:?}");
    assert_eq!(error.message, format!("skill not found: {slug}"));
    assert_eq!(error.details, json!({ "what": "skill", "id": slug }));
}

/// The page of the skill `slug` for `caller`.
fn page(app: &App, caller: &Caller, slug: &str) -> String {
    app.use_cases
        .load_skill(caller, request(slug))
        .unwrap()
        .markdown
}

/// A config with the two projects `nazarick` and `sample_app`.
fn two_projects() -> Config {
    let mut config = config();
    config.projects.insert(
        "sample_app".to_string(),
        ProjectConfig {
            trunk: "main".to_string(),
            workspaces: vec!["ws-oc".to_string()],
            ..ProjectConfig::default()
        },
    );
    config
}

/// A config where the project `secret` refuses the reads without an identity.
fn hidden_project() -> Config {
    let mut config = config();
    config.projects.insert(
        "secret".to_string(),
        ProjectConfig {
            trunk: "main".to_string(),
            workspaces: vec!["ws-secret".to_string()],
            anonymous_reads: false,
            ..ProjectConfig::default()
        },
    );
    config
}

#[test]
fn load_skill_gives_the_page_with_no_marker() {
    let app = open(config());
    let created = skill(&app, "mitts", None, PAGE);
    assert_eq!(
        created.blocks.len(),
        4,
        "a heading, a paragraph and two table rows"
    );

    let answer = app
        .use_cases
        .load_skill(&Caller::HUMAN, request("mitts"))
        .unwrap();

    assert_eq!(answer.item.id, created.id);
    assert_eq!(answer.item.slug, "mitts");
    assert_eq!(answer.markdown, PAGE);
    assert!(!answer.markdown.contains("<!-- nz"), "{}", answer.markdown);
    // The ids of the blocks are in the page in the format `markdown`, and not here.
    for block in &created.blocks {
        assert!(
            !answer.markdown.contains(block.id.as_str()),
            "the id {} is not in the page",
            block.id
        );
    }
}

#[test]
fn load_skill_leaves_out_the_blocks_that_are_phantom_for_the_caller() {
    let app = open(config());
    let created = skill(&app, "guide", None, GUIDE);
    // An agent on the branch `f1` with the gate `g1` adds a paragraph: its block has the
    // gate. The agent `b` is on another branch, with another gate. The agent `c` is on the
    // branch `f1`, with the gate `g2`.
    let a = agent(&app, "a", "f1", Some("g1"));
    let b = agent(&app, "b", "f2", Some("g2"));
    let c = agent(&app, "c", "f1", Some("g2"));
    app.use_cases
        .update_item(
            &a,
            update(
                created.id,
                created.version,
                vec![insert(InsertPoint::End, "A paragraph of the agent.")],
            ),
        )
        .unwrap();
    let anonymous = Caller::anonymous(&app.use_cases.current().config);

    // The human, a read without an identity, and an agent of another branch and of another
    // gate get the two blocks of the human.
    for caller in [&Caller::HUMAN, &anonymous, &b] {
        assert_eq!(page(&app, caller, "guide"), GUIDE, "the caller {caller:?}");
    }
    // The writer gets the three blocks. An agent on the branch of the origin too.
    for caller in [&a, &c] {
        let text = page(&app, caller, "guide");
        assert!(text.starts_with(GUIDE), "{text}");
        assert!(text.ends_with("A paragraph of the agent.\n"), "{text}");
    }
}

#[test]
fn a_table_that_loses_a_row_keeps_its_other_rows() {
    let app = open(config());
    let table = "| a | b |\n|---|---|\n| 1 | 2 |\n";
    let created = skill(&app, "table", None, table);
    // An agent with a gate adds one row to the table.
    let a = agent(&app, "a", "f1", Some("g1"));
    let written = app
        .use_cases
        .update_item(
            &a,
            update(
                created.id,
                created.version,
                vec![insert(InsertPoint::End, "| 3 | 4 |")],
            ),
        )
        .unwrap();
    assert!(
        written.blocks.last().unwrap().phantom,
        "the row of the agent is phantom"
    );

    // The human gets the table with the row of the human only.
    assert_eq!(page(&app, &Caller::HUMAN, "table"), table);
    // The agent gets the two rows.
    assert!(page(&app, &a, "table").contains("| 3 | 4 |"));
}

#[test]
fn an_item_of_another_kind_with_the_same_slug_is_not_the_skill() {
    let app = open(config());
    // A slug is unique in one scope, thus the `doc` is in another scope than the skill: it
    // has no project.
    create_as(&app, &Caller::HUMAN, Kind::Doc, "guide", None, "# A doc");
    // A `doc` with that slug is there, and no skill: the error of an unknown slug.
    not_found(
        app.use_cases
            .load_skill(&Caller::HUMAN, request("guide"))
            .unwrap_err(),
        "guide",
    );

    // A skill with the same slug is there, in the project `nazarick`: `load_skill` gives the
    // skill, not the `doc`.
    skill(&app, "guide", Some("nazarick"), "# A skill");
    let answer = app
        .use_cases
        .load_skill(&Caller::HUMAN, request("guide"))
        .unwrap();
    assert_eq!(answer.markdown, "# A skill\n");
    assert_eq!(answer.item.kind, Kind::Skill);
}

#[test]
fn a_deleted_skill_is_not_found() {
    let app = open(config());
    let created = skill(&app, "old", None, "# Old");
    app.use_cases
        .delete_item(&Caller::HUMAN, delete(created.id, created.version))
        .unwrap();

    not_found(
        app.use_cases
            .load_skill(&Caller::HUMAN, request("old"))
            .unwrap_err(),
        "old",
    );
}

#[test]
fn an_unknown_skill_is_not_found() {
    let app = open(config());
    not_found(
        app.use_cases
            .load_skill(&Caller::HUMAN, request("no-such-skill"))
            .unwrap_err(),
        "no-such-skill",
    );
}

#[test]
fn an_incorrect_slug_is_an_invalid_argument_for_skill() {
    let app = open(config());
    let error = app
        .use_cases
        .load_skill(&Caller::HUMAN, request("Bad_Slug"))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument, "{error:?}");
    assert_eq!(error.details, json!({ "field": "skill" }));
    assert!(
        error
            .message
            .starts_with("The slug must be lowercase words of letters and digits"),
        "{error:?}"
    );
}

#[test]
fn a_project_that_is_not_configured_is_an_invalid_argument() {
    let app = open(config());
    let error = app
        .use_cases
        .load_skill(&Caller::HUMAN, in_project("guide", "no-such-project"))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument, "{error:?}");
    assert_eq!(error.details, json!({ "field": "project" }));
    assert_eq!(
        error.message,
        "`no-such-project` is not a configured project."
    );
}

#[test]
fn the_project_selects_the_skill_of_that_project() {
    let app = open(two_projects());
    skill(&app, "guide", Some("nazarick"), "# Guide of nazarick");
    skill(
        &app,
        "sa-guide",
        Some("sample_app"),
        "# Guide of sample_app",
    );
    // A skill with no project.
    skill(&app, "mitts", None, "# Mitts");

    // The skill of that project.
    let answer = app
        .use_cases
        .load_skill(&Caller::HUMAN, in_project("guide", "nazarick"))
        .unwrap();
    assert_eq!(answer.markdown, "# Guide of nazarick\n");
    assert_eq!(answer.item.project.as_deref(), Some("nazarick"));
    let answer = app
        .use_cases
        .load_skill(&Caller::HUMAN, in_project("sa-guide", "sample_app"))
        .unwrap();
    assert_eq!(answer.markdown, "# Guide of sample_app\n");

    // A skill of another project, and a skill with no project, are not there.
    not_found(
        app.use_cases
            .load_skill(&Caller::HUMAN, in_project("guide", "sample_app"))
            .unwrap_err(),
        "guide",
    );
    not_found(
        app.use_cases
            .load_skill(&Caller::HUMAN, in_project("mitts", "nazarick"))
            .unwrap_err(),
        "mitts",
    );
}

#[test]
fn a_skill_of_a_hidden_project_is_not_found_without_an_identity() {
    let app = open(hidden_project());
    skill(&app, "secret-guide", Some("secret"), "# Secret");
    skill(&app, "open-guide", None, "# Open");
    let anonymous = Caller::anonymous(&app.use_cases.current().config);

    // The read without an identity gets the error of an unknown slug.
    not_found(
        app.use_cases
            .load_skill(&anonymous, request("secret-guide"))
            .unwrap_err(),
        "secret-guide",
    );
    // A skill with no project is readable.
    assert_eq!(page(&app, &anonymous, "open-guide"), "# Open\n");
    // The human reads the hidden skill.
    assert_eq!(page(&app, &Caller::HUMAN, "secret-guide"), "# Secret\n");
}

#[test]
fn load_skill_through_the_api_accepts_a_read_without_an_identity() {
    let app = open(config());
    let created = skill(&app, "mitts", None, PAGE);
    let api: Arc<dyn Api> = Arc::new(DirectApi::new(Arc::new(app.use_cases)));

    // No credential: the read without an identity.
    let answer = api.load_skill(&Auth::Anonymous, request("mitts")).unwrap();
    assert_eq!(answer.markdown, PAGE);
    // The human identity.
    let answer = api.load_skill(&Auth::Human, request("mitts")).unwrap();
    assert_eq!(answer.item.id, created.id);
    // The error of an unknown slug comes through the API.
    let error = api
        .load_skill(&Auth::Anonymous, request("no-such-skill"))
        .unwrap_err();
    not_found(error, "no-such-skill");
}

#[test]
fn the_request_and_the_answer_read_their_json_forms() {
    let app = open(config());
    let created = skill(&app, "mitts", None, "# Mitts");

    let parsed: LoadSkillRequest =
        serde_json::from_value(json!({ "skill": "mitts", "project": "nazarick" })).unwrap();
    assert_eq!(parsed, in_project("mitts", "nazarick"));
    let parsed: LoadSkillRequest = serde_json::from_value(json!({ "skill": "mitts" })).unwrap();
    assert_eq!(parsed.project, None);
    assert!(
        serde_json::from_value::<LoadSkillRequest>(json!({ "skill": "mitts", "other": 1 }))
            .is_err(),
        "a key that the request does not know is refused"
    );
    // An absent `project` is `null` in the JSON of the request.
    let value = serde_json::to_value(request("mitts")).unwrap();
    assert_eq!(value, json!({ "skill": "mitts", "project": null }));

    // The JSON of the answer has the row of the item and the page, and it makes a round trip.
    let answer = app
        .use_cases
        .load_skill(&Caller::HUMAN, request("mitts"))
        .unwrap();
    let value = serde_json::to_value(&answer).unwrap();
    let mut keys: Vec<&str> = value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, ["item", "markdown"]);
    assert_eq!(value["markdown"], "# Mitts\n");
    assert_eq!(
        serde_json::from_value::<nazarick_app::dto::LoadSkillResponse>(value.clone()).unwrap(),
        answer
    );
    let mut unknown = value;
    unknown["other"] = json!(1);
    assert!(
        serde_json::from_value::<nazarick_app::dto::LoadSkillResponse>(unknown).is_err(),
        "a key that the answer does not know is refused"
    );
    // `load_skill` is a read: one call more gives no new entry in the history.
    let ids = |app: &App| {
        let mut ids: Vec<_> = history_of(app, created.id)
            .into_iter()
            .map(|row| row.id)
            .collect();
        ids.sort_unstable();
        ids
    };
    let before = ids(&app);
    app.use_cases
        .load_skill(&Caller::HUMAN, request("mitts"))
        .unwrap();
    assert_eq!(ids(&app), before);
}

#[test]
fn a_slug_in_two_projects_gives_the_candidates_unless_the_project_selects_one() {
    let app = open(two_projects());
    let in_nazarick = skill(&app, "guide", Some("nazarick"), "# Guide of nazarick");
    let in_sample_app = skill(&app, "guide", Some("sample_app"), "# Guide of sample_app");

    // Without `project`, the slug names two skills. The error gives the two candidates, in
    // the order of the ids, and it names the field `skill`.
    let error = app
        .use_cases
        .load_skill(&Caller::HUMAN, request("guide"))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument, "{error:?}");
    assert_eq!(error.details["field"], "skill");
    assert_eq!(
        error.details["candidates"],
        json!([
            { "id": in_nazarick.id, "project": "nazarick" },
            { "id": in_sample_app.id, "project": "sample_app" },
        ])
    );
    assert_eq!(
        error.message,
        format!(
            "The slug `guide` is the slug of 2 skills: #{} (project nazarick), #{} (project \
             sample_app). Give the argument `project` to choose one.",
            in_nazarick.id, in_sample_app.id
        )
    );

    // `project` selects the skill of that project.
    let answer = app
        .use_cases
        .load_skill(&Caller::HUMAN, in_project("guide", "sample_app"))
        .unwrap();
    assert_eq!(answer.markdown, "# Guide of sample_app\n");
    assert_eq!(answer.item.id, in_sample_app.id);

    // A deleted skill is not a candidate: one skill is left, and the slug names it.
    app.use_cases
        .delete_item(&Caller::HUMAN, delete(in_nazarick.id, in_nazarick.version))
        .unwrap();
    let answer = app
        .use_cases
        .load_skill(&Caller::HUMAN, request("guide"))
        .unwrap();
    assert_eq!(answer.item.id, in_sample_app.id);
}

#[test]
fn a_candidate_of_a_hidden_project_is_not_in_the_list() {
    let app = open(hidden_project());
    skill(&app, "guide", Some("secret"), "# Secret");
    skill(&app, "guide", None, "# Open");
    let anonymous = Caller::anonymous(&app.use_cases.current().config);

    // The read without an identity sees one skill with the slug: the slug names it.
    assert_eq!(page(&app, &anonymous, "guide"), "# Open\n");

    // The human sees the two skills: the error gives the two candidates.
    let error = app
        .use_cases
        .load_skill(&Caller::HUMAN, request("guide"))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument, "{error:?}");
    assert_eq!(error.details["candidates"].as_array().unwrap().len(), 2);
}
