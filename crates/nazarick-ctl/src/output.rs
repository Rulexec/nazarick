//! The output of the commands: the JSON form, the text forms and the errors.

use std::borrow::Cow;
use std::io::Write;

use nazarick_core::error::{Error, ErrorCode, Result};
use serde::Serialize;

/// The space between two columns of a table, and between two pairs of a line.
const GAP: &str = "  ";

/// The text of a cell that is empty, and of a value that is empty.
const EMPTY: &str = "-";

/// Writes the JSON form of `value` on `out`: the pretty JSON, then a line break.
pub fn print_json<T: Serialize>(value: &T, out: &mut dyn Write) -> Result<()> {
    let text = serde_json::to_string_pretty(value)
        .map_err(|error| Error::internal(format!("Cannot encode the answer as JSON: {error}")))?;
    write_text(out, &text)
}

/// Writes a text form on `out`.
///
/// A text form has no line break at its end, and the function adds one. The text of [`table`]
/// has a line break at the end of each line, and the function adds none.
pub fn print_text(text: &str, out: &mut dyn Write) -> Result<()> {
    write_text(out, text)
}

/// Writes an error on stderr: the compact JSON `{"error": {code, message, details}}` with
/// `json`, or `error: <message>`. A failure of the write on stderr is ignored.
pub fn print_error(error: &Error, json: bool) {
    let stderr = std::io::stderr();
    let _ = writeln!(stderr.lock(), "{}", error_text(error, json));
}

/// `true` when the error comes from a write on a pipe whose reader is closed, for example
/// `nazarick-ctl list | head`. The reader got what it wanted, so this is not a failure.
///
/// An error with the code `Unavailable` gives `false`: it comes from the call of the daemon,
/// never from a write on stdout.
pub fn is_broken_pipe(error: &Error) -> bool {
    if error.code == ErrorCode::Unavailable {
        return false;
    }
    let message = error.message.to_ascii_lowercase();
    message.contains("os error 32") || message.contains("broken pipe")
}

/// Makes a table with aligned columns: two spaces between the columns, a line break at the
/// end of each line, and `-` for an empty cell. The last column has no space at its end.
///
/// A row with fewer cells than the headers gives `-` in the cells that it does not have.
pub fn table(headers: &[&str], rows: &[Vec<String>]) -> String {
    let columns = headers
        .len()
        .max(rows.iter().map(Vec::len).max().unwrap_or(0));
    let mut lines: Vec<Vec<String>> = Vec::with_capacity(rows.len() + 1);
    lines.push(headers.iter().map(|header| (*header).to_string()).collect());
    lines.extend(rows.iter().cloned());

    let mut widths = vec![0; columns];
    for line in &mut lines {
        line.resize(columns, String::new());
        for (index, cell) in line.iter().enumerate() {
            widths[index] = widths[index].max(cell_text(cell).chars().count());
        }
    }

    let mut text = String::new();
    for line in &lines {
        for (index, cell) in line.iter().enumerate() {
            if index > 0 {
                text.push_str(GAP);
            }
            let cell = cell_text(cell);
            let width = cell.chars().count();
            text.push_str(&cell);
            if index + 1 < columns {
                text.push_str(&" ".repeat(widths[index] - width));
            }
        }
        text.push('\n');
    }
    text
}

/// Makes one line of `key=value` pairs: two spaces between the pairs, and `-` for an empty
/// value.
pub fn one_line(pairs: &[(&str, String)]) -> String {
    pairs
        .iter()
        .map(|(key, value)| format!("{key}={}", cell_text(value)))
        .collect::<Vec<_>>()
        .join(GAP)
}

/// The text of an error for stderr: the compact JSON, or `error: <message>`.
fn error_text(error: &Error, json: bool) -> String {
    if !json {
        return format!("error: {}", error.message);
    }
    serde_json::to_string(&ErrorBody { error }).unwrap_or_else(|encode_error| {
        format!("error: Cannot encode the error as JSON: {encode_error}")
    })
}

