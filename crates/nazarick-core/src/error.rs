//! The error type of Nazarick.
//!
//! Each error has a code for the caller of the API, a message for a human and details that
//! depend on the code.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The code of an error. The JSON name of each code is in snake_case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// The caller has no right for the operation.
    Unauthorized,
    /// An argument of the call has a bad value.
    InvalidArgument,
    /// An entity is not in the database.
    NotFound,
    /// The call names a state that is not the current state, for example a stale write.
    Conflict,
    /// An error inside Nazarick.
    Internal,
    /// Nazarick does not answer: the daemon does not run, or the transport failed.
    Unavailable,
}

impl ErrorCode {
    /// The JSON name of the code.
    pub fn as_str(&self) -> &'static str {
        match self {
            ErrorCode::Unauthorized => "unauthorized",
            ErrorCode::InvalidArgument => "invalid_argument",
            ErrorCode::NotFound => "not_found",
            ErrorCode::Conflict => "conflict",
            ErrorCode::Internal => "internal",
            ErrorCode::Unavailable => "unavailable",
        }
    }

    /// The code with the JSON name, or `None` when the name is not a code.
    pub fn parse(name: &str) -> Option<ErrorCode> {
        match name {
            "unauthorized" => Some(ErrorCode::Unauthorized),
            "invalid_argument" => Some(ErrorCode::InvalidArgument),
            "not_found" => Some(ErrorCode::NotFound),
            "conflict" => Some(ErrorCode::Conflict),
            "internal" => Some(ErrorCode::Internal),
            "unavailable" => Some(ErrorCode::Unavailable),
            _ => None,
        }
    }
}

/// An error of Nazarick.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("{message}")]
pub struct Error {
    /// The code for the caller of the API.
    pub code: ErrorCode,
    /// The message for a human.
    pub message: String,
    /// The details that depend on the code, for example the field of an invalid argument.
    pub details: Value,
}

