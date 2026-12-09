//! The integration tests of `get_item` (FR-34, the row "Reads" of the plan of phase 3).

mod common;

#[path = "common/item_writes.rs"]
mod writes;

use common::{App, T1, blocks_of, config, open, two_projects};
use nazarick_app::caller::Caller;
use nazarick_app::dto::{CreateItemRequest, GetItemRequest, GetItemResponse, ItemFormat, ItemFull};
use nazarick_core::error::ErrorCode;
use nazarick_core::model::{Identity, Kind};
use nazarick_store::ops;
use serde_json::json;
use writes::{
    THREE_BLOCKS, agent, delete, open_with_page, replace, set_title, update, update_item,
};

/// A request of `get_item` for the item `item`, with the format `blocks` and without the
/// history.
fn get(item: &str) -> GetItemRequest {
    GetItemRequest {
        item: item.to_string(),
        format: ItemFormat::Blocks,
        history: false,
        project: None,
    }
}

/// Reads the item `item` for the human: the full item with its blocks.
fn full(app: &App, item: &str) -> ItemFull {
    let GetItemResponse::Full(full) = app.use_cases.get_item(&Caller::HUMAN, get(item)).unwrap()
    else {
        panic!("the format `blocks` gives the full item");
    };
    full
}

/// Creates an item of the kind `kind` with the slug `slug` and the page `markdown` for the
/// caller `caller`, in the project `project`.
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

/// An agent that only reads. Its identity is by hand: no token, and no row in the database.
fn reader(id: i64, name: &str, branch: &str, gate: &str) -> Caller {
    Caller::agent(Identity {
        id,
        name: name.to_string(),
        workspace: "ws-naz".to_string(),
        project: None,
        branch: Some(branch.to_string()),
        gate: Some(gate.to_string()),
    })
}

#[test]
fn an_item_is_readable_by_its_id_and_by_its_slug() {
    let (app, created) = open_with_page(THREE_BLOCKS);

    let by_id = full(&app, &created.id.to_string());
    let by_slug = full(&app, "notes");

    assert_eq!(by_id, created);
    assert_eq!(by_slug, created);
    assert_eq!(by_id.id, created.id);
    assert_eq!(by_id.kind, Kind::Memory);
    assert_eq!(by_id.blocks.len(), 3);
    assert_eq!(by_id.history, None);
}

/// Creates an item of the kind `kind` with the slug `slug` and the project `project`, for
/// the human, with the page `One.`.
fn create_in(app: &App, kind: Kind, slug: &str, project: Option<&str>) -> ItemFull {
    app.use_cases
        .create_item(
            &Caller::HUMAN,
            CreateItemRequest {
                kind,
                title: slug.to_string(),
                project: project.map(str::to_string),
                status: None,
                slug: Some(slug.to_string()),
                tags: None,
                fields: None,
                markdown: Some("One.".to_string()),
                relations: None,
                gate: None,
            },
        )
        .unwrap()
}

#[test]
fn a_slug_in_one_project_gives_the_item_of_that_project() {
    let app = open(two_projects());
    let item = create_in(&app, Kind::Doc, "todo-list", Some("nazarick"));

    assert_eq!(full(&app, "todo-list").id, item.id);
}

#[test]
fn a_slug_in_two_projects_gives_invalid_argument_with_the_candidates() {
    let app = open(two_projects());
    let first = create_in(&app, Kind::Doc, "todo-list", Some("nazarick"));
    let second = create_in(&app, Kind::Memory, "todo-list", Some("sample_app"));

    let error = app
        .use_cases
        .get_item(&Caller::HUMAN, get("todo-list"))
        .unwrap_err();

    assert_eq!(error.code, ErrorCode::InvalidArgument, "{}", error.message);
    assert_eq!(
        error.details,
        json!({
            "field": "item",
            "candidates": [
                { "id": first.id, "project": "nazarick" },
                { "id": second.id, "project": "sample_app" },
            ],
        })
    );
    assert_eq!(
        error.message,
        format!(
            "The slug `todo-list` is the slug of 2 items: #{} (project nazarick), #{} \
             (project sample_app). Give the argument `project` to choose one.",
            first.id, second.id
        )
    );
}

