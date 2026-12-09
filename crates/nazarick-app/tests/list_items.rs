//! The integration tests of `list_items` (FR-33, the row "Reads" of the plan of phase 3).

mod common;

#[path = "common/item_writes.rs"]
mod writes;

use common::{App, config, labels, open};
use nazarick_app::caller::Caller;
use nazarick_app::dto::{
    CreateItemRequest, ItemFull, ItemRow, ListItemsRequest, RelatedTo, RelationInput, Sort,
    StatusFilter,
};
use nazarick_core::error::ErrorCode;
use nazarick_core::model::{ItemId, Kind, RelationType, Status};
use serde_json::json;
use writes::delete;

/// Creates an item for the human identity from the request `request`.
fn create(app: &App, request: CreateItemRequest) -> ItemFull {
    app.use_cases.create_item(&Caller::HUMAN, request).unwrap()
}

/// A request of a new item of the kind `kind` with the slug `slug` and the title `slug`: no
/// project, the first status of the kind, no tag, no field, no page and no relation.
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

/// The request with the project `project`.
fn in_project(mut request: CreateItemRequest, project: &str) -> CreateItemRequest {
    request.project = Some(project.to_string());
    request
}

/// The request with the status `status`.
fn with_status(mut request: CreateItemRequest, status: &str) -> CreateItemRequest {
    request.status = Some(Status(status.to_string()));
    request
}

/// The request with the title `title`.
fn titled(mut request: CreateItemRequest, title: &str) -> CreateItemRequest {
    request.title = title.to_string();
    request
}

/// The request with the tags `tags`.
fn with_tags(mut request: CreateItemRequest, tags: &[&str]) -> CreateItemRequest {
    request.tags = Some(labels(tags));
    request
}

/// The request with one relation of the type `type_` to the item `to`.
fn related(mut request: CreateItemRequest, type_: &str, to: ItemId) -> CreateItemRequest {
    request.relations = Some(vec![RelationInput {
        type_: RelationType(type_.to_string()),
        to: to.to_string(),
    }]);
    request
}

/// The request of `list_items` for the kind `kind`, with the defaults.
fn list(kind: Kind) -> ListItemsRequest {
    ListItemsRequest {
        kind,
        project: None,
        status: StatusFilter::Active,
        tags: None,
        related_to: None,
        limit: None,
        min_tokens: None,
        sort: Sort::UpdatedDesc,
    }
}

/// The items of the answer of `list_items` for the human identity.
fn rows(app: &App, request: ListItemsRequest) -> Vec<ItemRow> {
    app.use_cases
        .list_items(&Caller::HUMAN, request)
        .unwrap()
        .items
}

/// The slugs of the items of the answer, in the order of the answer.
fn slugs(app: &App, request: ListItemsRequest) -> Vec<String> {
    rows(app, request).into_iter().map(|row| row.slug).collect()
}

#[test]
fn the_project_keeps_the_items_of_the_project() {
    let app = open(config());
    create(&app, in_project(new(Kind::Memory, "in"), "nazarick"));
    create(&app, new(Kind::Memory, "out"));

    let request = ListItemsRequest {
        project: Some("nazarick".to_string()),
        ..list(Kind::Memory)
    };
    assert_eq!(slugs(&app, request), ["in"]);
    let request = ListItemsRequest {
        project: Some("other".to_string()),
        ..list(Kind::Memory)
    };
    assert_eq!(slugs(&app, request), Vec::<String>::new());
}

#[test]
fn active_leaves_out_the_deleted_items_and_the_archived_items() {
    let app = open(config());
    create(&app, new(Kind::Memory, "live"));
    create(&app, with_status(new(Kind::Memory, "archived"), "Archived"));
    let gone = create(&app, new(Kind::Memory, "deleted"));
    app.use_cases
        .delete_item(&Caller::HUMAN, delete(gone.id, gone.version))
        .unwrap();

    // `active` is the default.
    assert_eq!(slugs(&app, list(Kind::Memory)), ["live"]);
    let request = ListItemsRequest {
        status: StatusFilter::Active,
        ..list(Kind::Memory)
    };
    assert_eq!(slugs(&app, request), ["live"]);
}

