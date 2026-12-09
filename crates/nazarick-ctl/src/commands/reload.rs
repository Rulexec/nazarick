//! The command `reload`: the daemon reads its config file again.

use std::io::Write;

use nazarick_app::api::RemoteApi;
use nazarick_app::dto::ReloadReport;
use nazarick_core::config::ConfigChange;
use nazarick_core::error::{Error, ErrorCode, Result};

use crate::commands::print_answer;
use crate::output::table;

/// The advice when the command does not find the daemon. The command reads the config file to
/// find the port and the admin token: a change of `server.port` or of `data_dir` makes it look
/// for the daemon where it does not run. The command adds it to the error of the client.
const ADVICE: &str = "A change of server.port or data_dir in the config file is the usual \
                      cause: the daemon keeps its old values. Stop the daemon and start it \
                      again.";

/// Makes the daemon read its config file again. The result has the keys that the reload
/// applied and the keys that need a restart of the daemon. The error `unavailable` gets the
/// advice: the daemon can stop between the open of its client and the call.
pub fn reload(api: &RemoteApi, out: &mut dyn Write, json: bool) -> Result<()> {
    let report = api.reload().map_err(unavailable_with_advice)?;
    print_answer(&report, text, json, out)
}

/// Adds the advice to the error `unavailable`: the command reads the config file to find the
/// port and the admin token of the daemon, and a change of `server.port` or of `data_dir`
/// makes it look for the daemon where it does not run. The advice is a new sentence: a
/// period and a space separate it from the message of the base, with no double period when
/// that message has its period. `main` calls the function when the client of the daemon
/// cannot open, for the command `reload` only; `reload` calls it when the call fails.
pub(crate) fn unavailable_with_advice(error: Error) -> Error {
    if error.code != ErrorCode::Unavailable {
        return error;
    }
    let message = error.message.trim_end_matches('.');
    Error::new(error.code, format!("{message}. {ADVICE}"), error.details)
}

/// The text form of the report of a reload.
fn text(report: &ReloadReport) -> String {
    let mut text = format!("The daemon read the config file {} again.\n", report.path);
    if report.changed.is_empty() {
        text.push_str("No key changed.\n");
    } else {
        text.push_str("Changed keys:\n");
        text.push_str(&table(&["Key", "Old", "New"], &rows(&report.changed)));
    }
    if !report.restart.is_empty() {
        text.push_str("A restart of the daemon is necessary for these keys:\n");
        text.push_str(&table(&["Key", "Old", "New"], &rows(&report.restart)));
    }
    text
}

/// The rows of the table of a list of changes: the key, the old value and the new value. An
/// absent value is `-`.
fn rows(changes: &[ConfigChange]) -> Vec<Vec<String>> {
    changes
        .iter()
        .map(|change| {
            vec![
                change.key.clone(),
                change.old.clone().unwrap_or_else(|| "-".to_string()),
                change.new.clone().unwrap_or_else(|| "-".to_string()),
            ]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_has_the_two_lists_and_says_when_nothing_changed() {
        let change = |key: &str, old: Option<&str>, new: Option<&str>| ConfigChange {
            key: key.to_string(),
            old: old.map(str::to_string),
            new: new.map(str::to_string),
        };
        let mut report = ReloadReport {
            path: "/tmp/config.yaml".to_string(),
            changed: Vec::new(),
            restart: Vec::new(),
        };
        let nothing = text(&report);
        assert!(nothing.contains("/tmp/config.yaml"), "{nothing}");
        assert!(nothing.contains("No key changed."), "{nothing}");
        assert!(!nothing.contains("restart"), "{nothing}");

        report.changed = vec![
            change("projects.demo", None, Some("a project")),
            change("search.weights.title", Some("5.0"), Some("6.0")),
        ];
        report.restart = vec![change("server.web_port", Some("7412"), Some("7413"))];
        let text = text(&report);
        assert!(text.starts_with("The daemon read the config file /tmp/config.yaml again.\n"));
        assert!(text.contains("Changed keys:\nKey"), "{text}");
        assert!(
            text.contains("projects.demo         -    a project"),
            "{text}"
        );
        assert!(text.contains("search.weights.title  5.0  6.0"), "{text}");
        assert!(
            text.contains("A restart of the daemon is necessary for these keys:\nKey"),
            "{text}"
        );
        assert!(text.contains("server.web_port  7412  7413"), "{text}");
    }

    #[test]
    fn the_advice_is_on_the_error_unavailable_only() {
        let unavailable = Error::unavailable("127.0.0.1:7411", "no daemon");
        let with_advice = unavailable_with_advice(unavailable);
        assert_eq!(with_advice.code, ErrorCode::Unavailable);
        // The message of the base has no period: the advice is a new sentence.
        assert_eq!(with_advice.message, format!("no daemon. {ADVICE}"));
        assert_eq!(
            with_advice.details.to_string(),
            "{\"address\":\"127.0.0.1:7411\"}"
        );

        // A message of the base with its period gives no double period.
        let with_period = Error::new(ErrorCode::Unavailable, "No daemon.", serde_json::json!({}));
        assert_eq!(
            unavailable_with_advice(with_period).message,
            format!("No daemon. {ADVICE}")
        );

        let other = Error::not_found("source", "notes");
        assert_eq!(unavailable_with_advice(other.clone()), other);
    }
}
