//! The integration tests of `create_item` (the row `create_item` of the plan of phase 3).

mod common;

use common::{
    App, T0, T1, block_ids, blocks_of, config, history, identity_request, labels, open,
    two_projects,
};
use nazarick_app::caller::Caller;
use nazarick_app::dto::{CreateItemRequest, Direction, ItemFull, RelationInput};
use nazarick_app::use_cases::auth::authenticate;
use nazarick_app::use_cases::item_full::item_full;
use nazarick_core::error::{ErrorCode, Result};
use nazarick_core::model::{
    BlockId, BlockKind, Gap, Item, ItemId, Kind, Origin, RelationType, Status,
};
use nazarick_core::slug::slugify;
use nazarick_store::repo::history::HistoryRow;
use nazarick_store::repo::items;
use serde_json::{Map, Value, json};

/// A Markdown text with five blocks.
const FIVE_BLOCKS: &str = "# Title\n\nFirst paragraph.\n\nSecond paragraph.\n\n> A quote.\n\n```rust\nfn main() {}\n```\n";

/// A request of `create_item` with the kind `kind` and the title `title`.
fn request(kind: Kind, title: &str) -> CreateItemRequest {
    CreateItemRequest {
        kind,
        title: title.to_string(),
        project: None,
        status: None,
        slug: None,
        tags: None,
        fields: None,
        markdown: None,
        relations: None,
        gate: None,
    }
}

fn with_markdown(request: CreateItemRequest, markdown: &str) -> CreateItemRequest {
    CreateItemRequest {
        markdown: Some(markdown.to_string()),
        ..request
    }
}

fn with_project(request: CreateItemRequest, project: &str) -> CreateItemRequest {
    CreateItemRequest {
        project: Some(project.to_string()),
        ..request
    }
}

fn with_status(request: CreateItemRequest, status: &str) -> CreateItemRequest {
    CreateItemRequest {
        status: Some(Status(status.to_string())),
        ..request
    }
}

fn with_slug(request: CreateItemRequest, slug: &str) -> CreateItemRequest {
    CreateItemRequest {
        slug: Some(slug.to_string()),
        ..request
    }
}

fn with_tags(request: CreateItemRequest, tags: &[&str]) -> CreateItemRequest {
    CreateItemRequest {
        tags: Some(tags.iter().map(|tag| tag.to_string()).collect()),
        ..request
    }
}

fn with_fields(request: CreateItemRequest, pairs: &[(&str, Value)]) -> CreateItemRequest {
    CreateItemRequest {
        fields: Some(fields(pairs)),
        ..request
    }
}

fn with_gate(request: CreateItemRequest, gate: &str) -> CreateItemRequest {
    CreateItemRequest {
        gate: Some(gate.to_string()),
        ..request
    }
}

fn with_relations(request: CreateItemRequest, relations: Vec<RelationInput>) -> CreateItemRequest {
    CreateItemRequest {
        relations: Some(relations),
        ..request
    }
}

fn relation(type_: &str, to: &str) -> RelationInput {
    RelationInput {
        type_: RelationType(type_.to_string()),
        to: to.to_string(),
    }
}

fn fields(pairs: &[(&str, Value)]) -> Map<String, Value> {
    pairs
        .iter()
        .map(|(name, value)| (name.to_string(), value.clone()))
        .collect()
}

fn create(app: &App, caller: &Caller, request: CreateItemRequest) -> Result<ItemFull> {
    app.use_cases.create_item(caller, request)
}

/// An agent with a token. The use case `identity` makes its identity, and its gate when it
/// has one.
fn agent(app: &App, name: &str, branch: &str, gate: Option<&str>) -> Caller {
    let request = identity_request(name, "ws-naz", branch);
    let request = match gate {
        Some(gate) => common::with_gate(request, gate),
        None => request,
    };
    let response = app.use_cases.identity(request).unwrap();
    authenticate(&app.use_cases, &response.token).unwrap()
}

/// The ids of the items of the database.
fn item_ids(app: &App) -> Vec<ItemId> {
    app.use_cases.store.read(items::all_ids).unwrap()
}

/// The ids of the blocks, in the order of the blocks.
fn ids_of(item: &ItemFull) -> Vec<BlockId> {
    item.blocks.iter().map(|block| block.id.clone()).collect()
}

