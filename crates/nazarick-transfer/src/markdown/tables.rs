//! The rows of the two-column tables of a page (FR-44, "Fields").
//!
//! The block parser gives the header of a table as one block (the header line and the
//! separator line) and each other row as one block. [`two_column_rows`] keeps the rows of the
//! tables that have exactly 2 columns, in the order of the page, without the header.

use nazarick_core::blocks::BlockDraft;
use nazarick_core::model::BlockKind;

/// Splits one row of a table at each `|` that is not escaped with `\`. Each cell is trimmed.
/// The leading and the trailing empty cell are removed.
pub fn split_row(row: &str) -> Vec<String> {
    let mut cells: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut escaped = false;
    for character in row.chars() {
        match character {
            '\\' if !escaped => {
                escaped = true;
            }
            '|' if !escaped => cells.push(std::mem::take(&mut cell)),
            other => {
                if escaped {
                    cell.push('\\');
                }
                escaped = false;
                cell.push(other);
            }
        }
    }
    if escaped {
        cell.push('\\');
    }
    cells.push(cell);
    let cells: Vec<String> = cells
        .into_iter()
        .map(|cell| cell.trim().to_string())
        .collect();
    let mut cells: Vec<String> = match cells.first() {
        Some(first) if first.is_empty() => cells.into_iter().skip(1).collect(),
        _ => cells,
    };
    match cells.last() {
        Some(last) if last.is_empty() => {
            cells.pop();
        }
        _ => {}
    }
    cells
}

/// Gives the rows of each table with exactly 2 columns, in the order of the page, without
/// the header. Each value is `(the first cell, the second cell)`, trimmed.
///
/// A table with another number of columns gives no row. A row of a blockquote or of a list
/// item is not a table row block, thus it is not a source.
pub fn two_column_rows(blocks: &[BlockDraft]) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    // The number of columns of the last header.
    let mut columns: Option<usize> = None;
    for block in blocks {
        if block.kind != BlockKind::TableRow {
            // A block of another kind ends the table.
            columns = None;
            continue;
        }
        let lines = block.markdown.lines().collect::<Vec<_>>();
        if lines.len() == 2 {
            columns = Some(split_row(lines[0]).len());
            continue;
        }
        if columns == Some(2) {
            let cells = lines.last().map(|line| split_row(line)).unwrap_or_default();
            if cells.len() >= 2 {
                rows.push((cells[0].clone(), cells[1].clone()));
            }
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use nazarick_core::blocks::parse_blocks;

    fn rows(text: &str) -> Vec<(String, String)> {
        two_column_rows(&parse_blocks(text))
    }

    #[test]
    fn a_row_is_split_at_each_pipe_that_is_not_escaped() {
        assert_eq!(
            split_row("| Key | Value |"),
            ["Key".to_string(), "Value".to_string()]
        );
        assert_eq!(split_row("Key | Value"), ["Key", "Value"]);
        assert_eq!(split_row("| a \\| b | c |"), ["a \\| b", "c"]);
        assert_eq!(split_row("| a |"), ["a"]);
        assert_eq!(split_row("|  |  |"), ["", ""]);
    }

    #[test]
    fn a_two_column_table_gives_its_rows_without_the_header() {
        let text = "| Field | Value |\n| --- | --- |\n| owner | Alice |\n| phase | 3 |\n";
        assert_eq!(
            rows(text),
            [
                ("owner".to_string(), "Alice".to_string()),
                ("phase".to_string(), "3".to_string())
            ]
        );
    }

    #[test]
    fn a_table_with_three_columns_is_not_a_source() {
        let text = "| a | b | c |\n| --- | --- | --- |\n| owner | x | Alice |\n";
        assert!(rows(text).is_empty());
    }

    #[test]
    fn the_rows_keep_the_order_of_the_page() {
        let text = "Paragraph.\n\n| Field | Value |\n| --- | --- |\n| first | 1 |\n\nText.\n\n| Field | Value |\n| --- | --- |\n| second | 2 |\n";
        assert_eq!(
            rows(text),
            [
                ("first".to_string(), "1".to_string()),
                ("second".to_string(), "2".to_string())
            ]
        );
    }
}
