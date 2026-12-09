//! The commands `identity issue`, `identity release` and `identity whoami`.

use std::io::Write;

use nazarick_app::api::{Api, Auth};
use nazarick_app::dto::{IdentityReleaseRequest, IdentityRequest, IdentityView};
use nazarick_core::error::Result;

use crate::commands::print_answer;
use crate::output::one_line;

/// Makes the identity of an agent and prints its token.
pub fn issue(
    api: &dyn Api,
    out: &mut dyn Write,
    json: bool,
    request: IdentityRequest,
) -> Result<()> {
    let response = api.identity(request)?;
    print_answer(&response, |response| response.token.clone(), json, out)
}

/// Releases the identities of a name, or the identity of a token.
pub fn release(
    api: &dyn Api,
    out: &mut dyn Write,
    json: bool,
    request: IdentityReleaseRequest,
) -> Result<()> {
    let response = api.identity_release(request)?;
    print_answer(
        &response,
        |response| release_text(response.released),
        json,
        out,
    )
}

/// Shows the identity of a token, or the human identity when `token` is `None`.
pub fn whoami(api: &dyn Api, out: &mut dyn Write, json: bool, token: Option<&str>) -> Result<()> {
    let auth = match token {
        Some(token) => Auth::Token(token.to_string()),
        None => Auth::Human,
    };
    let identity = api.whoami(&auth)?;
    print_answer(&identity, whoami_text, json, out)
}

/// The text form of the answer of `identity release`. The word is always `identities`, also
/// for one identity.
pub fn release_text(released: i64) -> String {
    format!("released {released} identities")
}

/// The text form of an identity.
pub fn whoami_text(identity: &IdentityView) -> String {
    one_line(&[
        ("name", identity.name.clone()),
        ("workspace", identity.workspace.clone()),
        ("project", identity.project.clone().unwrap_or_default()),
        ("branch", identity.branch.clone().unwrap_or_default()),
        ("gate", identity.gate.clone().unwrap_or_default()),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_text_always_says_identities() {
        assert_eq!(release_text(1), "released 1 identities");
        assert_eq!(release_text(3), "released 3 identities");
    }

    #[test]
    fn whoami_text_gives_a_dash_for_an_empty_project() {
        let identity = IdentityView {
            name: "agent".to_string(),
            workspace: "ws".to_string(),
            project: None,
            branch: Some("main".to_string()),
            gate: None,
        };
        assert_eq!(
            whoami_text(&identity),
            "name=agent  workspace=ws  project=-  branch=main  gate=-"
        );
    }
}
