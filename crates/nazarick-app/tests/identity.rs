//! The use case `identity`: the rules of FR-10 and the cases of the edge table of the
//! identity.

mod common;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use common::{
    App, T0, T1, config, database_bytes, identity_request, labels, open, with_gate, with_project,
};
use nazarick_app::caller::Caller;
use nazarick_app::dto::{GateState, IdentityReleaseRequest, IdentityReleaseResponse, IdentityView};
use nazarick_app::use_cases::auth;
use nazarick_core::error::ErrorCode;
use nazarick_core::model::Identity;
use nazarick_store::repo::identities;
use nazarick_store::repo::identities::HUMAN_ID;
use serde_json::json;

/// The view of an agent with no project and no gate.
fn view(name: &str, workspace: &str, branch: &str) -> IdentityView {
    IdentityView {
        name: name.to_string(),
        workspace: workspace.to_string(),
        project: None,
        branch: Some(branch.to_string()),
        gate: None,
    }
}

/// An agent on the branch `feature/x` with the gate `g1`, in the workspace `ws-other`.
fn agent_with_g1(app: &App, name: &str) -> IdentityView {
    app.use_cases
        .identity(with_gate(
            identity_request(name, "ws-other", "feature/x"),
            "g1",
        ))
        .unwrap()
        .identity
}

#[test]
fn an_agent_on_a_trunk_gets_a_token_and_an_identity() {
    let app = open(config());
    // An explicit empty project is no project, and `main` is a default trunk.
    let response = app
        .use_cases
        .identity(with_project(
            identity_request("nova", "ws-other", "main"),
            "",
        ))
        .unwrap();

    assert_eq!(response.token.len(), 43);
    assert_eq!(
        response.identity,
        IdentityView {
            project: None,
            ..view("nova", "ws-other", "main")
        }
    );

    // The token gives the caller, and `whoami` gives the identity of the caller.
    let caller = auth::authenticate(&app.use_cases, &response.token).unwrap();
    assert_eq!(
        caller,
        Caller::agent(Identity {
            id: 2,
            name: "nova".to_string(),
            workspace: "ws-other".to_string(),
            project: None,
            branch: Some("main".to_string()),
            gate: None,
        })
    );
    assert_eq!(app.use_cases.whoami(&caller).unwrap(), response.identity);
}

#[test]
fn the_token_is_32_bytes_in_base64url_without_padding() {
    let app = open(config());
    for name in ["a", "b", "c"] {
        let token = app
            .use_cases
            .identity(identity_request(name, "ws-other", "main"))
            .unwrap()
            .token;
        assert_eq!(token.len(), 43, "{token}");
        assert!(
            token
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'),
            "{token}"
        );
        assert_eq!(URL_SAFE_NO_PAD.decode(&token).unwrap().len(), 32);
    }
}

#[test]
fn the_database_file_has_the_hash_of_the_token_and_not_the_token() {
    let app = open(config());
    let response = app
        .use_cases
        .identity(identity_request("nova", "ws-other", "main"))
        .unwrap();
    let bytes = database_bytes(&app);
    assert!(
        !bytes
            .windows(43)
            .any(|window| window == response.token.as_bytes()),
        "the token is in the database file"
    );
    // The hash of the token is in the file: the search has something to find.
    let hash = auth::hash_token(&response.token);
    assert!(bytes.windows(32).any(|window| window == hash));
}

#[test]
fn the_name_the_workspace_and_the_branch_must_not_be_empty() {
    let app = open(config());
    for (request, field) in [
        (identity_request("", "ws", "main"), "name"),
        (identity_request("  ", "ws", "main"), "name"),
        (identity_request("nova", "", "main"), "workspace"),
        (identity_request("nova", "ws", ""), "branch"),
        (identity_request("nova", "ws", "\t"), "branch"),
    ] {
        let error = app.use_cases.identity(request).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument, "{field}");
        assert_eq!(error.details, json!({ "field": field }));
    }
    // Nothing was made: the database has the human identity only.
    let count = app
        .use_cases
        .store
        .read(|conn| identities::find_by_name(conn, ""))
        .unwrap();
    assert!(count.is_empty());
}