/// The result type of each fallible function of Nazarick.
pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    /// Makes an error from its three parts.
    pub fn new(code: ErrorCode, message: impl Into<String>, details: Value) -> Error {
        Error {
            code,
            message: message.into(),
            details,
        }
    }

    /// Makes an `invalid_argument` error: a field has a bad value.
    /// The details are `{"field": field}`.
    pub fn invalid(field: &str, message: impl Into<String>) -> Error {
        Error::new(
            ErrorCode::InvalidArgument,
            message,
            json!({ "field": field }),
        )
    }

    /// Makes an `unauthorized` error.
    /// The details are `{"reason": reason}`.
    pub fn unauthorized(reason: &str) -> Error {
        Error::new(
            ErrorCode::Unauthorized,
            format!("Unauthorized: {reason}"),
            json!({ "reason": reason }),
        )
    }

    /// Makes a `not_found` error: the entity `what` with this `id` is not in the database.
    /// The details are `{"what": what, "id": id}`. The `id` keeps its JSON type: an item id is
    /// a number, and a block id or a name is a string.
    pub fn not_found(what: &str, id: impl Serialize) -> Error {
        let id = serde_json::to_value(&id).unwrap_or(Value::Null);
        let text = match &id {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        Error::new(
            ErrorCode::NotFound,
            format!("{what} not found: {text}"),
            json!({ "what": what, "id": id }),
        )
    }

    /// Makes a `conflict` error for a stale write: the current version of the item is
    /// `current_version`.
    /// The details are `{"current_version": current_version}`.
    pub fn conflict(current_version: i64) -> Error {
        Error::new(
            ErrorCode::Conflict,
            format!("Conflict: the current version is {current_version}"),
            json!({ "current_version": current_version }),
        )
    }

    /// Makes an `internal` error. The message is the text of the source.
    pub fn internal(source: impl std::fmt::Display) -> Error {
        Error::new(ErrorCode::Internal, source.to_string(), json!({}))
    }

    /// Makes an `unavailable` error: the daemon at `address` does not answer.
    /// The details are `{"address": address}`.
    pub fn unavailable(address: &str, message: impl Into<String>) -> Error {
        Error::new(
            ErrorCode::Unavailable,
            message,
            json!({ "address": address }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_CODES: [ErrorCode; 6] = [
        ErrorCode::Unauthorized,
        ErrorCode::InvalidArgument,
        ErrorCode::NotFound,
        ErrorCode::Conflict,
        ErrorCode::Internal,
        ErrorCode::Unavailable,
    ];

    #[test]
    fn invalid_sets_the_code_and_the_details() {
        let error = Error::invalid("priority", "The value is not allowed.");
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert_eq!(error.message, "The value is not allowed.");
        assert_eq!(error.details, json!({ "field": "priority" }));
    }

    #[test]
    fn unauthorized_sets_the_code_and_the_details() {
        let error = Error::unauthorized("gate_closed");
        assert_eq!(error.code, ErrorCode::Unauthorized);
        assert_eq!(error.details, json!({ "reason": "gate_closed" }));
        assert_eq!(error.message, "Unauthorized: gate_closed");
    }

    #[test]
    fn not_found_sets_the_code_and_the_details() {
        let error = Error::not_found("item", 42);
        assert_eq!(error.code, ErrorCode::NotFound);
        assert_eq!(error.details, json!({ "what": "item", "id": 42 }));
        assert_eq!(error.message, "item not found: 42");

        let error = Error::not_found("block", "abcd1234");
        assert_eq!(error.details, json!({ "what": "block", "id": "abcd1234" }));
        assert_eq!(error.message, "block not found: abcd1234");
    }

    #[test]
    fn conflict_sets_the_code_and_the_details() {
        let error = Error::conflict(7);
        assert_eq!(error.code, ErrorCode::Conflict);
        assert_eq!(error.details, json!({ "current_version": 7 }));
    }

    #[test]
    fn internal_sets_the_code_and_the_details() {
        let error = Error::internal("the disk is full");
        assert_eq!(error.code, ErrorCode::Internal);
        assert_eq!(error.message, "the disk is full");
        assert_eq!(error.details, json!({}));
    }

    #[test]
    fn unavailable_sets_the_code_and_the_details() {
        let error = Error::unavailable("127.0.0.1:8080", "nazarick-ctl serve does not run.");
        assert_eq!(error.code, ErrorCode::Unavailable);
        assert_eq!(error.message, "nazarick-ctl serve does not run.");
        assert_eq!(error.details, json!({ "address": "127.0.0.1:8080" }));
    }

    #[test]
    fn there_are_6_codes() {
        assert_eq!(ALL_CODES.len(), 6);
    }

    #[test]
    fn display_gives_the_message() {
        let error = Error::invalid("title", "The title is empty.");
        assert_eq!(error.to_string(), "The title is empty.");
        let _: &dyn std::fmt::Display = &error;
        let _: &dyn std::error::Error = &error;
    }

    #[test]
    fn each_code_has_its_json_name_in_snake_case() {
        let names = [
            "unauthorized",
            "invalid_argument",
            "not_found",
            "conflict",
            "internal",
            "unavailable",
        ];
        for (code, name) in ALL_CODES.iter().zip(names) {
            assert_eq!(code.as_str(), name);
            assert_eq!(serde_json::to_value(code).unwrap(), json!(name));
            assert_eq!(ErrorCode::parse(name), Some(*code));
        }
        assert_eq!(ErrorCode::parse("InvalidArgument"), None);
    }

    #[test]
    fn an_error_keeps_its_parts_in_json() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let error = Error::conflict(3);
        let json = serde_json::to_value(&error)?;
        assert_eq!(
            json,
            json!({
                "code": "conflict",
                "message": "Conflict: the current version is 3",
                "details": { "current_version": 3 },
            })
        );
        let back: Error = serde_json::from_value(json)?;
        assert_eq!(back, error);
        Ok(())
    }
}
