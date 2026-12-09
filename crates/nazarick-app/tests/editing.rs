//! The integration tests of the diff of the file of an edit (the plan of phase 10).

mod common;

#[path = "common/item_writes.rs"]
mod writes;

use common::{App, config, open, two_projects};
use nazarick_app::caller::Caller;
use nazarick_app::dto::{
    CreateItemRequest, GetItemRequest, GetItemResponse, InsertPoint, ItemAtVersionRequest,
    ItemFormat, ItemFull, Operation, UpdateItemRequest,
};
use nazarick_app::editing::{
    EMPTY_TITLE, diff_item_file, parse_edit_file, plan_new, render_edit_template,
    render_new_template,
};
use nazarick_core::model::{Kind, Status};
use serde_json::json;
use writes::create_page;

/// The Markdown of a page of three paragraphs.
const THREE: &str = "A.\n\nB.\n\nC.";

/// An item `notes` of the kind `memory` with the page `markdown`, with its page.
fn item_with_page(markdown: &str) -> (App, ItemFull) {
    let app = open(config());
    let created = create_page(&app, markdown);
    let item = full(&app, &created.id.to_string());
    (app, item)
}

/// The item `item` (its id) with its blocks.
fn full(app: &App, item: &str) -> ItemFull {
    match app
        .use_cases
        .get_item(
            &Caller::HUMAN,
            GetItemRequest {
                item: item.to_string(),
                format: ItemFormat::Blocks,
                history: false,
                project: None,
            },
        )
        .unwrap()
    {
        GetItemResponse::Full(item) => item,
        GetItemResponse::Markdown { .. } => panic!("The format `blocks` gave `markdown`."),
    }
}

/// The plan for the file that `change` makes from the template of `item`.
fn plan(item: &ItemFull, change: impl FnOnce(String) -> String) -> nazarick_app::editing::EditPlan {
    let text = change(render_edit_template(item));
    let parsed = parse_edit_file(&text).expect("the file of the edit parses");
    diff_item_file(parsed, item.clone(), None)
}

/// The line of the id of the block `index` of `item`, with the line break: the marker of
/// the flavor `plain`.
fn marker(item: &ItemFull, index: usize) -> String {
    format!("<!-- nz:{} -->\n", item.blocks[index].id)
}

/// The names of the operations of `plan`.
fn names(plan: &nazarick_app::editing::EditPlan) -> Vec<&'static str> {
    plan.ops.iter().map(Operation::name).collect()
}

/// The id of the block of the first operation.
fn block_id(plan: &nazarick_app::editing::EditPlan) -> String {
    match &plan.ops[0] {
        Operation::ReplaceBlock { block_id, .. } | Operation::DeleteBlock { block_id } => {
            block_id.0.clone()
        }
        other => panic!("The operation is not on a block: {other:?}"),
    }
}

/// The insertion point and the Markdown of the only `insert_blocks` of `plan`.
fn insertion(plan: &nazarick_app::editing::EditPlan) -> (InsertPoint, String) {
    assert_eq!(names(plan), ["insert_blocks"], "{plan:?}");
    match &plan.ops[0] {
        Operation::InsertBlocks { after, markdown } => (after.clone(), markdown.clone()),
        other => panic!("The operation is not an insertion: {other:?}"),
    }
}

#[test]
fn the_same_file_gives_no_operation() {
    let (_app, item) = item_with_page(THREE);
    let plan = plan(&item, |text| text);
    assert!(plan.is_empty(), "{plan:?}");
    assert!(plan.notes.is_empty(), "{plan:?}");
}

#[test]
fn one_changed_paragraph_gives_one_replace_block_and_the_id_stays() {
    let (_app, item) = item_with_page(THREE);
    let plan = plan(&item, |text| text.replacen("B.\n", "B changed.\n", 1));
    assert_eq!(names(&plan), ["replace_block"]);
    assert_eq!(block_id(&plan), item.blocks[1].id.0);
    assert!(plan.notes.is_empty(), "{plan:?}");
}