#[test]
fn all_keeps_each_item_and_marks_the_deleted_items() {
    let app = open(config());
    create(&app, new(Kind::Memory, "live"));
    create(&app, with_status(new(Kind::Memory, "archived"), "Archived"));
    let gone = create(&app, new(Kind::Memory, "deleted"));
    app.use_cases
        .delete_item(&Caller::HUMAN, delete(gone.id, gone.version))
        .unwrap();

    let request = ListItemsRequest {
        status: StatusFilter::All,
        ..list(Kind::Memory)
    };
    let found = rows(&app, request);

    assert_eq!(
        found
            .iter()
            .map(|row| row.slug.as_str())
            .collect::<Vec<_>>(),
        ["live", "archived", "deleted"]
    );
    assert_eq!(
        found.iter().map(|row| row.deleted).collect::<Vec<_>>(),
        [false, false, true]
    );
    assert_eq!(found[2].id, gone.id);
}

#[test]
fn only_keeps_the_items_with_one_of_the_statuses() {
    let app = open(config());
    create(&app, new(Kind::Task, "initial"));
    create(&app, with_status(new(Kind::Task, "draft"), "Draft"));
    create(&app, with_status(new(Kind::Task, "pr"), "PR"));
    let gone = create(&app, with_status(new(Kind::Task, "gone"), "Draft"));
    app.use_cases
        .delete_item(&Caller::HUMAN, delete(gone.id, gone.version))
        .unwrap();

    let statuses =
        |names: &[&str]| StatusFilter::Only(labels(names).into_iter().map(Status).collect());
    let request = ListItemsRequest {
        status: statuses(&["Draft", "PR"]),
        ..list(Kind::Task)
    };
    // The deleted items are kept: `gone` has the status Draft.
    assert_eq!(slugs(&app, request), ["draft", "pr", "gone"]);
    let request = ListItemsRequest {
        status: statuses(&["Draft"]),
        ..list(Kind::Task)
    };
    let found = rows(&app, request);
    assert_eq!(
        found
            .iter()
            .map(|row| row.slug.as_str())
            .collect::<Vec<_>>(),
        ["draft", "gone"]
    );
    assert!(found[1].deleted);
}

#[test]
fn the_tags_keep_the_items_that_have_each_tag() {
    let app = open(config());
    create(
        &app,
        with_tags(new(Kind::Memory, "rust-sqlite"), &["rust", "sqlite"]),
    );
    create(&app, with_tags(new(Kind::Memory, "rust-only"), &["rust"]));
    create(&app, new(Kind::Memory, "untagged"));

    let request = ListItemsRequest {
        tags: Some(labels(&["rust", "sqlite"])),
        ..list(Kind::Memory)
    };
    assert_eq!(slugs(&app, request), ["rust-sqlite"]);
    let request = ListItemsRequest {
        tags: Some(labels(&["rust"])),
        ..list(Kind::Memory)
    };
    assert_eq!(slugs(&app, request), ["rust-sqlite", "rust-only"]);
    // An empty list matches no item.
    let request = ListItemsRequest {
        tags: Some(Vec::new()),
        ..list(Kind::Memory)
    };
    assert_eq!(slugs(&app, request), Vec::<String>::new());
}