#[test]
fn the_argument_project_gives_the_item_of_that_project() {
    let app = open(two_projects());
    let first = create_in(&app, Kind::Doc, "todo-list", Some("nazarick"));
    let second = create_in(&app, Kind::Memory, "todo-list", Some("sample_app"));

    for (project, expected) in [("nazarick", &first), ("sample_app", &second)] {
        let request = GetItemRequest {
            project: Some(project.to_string()),
            ..get("todo-list")
        };
        let GetItemResponse::Full(found) = app.use_cases.get_item(&Caller::HUMAN, request).unwrap()
        else {
            panic!("the format `blocks` gives the full item");
        };
        assert_eq!(found.id, expected.id, "{project}");
    }

    // A project that does not have the slug gives `not_found`, and the message names the
    // project. A text with spaces only is the same as no argument.
    let request = GetItemRequest {
        project: Some("journal".to_string()),
        ..get("todo-list")
    };
    let error = app.use_cases.get_item(&Caller::HUMAN, request).unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    assert_eq!(
        error.details,
        json!({ "what": "item", "id": "todo-list", "project": "journal" })
    );
    assert_eq!(
        error.message,
        "item not found: todo-list in the project journal"
    );
    let request = GetItemRequest {
        project: Some("  ".to_string()),
        ..get("todo-list")
    };
    let error = app.use_cases.get_item(&Caller::HUMAN, request).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);

    // With an id, the project has no effect.
    let request = GetItemRequest {
        project: Some("journal".to_string()),
        ..get(&first.id.to_string())
    };
    assert_eq!(full(&app, &first.id.to_string()).id, first.id);
    let GetItemResponse::Full(found) = app.use_cases.get_item(&Caller::HUMAN, request).unwrap()
    else {
        panic!("the format `blocks` gives the full item");
    };
    assert_eq!(found.id, first.id);
}

#[test]
fn a_slug_with_no_project_and_in_a_project_gives_two_candidates() {
    let app = open(two_projects());
    let without_project = create_in(&app, Kind::Doc, "todo-list", None);
    let in_project = create_in(&app, Kind::Doc, "todo-list", Some("nazarick"));

    let error = app
        .use_cases
        .get_item(&Caller::HUMAN, get("todo-list"))
        .unwrap_err();

    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(
        error.details["candidates"],
        json!([
            { "id": without_project.id, "project": null },
            { "id": in_project.id, "project": "nazarick" },
        ])
    );
    assert!(
        error
            .message
            .contains(&format!("#{} (no project)", without_project.id)),
        "{}",
        error.message
    );

    // The scope with no project has no name: the caller uses the id of the item.
    let request = GetItemRequest {
        project: Some("nazarick".to_string()),
        ..get("todo-list")
    };
    let GetItemResponse::Full(found) = app.use_cases.get_item(&Caller::HUMAN, request).unwrap()
    else {
        panic!("the format `blocks` gives the full item");
    };
    assert_eq!(found.id, in_project.id);
}

#[test]
fn an_unknown_item_is_not_found_by_its_id_and_by_its_slug() {
    let app = open(config());

    for item in ["424242", "no-such-slug"] {
        let error = app
            .use_cases
            .get_item(&Caller::HUMAN, get(item))
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound, "{item}");
    }
}

#[test]
fn the_history_is_present_newest_first_only_when_it_is_asked() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    app.clock.set(T1);
    update_item(&app, created.id, vec![set_title("Changed")]).unwrap();

    let request = GetItemRequest {
        history: true,
        project: None,
        ..get(&created.id.to_string())
    };
    let GetItemResponse::Full(full) = app.use_cases.get_item(&Caller::HUMAN, request).unwrap()
    else {
        panic!("the format `blocks` gives the full item");
    };
    let entries = full.history.expect("the history is present");

    assert_eq!(entries[0].at, T1);
    assert_eq!(entries[0].operation, ops::SET_TITLE);
    assert!(
        entries.windows(2).all(|pair| pair[0].entry > pair[1].entry),
        "the newest entry is first"
    );
    assert_eq!(entries.last().unwrap().operation, ops::ITEM_CREATE);
}