#[test]
fn one_paragraph_more_at_the_end_gives_one_insert_blocks_after_end() {
    let (_app, item) = item_with_page(THREE);
    let plan = plan(&item, |text| format!("{text}\nD.\n"));
    assert_eq!(insertion(&plan), (InsertPoint::End, "D.\n".to_string()));
}

#[test]
fn one_paragraph_more_in_the_middle_gives_one_insert_blocks_after_the_block_before() {
    let (_app, item) = item_with_page(THREE);
    let plan = plan(&item, |text| {
        text.replacen(
            &marker(&item, 0),
            &format!("{}\nNew.\n\n", marker(&item, 0)),
            1,
        )
    });
    let (after, markdown) = insertion(&plan);
    assert_eq!(after, InsertPoint::After(item.blocks[0].id.clone()));
    assert_eq!(markdown, "New.\n");
}

#[test]
fn three_paragraphs_more_in_the_middle_give_one_insert_blocks() {
    let (_app, item) = item_with_page("# Title\n\nFirst.\n\n## Part two\n\nSecond.");
    let plan = plan(&item, |text| {
        text.replacen(
            &marker(&item, 2),
            &format!("{}\nP1.\n\nP2.\n\nP3.\n\n", marker(&item, 2)),
            1,
        )
    });
    let (after, markdown) = insertion(&plan);
    assert_eq!(after, InsertPoint::After(item.blocks[2].id.clone()));
    assert_eq!(markdown, "P1.\n\nP2.\n\nP3.\n");
}

#[test]
fn one_paragraph_less_gives_one_delete_block() {
    let (_app, item) = item_with_page(THREE);
    let plan = plan(&item, |text| {
        text.replace(&format!("B.\n{}", marker(&item, 1)), "")
    });
    assert_eq!(names(&plan), ["delete_block"]);
    assert_eq!(block_id(&plan), item.blocks[1].id.0);
}

#[test]
fn a_block_that_moved_gives_one_delete_block_and_one_insert_blocks() {
    let (_app, item) = item_with_page(THREE);
    // The page `C. A. B.`: the block C is now first.
    let c = format!("C.\n{}", marker(&item, 2));
    let plan = plan(&item, |text| {
        let text = text.replace(&format!("\n\n{c}"), "");
        let first = text.find("---\n").expect("the start of the frontmatter");
        let body = first
            + 4
            + text[first + 4..]
                .find("---\n")
                .expect("the end of the frontmatter")
            + 4;
        format!("{}{c}\n\n{}", &text[..body], &text[body..])
    });
    assert_eq!(names(&plan), ["delete_block", "insert_blocks"], "{plan:?}");
    assert_eq!(block_id(&plan), item.blocks[2].id.0);
    let Operation::InsertBlocks { after, markdown } = &plan.ops[1] else {
        panic!("The second operation is not an insertion.");
    };
    assert_eq!(after, &InsertPoint::Start);
    assert_eq!(markdown, "C.\n");
    assert_eq!(plan.notes, ["a block that moved gets a new id"]);
}

#[test]
fn a_new_paragraph_with_the_text_of_an_old_paragraph_is_the_same_block() {
    // The marker of the block B is gone: the file has B without an id.
    let (_app, item) = item_with_page(THREE);
    let plan = plan(&item, |text| text.replace(&marker(&item, 1), ""));
    assert!(plan.is_empty(), "{plan:?}");
    assert!(plan.notes.is_empty(), "{plan:?}");
}

#[test]
fn a_block_without_an_id_with_a_text_that_no_old_block_has_is_new() {
    let (_app, item) = item_with_page(THREE);
    // The marker of B is gone and its text changed: B is not in the file, and the block is new.
    let plan = plan(&item, |text| {
        text.replace(&format!("B.\n{}", marker(&item, 1)), "B changed.\n")
    });
    assert_eq!(names(&plan), ["delete_block", "insert_blocks"], "{plan:?}");
    assert_eq!(block_id(&plan), item.blocks[1].id.0);
}

