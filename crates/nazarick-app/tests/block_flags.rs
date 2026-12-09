//! The flags of the blocks of an item that an agent with a gate wrote (FR-18, FR-19). This
//! is the row "Block flags" of the plan of phase 3.

mod common;

use common::{App, config, identity_request, open};
use nazarick_app::caller::Caller;
use nazarick_app::dto::CreateItemRequest;
use nazarick_app::use_cases::auth::authenticate;
use nazarick_app::use_cases::item_full::item_full;
use nazarick_core::model::{Identity, ItemId, Kind};

/// `(phantom, phantom_for_you)` of the single block of the item `id`, for `reader`.
fn flags(app: &App, id: ItemId, reader: &Caller) -> (bool, bool) {
    app.use_cases
        .store
        .read(|conn| {
            let item = item_full(conn, id, reader, false)?;
            Ok((item.blocks[0].phantom, item.blocks[0].phantom_for_you))
        })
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
fn the_flags_of_the_table_of_the_plan() {
    let app = open(config());

    // Agent A on the branch `f1` with the gate `g1` creates an item with one block. Its
    // identity makes the gate.
    let ask = common::with_gate(identity_request("a", "ws-naz", "f1"), "g1");
    let response = app.use_cases.identity(ask).unwrap();
    let a = authenticate(&app.use_cases, &response.token).unwrap();
    let item = app
        .use_cases
        .create_item(
            &a,
            CreateItemRequest {
                markdown: Some("Text.".to_string()),
                ..request(Kind::Task, "Flags")
            },
        )
        .unwrap();
    assert_eq!(item.blocks.len(), 1);
    assert_eq!(item.blocks[0].gate.as_deref(), Some("g1"));

    // The writer has the branch of the block and the gate of the block.
    assert_eq!(flags(&app, item.id, &a), (true, false));

    // Agent B on the branch `f2` with another gate reads: `phantom: true`,
    // `phantom_for_you: true`.
    assert_eq!(
        flags(&app, item.id, &reader(2, "b", "f2", "g2")),
        (true, true)
    );

    // Agent C on the branch `f1` with the gate `g2` reads: the same branch.
    assert_eq!(
        flags(&app, item.id, &reader(3, "c", "f1", "g2")),
        (true, false)
    );

    // Agent D on the branch `f2` with the gate `g1` reads: the same gate.
    assert_eq!(
        flags(&app, item.id, &reader(4, "d", "f2", "g1")),
        (true, false)
    );

    // The human reads: no branch and no gate.
    assert_eq!(flags(&app, item.id, &Caller::Human), (true, true));
}

/// A request of `create_item` for a task with the title `title`.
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