#[test]
fn the_format_markdown_gives_one_text_with_the_id_of_each_block() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    let blocks = blocks_of(&app, created.id);
    assert_eq!(blocks.len(), 3, "a heading and two paragraphs");
    let request = GetItemRequest {
        format: ItemFormat::Markdown,
        ..get("notes")
    };

    let GetItemResponse::Markdown { item, markdown, .. } =
        app.use_cases.get_item(&Caller::HUMAN, request).unwrap()
    else {
        panic!("the format `markdown` gives the item and the text");
    };

    assert_eq!(item.id, created.id);
    assert_eq!(
        markdown,
        format!(
            "# Title\n<!-- nz:{} -->\n\nFirst paragraph.\n<!-- nz:{} -->\n\nSecond paragraph.\n<!-- nz:{} -->\n",
            blocks[0].id.as_str(),
            blocks[1].id.as_str(),
            blocks[2].id.as_str()
        )
    );
    assert_eq!(
        markdown.matches("<!-- nz:").count(),
        3,
        "one marker line for each block"
    );
    assert_eq!(markdown.matches('^').count(), 0, "no inline marker");
}

#[test]
fn the_format_markdown_gives_the_history_newest_first_only_when_it_is_asked() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    app.clock.set(T1);
    update_item(&app, created.id, vec![set_title("Changed")]).unwrap();
    let request = |history| GetItemRequest {
        format: ItemFormat::Markdown,
        history,
        project: None,
        ..get(&created.id.to_string())
    };

    let answer = app
        .use_cases
        .get_item(&Caller::HUMAN, request(true))
        .unwrap();
    let GetItemResponse::Markdown {
        history: Some(entries),
        ..
    } = &answer
    else {
        panic!("the format `markdown` gives the item, the text and the history: {answer:?}");
    };
    // The creation of the item is an entry, and the write is the newest entry.
    assert_eq!(entries.last().unwrap().operation, ops::ITEM_CREATE);
    assert_eq!(entries[0].at, T1);
    assert_eq!(entries[0].operation, ops::SET_TITLE);
    assert!(
        entries.windows(2).all(|pair| pair[0].entry > pair[1].entry),
        "the newest entry is first"
    );
    // The history is the history of the format `blocks`.
    let blocks = GetItemRequest {
        history: true,
        project: None,
        ..get(&created.id.to_string())
    };
    let GetItemResponse::Full(full) = app.use_cases.get_item(&Caller::HUMAN, blocks).unwrap()
    else {
        panic!("the format `blocks` gives the full item");
    };
    assert_eq!(full.history.as_deref(), Some(entries.as_slice()));
    // The JSON of the answer has the history.
    let value = serde_json::to_value(&answer).unwrap();
    assert_eq!(
        value["history"].as_array().map(Vec::len),
        Some(entries.len())
    );

    // Without the request, the JSON of the answer has no key `history`: it has exactly the
    // row of the item and the Markdown of the page.
    let answer = app
        .use_cases
        .get_item(&Caller::HUMAN, request(false))
        .unwrap();
    let value = serde_json::to_value(&answer).unwrap();
    assert!(value.get("history").is_none());
    let mut keys: Vec<&str> = value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, ["item", "markdown"]);
}

#[test]
fn the_format_clean_gives_one_text_with_no_marker() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    let request = GetItemRequest {
        format: ItemFormat::Clean,
        ..get("notes")
    };

    let GetItemResponse::Markdown { item, markdown, .. } =
        app.use_cases.get_item(&Caller::HUMAN, request).unwrap()
    else {
        panic!("the format `clean` gives the item and the text");
    };

    assert_eq!(item.id, created.id);
    // The text of the three blocks with their gaps, and no marker line.
    assert_eq!(
        markdown,
        "# Title\n\nFirst paragraph.\n\nSecond paragraph.\n"
    );
    assert!(!markdown.contains("<!-- nz"), "no marker: {markdown}");
    // The JSON of the answer makes a round trip: the form is the form of `markdown`.
    let answer = GetItemResponse::Markdown {
        item,
        markdown,
        history: None,
    };
    let value = serde_json::to_value(&answer).unwrap();
    assert_eq!(
        serde_json::from_value::<GetItemResponse>(value).unwrap(),
        answer
    );
}

