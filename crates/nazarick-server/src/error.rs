//! The HTTP response of an error: `{error: {code, message, details}}` (FR-54).

use axum::http::StatusCode;
use axum::response::Json;
use nazarick_core::error::{Error, ErrorCode};
use serde_json::{Value, json};

/// The response of a handler: the HTTP status and the JSON body.
pub type Reply = (StatusCode, Json<Value>);

/// The HTTP status of a code of error.
pub fn status_of(code: ErrorCode) -> StatusCode {
    match code {
        ErrorCode::Unauthorized => StatusCode::UNAUTHORIZED,
        ErrorCode::InvalidArgument => StatusCode::BAD_REQUEST,
        ErrorCode::NotFound => StatusCode::NOT_FOUND,
        ErrorCode::Conflict => StatusCode::CONFLICT,
        ErrorCode::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        // The daemon does not give this code. The CLI gives it when the daemon does not answer.
        ErrorCode::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

/// The response of an error: the status of its code, and its three parts in the body.
pub fn error_response(error: &Error) -> Reply {
    (status_of(error.code), Json(json!({ "error": error })))
}

/// The response for a request to an unknown path: `404` with the code `not_found`.
pub fn not_found_response(message: &str) -> Reply {
    error_response(&Error::new(ErrorCode::NotFound, message, json!({})))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_gives_the_status_503() {
        assert_eq!(
            status_of(ErrorCode::Unavailable),
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert_eq!(status_of(ErrorCode::Unavailable).as_u16(), 503);
    }
}