#[test]
fn markdown_with_five_blocks_gives_five_blocks_in_order() {
    let app = open(config());
    let item = create(
        &app,
        &Caller::Human,
        with_markdown(request(Kind::Task, "Five blocks"), FIVE_BLOCKS),
    )
    .unwrap();

    assert_eq!(item.blocks.len(), 5);
    assert_eq!(
        item.blocks
            .iter()
            .map(|block| block.position)
            .collect::<Vec<_>>(),
        [0, 1, 2, 3, 4]
    );
    assert_eq!(
        item.blocks
            .iter()
            .map(|block| block.kind)
            .collect::<Vec<_>>(),
        [
            BlockKind::Heading,
            BlockKind::Paragraph,
            BlockKind::Paragraph,
            BlockKind::Quote,
            BlockKind::CodeBlock,
        ]
    );
    for block in &item.blocks {
        assert_eq!(block.id.as_str().len(), 8, "{}", block.id);
        assert_eq!(block.created_at, T0);
        assert_eq!(block.updated_at, T0);
    }
    assert_eq!(item.blocks[0].markdown, "# Title");
    assert_eq!(item.blocks[1].markdown, "First paragraph.");
    // The first block of a page has no gap before it.
    assert_eq!(item.blocks[0].gap_before, Gap::Blank);

    // The blocks of the response are the blocks of the database, in the order of the page.
    assert_eq!(ids_of(&item), block_ids(&blocks_of(&app, item.id)));
    // The slug comes from the title.
    assert_eq!(item.slug, "five-blocks");
}

#[test]
fn a_new_item_has_version_1_the_first_status_and_the_slug_of_the_title() {
    let app = open(config());
    let item = create(&app, &Caller::Human, request(Kind::Task, "Fix the bug")).unwrap();
    assert_eq!(item.version, 1);
    assert_eq!(item.status, Status("Initial".to_string()));
    assert_eq!(item.slug, "fix-the-bug");
    assert_eq!(item.title, "Fix the bug");
    assert_eq!(item.created_at, T0);
    assert_eq!(item.updated_at, T0);
    assert_eq!(item.deleted_at, None);
    assert_eq!(item.source, None);
    assert_eq!(item.project, None);
    assert!(item.tags.is_empty());
    assert!(item.fields.is_empty());
    assert!(item.blocks.is_empty());
    assert!(item.relations.is_empty());
    assert!(item.history.is_none());

    // The first status of a plan is `Draft`.
    let plan = create(&app, &Caller::Human, request(Kind::Plan, "First plan")).unwrap();
    assert_eq!(plan.status, Status("Draft".to_string()));
    assert_eq!(plan.slug, "first-plan");

    // The arguments replace the defaults.
    let item = create(
        &app,
        &Caller::Human,
        with_tags(
            with_fields(
                with_slug(
                    with_status(
                        with_project(request(Kind::Task, "Other name"), "nazarick"),
                        "Draft",
                    ),
                    "my-task",
                ),
                &[("priority", json!("High"))],
            ),
            &["a", "b"],
        ),
    )
    .unwrap();
    assert_eq!(item.project.as_deref(), Some("nazarick"));
    assert_eq!(item.status, Status("Draft".to_string()));
    assert_eq!(item.slug, "my-task");
    assert_eq!(item.title, "Other name");
    assert_eq!(item.fields, fields(&[("priority", json!("High"))]));
    assert_eq!(item.tags, ["a", "b"]);

    // The snapshot of the history has the tags and the fields of the item.
    let rows = history(&app);
    assert_eq!(rows[0].operation, "item_create");
    let state = &rows[0].after.as_ref().unwrap()["state"];
    assert_eq!(state["id"], json!(item.id));
    assert_eq!(state["tags"], json!(["a", "b"]));
    assert_eq!(state["fields"]["priority"], json!("High"));
    assert_eq!(state["project"], json!("nazarick"));
    assert_eq!(state["version"], json!(1));

    // An empty project is no project.
    let item = create(
        &app,
        &Caller::Human,
        with_project(request(Kind::Task, "No project"), "  "),
    )
    .unwrap();
    assert_eq!(item.project, None);
}

