//! The conversion of the errors of SQLite to the error type of Nazarick.
//!
//! An error of a constraint that a use case does not expect becomes an error with the code
//! `internal` and the message of SQLite.
//!
//! The crate `nazarick-store` cannot have `impl From<rusqlite::Error> for Error`: Rust permits
//! an implementation of a foreign trait only when one of its types is local to the crate, and
//! `rusqlite::Error` and `Error` are both foreign here (the orphan rule). Thus the conversion
//! has two forms:
//!
//! - the function [`sqlite`], and
//! - the extension trait [`SqlResultExt`], with the method [`SqlResultExt::internal`], that
//!   turns a result of SQLite into a result of Nazarick.

use nazarick_core::error::{Error, Result};

/// Makes the error of Nazarick for an error of SQLite: the code `internal` and the message of
/// SQLite.
pub fn sqlite(error: rusqlite::Error) -> Error {
    Error::internal(error)
}

/// Makes the error of Nazarick for an error of the file system, with the name of the operation.
pub fn io(operation: &str, error: std::io::Error) -> Error {
    Error::internal(format!("{operation}: {error}"))
}

/// Makes the error of Nazarick for an error of JSON, with the name of the operation.
pub fn json(operation: &str, error: serde_json::Error) -> Error {
    Error::internal(format!("{operation}: {error}"))
}

/// Turns a result of SQLite that can have no row into an option: a result with no row is
/// `None`, and it is not an error.
pub fn optional<T>(result: rusqlite::Result<T>) -> Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(error) => Err(sqlite(error)),
    }
}

/// The results of SQLite, with a conversion to the results of Nazarick.
pub trait SqlResultExt<T> {
    /// Converts the error of SQLite into an error of Nazarick with the code `internal`.
    fn internal(self) -> Result<T>;
}

impl<T> SqlResultExt<T> for rusqlite::Result<T> {
    fn internal(self) -> Result<T> {
        self.map_err(sqlite)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nazarick_core::error::ErrorCode;
    use rusqlite::Connection;

    #[test]
    fn an_error_of_sqlite_keeps_its_message_and_has_the_code_internal() {
        let conn = Connection::open_in_memory().unwrap();
        let error = conn
            .query_row("SELECT name FROM no_such_table", [], |row| {
                row.get::<_, String>(0)
            })
            .unwrap_err();
        let mapped = sqlite(error);
        assert_eq!(mapped.code, ErrorCode::Internal);
        assert_eq!(mapped.message, "no such table: no_such_table");
    }

    #[test]
    fn the_extension_turns_a_result_of_sqlite_into_a_result_of_nazarick() {
        let conn = Connection::open_in_memory().unwrap();
        let value: i64 = conn
            .query_row("SELECT 1 + 1", [], |row| row.get(0))
            .internal()
            .unwrap();
        assert_eq!(value, 2);

        // A value of a type that the column does not have is an error of conversion.
        let error = conn
            .query_row("SELECT 1 + 1", [], |row| row.get::<_, String>(0))
            .internal()
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::Internal);
        assert!(
            error
                .message
                .starts_with("Invalid column type Integer at index: 0"),
            "{}",
            error.message
        );
    }

    #[test]
    fn an_error_of_a_file_or_of_json_names_the_operation() {
        let error = io(
            "The store cannot read the metadata of a snapshot",
            std::io::Error::new(std::io::ErrorKind::NotFound, "no file"),
        );
        assert_eq!(error.code, ErrorCode::Internal);
        assert_eq!(
            error.message,
            "The store cannot read the metadata of a snapshot: no file"
        );

        let error = json(
            "The store cannot read the metadata of a snapshot",
            serde_json::from_str::<serde_json::Value>("{").unwrap_err(),
        );
        assert_eq!(error.code, ErrorCode::Internal);
        assert!(
            error
                .message
                .starts_with("The store cannot read the metadata of a snapshot: ")
        );
    }
}
