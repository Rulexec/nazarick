//! The integration tests of the admin `history` (the row "Reads" of the plan of phase 3).

mod common;

#[path = "common/item_writes.rs"]
mod writes;

use common::{App, T0, T1, config, open};
use nazarick_app::caller::Caller;
use nazarick_app::dto::{CreateItemRequest, HistoryRequest, HistoryView, ItemFull};
use nazarick_core::error::ErrorCode;
use nazarick_core::model::{ItemId, Kind};
use nazarick_store::ops;
use writes::{agent, create_page, set_title, update_item};

/// The request of `history` without a filter.
fn request() -> HistoryRequest {
    HistoryRequest {
        item: None,
        identity: None,
        since: None,
        limit: None,
    }
}

/// The entries of the history of the app.
fn history(app: &App, request: HistoryRequest) -> Vec<HistoryView> {
    app.use_cases.history(request).unwrap().entries
}

/// `true` when the newest entry is first.
fn newest_first(entries: &[HistoryView]) -> bool {
    entries.windows(2).all(|pair| pair[0].entry > pair[1].entry)
}

/// Creates an item of the kind `kind` with the slug `slug` and the page `markdown` for the
/// caller `caller`.
fn create_as(app: &App, caller: &Caller, kind: Kind, slug: &str, markdown: &str) -> ItemFull {
    app.use_cases
        .create_item(
            caller,
            CreateItemRequest {
                kind,
                title: slug.to_string(),
                project: None,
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

#[test]
fn without_a_filter_the_history_has_each_entry_newest_first() {
    let app = open(config());
    let notes = create_page(&app, "One.");
    let other = create_as(&app, &Caller::HUMAN, Kind::Memory, "other", "Two.");

    let entries = history(&app, request());

    // The creation of each item: the item and its one block.
    assert_eq!(entries.len(), 4);
    assert!(newest_first(&entries), "the newest entry is first");
    assert!(entries.iter().all(|entry| entry.identity.name == "ada"));
    assert_eq!(entries[0].item_id, Some(other.id));
    assert_eq!(entries.last().unwrap().item_id, Some(notes.id));
    assert_eq!(entries.last().unwrap().operation, ops::ITEM_CREATE);
}

#[test]
fn the_item_keeps_the_entries_of_the_item() {
    let app = open(config());
    let notes = create_page(&app, "One.");
    create_as(&app, &Caller::HUMAN, Kind::Memory, "other", "Two.");
    app.clock.set(T1);
    update_item(&app, notes.id, vec![set_title("Changed")]).unwrap();

    let entries = history(
        &app,
        HistoryRequest {
            item: Some(notes.id),
            ..request()
        },
    );

    assert_eq!(entries.len(), 3);
    assert!(newest_first(&entries));
    assert!(
        entries.iter().all(|entry| entry.item_id == Some(notes.id)),
        "no entry of the other item"
    );
    assert_eq!(entries[0].operation, ops::SET_TITLE);
    assert_eq!(entries[0].at, T1);
}

#[test]
fn the_identity_keeps_the_entries_of_the_transactions_of_that_name() {
    let app = open(config());
    let notes = create_page(&app, "One.");
    // An agent on the trunk needs no gate.
    let bob = agent(&app, "bob", "stable", None);
    let by_bob = create_as(&app, &bob, Kind::Memory, "by-bob", "Text.");

    let entries = history(
        &app,
        HistoryRequest {
            identity: Some("bob".to_string()),
            ..request()
        },
    );

    assert_eq!(entries.len(), 2, "the item and its one block");
    assert!(entries.iter().all(|entry| entry.identity.name == "bob"));

    // With an item: the entries of the item that come from that identity.
    let entries = history(
        &app,
        HistoryRequest {
            item: Some(notes.id),
            identity: Some("bob".to_string()),
            ..request()
        },
    );
    assert!(entries.is_empty(), "the human wrote the item `notes`");
    let entries = history(
        &app,
        HistoryRequest {
            item: Some(by_bob.id),
            identity: Some("bob".to_string()),
            ..request()
        },
    );
    assert_eq!(entries.len(), 2);
    let entries = history(
        &app,
        HistoryRequest {
            identity: Some("nobody".to_string()),
            ..request()
        },
    );
    assert!(entries.is_empty());
}

#[test]
fn since_keeps_the_entries_from_that_time() {
    let app = open(config());
    let notes = create_page(&app, "One.");
    app.clock.set(T1);
    update_item(&app, notes.id, vec![set_title("Changed")]).unwrap();

    let all = history(&app, request());
    assert_eq!(all.len(), 3);

    let late = history(
        &app,
        HistoryRequest {
            since: Some(T1.to_string()),
            ..request()
        },
    );
    assert_eq!(late.len(), 1);
    assert_eq!(late[0].operation, ops::SET_TITLE);
    assert!(
        late.iter().all(|entry| entry.at == T1),
        "the entries of the time T0 are not there"
    );
    let from_start = HistoryRequest {
        since: Some(T0.to_string()),
        ..request()
    };
    assert_eq!(history(&app, from_start), all);
}

#[test]
fn the_limit_keeps_the_newest_entries() {
    let app = open(config());
    create_page(&app, "One.\n\nTwo.\n\nThree.");

    let all = history(&app, request());
    assert_eq!(all.len(), 4, "the item and its three blocks");
    let some = history(
        &app,
        HistoryRequest {
            limit: Some(2),
            ..request()
        },
    );
    assert_eq!(some.len(), 2);
    assert_eq!(some[0], all[0]);
    assert_eq!(some[1], all[1]);

    let error = app
        .use_cases
        .history(HistoryRequest {
            limit: Some(0),
            ..request()
        })
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
}

#[test]
fn an_unknown_item_is_not_found() {
    let app = open(config());

    let error = app
        .use_cases
        .history(HistoryRequest {
            item: Some(ItemId(424242)),
            ..request()
        })
        .unwrap_err();

    assert_eq!(error.code, ErrorCode::NotFound);
}