#[test]
fn the_frontmatter_gives_one_operation_for_each_key_and_a_note_for_the_others() {
    let app = open(config());
    let created = app
        .use_cases
        .create_item(
            &Caller::HUMAN,
            CreateItemRequest {
                kind: Kind::Ticket,
                title: "Old title".to_string(),
                project: None,
                status: None,
                slug: Some("old-slug".to_string()),
                tags: Some(vec!["alpha".to_string()]),
                fields: Some(
                    serde_json::from_value(json!({"key": "NAZ-1", "url": "https://example.com/1"}))
                        .unwrap(),
                ),
                markdown: Some(THREE.to_string()),
                relations: None,
                gate: None,
            },
        )
        .unwrap();
    let item = full(&app, &created.id.to_string());
    let changed = plan(&item, |text| {
        text.replace("title: Old title\n", "title: New title\n")
            .replace("slug: old-slug\n", "slug: new-slug\n")
            .replace("status: Active\n", "status: Done\n")
            .replace("tags: [alpha]", "tags: [alpha, beta]")
            .replace("  key: \"NAZ-1\"", "  key: \"NAZ-2\"\n  state: open")
            .replace(&format!("id: {}\n", item.id), "id: 999\n")
            .replace(&format!("\nversion: {}\n", item.version), "\nversion: 99\n")
    });
    assert_eq!(
        names(&changed),
        [
            "set_title",
            "set_slug",
            "set_status",
            "set_tags",
            "set_fields"
        ]
    );
    assert_eq!(
        changed.notes,
        [
            "id does not change in edit",
            "version does not change in edit"
        ]
    );
    assert_eq!(
        changed.ops,
        vec![
            Operation::SetTitle {
                title: "New title".to_string()
            },
            Operation::SetSlug {
                slug: "new-slug".to_string()
            },
            Operation::SetStatus {
                status: Status("Done".to_string())
            },
            Operation::SetTags {
                tags: vec!["alpha".to_string(), "beta".to_string()]
            },
            Operation::SetFields {
                fields: serde_json::from_value(json!({"key": "NAZ-2", "state": "open"})).unwrap()
            },
        ]
    );
    // A removed field gives `null`.
    let removed = plan(&item, |text| {
        text.replace("  url: https://example.com/1\n", "")
    });
    assert_eq!(names(&removed), ["set_fields"]);
    assert_eq!(
        removed.ops,
        vec![Operation::SetFields {
            fields: serde_json::from_value(json!({"url": null})).unwrap()
        }]
    );
}

#[test]
fn a_change_of_a_gap_gives_the_note_and_no_operation() {
    let (_app, item) = item_with_page("- One\n- Two");
    // The list items have the gap `newline`; an empty line between them gives `blank`.
    let plan = plan(&item, |text| text.replacen("- Two", "\n- Two", 1));
    assert!(plan.is_empty(), "{plan:?}");
    assert_eq!(plan.notes, ["gap changes do not apply"]);
}

