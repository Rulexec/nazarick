//! The command `ask`.

use std::io::Write;

use nazarick_app::api::{Api, Auth};
use nazarick_app::dto::{AskAnswer, AskInput};
use nazarick_core::error::Result;

use crate::commands::items::parse_kind;
use crate::commands::print_answer;
use crate::commands::search::{items_text, split_list};

/// The reason of the fallback of the version 1.
const NO_LLM: &str = "no_llm";

/// The options of `ask`, as the parser of the command line reads them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskArgs {
    /// The question.
    pub question: String,
    /// The names of the kinds, separated by commas. `None` is each kind.
    pub kinds: Option<String>,
    /// The names of the projects, separated by commas.
    pub project: Option<String>,
    /// The maximum number of blocks in the answer.
    pub limit: Option<u32>,
}

/// Answers a question (FR-36 to FR-39). `kinds` is a list of names of kinds separated by
/// commas, and `project` is a list of names of projects (see [`split_list`]).
///
/// The credential is always the human identity: the CLI has no token of an agent.
pub fn ask(api: &dyn Api, out: &mut dyn Write, json: bool, arguments: AskArgs) -> Result<()> {
    let AskArgs {
        question,
        kinds,
        project,
        limit,
    } = arguments;
    let input = AskInput {
        question,
        kinds: match kinds {
            None => Vec::new(),
            Some(value) if value.trim().is_empty() => Vec::new(),
            Some(value) => parse_kinds(&value)?,
        },
        projects: project
            .map(|value| split_list("project", &value))
            .transpose()?,
        limit,
    };
    let response = api.ask(&Auth::Human, input)?;
    print_answer(&response, ask_text, json, out)
}

/// The kinds from `--kinds`: a list of names of kinds separated by commas, or an empty list
/// for each kind. The errors are those of [`split_list`] and of [`parse_kind`].
fn parse_kinds(value: &str) -> Result<Vec<nazarick_core::model::Kind>> {
    split_list("kinds", value)?
        .iter()
        .map(|name| parse_kind(name))
        .collect()
}

/// The text form of the answer of `ask`: the text form of the answer of `search`, then one
/// line with the reason of the fallback.
pub fn ask_text(answer: &AskAnswer) -> String {
    let reason = answer.fallback_reason.as_deref().unwrap_or(NO_LLM);
    format!("{}\nfallback: {reason}", items_text(&answer.items))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nazarick_app::dto::ItemHits;
    use nazarick_core::model::{ItemId, Status};

    /// An answer with one item and no block.
    fn answer() -> AskAnswer {
        AskAnswer {
            items: vec![ItemHits {
                id: ItemId(7),
                kind: nazarick_core::model::Kind::Task,
                slug: "first-task".to_string(),
                title: "First task".to_string(),
                status: Status("Initial".to_string()),
                project: None,
                score: 1.5,
                blocks: Vec::new(),
            }],
            blocks: 0,
            truncated: false,
            relations: Vec::new(),
            fallback: true,
            fallback_reason: Some("no_llm".to_string()),
        }
    }

    #[test]
    fn ask_text_is_the_text_of_search_then_the_fallback() {
        assert_eq!(
            ask_text(&answer()),
            "#7 task First task (Initial)\nfallback: no_llm"
        );
        let mut empty = answer();
        empty.items.clear();
        assert_eq!(ask_text(&empty), "no results\nfallback: no_llm");
    }

    #[test]
    fn parse_kinds_reads_a_list_of_kinds() {
        assert_eq!(
            parse_kinds("task, ticket").unwrap(),
            vec![
                nazarick_core::model::Kind::Task,
                nazarick_core::model::Kind::Ticket
            ]
        );
        assert_eq!(
            parse_kinds("task,,ticket").unwrap_err().details["field"],
            "kinds"
        );
        assert_eq!(
            parse_kinds("task,epic").unwrap_err().details["field"],
            "kind"
        );
    }
}
