//! The command `history`.

use std::io::Write;

use nazarick_app::api::Api;
use nazarick_app::dto::{HistoryRequest, HistoryResponse, HistoryView};
use nazarick_app::time_args::parse_time_field;
use nazarick_core::error::Result;
use nazarick_core::model::ItemId;

use crate::commands::print_answer;
use crate::output::table;

/// The text of `history` when the answer has no entry.
const NO_HISTORY: &str = "no history";

/// The headers of the table of the history.
const HEADERS: [&str; 5] = ["seq", "at", "identity", "item", "operation"];

/// Prints the entries of the history, the newest entry first. The filters are optional: `item`
/// is the id of an item, `identity` is the name of an identity, `since` is a time (RFC 3339 or
/// a date) and `limit` is the maximum number of entries.
///
/// The history is an admin operation: the credential is always the human identity, so the
/// method `history` of the API takes no credential.
pub fn history(
    api: &dyn Api,
    out: &mut dyn Write,
    json: bool,
    item: Option<i64>,
    identity: Option<String>,
    since: Option<String>,
    limit: Option<u32>,
) -> Result<()> {
    let request = HistoryRequest {
        item: item.map(ItemId),
        identity,
        since: since
            .as_deref()
            .map(|value| parse_time_field("since", value))
            .transpose()?,
        limit,
    };
    let response = api.history(request)?;
    print_answer(&response, history_text, json, out)
}

/// The text form of the answer of `history`: a table with one line per entry, or `no history`.
pub fn history_text(response: &HistoryResponse) -> String {
    history_entries_text(&response.entries)
}

/// The text form of a list of entries of the history: a table with one line per entry, or
/// `no history`. `show` uses it for the history of an item.
pub(crate) fn history_entries_text(entries: &[HistoryView]) -> String {
    if entries.is_empty() {
        return NO_HISTORY.to_string();
    }
    let rows: Vec<Vec<String>> = entries.iter().map(entry_row).collect();
    table(&HEADERS, &rows)
}

/// The row of an entry. The item is empty (thus `-` in the table) when the entry has no item.
fn entry_row(entry: &HistoryView) -> Vec<String> {
    vec![
        entry.seq.to_string(),
        entry.at.clone(),
        entry.identity.name.clone(),
        entry.item_id.map(|id| id.to_string()).unwrap_or_default(),
        entry.operation.clone(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use nazarick_app::dto::IdentityView;

    /// An entry of the history: the identity `agent` made the item 12. `item_id` is the item
    /// of the entry.
    fn entry(item_id: Option<i64>) -> HistoryView {
        HistoryView {
            seq: 1,
            entry: 3,
            at: "2026-11-26T10:00:00Z".to_string(),
            identity: IdentityView {
                name: "agent".to_string(),
                workspace: "ws".to_string(),
                project: None,
                branch: Some("main".to_string()),
                gate: None,
            },
            item_id: item_id.map(ItemId),
            block_id: None,
            operation: "item_create".to_string(),
            entity: None,
            before: None,
            after: None,
            ref_seq: None,
        }
    }

    #[test]
    fn history_text_says_no_history_when_there_is_no_entry() {
        assert_eq!(
            history_text(&HistoryResponse {
                entries: Vec::new()
            }),
            "no history"
        );
    }

    #[test]
    fn history_text_gives_the_table_with_the_headers() {
        let response = HistoryResponse {
            entries: vec![entry(Some(12))],
        };
        assert_eq!(
            history_text(&response),
            [
                "seq  at                    identity  item  operation",
                "1    2026-11-26T10:00:00Z  agent     12    item_create",
            ]
            .join("\n")
                + "\n"
        );
    }

    #[test]
    fn history_text_gives_a_dash_for_the_item_of_an_entry_without_item() {
        let response = HistoryResponse {
            entries: vec![entry(Some(12)), entry(None)],
        };
        assert_eq!(
            history_text(&response),
            [
                "seq  at                    identity  item  operation",
                "1    2026-11-26T10:00:00Z  agent     12    item_create",
                "1    2026-11-26T10:00:00Z  agent     -     item_create",
            ]
            .join("\n")
                + "\n"
        );
    }
}