#[test]
fn the_item_at_a_version_is_the_state_before_the_update() {
    let (app, item) = item_with_page(THREE);
    let id = item.id;
    let first = app
        .use_cases
        .update_item(
            &Caller::HUMAN,
            UpdateItemRequest {
                id,
                expected_version: 1,
                ops: vec![
                    Operation::SetTitle {
                        title: "New title".to_string(),
                    },
                    Operation::DeleteBlock {
                        block_id: item.blocks[0].id.clone(),
                    },
                ],
            },
        )
        .unwrap();
    assert_eq!(first.version, 2);
    app.use_cases
        .update_item(
            &Caller::HUMAN,
            UpdateItemRequest {
                id,
                expected_version: 2,
                ops: vec![Operation::SetTitle {
                    title: "Last title".to_string(),
                }],
            },
        )
        .unwrap();

    let request = |version: i64| ItemAtVersionRequest {
        item: id.to_string(),
        version,
        project: None,
    };
    let base = app.use_cases.item_at_version(request(1)).unwrap();
    assert_eq!(base.version, 1);
    assert_eq!(base.title, "notes");
    assert_eq!(base.blocks.len(), 3);
    assert_eq!(base.blocks[0].id, item.blocks[0].id);
    let base = app.use_cases.item_at_version(request(2)).unwrap();
    assert_eq!(base.title, "New title");
    assert_eq!(base.blocks.len(), 2);
    // The current version is the current item; an unknown version gives `not_found`.
    let current = app.use_cases.item_at_version(request(3)).unwrap();
    assert_eq!(current.title, "Last title");
    let error = app.use_cases.item_at_version(request(9)).unwrap_err();
    assert_eq!(error.code, nazarick_core::error::ErrorCode::NotFound);
}

#[test]
fn the_item_at_a_version_takes_the_project_of_a_slug() {
    let app = open(two_projects());
    let make = |project: &str| {
        app.use_cases
            .create_item(
                &Caller::HUMAN,
                CreateItemRequest {
                    kind: Kind::Memory,
                    title: "notes".to_string(),
                    project: Some(project.to_string()),
                    status: None,
                    slug: Some("notes".to_string()),
                    tags: None,
                    fields: None,
                    markdown: Some("One.".to_string()),
                    relations: None,
                    gate: None,
                },
            )
            .unwrap()
    };
    let in_nazarick = make("nazarick");
    let in_sample_app = make("sample_app");
    for item in [&in_nazarick, &in_sample_app] {
        app.use_cases
            .update_item(
                &Caller::HUMAN,
                UpdateItemRequest {
                    id: item.id,
                    expected_version: 1,
                    ops: vec![Operation::SetTitle {
                        title: format!("New title of {}", item.id),
                    }],
                },
            )
            .unwrap();
    }
    let request = |project: &str| ItemAtVersionRequest {
        item: "notes".to_string(),
        version: 1,
        project: Some(project.to_string()),
    };

    // The slug with `project` gives the item of that project.
    let base = app
        .use_cases
        .item_at_version(request("sample_app"))
        .unwrap();
    assert_eq!(base.id, in_sample_app.id);
    assert_eq!(base.version, 1);
    assert_eq!(base.title, "notes");
    let base = app.use_cases.item_at_version(request("nazarick")).unwrap();
    assert_eq!(base.id, in_nazarick.id);

    // The slug alone is in two projects, and a project that does not have it gives
    // `not_found`.
    let error = app
        .use_cases
        .item_at_version(ItemAtVersionRequest {
            item: "notes".to_string(),
            version: 1,
            project: None,
        })
        .unwrap_err();
    assert_eq!(error.code, nazarick_core::error::ErrorCode::InvalidArgument);
    assert_eq!(error.details["candidates"].as_array().unwrap().len(), 2);
    let error = app
        .use_cases
        .item_at_version(request("journal"))
        .unwrap_err();
    assert_eq!(error.code, nazarick_core::error::ErrorCode::NotFound);
    assert_eq!(
        error.message,
        "item not found: notes in the project journal"
    );
}