#[test]
fn the_format_clean_leaves_out_the_blocks_that_are_phantom_for_the_caller() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    // An agent on the branch `f1` with the gate `g1` changes the first paragraph: its block
    // gets the gate.
    let a = agent(&app, "a", "f1", Some("g1"));
    let written = app
        .use_cases
        .update_item(
            &a,
            update(
                created.id,
                created.version,
                vec![replace(&created.blocks[1].id, "By the agent.")],
            ),
        )
        .unwrap();
    assert!(
        written.blocks[1].phantom,
        "the block of the agent is phantom"
    );

    let clean = |reader: &Caller| {
        let request = GetItemRequest {
            format: ItemFormat::Clean,
            ..get("notes")
        };
        let GetItemResponse::Markdown { markdown, .. } =
            app.use_cases.get_item(reader, request).unwrap()
        else {
            panic!("the format `clean` gives the item and the text");
        };
        markdown
    };

    // The human has no branch and no gate: the block of the agent is not there.
    assert_eq!(clean(&Caller::HUMAN), "# Title\n\nSecond paragraph.\n");
    // An agent of another branch with another gate does not see it either.
    assert_eq!(
        clean(&reader(2, "b", "f2", "g2")),
        "# Title\n\nSecond paragraph.\n"
    );
    // The writer has the branch of the block and its gate: the block is there.
    assert_eq!(clean(&a), "# Title\n\nBy the agent.\n\nSecond paragraph.\n");
    // An agent on the branch of the origin of the block sees it.
    assert_eq!(
        clean(&reader(3, "c", "f1", "g2")),
        "# Title\n\nBy the agent.\n\nSecond paragraph.\n"
    );

    // A page that an agent with a gate writes has its gate on each block: the human gets
    // the empty text, and the agent gets the full page.
    let gated = create_as(&app, &a, Kind::Memory, "gated", None, THREE_BLOCKS);
    let id = gated.id.to_string();
    let clean = |reader: &Caller, item: &str| {
        let request = GetItemRequest {
            format: ItemFormat::Clean,
            ..get(item)
        };
        let GetItemResponse::Markdown { markdown, .. } =
            app.use_cases.get_item(reader, request).unwrap()
        else {
            panic!("the format `clean` gives the item and the text");
        };
        markdown
    };
    assert_eq!(clean(&Caller::HUMAN, &id), "");
    assert_eq!(
        clean(&a, &id),
        "# Title\n\nFirst paragraph.\n\nSecond paragraph.\n"
    );
}

#[test]
fn the_format_clean_gives_the_history_when_it_is_asked() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    app.clock.set(T1);
    update_item(&app, created.id, vec![set_title("Changed")]).unwrap();
    let request = |history| GetItemRequest {
        format: ItemFormat::Clean,
        history,
        ..get(&created.id.to_string())
    };

    let answer = app
        .use_cases
        .get_item(&Caller::HUMAN, request(true))
        .unwrap();
    let GetItemResponse::Markdown {
        history: Some(entries),
        ..
    } = &answer
    else {
        panic!("the format `clean` gives the item, the text and the history: {answer:?}");
    };
    assert_eq!(entries[0].at, T1);
    assert_eq!(entries[0].operation, ops::SET_TITLE);
    assert_eq!(entries.last().unwrap().operation, ops::ITEM_CREATE);

    // Without the request, the JSON of the answer has no key `history`.
    let answer = app
        .use_cases
        .get_item(&Caller::HUMAN, request(false))
        .unwrap();
    let value = serde_json::to_value(&answer).unwrap();
    assert!(value.get("history").is_none());
}

#[test]
fn a_deleted_item_is_readable_with_its_deleted_at() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    app.clock.set(T1);
    app.use_cases
        .delete_item(&Caller::HUMAN, delete(created.id, created.version))
        .unwrap();

    let by_slug = full(&app, "notes");

    assert_eq!(by_slug.deleted_at.as_deref(), Some(T1));
    assert_eq!(by_slug.blocks.len(), 3);
    assert_eq!(full(&app, &created.id.to_string()), by_slug);
}