#[test]
fn related_to_keeps_the_items_with_a_relation_to_or_from_the_item() {
    let app = open(config());
    let a = create(&app, new(Kind::Task, "a"));
    let b = create(&app, related(new(Kind::Task, "b"), "blocked-by", a.id));
    create(&app, related(new(Kind::Task, "c"), "see-also", b.id));
    create(&app, new(Kind::Task, "lonely"));

    // `b` points to `a`.
    let request = ListItemsRequest {
        related_to: Some(RelatedTo {
            id: a.id,
            type_: None,
        }),
        ..list(Kind::Task)
    };
    assert_eq!(slugs(&app, request), ["b"]);
    // `a` points to `b`, and `c` points to `b`.
    let request = ListItemsRequest {
        related_to: Some(RelatedTo {
            id: b.id,
            type_: None,
        }),
        ..list(Kind::Task)
    };
    assert_eq!(slugs(&app, request), ["a", "c"]);
    // Only the relations of the type.
    let request = ListItemsRequest {
        related_to: Some(RelatedTo {
            id: b.id,
            type_: Some(RelationType("see-also".to_string())),
        }),
        ..list(Kind::Task)
    };
    assert_eq!(slugs(&app, request), ["c"]);
    // An unknown item gives an empty list.
    let request = ListItemsRequest {
        related_to: Some(RelatedTo {
            id: ItemId(424242),
            type_: None,
        }),
        ..list(Kind::Task)
    };
    assert_eq!(slugs(&app, request), Vec::<String>::new());
}

#[test]
fn the_default_sort_is_the_last_change_first() {
    let app = open(config());
    create(&app, titled(new(Kind::Memory, "first"), "Zed"));
    app.clock.set(common::T1);
    create(&app, titled(new(Kind::Memory, "second"), "Alpha"));

    assert_eq!(slugs(&app, list(Kind::Memory)), ["second", "first"]);
    let request = ListItemsRequest {
        sort: Sort::UpdatedAsc,
        ..list(Kind::Memory)
    };
    assert_eq!(slugs(&app, request), ["first", "second"]);
    let request = ListItemsRequest {
        sort: Sort::TitleAsc,
        ..list(Kind::Memory)
    };
    assert_eq!(slugs(&app, request), ["second", "first"]);
    let request = ListItemsRequest {
        sort: Sort::TitleDesc,
        ..list(Kind::Memory)
    };
    assert_eq!(slugs(&app, request), ["first", "second"]);
}

#[test]
fn the_sort_status_is_the_order_of_the_statuses_then_the_last_change_first() {
    let app = open(config());
    create(&app, with_status(new(Kind::Task, "pr"), "PR"));
    create(&app, with_status(new(Kind::Task, "initial-a"), "Initial"));
    create(&app, with_status(new(Kind::Task, "draft"), "Draft"));
    app.clock.set(common::T1);
    create(&app, with_status(new(Kind::Task, "initial-b"), "Initial"));

    let request = ListItemsRequest {
        sort: Sort::Status,
        ..list(Kind::Task)
    };
    assert_eq!(
        slugs(&app, request),
        ["initial-b", "initial-a", "draft", "pr"]
    );
}

#[test]
fn the_limit_is_3_and_0_is_an_invalid_argument() {
    let app = open(config());
    for index in 0..5 {
        create(&app, new(Kind::Memory, &format!("m{index}")));
    }

    let request = ListItemsRequest {
        limit: Some(3),
        ..list(Kind::Memory)
    };
    assert_eq!(slugs(&app, request), ["m0", "m1", "m2"]);
    let error = app
        .use_cases
        .list_items(
            &Caller::HUMAN,
            ListItemsRequest {
                limit: Some(0),
                ..list(Kind::Memory)
            },
        )
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
}

#[test]
fn the_default_limit_is_100() {
    let app = open(config());
    for index in 0..101 {
        create(&app, new(Kind::Memory, &format!("m{index:03}")));
    }

    // The items have the same time: the order is the order of the ids.
    let found = slugs(&app, list(Kind::Memory));
    assert_eq!(found.len(), 100);
    assert_eq!(found[0], "m000");
    assert_eq!(found[99], "m099");
    let request = ListItemsRequest {
        limit: Some(101),
        ..list(Kind::Memory)
    };
    assert_eq!(slugs(&app, request).len(), 101);
    // A limit above the maximum is the maximum.
    let request = ListItemsRequest {
        limit: Some(5000),
        ..list(Kind::Memory)
    };
    assert_eq!(slugs(&app, request).len(), 101);
}