#[test]
fn with_a_base_the_changes_that_came_after_the_file_stay() {
    let (app, item) = item_with_page(THREE);
    let id = item.id;
    let base = full(&app, &id.to_string());
    let template = render_edit_template(&base);
    // The file changes A and removes C.
    let file = template
        .replacen("A.\n", "A changed.\n", 1)
        .replace(&format!("C.\n{}", marker(&base, 2)), "");
    // Another call appends D and changes B.
    app.use_cases
        .update_item(
            &Caller::HUMAN,
            UpdateItemRequest {
                id,
                expected_version: 1,
                ops: vec![
                    Operation::ReplaceBlock {
                        block_id: base.blocks[1].id.clone(),
                        markdown: "B other.".to_string(),
                    },
                    Operation::InsertBlocks {
                        after: InsertPoint::End,
                        markdown: "D.".to_string(),
                    },
                ],
            },
        )
        .unwrap();
    let current = full(&app, &id.to_string());

    let parsed = parse_edit_file(&file).unwrap();
    let plan = diff_item_file(parsed, current.clone(), Some(&base));

    assert_eq!(names(&plan), ["delete_block", "replace_block"], "{plan:?}");
    let ops = vec![
        Operation::DeleteBlock {
            block_id: base.blocks[2].id.clone(),
        },
        Operation::ReplaceBlock {
            block_id: base.blocks[0].id.clone(),
            markdown: "A changed.".to_string(),
        },
    ];
    assert_eq!(plan.ops, ops, "{plan:?}");
    let added = current.blocks[3].id.0.as_str();
    // The file does not change B: the change of the other call stays without a note.
    assert_eq!(
        plan.notes,
        [format!("block {added} was added in the meantime: it stays")]
    );

    // The same block in the file and in the other call: the other call stays, with the note.
    let parsed = parse_edit_file(&template.replacen("B.\n", "B file.\n", 1)).unwrap();
    let plan = diff_item_file(parsed, current.clone(), Some(&base));
    assert!(plan.is_empty(), "{plan:?}");
    let changed = base.blocks[1].id.0.as_str();
    assert_eq!(
        plan.notes,
        [
            format!("block {changed} changed in the meantime: the file does not change it"),
            format!("block {added} was added in the meantime: it stays"),
        ]
    );

    // A new block of the file goes after the last old block before it that still exists.
    let parsed = parse_edit_file(&template.replace(
        &marker(&base, 0),
        &format!("{}\nNew.\n\n", marker(&base, 0)),
    ))
    .unwrap();
    let plan = diff_item_file(parsed, current, Some(&base));
    assert_eq!(
        plan.ops,
        vec![Operation::InsertBlocks {
            after: InsertPoint::After(base.blocks[0].id.clone()),
            markdown: "New.\n".to_string(),
        }],
        "{plan:?}"
    );
}

#[test]
fn with_a_base_the_frontmatter_keeps_the_keys_changed_by_the_other_call() {
    let (app, item) = item_with_page(THREE);
    let id = item.id;
    let base = full(&app, &id.to_string());
    let file = render_edit_template(&base).replace("title: notes\n", "title: By the file\n");
    // Another call changes the slug only.
    app.use_cases
        .update_item(
            &Caller::HUMAN,
            UpdateItemRequest {
                id,
                expected_version: 1,
                ops: vec![Operation::SetSlug {
                    slug: "other-slug".to_string(),
                }],
            },
        )
        .unwrap();
    let current = full(&app, &id.to_string());

    let parsed = parse_edit_file(&file).unwrap();
    let plan = diff_item_file(parsed, current, Some(&base));
    assert_eq!(names(&plan), ["set_title"], "{plan:?}");

    // Another call changed the title: the change of the other call stays, with the note.
    let (app, item) = item_with_page(THREE);
    let id = item.id;
    let base = full(&app, &id.to_string());
    let file = render_edit_template(&base).replace("title: notes\n", "title: By the file\n");
    app.use_cases
        .update_item(
            &Caller::HUMAN,
            UpdateItemRequest {
                id,
                expected_version: 1,
                ops: vec![Operation::SetTitle {
                    title: "By the other".to_string(),
                }],
            },
        )
        .unwrap();
    let current = full(&app, &id.to_string());

    let parsed = parse_edit_file(&file).unwrap();
    let plan = diff_item_file(parsed, current, Some(&base));

    assert!(plan.is_empty(), "{plan:?}");
    assert_eq!(
        plan.notes,
        ["title changed in the meantime: the file does not change it"]
    );
}

