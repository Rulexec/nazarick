//! The use cases of the identity: `identity`, `whoami` and `identity_release` (FR-10, FR-12,
//! FR-14).

use nazarick_core::error::{Error, Result};
use nazarick_core::model::GateState;
use nazarick_store::repo::gates;
use nazarick_store::repo::identities::{self, HUMAN_ID};
use subtle::ConstantTimeEq as _;

use super::Current;
use crate::caller::Caller;
use crate::dto::{
    IdentityReleaseRequest, IdentityReleaseResponse, IdentityRequest, IdentityResponse,
    IdentityView,
};
use crate::use_cases::UseCases;
use crate::use_cases::auth;
use crate::use_cases::gate_error;
use crate::use_cases::gate_label;

/// The number of bytes of the hash of a token that find the candidates of a token.
const TOKEN_PREFIX_BYTES: usize = 8;

/// The advice for a gate that is not open (FR-10).
const ADVICE_NEW_GATE: &str = "Choose a new gate: a closed gate keeps its state (FR-21).";

impl UseCases {
    /// Makes the identity of an agent and its token (FR-10).
    ///
    /// - `name`, `workspace` and `branch` must not be empty.
    /// - `project` is empty, or the name of a configured project. When the request omits
    ///   `project`, the project is the project whose `workspaces` has the workspace, or none.
    /// - When `branch` is a trunk, the request must omit `gate`. Else `gate` is mandatory.
    /// - A gate that the database does not have is new: it gets the state `open`. A gate that
    ///   is not open is an error with its state.
    ///
    /// The project and the trunk are those of the config in effect at the write: the function
    /// reads the config inside the transaction of the store (see [`UseCases::current`]).
    pub fn identity(&self, request: IdentityRequest) -> Result<IdentityResponse> {
        let name = required(&request.name, "name")?;
        let workspace = required(&request.workspace, "workspace")?;
        let branch = required(&request.branch, "branch")?;
        let gate = match request.gate.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(label) => Some(gate_label(label, "gate")?),
        };

        let token = auth::new_token()?;
        let token_hash = auth::hash_token(&token);
        // The row of `transactions` is for the human identity: the new identity has no id
        // before its insert. The write makes no entry in the history.
        let identity = self.store.write(HUMAN_ID, |tx, log| {
            let now = log.now().to_string();
            let current = self.current();
            let project = project_of(&current, request.project.as_deref(), &workspace)?;
            let trunk = current.schema.is_trunk(project.as_deref(), &branch);
            if !trunk && gate.is_none() {
                return Err(Error::invalid(
                    "gate",
                    "The gate is required on a branch that is not a trunk.",
                ));
            }
            let gate_id = match gate.as_deref() {
                // A trunk has no gate: the blocks of the identity are common blocks (FR-17).
                None => None,
                Some(label) => {
                    if trunk {
                        let state = gates::get_by_label(tx, label)?.map(|gate| gate.state);
                        return Err(gate_error(
                            "gate",
                            label,
                            state,
                            format!(
                                "The branch `{branch}` is a trunk: the argument `gate` must be omitted."
                            ),
                        ));
                    }
                    Some(gate_id_for(tx, label, &now)?)
                }
            };
            identities::insert(
                tx,
                identities::NewIdentity {
                    name,
                    workspace,
                    project,
                    branch: Some(branch),
                    gate_id,
                    token_hash: token_hash.to_vec(),
                    now,
                },
            )
        })?;
        Ok(IdentityResponse {
            token,
            identity: IdentityView::from(identity),
        })
    }

    /// The identity of the caller (FR-14). For the human identity, the name comes from the
    /// database.
    pub fn whoami(&self, caller: &Caller) -> Result<IdentityView> {
        self.store.read(|conn| {
            let id = caller.identity_id();
            let identity = identities::get(conn, id)?.ok_or_else(|| {
                Error::internal(format!(
                    "The identity {id} of the caller is not in the database"
                ))
            })?;
            Ok(IdentityView::from(identity))
        })
    }

    /// Releases the identities of the target (the admin operation `identity_release`).
    ///
    /// The target is a token: the call releases its one identity. Else the target is a name:
    /// the call releases each identity with that name that is not released. The human
    /// identity is never released by a name. An identity that is already released does not
    /// change, and it is not in the response. The write makes no entry in the history.
    pub fn identity_release(
        &self,
        caller: &Caller,
        request: IdentityReleaseRequest,
    ) -> Result<IdentityReleaseResponse> {
        let target = required(&request.target, "target")?;
        let hash = auth::hash_token(&target);
        self.store.write(caller.identity_id(), |tx, log| {
            let mut released = Vec::new();
            let by_token = identities::find_by_hash_prefix(tx, &hash[..TOKEN_PREFIX_BYTES])?
                .into_iter()
                .find(|row| bool::from(row.token_hash.as_slice().ct_eq(&hash[..])));
            match by_token {
                Some(row) => {
                    if row.released_at.is_none() {
                        identities::release(tx, row.identity.id, log.now())?;
                        released.push(row.identity);
                    }
                }
                None => {
                    for identity in identities::unreleased_by_name(tx, &target)? {
                        identities::release(tx, identity.id, log.now())?;
                        released.push(identity);
                    }
                }
            }
            Ok(IdentityReleaseResponse {
                released: released.len() as i64,
                identities: released.iter().map(IdentityView::from).collect(),
            })
        })
    }
}

/// The project of the request of `identity`: the explicit project (empty, or a configured
/// project), or the project whose `workspaces` has the workspace. `current` is the config in
/// effect and its schema.
fn project_of(current: &Current, project: Option<&str>, workspace: &str) -> Result<Option<String>> {
    match project.map(str::trim).filter(|project| !project.is_empty()) {
        None => Ok(current
            .schema
            .project_for_workspace(workspace)
            .map(str::to_string)),
        Some(project) => {
            if !current.config.is_project(project) {
                return Err(Error::invalid(
                    "project",
                    format!(
                        "`{project}` is not a configured project. Give an empty project, \
                         or omit it."
                    ),
                ));
            }
            Ok(Some(project.to_string()))
        }
    }
}

/// Reads an argument that must not be empty: the argument without the spaces around it.
pub(crate) fn required(value: &str, field: &str) -> Result<String> {
    let value = value.trim();
    if value.is_empty() {
        return Err(Error::invalid(field, "The argument must not be empty."));
    }
    Ok(value.to_string())
}

/// The id of the gate with the label `label` for an identity on a branch that is not a
/// trunk. A gate that the database does not have is new: it gets the state `open` and `now`
/// as its creation time. A gate that is not open is an error with its state and the advice
/// to choose a new gate.
fn gate_id_for(
    tx: &nazarick_store::rusqlite::Transaction<'_>,
    label: &str,
    now: &str,
) -> Result<i64> {
    match gates::get_by_label(tx, label)? {
        Some(gate) if gate.state != GateState::Open => Err(gate_error(
            "gate",
            label,
            Some(gate.state),
            format!(
                "The gate `{label}` is {}. {ADVICE_NEW_GATE}",
                gate.state.as_str()
            ),
        )),
        Some(gate) => Ok(gate.id),
        None => Ok(gates::insert(tx, label, GateState::Open, now)?.id),
    }
}
