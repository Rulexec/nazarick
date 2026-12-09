//! The command `search`.

use std::io::Write;

use nazarick_app::api::{Api, Auth};
use nazarick_app::dto::{ItemHits, RelatedTo, SearchInput, SearchResults, StatusFilter};
use nazarick_app::time_args::parse_time_field;
use nazarick_core::error::{Error, Result};
use nazarick_core::model::{ItemId, Kind, RelationType};

use crate::commands::items::{parse_kind, parse_status};
use crate::commands::print_answer;

/// The text of `search` when the answer has no item.
const NO_RESULTS: &str = "no results";

/// The separator of the parts of a heading path.
const PATH: &str = " \u{203a} ";

/// The text of an empty heading path.
const EMPTY: &str = "-";

/// The indentation of a block under its item, and of a line of a snippet under its block.
const INDENT: &str = "  ";

/// The number of blocks in the answer when the command line has no `--limit`: the default of
/// the API.
const DEFAULT_LIMIT: u32 = 20;

/// The options of `search`, as the parser of the command line reads them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchArgs {
    /// The text of the query.
    pub query: String,
    /// The names of the kinds, separated by commas.
    pub kinds: String,
    /// The names of the projects, separated by commas.
    pub project: Option<String>,
    /// The filter of the status (see [`parse_status`]).
    pub status: Option<String>,
    /// The tags that the items have.
    pub tag: Vec<String>,
    /// The mentions that the blocks have.
    pub mentions: Vec<String>,
    /// The id of the item of the relations.
    pub related_to: Option<i64>,
    /// The type of the relation.
    pub related_type: Option<String>,
    /// The items that changed after this time.
    pub updated_after: Option<String>,
    /// The items that changed before this time.
    pub updated_before: Option<String>,
    /// The maximum number of blocks in the answer.
    pub limit: Option<u32>,
}

/// Searches the pages of the items. `kinds` is a list of names of kinds separated by commas
/// (see [`parse_kinds`]), `project` is a list of names of projects (see [`split_list`]), and
/// `updated_after` and `updated_before` are a time (RFC 3339 or a date).
///
/// The credential is always the human identity: the CLI has no token of an agent.
pub fn search(api: &dyn Api, out: &mut dyn Write, json: bool, arguments: SearchArgs) -> Result<()> {
    let SearchArgs {
        query,
        kinds,
        project,
        status,
        tag,
        mentions,
        related_to,
        related_type,
        updated_after,
        updated_before,
        limit,
    } = arguments;
    let input = SearchInput {
        query,
        kinds: parse_kinds(&kinds)?,
        projects: project
            .map(|value| split_list("project", &value))
            .transpose()?,
        status: match status.as_deref() {
            None => StatusFilter::Active,
            Some(value) => parse_status(value)?,
        },
        tags: (!tag.is_empty()).then_some(tag),
        mentions: (!mentions.is_empty()).then_some(mentions),
        related_to: related_to
            .map(|id| related_to_input(id, related_type.as_deref()))
            .transpose()?,
        updated_after: updated_after
            .as_deref()
            .map(|value| parse_time_field("updated_after", value))
            .transpose()?,
        updated_before: updated_before
            .as_deref()
            .map(|value| parse_time_field("updated_before", value))
            .transpose()?,
        limit: limit.unwrap_or(DEFAULT_LIMIT),
    };
    let response = api.search(&Auth::Human, input)?;
    print_answer(&response, search_text, json, out)
}

/// The relation of the request from the id of the item and the optional name of a type.
fn related_to_input(id: i64, type_: Option<&str>) -> Result<RelatedTo> {
    let type_ = match type_ {
        None => None,
        Some("") => {
            return Err(Error::invalid(
                "related_type",
                "the type of a relation is not empty",
            ));
        }
        Some(name) => Some(RelationType(name.to_string())),
    };
    Ok(RelatedTo {
        id: ItemId(id),
        type_,
    })
}

/// The kinds from `--kinds`: a list of names of kinds separated by commas. An empty name in
/// the list gives an `invalid_argument` error for the field `kinds`. A name that is not a
/// kind gives the error of [`parse_kind`].
pub fn parse_kinds(value: &str) -> Result<Vec<Kind>> {
    split_list("kinds", value)?
        .iter()
        .map(|name| parse_kind(name))
        .collect()
}

/// The parts of a list of the command line: the names separated by commas, without the
/// spaces at their ends. An empty name gives an `invalid_argument` error for the field
/// `field`.
pub fn split_list(field: &str, value: &str) -> Result<Vec<String>> {
    let names: Vec<&str> = value.split(',').map(str::trim).collect();
    if names.iter().any(|name| name.is_empty()) {
        return Err(Error::invalid(field, "the list has an empty name"));
    }
    Ok(names.iter().map(|name| (*name).to_string()).collect())
}

/// The text form of the answer of `search`: the items in the order of the answer, then
/// `no results` when the answer has no item.
///
/// Each item has a line with its id, its kind, its title and its status; then one line per
/// block with the score, the id of the block and its heading path; then the snippet of the
/// block, with two more spaces of indentation on each of its lines.
pub fn search_text(results: &SearchResults) -> String {
    items_text(&results.items)
}