#[test]
fn a_change_of_the_project_gives_set_project_and_no_note() {
    let (_app, item) = item_with_page(THREE);
    assert!(item.project.is_none());

    let added = plan(&item, |text| {
        text.replace("project: null\n", "project: nazarick\n")
    });

    assert_eq!(names(&added), ["set_project"], "{added:?}");
    assert_eq!(added.notes, Vec::<String>::new());
    assert_eq!(
        added.ops,
        vec![Operation::SetProject {
            project: "nazarick".to_string()
        }]
    );

    // An empty text removes the project.
    let (app, item) = item_with_page(THREE);
    let id = item.id;
    app.use_cases
        .update_item(
            &Caller::HUMAN,
            UpdateItemRequest {
                id,
                expected_version: 1,
                ops: vec![Operation::SetProject {
                    project: "nazarick".to_string(),
                }],
            },
        )
        .unwrap();
    let current = full(&app, &id.to_string());
    assert_eq!(current.project.as_deref(), Some("nazarick"));
    let removal = plan(&current, |text| {
        text.replace("project: nazarick\n", "project: null\n")
    });
    assert_eq!(
        removal.ops,
        vec![Operation::SetProject {
            project: String::new()
        }]
    );
    assert_eq!(removal.notes, Vec::<String>::new());

    // Another call changed the project: the change of the other call stays, with the note.
    let base = item;
    let file = render_edit_template(&base).replace("project: null\n", "project: By the file\n");
    let parsed = parse_edit_file(&file).unwrap();
    let plan = diff_item_file(parsed, current, Some(&base));
    assert!(plan.is_empty(), "{plan:?}");
    assert_eq!(
        plan.notes,
        ["project changed in the meantime: the file does not change it"]
    );
}

#[test]
fn new_takes_the_project_of_the_file() {
    let template = render_new_template(Kind::Memory, &Status("Initial".to_string()));
    assert!(template.contains("\nproject: null\n"), "{template}");
    // The title of the template is empty: the file gives it.
    let template = template.replacen("title:", "title: New note #", 1);

    let text = template.replace("project: null\n", "project: nazarick\n");
    let parsed = parse_edit_file(&text).unwrap();
    let request = plan_new(parsed, Kind::Memory).unwrap();
    assert_eq!(request.project.as_deref(), Some("nazarick"));

    // An empty text gives no project.
    let text = template.replace("project: null\n", "project: ''\n");
    let parsed = parse_edit_file(&text).unwrap();
    let request = plan_new(parsed, Kind::Memory).unwrap();
    assert_eq!(request.project, None);

    // The template without a change gives no project.
    let parsed = parse_edit_file(&template).unwrap();
    let request = plan_new(parsed, Kind::Memory).unwrap();
    assert_eq!(request.project, None);
}

#[test]
fn new_gives_the_request_of_create_item() {
    let template = render_new_template(Kind::Memory, &Status("Initial".to_string()));
    // The frontmatter with the status of the template, then an empty body.
    assert!(template.contains("\nstatus: Initial\n"), "{template}");
    assert!(template.ends_with("---\n\n"), "{template}");
    let text = format!("{template}First paragraph.\n\nSecond paragraph.\n").replacen(
        "title:",
        "title: New note #",
        1,
    );
    let parsed = parse_edit_file(&text).unwrap();
    let request = plan_new(parsed, Kind::Memory).unwrap();
    assert_eq!(request.kind, Kind::Memory);
    assert_eq!(request.title, "New note");
    assert_eq!(request.status, Some(Status("Initial".to_string())));
    assert_eq!(
        request.markdown.as_deref(),
        Some("First paragraph.\n\nSecond paragraph.\n")
    );
    assert_eq!(request.slug, None);
    // The empty title is an error.
    let parsed = parse_edit_file(&format!("{template}Body.\n")).unwrap();
    let error = plan_new(parsed, Kind::Memory).unwrap_err();
    assert_eq!(error.message, EMPTY_TITLE);
    assert_eq!(error.details["field"], "title");
}