#[test]
fn the_project_comes_from_the_workspace_when_the_request_omits_it() {
    let app = open(config());
    // `stable` is the trunk of `nazarick`: the gate is optional.
    let response = app
        .use_cases
        .identity(identity_request("nova", "ws-naz", "stable"))
        .unwrap();
    let mut expected = view("nova", "ws-naz", "stable");
    expected.project = Some("nazarick".to_string());
    assert_eq!(response.identity, expected);

    // `main` is a default trunk, but it is not the trunk of `nazarick`: the gate is required.
    let error = app
        .use_cases
        .identity(identity_request("nova", "ws-naz", "main"))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(error.details, json!({ "field": "gate" }));

    // With a gate, the same branch is accepted.
    let response = app
        .use_cases
        .identity(with_gate(identity_request("nova", "ws-naz", "main"), "g1"))
        .unwrap();
    assert_eq!(response.identity.project.as_deref(), Some("nazarick"));
    assert_eq!(response.identity.gate.as_deref(), Some("g1"));

    // A path pattern gives the project to each workspace below its directory. `stable` is a
    // trunk only when the project comes from the pattern.
    let mut config = config();
    config
        .projects
        .get_mut("nazarick")
        .expect("the project is in the config")
        .workspaces
        .push("/Users/u/nazarick/*".to_string());
    let app = open(config);
    let response = app
        .use_cases
        .identity(identity_request(
            "nova",
            "/Users/u/nazarick/wt/x/",
            "stable",
        ))
        .unwrap();
    assert_eq!(response.identity.project.as_deref(), Some("nazarick"));
    // The identity keeps the text of the workspace as the request gives it.
    assert_eq!(response.identity.workspace, "/Users/u/nazarick/wt/x/");

    // `main` is not a trunk of `nazarick`: the gate is necessary.
    let error = app
        .use_cases
        .identity(identity_request("nova", "/Users/u/nazarick/wt/x", "main"))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(error.details, json!({ "field": "gate" }));

    // `/Users/u/nazarick-wt` is below `/Users/u`, not below `/Users/u/nazarick`: no pattern
    // agrees with that workspace. There is no project, and `stable` is not a trunk.
    let error = app
        .use_cases
        .identity(identity_request("nova", "/Users/u/nazarick-wt/x", "stable"))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(error.details, json!({ "field": "gate" }));
}

#[test]
fn an_unknown_workspace_gives_no_project() {
    let app = open(config());
    // Without a project, the trunks are the default trunks: `main` is a trunk.
    let response = app
        .use_cases
        .identity(identity_request("nova", "ws-other", "main"))
        .unwrap();
    assert_eq!(response.identity.project, None);

    // `stable` is a trunk only for the project `nazarick`.
    let error = app
        .use_cases
        .identity(identity_request("nova", "ws-other", "stable"))
        .unwrap_err();
    assert_eq!(error.details, json!({ "field": "gate" }));
}

#[test]
fn an_explicit_project_must_be_empty_or_a_configured_project() {
    let app = open(config());
    let error = app
        .use_cases
        .identity(with_project(
            identity_request("nova", "ws-other", "main"),
            "nope",
        ))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(error.details, json!({ "field": "project" }));

    // An explicit project replaces the project of the workspace.
    let response = app
        .use_cases
        .identity(with_gate(
            with_project(
                identity_request("nova", "ws-other", "feature/x"),
                "nazarick",
            ),
            "g1",
        ))
        .unwrap();
    assert_eq!(response.identity.project.as_deref(), Some("nazarick"));

    // The trunk of the explicit project counts, in the other workspace.
    let response = app
        .use_cases
        .identity(with_project(
            identity_request("nova", "ws-other", "stable"),
            " nazarick ",
        ))
        .unwrap();
    assert_eq!(response.identity.project.as_deref(), Some("nazarick"));
    assert_eq!(response.identity.gate, None);
}