#[test]
fn a_trunk_writer_makes_common_blocks() {
    let app = open(config());
    let writer = agent(&app, "trunk", "stable", None);
    let item = create(
        &app,
        &writer,
        with_markdown(request(Kind::Task, "On the trunk"), "One.\n\nTwo."),
    )
    .unwrap();
    assert_eq!(item.blocks.len(), 2);
    for block in &item.blocks {
        assert_eq!(block.gate, None);
        assert!(!block.phantom);
        assert!(!block.phantom_for_you);
        assert_eq!(
            block.origin,
            Origin::Agent {
                name: "trunk".to_string(),
                workspace: "ws-naz".to_string(),
                branch: "stable".to_string(),
            }
        );
    }

    // The human makes common blocks too.
    let item = create(
        &app,
        &Caller::Human,
        with_markdown(request(Kind::Task, "By the human"), "One."),
    )
    .unwrap();
    assert_eq!(item.blocks[0].gate, None);
    assert!(!item.blocks[0].phantom);
    assert_eq!(item.blocks[0].origin, Origin::Human);
}

#[test]
fn the_gate_of_the_writer_is_on_each_block() {
    let app = open(config());
    let writer = agent(&app, "nova", "f1", Some("g1"));
    let item = create(
        &app,
        &writer,
        with_markdown(request(Kind::Task, "On a branch"), "One.\n\nTwo."),
    )
    .unwrap();
    assert_eq!(item.blocks.len(), 2);
    for block in &item.blocks {
        assert_eq!(block.gate.as_deref(), Some("g1"));
        assert!(block.phantom);
        // The writer has the branch of the block and its gate.
        assert!(!block.phantom_for_you);
        assert_eq!(
            block.origin,
            Origin::Agent {
                name: "nova".to_string(),
                workspace: "ws-naz".to_string(),
                branch: "f1".to_string(),
            }
        );
    }
}

#[test]
fn the_argument_gate_sets_the_gate_of_the_blocks() {
    let app = open(config());
    // The gate must exist: an agent picks it.
    let _ = agent(&app, "nova", "f1", Some("g1"));

    let item = create(
        &app,
        &Caller::Human,
        with_markdown(with_gate(request(Kind::Task, "With a gate"), "g1"), "One."),
    )
    .unwrap();
    assert_eq!(item.blocks[0].gate.as_deref(), Some("g1"));
    assert!(item.blocks[0].phantom);
    // The human has neither the branch of the block nor its gate.
    assert!(item.blocks[0].phantom_for_you);

    // The argument replaces the gate of a writer that has one.
    let writer = agent(&app, "other", "f2", Some("g2"));
    let item = create(
        &app,
        &writer,
        with_markdown(with_gate(request(Kind::Task, "Another gate"), "g1"), "One."),
    )
    .unwrap();
    assert_eq!(item.blocks[0].gate.as_deref(), Some("g1"));
    // The writer has the branch of the block: the block is not phantom for the writer.
    assert!(!item.blocks[0].phantom_for_you);
    // The human has neither the branch of the block nor its gate.
    let views = app
        .use_cases
        .store
        .read(|conn| item_full(conn, item.id, &Caller::Human, false))
        .unwrap();
    assert!(views.blocks[0].phantom_for_you);
}

#[test]
fn a_gate_that_does_not_exist_or_that_is_not_open_is_an_error() {
    let app = open(config());
    let error = create(
        &app,
        &Caller::Human,
        with_gate(request(Kind::Task, "Gate"), "no-such-gate"),
    )
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(
        error.details,
        json!({ "field": "gate", "gate": "no-such-gate", "gate_state": null })
    );

    let _ = agent(&app, "nova", "f1", Some("g1"));
    app.use_cases
        .release_gate(&Caller::Human, &labels(&["g1"]))
        .unwrap();
    let error = create(
        &app,
        &Caller::Human,
        with_gate(request(Kind::Task, "Gate"), "g1"),
    )
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(
        error.details,
        json!({ "field": "gate", "gate": "g1", "gate_state": "released" })
    );
    assert!(item_ids(&app).is_empty());
}

#[test]
fn a_writer_with_a_gate_that_is_not_open_is_unauthorized() {
    let app = open(config());
    let writer = agent(&app, "nova", "f1", Some("g1"));
    app.use_cases
        .release_gate(&Caller::Human, &labels(&["g1"]))
        .unwrap();

    let error = create(&app, &writer, request(Kind::Task, "Closed gate")).unwrap_err();
    assert_eq!(error.code, ErrorCode::Unauthorized);
    assert_eq!(error.details["reason"], json!("gate_closed"));
    assert!(item_ids(&app).is_empty());
    assert!(
        history(&app)
            .iter()
            .all(|row| row.operation != "item_create")
    );
}