#[test]
fn the_request_and_the_answer_read_their_json_forms() {
    let (app, created) = open_with_page(THREE_BLOCKS);

    let request: GetItemRequest = serde_json::from_value(json!({"item": "notes"})).unwrap();
    assert_eq!(request, get("notes"));
    let request: GetItemRequest =
        serde_json::from_value(json!({"item": "7", "format": "markdown", "history": true}))
            .unwrap();
    assert_eq!(request.format, ItemFormat::Markdown);
    assert!(request.history);
    let request: GetItemRequest =
        serde_json::from_value(json!({"item": "7", "format": "clean"})).unwrap();
    assert_eq!(request.format, ItemFormat::Clean);
    assert_eq!(
        serde_json::to_value(ItemFormat::Clean).unwrap(),
        json!("clean")
    );
    assert!(
        serde_json::from_value::<GetItemRequest>(json!({"item": "7", "other": 1})).is_err(),
        "a key that the request does not know is refused"
    );

    // The two forms of the answer make a round trip through JSON.
    let answer = app
        .use_cases
        .get_item(&Caller::HUMAN, get("notes"))
        .unwrap();
    let value = serde_json::to_value(&answer).unwrap();
    assert_eq!(value["blocks"].as_array().unwrap().len(), 3);
    assert!(value.get("markdown").is_none());
    assert_eq!(
        serde_json::from_value::<GetItemResponse>(value).unwrap(),
        answer
    );
    let request = GetItemRequest {
        format: ItemFormat::Markdown,
        ..get("notes")
    };
    let answer = app.use_cases.get_item(&Caller::HUMAN, request).unwrap();
    let value = serde_json::to_value(&answer).unwrap();
    assert_eq!(value["item"]["id"], json!(created.id));
    assert!(
        value["markdown"]
            .as_str()
            .is_some_and(|text| text.ends_with('\n'))
    );
    assert!(value.get("blocks").is_none());
    assert_eq!(
        serde_json::from_value::<GetItemResponse>(value.clone()).unwrap(),
        answer
    );

    // A key that the answer does not know is refused.
    let mut unknown = value;
    unknown["other"] = json!(1);
    assert!(
        serde_json::from_value::<GetItemResponse>(unknown).is_err(),
        "the format `markdown` refuses an unknown key"
    );
}

#[test]
fn the_flags_of_the_blocks_are_the_flags_of_the_reader() {
    let app = open(config());
    let a = agent(&app, "a", "f1", Some("g1"));
    let created = create_as(&app, &a, Kind::Task, "flags", None, "Text.");
    let item = created.id.to_string();
    assert!(created.blocks[0].phantom);

    let flags = |reader: &Caller| {
        let found = match app.use_cases.get_item(reader, get(&item)).unwrap() {
            GetItemResponse::Full(found) => found,
            other => panic!("the format `blocks` gives the full item: {other:?}"),
        };
        (found.blocks[0].phantom, found.blocks[0].phantom_for_you)
    };

    // The writer has the branch of the block and the gate of the block.
    assert_eq!(flags(&a), (true, false));
    // Another branch and another gate.
    assert_eq!(flags(&reader(2, "b", "f2", "g2")), (true, true));
    // The same branch.
    assert_eq!(flags(&reader(3, "c", "f1", "g2")), (true, false));
    // The human has no branch and no gate.
    assert_eq!(flags(&Caller::HUMAN), (true, true));
}

#[test]
fn the_two_formats_have_the_count_of_the_page() {
    let (app, created) = open_with_page(THREE_BLOCKS);
    let item = created.id.to_string();
    assert!(created.token_count > 0);

    let blocks = full(&app, &item);
    assert_eq!(blocks.token_count, created.token_count);

    let request = GetItemRequest {
        item,
        format: ItemFormat::Markdown,
        history: false,
        project: None,
    };
    let GetItemResponse::Markdown { item: row, .. } =
        app.use_cases.get_item(&Caller::HUMAN, request).unwrap()
    else {
        panic!("the format `markdown` gives the row of the item and the page");
    };
    assert_eq!(row.token_count, created.token_count);
}
