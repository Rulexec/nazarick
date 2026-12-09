//! The tokens and the authentication (FR-11, FR-13).
//!
//! A token is 32 random bytes in base64url without padding: 43 characters. The database has
//! the SHA-256 of the token only. The authentication finds the rows with the same first 8
//! bytes of the hash, then it compares the full hash in constant time.
//!
//! A token is valid until its identity is released, or until 24 hours pass without a use.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jiff::Timestamp;
use nazarick_core::error::{Error, ErrorCode, Result};
use nazarick_core::model::GateState;
use nazarick_core::time::format_rfc3339;
use nazarick_store::error_map::SqlResultExt as _;
use nazarick_store::repo::{gates, identities};
use serde_json::json;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq as _;

use crate::caller::Caller;
use crate::use_cases::UseCases;

/// The number of random bytes of a token.
pub const TOKEN_BYTES: usize = 32;

/// The number of characters of a token: 32 bytes in base64url without padding.
pub const TOKEN_CHARS: usize = 43;

/// The number of bytes of the hash of a token.
pub const HASH_BYTES: usize = 32;

/// The number of bytes of the hash that find the candidates of a token.
const PREFIX_BYTES: usize = 8;

/// The time without a use after which a token is expired: 24 hours, in milliseconds.
const IDLE_MILLIS: i64 = 24 * 60 * 60 * 1000;

/// The reason of the error for a token that the database does not have.
pub const REASON_UNKNOWN: &str = "unknown";

/// The reason of the error for a token of a released identity.
pub const REASON_RELEASED: &str = "released";

/// The reason of the error for a token that had no use for 24 hours.
pub const REASON_EXPIRED: &str = "expired";

/// The reason of the error for a write by an identity with a gate that is not open.
pub const REASON_GATE_CLOSED: &str = "gate_closed";

/// The advice for an identity with a gate that is not open.
pub const ADVICE_NEW_GATE: &str = "Call `identity` again with a new gate.";