#[test]
fn relations_creates_the_relation() {
    let app = open(config());
    let plan = create(&app, &Caller::Human, request(Kind::Plan, "First plan")).unwrap();

    // By slug.
    let item = create(
        &app,
        &Caller::Human,
        with_relations(
            request(Kind::Task, "With a plan"),
            vec![relation("has-plan", "first-plan")],
        ),
    )
    .unwrap();
    assert_eq!(item.relations.len(), 1);
    let view = &item.relations[0];
    assert_eq!(view.type_.as_str(), "has-plan");
    assert_eq!(view.direction, Direction::Out);
    assert!(!view.dangling);
    assert_eq!(view.other.id, plan.id);
    assert_eq!(view.other.kind, Kind::Plan);
    assert_eq!(view.other.slug, "first-plan");
    assert_eq!(view.other.title, "First plan");
    assert!(!view.other.deleted);

    // By id.
    let by_id = create(
        &app,
        &Caller::Human,
        with_relations(
            request(Kind::Task, "By id"),
            vec![relation("has-plan", &plan.id.to_string())],
        ),
    )
    .unwrap();
    assert_eq!(by_id.relations[0].other.id, plan.id);

    // By key: the ticket exists, thus there is no stub.
    let ticket = create(
        &app,
        &Caller::Human,
        with_fields(
            request(Kind::Ticket, "The ticket"),
            &[("key", json!("NAZ-1"))],
        ),
    )
    .unwrap();
    let by_key = create(
        &app,
        &Caller::Human,
        with_relations(
            request(Kind::Task, "With a ticket"),
            vec![relation("tracks-ticket", "NAZ-1")],
        ),
    )
    .unwrap();
    assert_eq!(by_key.relations[0].other.id, ticket.id);
    // The plan, the task, the task by id, the ticket and the task by key.
    assert_eq!(item_ids(&app).len(), 5);

    // The relation is on the two sides of the two items.
    let views = app
        .use_cases
        .store
        .read(|conn| item_full(conn, plan.id, &Caller::Human, false))
        .unwrap()
        .relations;
    assert_eq!(views.len(), 2);
    assert!(
        views
            .iter()
            .all(|view| view.direction == Direction::In && view.type_.as_str() == "has-plan")
    );
    let mut others: Vec<ItemId> = views.iter().map(|view| view.other.id).collect();
    others.sort();
    let mut expected = vec![item.id, by_id.id];
    expected.sort();
    assert_eq!(others, expected);
}

#[test]
fn a_stub_is_made_for_a_target_that_no_item_has() {
    let app = open(config());
    let cases = [
        (
            "tracks-ticket",
            "NAZ-42",
            Kind::Ticket,
            "key",
            json!("NAZ-42"),
        ),
        (
            "on-branch",
            "feature/x",
            Kind::Branch,
            "name",
            json!("feature/x"),
        ),
        ("has-pr", "42", Kind::Pr, "number", json!(42)),
        (
            "has-pr",
            "https://github.com/o/r/pull/7",
            Kind::Pr,
            "url",
            json!("https://github.com/o/r/pull/7"),
        ),
    ];
    // Each task has its own title: a slug of a title that is taken is an error.
    for (type_, to, kind, field, value) in cases {
        let item = create(
            &app,
            &Caller::Human,
            with_relations(
                request(Kind::Task, &format!("Stub {to}")),
                vec![relation(type_, to)],
            ),
        )
        .unwrap();
        assert_stub(&app, &item, to, kind, field, value);
    }

    // `has-requirement` makes a document.
    let url = "https://docs.example.test/requirements/login";
    let item = create(
        &app,
        &Caller::Human,
        with_relations(
            request(Kind::Task, "With a requirement"),
            vec![relation("has-requirement", url)],
        ),
    )
    .unwrap();
    assert_stub(&app, &item, url, Kind::Doc, "url", json!(url));

    // The item that names the same target has the relation to the stub that exists.
    let again = create(
        &app,
        &Caller::Human,
        with_relations(
            request(Kind::Task, "The same ticket"),
            vec![relation("tracks-ticket", "NAZ-42")],
        ),
    )
    .unwrap();
    let tickets: Vec<Item> = kinds_of(&app, Kind::Ticket);
    assert_eq!(tickets.len(), 1);
    assert_eq!(tickets[0].id, again.relations[0].other.id);

    // The slug of a stub obeys the rule of the suffix.
    create(
        &app,
        &Caller::Human,
        with_slug(
            with_fields(
                request(Kind::Ticket, "Another ticket"),
                &[("key", json!("OTHER"))],
            ),
            "naz-7",
        ),
    )
    .unwrap();
    let item = create(
        &app,
        &Caller::Human,
        with_relations(
            request(Kind::Task, "With the second stub"),
            vec![relation("tracks-ticket", "NAZ-7")],
        ),
    )
    .unwrap();
    let stub = item_of(&app, item.relations[0].other.id);
    assert_eq!(stub.slug, "naz-7-2");
}