#[test]
fn a_limit_above_the_maximum_gives_1000_items_of_1001() {
    let app = open(config());
    for index in 0..1001 {
        create(&app, new(Kind::Memory, &format!("m{index:04}")));
    }

    let request = ListItemsRequest {
        limit: Some(5000),
        ..list(Kind::Memory)
    };
    assert_eq!(slugs(&app, request).len(), 1000);
    let request = ListItemsRequest {
        limit: Some(1001),
        ..list(Kind::Memory)
    };
    assert_eq!(slugs(&app, request).len(), 1000);
}

#[test]
fn the_request_reads_the_json_forms_of_its_fields() {
    let request: ListItemsRequest = serde_json::from_value(json!({"kind": "task"})).unwrap();
    assert_eq!(request, list(Kind::Task));

    let request: ListItemsRequest =
        serde_json::from_value(json!({"kind": "task", "status": "all"})).unwrap();
    assert_eq!(request.status, StatusFilter::All);
    let request: ListItemsRequest =
        serde_json::from_value(json!({"kind": "task", "status": "active"})).unwrap();
    assert_eq!(request.status, StatusFilter::Active);
    let request: ListItemsRequest = serde_json::from_value(json!({
        "kind": "task",
        "status": ["Draft", "PR"],
        "related_to": {"id": 7, "type": "see-also"},
        "limit": 5,
        "min_tokens": 1200,
        "sort": "title_asc",
    }))
    .unwrap();
    assert_eq!(
        request.status,
        StatusFilter::Only(labels(&["Draft", "PR"]).into_iter().map(Status).collect())
    );
    assert_eq!(
        request.related_to,
        Some(RelatedTo {
            id: ItemId(7),
            type_: Some(RelationType("see-also".to_string())),
        })
    );
    assert_eq!(request.limit, Some(5));
    assert_eq!(request.min_tokens, Some(1200));
    assert_eq!(request.sort, Sort::TitleAsc);

    // A key that the request does not know is refused.
    assert!(
        serde_json::from_value::<ListItemsRequest>(json!({"kind": "task", "other": 1})).is_err()
    );
    assert!(serde_json::from_value::<ListItemsRequest>(json!({})).is_err());
    // The minimum of tokens is a whole number.
    assert!(
        serde_json::from_value::<ListItemsRequest>(json!({"kind": "task", "min_tokens": -1}))
            .is_err()
    );
}

/// A request of a new item of the kind `memory` with the slug `slug` and the page `markdown`.
fn paged(slug: &str, markdown: &str) -> CreateItemRequest {
    let mut request = new(Kind::Memory, slug);
    request.markdown = Some(markdown.to_string());
    request
}

/// A page whose paragraph has `lines` lines of text.
fn page_of(lines: usize) -> String {
    format!(
        "# Title\n\n{}",
        "One line of plain English text.\n\n".repeat(lines)
    )
}

/// `token_count` of the row of the slug `slug` in `rows`.
fn count_of(rows: &[ItemRow], slug: &str) -> i64 {
    rows.iter()
        .find(|row| row.slug == slug)
        .unwrap_or_else(|| panic!("the row {slug} is in the answer"))
        .token_count
}

#[test]
fn each_row_has_the_count_of_its_page() {
    let app = open(config());
    create(&app, paged("short", &page_of(1)));
    create(&app, paged("medium", &page_of(20)));
    create(&app, paged("long", &page_of(200)));
    create(&app, new(Kind::Memory, "empty"));

    let rows = rows(&app, list(Kind::Memory));
    let short = count_of(&rows, "short");
    let medium = count_of(&rows, "medium");
    let long = count_of(&rows, "long");
    assert!(short > 0);
    assert!(medium > short);
    assert!(long > medium);
    // The item with no page has no token.
    assert_eq!(count_of(&rows, "empty"), 0);
}