/// The text form of the items of the answer of a search or of `ask`: each item in the
/// order of the answer, then `no results` when the list is empty.
pub fn items_text(items: &[ItemHits]) -> String {
    if items.is_empty() {
        return NO_RESULTS.to_string();
    }
    let mut lines: Vec<String> = Vec::new();
    for item in items {
        lines.push(format!(
            "#{} {} {} ({})",
            item.id,
            item.kind.as_str(),
            item.title,
            item.status
        ));
        for block in &item.blocks {
            lines.push(format!(
                "{INDENT}{:.2}  {}  {}",
                block.score,
                block.id,
                heading_path(&block.heading_path)
            ));
            for line in block.snippet.lines() {
                lines.push(format!("{INDENT}{INDENT}{line}"));
            }
        }
    }
    lines.join("\n")
}

/// The heading path of a block as one line: the headings with `PATH` between them, or `-`
/// when the path is empty.
fn heading_path(parts: &[String]) -> String {
    if parts.is_empty() {
        EMPTY.to_string()
    } else {
        parts.join(PATH)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nazarick_app::dto::Hit;
    use nazarick_core::model::{BlockId, Origin, Status};

    /// A hit with the heading path `path`, the snippet `snippet` and the score `score`.
    fn hit(id: u32, path: &[&str], snippet: &str, score: f64) -> Hit {
        Hit {
            id: BlockId(id.to_string()),
            heading_path: path.iter().map(|part| (*part).to_string()).collect(),
            snippet: snippet.to_string(),
            truncated: false,
            score,
            matched: Vec::new(),
            gate: None,
            origin: Origin::Human,
            phantom: false,
            phantom_for_you: false,
        }
    }

    /// The results of the items `items`.
    fn results(items: Vec<ItemHits>) -> SearchResults {
        SearchResults {
            items,
            blocks: 0,
            truncated: false,
        }
    }

    /// An item with the blocks `blocks`.
    fn item(id: i64, blocks: Vec<Hit>) -> ItemHits {
        ItemHits {
            id: ItemId(id),
            kind: Kind::Task,
            slug: "first-task".to_string(),
            title: "First task".to_string(),
            status: Status("Initial".to_string()),
            project: None,
            score: 1.5,
            blocks,
        }
    }

    #[test]
    fn search_text_says_no_results_when_there_is_no_item() {
        assert_eq!(search_text(&results(Vec::new())), "no results");
    }

    #[test]
    fn search_text_gives_the_item_then_its_block_and_its_snippet() {
        let text = search_text(&results(vec![item(
            7,
            vec![hit(3, &["Heading"], "First paragraph.", 0.375)],
        )]));
        assert_eq!(
            text,
            [
                "#7 task First task (Initial)",
                "  0.38  3  Heading",
                "    First paragraph.",
            ]
            .join("\n")
        );
    }

    #[test]
    fn search_text_gives_a_dash_for_an_empty_heading_path() {
        let text = search_text(&results(vec![item(
            7,
            vec![hit(3, &[], "First paragraph.", 1.0)],
        )]));
        assert_eq!(
            text,
            [
                "#7 task First task (Initial)",
                "  1.00  3  -",
                "    First paragraph.",
            ]
            .join("\n")
        );
    }

    #[test]
    fn search_text_gives_the_items_in_the_order_of_the_answer() {
        let text = search_text(&results(vec![
            item(
                7,
                vec![hit(3, &["Heading", "Part"], "First paragraph.", 2.0)],
            ),
            item(8, vec![hit(1, &[], "Only one paragraph.", 1.0)]),
        ]));
        assert_eq!(
            text,
            [
                "#7 task First task (Initial)",
                "  2.00  3  Heading \u{203a} Part",
                "    First paragraph.",
                "#8 task First task (Initial)",
                "  1.00  1  -",
                "    Only one paragraph.",
            ]
            .join("\n")
        );
    }

    #[test]
    fn search_text_indents_each_line_of_a_snippet() {
        let text = search_text(&results(vec![item(
            7,
            vec![hit(3, &[], "First line.\nSecond line.", 1.0)],
        )]));
        assert_eq!(
            text,
            [
                "#7 task First task (Initial)",
                "  1.00  3  -",
                "    First line.",
                "    Second line.",
            ]
            .join("\n")
        );
    }

    #[test]
    fn parse_kinds_reads_a_list_of_kinds() {
        assert_eq!(
            parse_kinds("task, ticket").unwrap(),
            vec![Kind::Task, Kind::Ticket]
        );
    }

    #[test]
    fn parse_kinds_refuses_an_empty_name_and_another_name() {
        let error = parse_kinds("task,,ticket").unwrap_err();
        assert_eq!(error.details["field"], "kinds");
        assert_eq!(error.message, "the list has an empty name");
        let error = parse_kinds("task,epic").unwrap_err();
        assert_eq!(error.details["field"], "kind");
    }
}