/// The items of the kind `kind`.
fn kinds_of(app: &App, kind: Kind) -> Vec<Item> {
    app.use_cases
        .store
        .read(|conn| {
            items::list(
                conn,
                items::ItemFilter {
                    kind: Some(kind),
                    ..Default::default()
                },
            )
        })
        .unwrap()
}

/// The item `id`.
fn item_of(app: &App, id: ItemId) -> Item {
    app.use_cases
        .store
        .read(|conn| items::get(conn, id))
        .unwrap()
        .expect("the item exists")
}

/// Checks that the single relation of `item` points to the stub of the target `to`.
fn assert_stub(app: &App, item: &ItemFull, to: &str, kind: Kind, field: &str, value: Value) {
    assert_eq!(item.relations.len(), 1, "{to}");
    assert!(!item.relations[0].dangling, "{to}");
    assert_eq!(item.relations[0].direction, Direction::Out, "{to}");
    let stub_id = item.relations[0].other.id;
    let stub = item_of(app, stub_id);
    assert_eq!(stub.kind, kind, "{to}");
    assert_eq!(stub.source.as_deref(), Some("stub"), "{to}");
    assert_eq!(stub.status, Status("Active".to_string()), "{to}");
    assert_eq!(stub.title, to);
    assert_eq!(stub.fields, fields(&[(field, value)]), "{to}");
    assert_eq!(stub.version, 1);
    assert_eq!(stub.project, None, "{to}");
    assert_eq!(stub.created_at, T0);
    assert!(blocks_of(app, stub_id).is_empty(), "{to}");
    assert_eq!(stub.slug, slugify(to), "{to}");

    // The stub has its entry `item_create` in the same transaction as the item.
    let rows = history(app);
    let own = rows
        .iter()
        .find(|row| row.operation == "item_create" && row.item_id == Some(item.id))
        .unwrap_or_else(|| panic!("no item_create for {}", item.id));
    let entry = rows
        .iter()
        .find(|row| row.operation == "item_create" && row.item_id == Some(stub_id))
        .unwrap_or_else(|| panic!("no item_create for the stub"));
    assert_eq!(entry.seq, own.seq);
    assert!(entry.before.is_none());
    assert_eq!(entry.after.as_ref().unwrap()["entity"], json!("item"));
}

#[test]
fn an_argument_that_is_not_valid_gives_invalid_argument_with_the_field() {
    let app = open(config());
    let cases: Vec<(CreateItemRequest, &str)> = vec![
        (request(Kind::Task, "   \n"), "title"),
        (
            with_project(request(Kind::Task, "Project"), "no-such-project"),
            "project",
        ),
        (
            with_status(request(Kind::Task, "Status"), "Later"),
            "status",
        ),
        (
            with_status(request(Kind::Task, "Status"), "Active"),
            "status",
        ),
        (with_slug(request(Kind::Task, "Slug"), "Not Valid"), "slug"),
        (with_slug(request(Kind::Task, "Slug"), "-notes"), "slug"),
        (with_slug(request(Kind::Task, "Slug"), ""), "slug"),
        (
            with_fields(request(Kind::Task, "Fields"), &[("nope", json!(1))]),
            "fields.nope",
        ),
        (
            with_fields(request(Kind::Task, "Fields"), &[("priority", json!(3))]),
            "fields.priority",
        ),
        (
            with_fields(request(Kind::Plan, "Fields"), &[("phase", json!("two"))]),
            "fields.phase",
        ),
    ];
    for (request, field) in cases {
        let error = create(&app, &Caller::Human, request).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument, "{field}");
        assert_eq!(error.details, json!({ "field": field }), "{field}");
        assert!(!error.message.is_empty(), "{field}");
    }
    // Nothing changes.
    assert!(item_ids(&app).is_empty());
    assert!(history(&app).is_empty());
}