#[test]
fn a_trunk_with_a_gate_is_an_error_with_the_gate_state() {
    let app = open(config());
    // A label that the database does not have has no state.
    let error = app
        .use_cases
        .identity(with_gate(
            identity_request("nova", "ws-other", "main"),
            "no-such-gate",
        ))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(
        error.details,
        json!({ "field": "gate", "gate": "no-such-gate", "gate_state": null })
    );
    // The error made no gate and no identity.
    assert!(
        app.use_cases
            .gates(Default::default())
            .unwrap()
            .gates
            .is_empty()
    );
    assert!(unreleased(&app, "nova").is_empty());

    // The state of a gate that exists.
    agent_with_g1(&app, "orion");
    let error = app
        .use_cases
        .identity(with_gate(
            identity_request("nova", "ws-other", "main"),
            "g1",
        ))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(error.details["gate_state"], json!("open"));
    assert!(
        error.message.contains("must be omitted"),
        "{}",
        error.message
    );

    // The trunk of a project has the same rule.
    let error = app
        .use_cases
        .identity(with_gate(
            identity_request("nova", "ws-naz", "stable"),
            "g1",
        ))
        .unwrap_err();
    assert_eq!(error.details["gate_state"], json!("open"));
}

#[test]
fn a_branch_that_is_not_a_trunk_needs_a_gate() {
    let app = open(config());
    let error = app
        .use_cases
        .identity(identity_request("nova", "ws-other", "feature/x"))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(error.details, json!({ "field": "gate" }));

    // An empty gate is the same as no gate.
    let error = app
        .use_cases
        .identity(with_gate(
            identity_request("nova", "ws-other", "feature/x"),
            "  ",
        ))
        .unwrap_err();
    assert_eq!(error.details, json!({ "field": "gate" }));
}

#[test]
fn a_new_gate_is_open_and_has_now_as_its_creation_time() {
    let app = open(config());
    let response = agent_with_g1(&app, "nova");
    assert_eq!(response.gate.as_deref(), Some("g1"));

    let gates = app.use_cases.gates(Default::default()).unwrap().gates;
    assert_eq!(gates.len(), 1);
    assert_eq!(gates[0].label, "g1");
    assert_eq!(gates[0].state, GateState::Open);
    assert_eq!(gates[0].created_at, T0);
    assert_eq!(gates[0].block_count, 0);
    assert_eq!(gates[0].item_count, 0);
    assert_eq!(gates[0].first_write, None);
    assert_eq!(gates[0].last_write, None);
    assert_eq!(gates[0].identities, vec![response.clone()]);

    // A second identity with the same label uses the same gate: the label is unique.
    app.clock.set(T1);
    let second = agent_with_g1(&app, "orion");
    let gates = app.use_cases.gates(Default::default()).unwrap().gates;
    assert_eq!(gates.len(), 1);
    assert_eq!(gates[0].created_at, T0);
    assert_eq!(gates[0].identities, vec![response, second]);
}

#[test]
fn a_closed_gate_is_an_error_with_its_state_and_the_advice() {
    let app = open(config());
    agent_with_g1(&app, "nova");
    app.use_cases
        .release_gate(&Caller::Human, &labels(&["g1"]))
        .unwrap();

    let error = app
        .use_cases
        .identity(with_gate(
            identity_request("orion", "ws-other", "feature/x"),
            "g1",
        ))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(
        error.details,
        json!({ "field": "gate", "gate": "g1", "gate_state": "released" })
    );
    assert!(
        error.message.contains("Choose a new gate"),
        "{}",
        error.message
    );
    // The database has one gate only.
    assert_eq!(
        app.use_cases.gates(Default::default()).unwrap().gates.len(),
        1
    );
}

#[test]
fn a_label_has_1_to_200_characters_after_the_trim() {
    let app = open(config());
    let long = "g".repeat(200);
    let response = app
        .use_cases
        .identity(with_gate(
            identity_request("nova", "ws-other", "feature/x"),
            &format!("  {long}  "),
        ))
        .unwrap();
    // The spaces around the label do not count.
    assert_eq!(response.identity.gate.as_deref(), Some(long.as_str()));

    let error = app
        .use_cases
        .identity(with_gate(
            identity_request("nova", "ws-other", "feature/x"),
            &"g".repeat(201),
        ))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(error.details, json!({ "field": "gate" }));
}