/// Makes a new token: 32 random bytes in base64url without padding.
pub fn new_token() -> Result<String> {
    let mut bytes = [0u8; TOKEN_BYTES];
    getrandom::fill(&mut bytes).map_err(Error::internal)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// The SHA-256 of the token `token`.
pub fn hash_token(token: &str) -> [u8; HASH_BYTES] {
    let digest = Sha256::digest(token.as_bytes());
    let mut hash = [0u8; HASH_BYTES];
    hash.copy_from_slice(digest.as_slice());
    hash
}

/// The row of the identity of the token `token`, or `None` when no identity has the token.
///
/// The candidates are the rows with the same first 8 bytes of the hash. The full hash of each
/// candidate is compared in constant time.
pub fn row_of_token(
    conn: &nazarick_store::rusqlite::Connection,
    token: &str,
) -> Result<Option<identities::IdentityRow>> {
    let hash = hash_token(token);
    let row = identities::find_by_hash_prefix(conn, &hash[..PREFIX_BYTES])?
        .into_iter()
        .find(|row| bool::from(row.token_hash.as_slice().ct_eq(&hash[..])));
    Ok(row)
}

/// `true` when the last use of the token is more than 24 hours before `now`.
fn is_expired(last_used_at: &str, now: Timestamp) -> Result<bool> {
    let last_used = last_used_at.parse::<Timestamp>().map_err(|error| {
        Error::internal(format!(
            "The database has a time of the last use that is not RFC 3339 text: {error}"
        ))
    })?;
    Ok(now.as_millisecond() - last_used.as_millisecond() > IDLE_MILLIS)
}

/// Authenticates the token `token` and gives the caller of the token (FR-13).
///
/// - No identity has the token: `unauthorized` with the reason `unknown`.
/// - The identity is released: `unauthorized` with the reason `released`.
/// - The token had no use for more than 24 hours: the identity is released, and the result
///   is `unauthorized` with the reason `expired`.
/// - Else the time of the last use of the identity is now, and the result is the agent.
pub fn authenticate(app: &UseCases, token: &str) -> Result<Caller> {
    let time = app.clock.now();
    let now = format_rfc3339(time);
    app.store.read(|conn| {
        let Some(row) = row_of_token(conn, token)? else {
            tracing::debug!(reason = REASON_UNKNOWN, "The token gives no identity");
            return Err(Error::unauthorized(REASON_UNKNOWN));
        };
        if row.released_at.is_some() {
            return Err(Error::unauthorized(REASON_RELEASED));
        }
        if is_expired(&row.last_used_at, time)? {
            // The release is one small transaction on the connection of the read.
            let tx = conn.unchecked_transaction().internal()?;
            identities::release(&tx, row.identity.id, &now)?;
            tx.commit().internal()?;
            tracing::debug!(
                identity = row.identity.id,
                reason = REASON_EXPIRED,
                "The token is expired"
            );
            return Err(Error::unauthorized(REASON_EXPIRED));
        }
        identities::touch(conn, row.identity.id, &now)?;
        Ok(Caller::agent(row.identity))
    })
}

/// The error of a write by an identity with the gate `label` that is not open (decision 18 of
/// the grand plan): `unauthorized` with the reason `gate_closed`.
pub fn gate_closed(label: &str, state: Option<GateState>) -> Error {
    let state = state.map_or_else(|| "unknown".to_string(), |state| state.as_str().to_string());
    Error::new(
        ErrorCode::Unauthorized,
        format!("Unauthorized: the gate `{label}` is {state}. {ADVICE_NEW_GATE}"),
        json!({
            "reason": REASON_GATE_CLOSED,
            "gate": label,
            "gate_state": state,
            "advice": ADVICE_NEW_GATE,
        }),
    )
}

/// Checks that the caller can write (decision 18 of the grand plan).
///
/// The caller has no gate, or its gate is `open`: `Ok`. Else the result is `unauthorized` with
/// the reason `gate_closed`. A read by that caller stays valid.
pub fn check_can_write(app: &UseCases, caller: &Caller) -> Result<()> {
    let Some(label) = caller.gate() else {
        return Ok(());
    };
    let label = label.to_string();
    let state = app
        .store
        .read(|conn| Ok(gates::get_by_label(conn, &label)?.map(|gate| gate.state)))?;
    match state {
        Some(GateState::Open) => Ok(()),
        state => Err(gate_closed(&label, state)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_has_43_characters_and_32_bytes_in_base64url() {
        let token = new_token().unwrap();
        assert_eq!(token.len(), TOKEN_CHARS, "{token}");
        assert!(token.is_ascii());
        assert!(
            token
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        );
        assert!(!token.contains('='));
        assert_eq!(URL_SAFE_NO_PAD.decode(&token).unwrap().len(), 32);
        assert_ne!(token, new_token().unwrap());
    }

    #[test]
    fn the_hash_of_a_token_is_the_sha256_of_32_bytes() {
        // The SHA-256 of the empty text.
        assert_eq!(
            hash_token(""),
            [
                0xe3, 0xb0, 0xc4, 0x42, 0x98, 0xfc, 0x1c, 0x14, 0x9a, 0xfb, 0xf4, 0xc8, 0x99, 0x6f,
                0xb9, 0x24, 0x27, 0xae, 0x41, 0xe4, 0x64, 0x9b, 0x93, 0x4c, 0xa4, 0x95, 0x99, 0x1b,
                0x78, 0x52, 0xb8, 0x55,
            ]
        );
        let token = new_token().unwrap();
        assert_eq!(hash_token(&token), hash_token(&token));
        assert_ne!(hash_token(&token), hash_token("other"));
    }

    #[test]
    fn a_token_is_expired_after_24_hours_without_a_use() {
        let last = "2026-11-26T10:00:00.000Z";
        let at = |text: &str| text.parse::<Timestamp>().unwrap();
        assert!(!is_expired(last, at("2026-11-27T10:00:00.000Z")).unwrap());
        assert!(is_expired(last, at("2026-11-27T10:00:00.001Z")).unwrap());
        assert!(is_expired("bad", at("2026-11-26T10:00:00.000Z")).is_err());
    }

    #[test]
    fn the_error_of_a_closed_gate_has_the_reason_and_the_advice() {
        let error = gate_closed("g1", Some(GateState::Released));
        assert_eq!(error.code, ErrorCode::Unauthorized);
        assert_eq!(
            error.details,
            json!({
                "reason": "gate_closed",
                "gate": "g1",
                "gate_state": "released",
                "advice": ADVICE_NEW_GATE,
            })
        );
        assert_eq!(
            gate_closed("g1", None).details["gate_state"],
            json!("unknown")
        );
    }
}