#[test]
fn a_slug_that_is_taken_gives_the_error_with_a_free_suggestion() {
    let app = open(config());
    let first = create(
        &app,
        &Caller::Human,
        with_slug(request(Kind::Task, "One"), "notes"),
    )
    .unwrap();
    assert_eq!(first.slug, "notes");

    let error = create(
        &app,
        &Caller::Human,
        with_slug(request(Kind::Task, "Two"), "notes"),
    )
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(
        error.details,
        json!({ "field": "slug", "suggestion": "notes-2", "project": null })
    );

    // Another kind of the same scope refuses the slug too: a slug is unique in one scope,
    // in each kind.
    let error = create(
        &app,
        &Caller::Human,
        with_slug(request(Kind::Plan, "Plan"), "notes"),
    )
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(error.details["field"], json!("slug"));

    // The same title twice: the slug of the title is taken, and the error offers the suffix.
    create(&app, &Caller::Human, request(Kind::Task, "Same title")).unwrap();
    let error = create(&app, &Caller::Human, request(Kind::Task, "Same title")).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(
        error.details,
        json!({ "field": "slug", "suggestion": "same-title-2", "project": null })
    );

    // The suggestion is a slug that is free.
    create(
        &app,
        &Caller::Human,
        with_slug(request(Kind::Task, "Three"), "same-title-2"),
    )
    .unwrap();
    let error = create(
        &app,
        &Caller::Human,
        with_slug(request(Kind::Task, "Four"), "same-title"),
    )
    .unwrap_err();
    assert_eq!(error.details["suggestion"], json!("same-title-3"));
}

#[test]
fn two_projects_accept_the_same_slug_and_one_project_refuses_it_in_two_kinds() {
    let app = open(two_projects());

    let in_nazarick = create(
        &app,
        &Caller::Human,
        with_project(
            with_slug(request(Kind::Doc, "List"), "todo-list"),
            "nazarick",
        ),
    )
    .unwrap();
    let in_sample_app = create(
        &app,
        &Caller::Human,
        with_project(
            with_slug(request(Kind::Doc, "List"), "todo-list"),
            "sample_app",
        ),
    )
    .unwrap();
    assert_eq!(in_nazarick.slug, "todo-list");
    assert_eq!(in_sample_app.slug, "todo-list");
    assert_ne!(in_nazarick.id, in_sample_app.id);

    // The project `nazarick` has the slug: another kind of that project refuses it, and
    // the error names the project and a slug that is free there.
    let error = create(
        &app,
        &Caller::Human,
        with_project(
            with_slug(request(Kind::Task, "Task"), "todo-list"),
            "nazarick",
        ),
    )
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(
        error.details,
        json!({ "field": "slug", "suggestion": "todo-list-2", "project": "nazarick" })
    );
    assert_eq!(
        error.message,
        "The slug `todo-list` is the slug of an item of the project `nazarick`. The slug \
         `todo-list-2` is free."
    );

    // Nothing changed for the base: the two items are there.
    assert_eq!(item_ids(&app).len(), 2);
}