/// The JSON form of an error on stderr: `{"error": {code, message, details}}`. The body is a
/// struct, so the order of the members is the order of the fields of `Error`.
#[derive(Serialize)]
struct ErrorBody<'a> {
    error: &'a Error,
}

/// The text of a cell: the cell, or `-` when the cell is empty.
fn cell_text(cell: &str) -> Cow<'_, str> {
    if cell.is_empty() {
        Cow::Borrowed(EMPTY)
    } else {
        Cow::Borrowed(cell)
    }
}

/// Writes `text` on stdout, with one line break at its end.
fn write_text(out: &mut dyn Write, text: &str) -> Result<()> {
    let mut output = String::with_capacity(text.len() + 1);
    output.push_str(text);
    if !text.ends_with('\n') {
        output.push('\n');
    }
    out.write_all(output.as_bytes()).map_err(stdout_error)
}

/// The error of a write on stdout. The message has the text of the system error, so that
/// [`is_broken_pipe`] can find a closed pipe.
fn stdout_error(error: std::io::Error) -> Error {
    Error::internal(format!("Cannot write on stdout: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row of a table from the cells.
    fn row(cells: &[&str]) -> Vec<String> {
        cells.iter().map(|cell| (*cell).to_string()).collect()
    }

    #[test]
    fn table_aligns_the_columns_and_gives_a_dash_for_an_empty_cell() {
        let text = table(
            &["id", "kind", "title"],
            &[row(&["12", "task", ""]), row(&["7", "memory", "Notes"])],
        );
        assert_eq!(
            text,
            "id  kind    title\n12  task    -\n7   memory  Notes\n"
        );
    }

    #[test]
    fn table_gives_a_dash_for_a_cell_that_a_row_does_not_have() {
        assert_eq!(table(&["id", "kind"], &[row(&["12"])]), "id  kind\n12  -\n");
    }

    #[test]
    fn one_line_gives_each_key_with_an_equal_sign() {
        assert_eq!(
            one_line(&[("a", "1".to_string()), ("k", "v".to_string())]),
            "a=1  k=v"
        );
    }

    #[test]
    fn one_line_gives_a_dash_for_an_empty_value() {
        assert_eq!(
            one_line(&[("a", String::new()), ("k", "v".to_string())]),
            "a=-  k=v"
        );
    }

    #[test]
    fn print_json_writes_the_pretty_json_and_a_line_break() {
        let mut out = Vec::new();
        print_json(&vec![1, 2], &mut out).unwrap();
        assert_eq!(String::from_utf8(out).unwrap(), "[\n  1,\n  2\n]\n");
    }

    #[test]
    fn print_text_adds_one_line_break() {
        let mut out = Vec::new();
        print_text("a  b", &mut out).unwrap();
        print_text("c\n", &mut out).unwrap();
        assert_eq!(String::from_utf8(out).unwrap(), "a  b\nc\n");
    }

    #[test]
    fn error_text_has_the_form_of_each_mode() {
        let error = Error::invalid("name", "The name is empty.");
        assert_eq!(error_text(&error, false), "error: The name is empty.");
        assert_eq!(
            error_text(&error, true),
            r#"{"error":{"code":"invalid_argument","message":"The name is empty.","details":{"field":"name"}}}"#
        );
    }

    #[test]
    fn a_closed_pipe_is_in_the_message_of_the_write_error() {
        let error = stdout_error(std::io::Error::new(
            std::io::ErrorKind::BrokenPipe,
            "broken pipe",
        ));
        assert!(is_broken_pipe(&error));
        assert!(!is_broken_pipe(&Error::invalid(
            "name",
            "The name is empty."
        )));
    }

    #[test]
    fn an_unavailable_error_is_not_a_broken_pipe() {
        let error = Error::unavailable(
            "127.0.0.1:8080",
            "nazarick-ctl serve does not answer on 127.0.0.1:8080: os error 32: broken pipe. \
             Start it with: nazarick-ctl serve",
        );
        assert!(!is_broken_pipe(&error));
    }
}