/// `true` when `rows` is in the order of the counts (`descending` picks the direction), and
/// when the rows with the same count are in the order of their ids, from the smallest.
fn in_the_order_of_the_counts(rows: &[ItemRow], descending: bool) -> bool {
    rows.windows(2).all(|pair| {
        let (a, b) = (&pair[0], &pair[1]);
        let by_count = if descending {
            b.token_count.cmp(&a.token_count)
        } else {
            a.token_count.cmp(&b.token_count)
        };
        by_count.then_with(|| a.id.cmp(&b.id)) != std::cmp::Ordering::Greater
    })
}

#[test]
fn the_sort_tokens_is_the_count_first_then_last() {
    let app = open(config());
    create(&app, paged("short", &page_of(1)));
    create(&app, paged("medium", &page_of(20)));
    create(&app, paged("long", &page_of(200)));
    // The count includes the marker lines with the ids of the blocks, and the ids are random:
    // two pages with the same text can have counts that differ by a token. Thus no tie
    // between two pages is certain. The twelve pages are between `medium` and `short`.
    for index in 0..12 {
        create(&app, paged(&format!("same-{index:02}"), &page_of(3)));
    }
    // Two items with no page have the count 0: their tie is certain.
    create(&app, new(Kind::Memory, "bare-a"));
    create(&app, new(Kind::Memory, "bare-b"));

    let request = ListItemsRequest {
        sort: Sort::TokensDesc,
        ..list(Kind::Memory)
    };
    let sorted = rows(&app, request);
    assert_eq!(sorted.len(), 17);
    let slugs: Vec<&str> = sorted.iter().map(|row| row.slug.as_str()).collect();
    assert_eq!(&slugs[..2], ["long", "medium"]);
    assert_eq!(&slugs[14..], ["short", "bare-a", "bare-b"]);
    assert!(slugs[2..14].iter().all(|slug| slug.starts_with("same-")));
    assert!(in_the_order_of_the_counts(&sorted, true), "{slugs:?}");

    let request = ListItemsRequest {
        sort: Sort::TokensAsc,
        ..list(Kind::Memory)
    };
    let sorted = rows(&app, request);
    let slugs: Vec<&str> = sorted.iter().map(|row| row.slug.as_str()).collect();
    assert_eq!(&slugs[..3], ["bare-a", "bare-b", "short"]);
    assert_eq!(&slugs[15..], ["medium", "long"]);
    assert!(slugs[3..15].iter().all(|slug| slug.starts_with("same-")));
    assert!(in_the_order_of_the_counts(&sorted, false), "{slugs:?}");
}

#[test]
fn min_tokens_keeps_the_items_at_or_above_the_value() {
    let app = open(config());
    create(&app, paged("short", &page_of(1)));
    create(&app, paged("medium", &page_of(20)));
    create(&app, paged("long", &page_of(200)));

    let all = rows(&app, list(Kind::Memory));
    let short = count_of(&all, "short") as u32;
    let medium = count_of(&all, "medium") as u32;
    let long = count_of(&all, "long") as u32;

    let with = |minimum: Option<u32>| ListItemsRequest {
        min_tokens: minimum,
        ..list(Kind::Memory)
    };
    assert_eq!(slugs(&app, with(None)).len(), 3);
    assert_eq!(slugs(&app, with(Some(0))).len(), 3);
    // The value of a count keeps the page of that count.
    assert_eq!(slugs(&app, with(Some(short))), ["short", "medium", "long"]);
    assert_eq!(slugs(&app, with(Some(medium))), ["medium", "long"]);
    // A value above the middle count and below the largest gives the longest page only.
    assert_eq!(slugs(&app, with(Some(long - 1))), ["long"]);
    assert_eq!(slugs(&app, with(Some(long + 1))), Vec::<String>::new());
}
