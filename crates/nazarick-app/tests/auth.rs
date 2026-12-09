//! The authentication of a token (`authenticate`, `check_can_write`) and the case of a closed
//! gate (decision 18 of the grand plan).

mod common;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use common::{T0, config, identity_request, labels, open, with_gate};
use nazarick_app::caller::Caller;
use nazarick_app::use_cases::auth;
use nazarick_core::error::ErrorCode;
use nazarick_core::model::Identity;
use nazarick_store::repo::identities;
use serde_json::json;

/// A time 24 hours after [`T0`].
const T0_24H: &str = "2026-11-27T10:00:00.000Z";

/// Makes an agent on the trunk `main` with the name `name`, and returns its token.
fn trunk_token(name: &str) -> (common::App, String) {
    let app = open(config());
    let token = app
        .use_cases
        .identity(identity_request(name, "ws-other", "main"))
        .unwrap()
        .token;
    (app, token)
}

/// The row of the identity of `token`, with the times of its use.
fn row(app: &common::App, token: &str) -> identities::IdentityRow {
    let hash = auth::hash_token(token);
    app.use_cases
        .store
        .read(|conn| identities::find_by_hash_prefix(conn, &hash[..8]))
        .unwrap()
        .remove(0)
}

#[test]
fn a_good_token_gives_the_caller() {
    let (app, token) = trunk_token("nova");
    let caller = auth::authenticate(&app.use_cases, &token).unwrap();
    assert_eq!(
        caller,
        Caller::Agent(Identity {
            id: 2,
            name: "nova".to_string(),
            workspace: "ws-other".to_string(),
            project: None,
            branch: Some("main".to_string()),
            gate: None,
        })
    );
    assert_eq!(caller.identity_id(), 2);
}

#[test]
fn an_unknown_token_is_unauthorized() {
    let (app, _) = trunk_token("nova");
    let random = URL_SAFE_NO_PAD.encode([7u8; 32]);
    for unknown in ["nobody-knows-this-token", "", random.as_str()] {
        let error = auth::authenticate(&app.use_cases, unknown).unwrap_err();
        assert_eq!(error.code, ErrorCode::Unauthorized, "{unknown:?}");
        assert_eq!(error.details, json!({ "reason": "unknown" }));
    }
}

#[test]
fn a_released_token_is_unauthorized() {
    let (app, token) = trunk_token("nova");
    auth::authenticate(&app.use_cases, &token).unwrap();
    app.use_cases
        .identity_release(
            &Caller::Human,
            nazarick_app::dto::IdentityReleaseRequest {
                target: token.clone(),
            },
        )
        .unwrap();

    let error = auth::authenticate(&app.use_cases, &token).unwrap_err();
    assert_eq!(error.code, ErrorCode::Unauthorized);
    assert_eq!(error.details, json!({ "reason": "released" }));
    // The release keeps the time of the last use.
    assert_eq!(row(&app, &token).last_used_at, T0);
}

#[test]
fn a_token_without_use_for_more_than_24_hours_is_expired_and_released() {
    let (app, token) = trunk_token("nova");

    // 24 hours exactly is not more than 24 hours.
    app.clock.set(T0_24H);
    auth::authenticate(&app.use_cases, &token).unwrap();

    // The last use is at `T0_24H`: 24 hours and 1 millisecond after it, the token is expired.
    app.clock.set("2026-11-28T10:00:00.001Z");
    let error = auth::authenticate(&app.use_cases, &token).unwrap_err();
    assert_eq!(error.code, ErrorCode::Unauthorized);
    assert_eq!(error.details, json!({ "reason": "expired" }));

    // The expired identity is released: a later call gives `released`.
    let error = auth::authenticate(&app.use_cases, &token).unwrap_err();
    assert_eq!(error.details, json!({ "reason": "released" }));
    assert_eq!(
        row(&app, &token).released_at.as_deref(),
        Some("2026-11-28T10:00:00.001Z")
    );
}

#[test]
fn a_token_with_a_use_inside_each_period_of_24_hours_stays_valid() {
    // The last use starts at the creation of the identity.
    let (app, token) = trunk_token("nova");

    // Each use inside 24 hours starts a new period.
    for time in [
        "2026-11-26T22:00:00.000Z",
        "2026-11-27T22:00:00.000Z",
        "2026-11-28T22:00:00.000Z",
    ] {
        app.clock.set(time);
        auth::authenticate(&app.use_cases, &token).unwrap();
        assert_eq!(row(&app, &token).last_used_at, time);
    }

    // 24 hours and 1 millisecond after the last use, the token is expired.
    app.clock.set("2026-11-29T22:00:00.001Z");
    let error = auth::authenticate(&app.use_cases, &token).unwrap_err();
    assert_eq!(error.details, json!({ "reason": "expired" }));
}

#[test]
fn last_used_at_changes_with_each_use() {
    let (app, token) = trunk_token("nova");
    assert_eq!(row(&app, &token).last_used_at, T0);

    app.clock.set("2026-11-26T10:30:00.000Z");
    auth::authenticate(&app.use_cases, &token).unwrap();
    assert_eq!(row(&app, &token).last_used_at, "2026-11-26T10:30:00.000Z");

    app.clock.set("2026-11-26T11:00:00.000Z");
    auth::authenticate(&app.use_cases, &token).unwrap();
    assert_eq!(row(&app, &token).last_used_at, "2026-11-26T11:00:00.000Z");
    assert_eq!(row(&app, &token).released_at, None);
}

#[test]
fn check_can_write_accepts_the_human_and_an_agent_without_a_gate_or_with_an_open_gate() {
    let app = open(config());
    auth::check_can_write(&app.use_cases, &Caller::Human).unwrap();

    let trunk = auth::authenticate(
        &app.use_cases,
        &app.use_cases
            .identity(identity_request("nova", "ws-other", "main"))
            .unwrap()
            .token,
    )
    .unwrap();
    auth::check_can_write(&app.use_cases, &trunk).unwrap();

    let gated = auth::authenticate(
        &app.use_cases,
        &app.use_cases
            .identity(with_gate(
                identity_request("orion", "ws-other", "feature/x"),
                "g1",
            ))
            .unwrap()
            .token,
    )
    .unwrap();
    auth::check_can_write(&app.use_cases, &gated).unwrap();
}

#[test]
fn after_the_release_of_a_gate_a_write_is_unauthorized_and_the_token_stays_valid() {
    let app = open(config());
    let token = app
        .use_cases
        .identity(with_gate(
            identity_request("orion", "ws-other", "feature/x"),
            "g1",
        ))
        .unwrap()
        .token;
    let caller = auth::authenticate(&app.use_cases, &token).unwrap();
    auth::check_can_write(&app.use_cases, &caller).unwrap();

    app.use_cases
        .release_gate(&Caller::Human, &labels(&["g1"]))
        .unwrap();

    // The write is refused with the reason `gate_closed` and the advice.
    let error = auth::check_can_write(&app.use_cases, &caller).unwrap_err();
    assert_eq!(error.code, ErrorCode::Unauthorized);
    assert_eq!(
        error.details,
        json!({
            "reason": "gate_closed",
            "gate": "g1",
            "gate_state": "released",
            "advice": "Call `identity` again with a new gate.",
        })
    );

    // The read stays valid: the token is still accepted, and `whoami` works.
    let again = auth::authenticate(&app.use_cases, &token).unwrap();
    assert_eq!(again, caller);
    assert_eq!(
        app.use_cases.whoami(&again).unwrap().gate.as_deref(),
        Some("g1")
    );
    // The identity did not change (FR-12).
    assert_eq!(row(&app, &token).released_at, None);
}