#[test]
fn whoami_gives_the_human_identity() {
    let app = open(config());
    assert_eq!(
        app.use_cases.whoami(&Caller::Human).unwrap(),
        IdentityView {
            name: "ada".to_string(),
            workspace: "host".to_string(),
            project: None,
            branch: None,
            gate: None,
        }
    );
}

/// Releases the identities of `target` as the human.
fn release(app: &App, target: &str) -> IdentityReleaseResponse {
    app.use_cases
        .identity_release(
            &Caller::Human,
            IdentityReleaseRequest {
                target: target.to_string(),
            },
        )
        .unwrap()
}

/// The names of the identities with the name `name` that are not released.
fn unreleased(app: &App, name: &str) -> Vec<String> {
    app.use_cases
        .store
        .read(|conn| identities::unreleased_by_name(conn, name))
        .unwrap()
        .into_iter()
        .map(|identity| identity.name)
        .collect()
}

#[test]
fn identity_release_by_name_releases_each_identity_with_that_name() {
    let app = open(config());
    let nova_1 = agent_with_g1(&app, "nova");
    agent_with_g1(&app, "orion");
    let nova_2 = agent_with_g1(&app, "nova");

    let response = release(&app, "nova");
    assert_eq!(response.released, 2);
    assert_eq!(response.identities, vec![nova_1, nova_2]);

    // The identities of the other name stay valid.
    assert_eq!(unreleased(&app, "orion"), vec!["orion"]);
    assert!(unreleased(&app, "nova").is_empty());

    // A second call releases nothing: the identities keep their time of release.
    let response = release(&app, "nova");
    assert_eq!(response.released, 0);
    assert!(response.identities.is_empty());
    assert_eq!(
        app.use_cases
            .store
            .read(|conn| identities::find_by_name(conn, "nova"))
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn identity_release_by_token_releases_one_identity() {
    let app = open(config());
    agent_with_g1(&app, "nova");
    let token = app
        .use_cases
        .identity(with_gate(
            identity_request("nova", "ws-other", "feature/x"),
            "g1",
        ))
        .unwrap()
        .token;

    let response = release(&app, &token);
    assert_eq!(response.released, 1);
    assert_eq!(response.identities.len(), 1);
    assert_eq!(response.identities[0].name, "nova");
    assert_eq!(response.identities[0].gate.as_deref(), Some("g1"));
    // The other identity with the same name is not released by a token.
    assert_eq!(unreleased(&app, "nova").len(), 1);

    let error = auth::authenticate(&app.use_cases, &token).unwrap_err();
    assert_eq!(error.details, json!({ "reason": "released" }));

    // A second call on the same token releases nothing.
    let response = release(&app, &token);
    assert_eq!(response.released, 0);
    assert!(response.identities.is_empty());
}

#[test]
fn identity_release_never_releases_the_human_identity_by_name() {
    let app = open(config());
    // An agent with the name of the human identity.
    agent_with_g1(&app, "ada");
    let response = release(&app, "ada");
    assert_eq!(response.released, 1);
    assert_eq!(response.identities[0].branch.as_deref(), Some("feature/x"));
    assert!(unreleased(&app, "ada").is_empty());

    let human = app
        .use_cases
        .store
        .read(|conn| identities::get(conn, HUMAN_ID))
        .unwrap()
        .unwrap();
    assert_eq!(human.name, "ada");
    assert_eq!(app.use_cases.whoami(&Caller::Human).unwrap().name, "ada");

    // A name with no identity releases nothing, and it is not an error.
    let response = release(&app, "nobody");
    assert_eq!(response.released, 0);
    assert!(response.identities.is_empty());

    // An empty target is an error.
    let error = app
        .use_cases
        .identity_release(
            &Caller::Human,
            IdentityReleaseRequest {
                target: " ".to_string(),
            },
        )
        .unwrap_err();
    assert_eq!(error.details, json!({ "field": "target" }));
}