#[test]
fn a_relation_that_is_not_valid_gives_the_field_relations_and_the_index() {
    let app = open(config());
    // The first item of the database gets the id 1: the relation points to the item itself.
    let error = create(
        &app,
        &Caller::Human,
        with_relations(
            request(Kind::Task, "Itself"),
            vec![relation("see-also", "1")],
        ),
    )
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(error.details, json!({ "field": "relations", "index": 0 }));
    // The item is not there: the write is one transaction.
    assert!(item_ids(&app).is_empty());
    assert!(history(&app).is_empty());

    // The plan and another task exist.
    create(&app, &Caller::Human, request(Kind::Plan, "First plan")).unwrap();
    let other = create(&app, &Caller::Human, request(Kind::Task, "Other task")).unwrap();

    // The index is the index in the list, and the first error stops the write.
    let error = create(
        &app,
        &Caller::Human,
        with_relations(
            request(Kind::Task, "Bad target"),
            vec![
                relation("has-plan", "first-plan"),
                relation("has-plan", "no-such-plan"),
                relation("see-also", "1"),
            ],
        ),
    )
    .unwrap_err();
    assert_eq!(error.details, json!({ "field": "relations", "index": 1 }));

    // An unknown relation type.
    let error = create(
        &app,
        &Caller::Human,
        with_relations(
            request(Kind::Task, "Bad type"),
            vec![relation("loves", "1")],
        ),
    )
    .unwrap_err();
    assert_eq!(error.details, json!({ "field": "relations", "index": 0 }));

    // A relation type that does not start from the kind of the item.
    let error = create(
        &app,
        &Caller::Human,
        with_relations(
            request(Kind::Memory, "Bad from"),
            vec![relation("has-plan", "first-plan")],
        ),
    )
    .unwrap_err();
    assert_eq!(error.details, json!({ "field": "relations", "index": 0 }));

    // A relation type that does not point to the kind of the target.
    let error = create(
        &app,
        &Caller::Human,
        with_relations(
            request(Kind::Task, "Bad to"),
            vec![relation("has-plan", &other.id.to_string())],
        ),
    )
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(error.details, json!({ "field": "relations", "index": 0 }));

    // A relation that exists is not an error. The list names it twice: the item has it one
    // time, with one entry in the history.
    let before = history(&app)
        .iter()
        .filter(|row| row.operation == "relation_add")
        .count();
    let twice = create(
        &app,
        &Caller::Human,
        with_relations(
            request(Kind::Task, "Twice"),
            vec![
                relation("see-also", &other.id.to_string()),
                relation("see-also", &other.id.to_string()),
            ],
        ),
    )
    .unwrap();
    assert_eq!(twice.relations.len(), 1);
    assert_eq!(twice.relations[0].other.id, other.id);
    let added = history(&app)
        .iter()
        .filter(|row| row.operation == "relation_add")
        .count();
    assert_eq!(added, before + 1);
    assert_eq!(item_ids(&app).len(), 3);
}

#[test]
fn the_history_has_item_create_and_one_block_insert_per_block_in_one_transaction() {
    let app = open(config());
    let plan = create(&app, &Caller::Human, request(Kind::Plan, "First plan")).unwrap();
    let before = history(&app).len();
    let item = create(
        &app,
        &Caller::Human,
        with_markdown(
            with_relations(
                request(Kind::Task, "With history"),
                vec![relation("has-plan", "first-plan")],
            ),
            "One.\n\nTwo.",
        ),
    )
    .unwrap();

    // The history is the newest entry first: the four entries of the item come first.
    let all = history(&app);
    assert_eq!(all.len(), before + 4);
    let rows: Vec<HistoryRow> = all[..4].to_vec();
    assert_eq!(rows.len(), 4);
    assert_eq!(
        rows.iter()
            .map(|row| row.operation.as_str())
            .collect::<Vec<_>>(),
        [
            "relation_add",
            "block_insert",
            "block_insert",
            "item_create"
        ]
    );
    assert!(rows.iter().all(|row| row.seq == rows[0].seq));
    assert!(rows.iter().all(|row| row.item_id == Some(item.id)));
    assert!(rows.iter().all(|row| row.at == T0));
    assert!(rows.iter().all(|row| row.before.is_none()));
    assert!(rows.iter().all(|row| {
        row.after
            .as_ref()
            .is_some_and(|after| after["state"].is_object())
    }));
    let entities: Vec<&str> = rows
        .iter()
        .map(|row| row.after.as_ref().unwrap()["entity"].as_str().unwrap())
        .collect();
    assert_eq!(entities, ["relation", "block", "block", "item"]);

    // In the order of the application.
    let created = &rows[3];
    assert_eq!(created.block_id, None);
    assert_eq!(
        created.after.as_ref().unwrap()["state"]["id"],
        json!(item.id)
    );
    assert_eq!(rows[2].block_id, Some(item.blocks[0].id.clone()));
    assert_eq!(rows[1].block_id, Some(item.blocks[1].id.clone()));
    let added = &rows[0];
    assert_eq!(added.block_id, None);
    assert_eq!(
        added.after.as_ref().unwrap()["state"],
        json!({ "from": item.id, "type": "has-plan", "to": plan.id })
    );

    // The creation of the plan is another transaction.
    assert!(all[4..].iter().all(|row| row.seq != rows[0].seq));

    // The time of the write is the time of the clock.
    app.clock.set(T1);
    let later = create(&app, &Caller::Human, request(Kind::Task, "Later")).unwrap();
    assert_eq!(later.created_at, T1);
    assert_eq!(later.updated_at, T1);
    assert_eq!(history(&app)[0].operation, "item_create");
    assert_eq!(history(&app)[0].at, T1);
}
