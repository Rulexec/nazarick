//! The commands `list`, `show` and `graph`.

use std::io::Write;

use nazarick_app::api::{Api, Auth};
use nazarick_app::block_view::BlockView;
use nazarick_app::dto::{
    Direction, Edge, GetItemRequest, GetItemResponse, GraphRequest, GraphResponse, HistoryView,
    ItemFormat, ItemFull, ItemRow, ListItemsRequest, ListItemsResponse, RelatedTo, RelationView,
    Sort, StatusFilter,
};
use nazarick_core::error::{Error, Result};
use nazarick_core::model::{ItemId, Kind, RelationType, Status};
use serde_json::Value;

use crate::commands::history::history_entries_text;
use crate::commands::print_answer;
use crate::output::{one_line, table};

/// The text of `list` when the answer has no item.
const NO_ITEMS: &str = "no items";

/// The headers of the table of the items, in `list` and in `graph`. `tokens` is the count of
/// the tokens of the page of the item.
const HEADERS: [&str; 7] = [
    "id", "kind", "title", "status", "project", "tokens", "updated",
];

/// The marks of the two directions of a relation, in `show`.
const OUT: &str = "->";
const IN: &str = "<-";

/// Lists the items of a kind, without their pages. The filters are optional: `project` is the
/// name of a project, `status` is `active` (the default), `all` or a list of statuses (see
/// [`parse_status`]), `tag` has the tags that the items have, `related_to` is `<id>` or
/// `<type>:<id>` (see [`parse_related_to`]), `min_tokens` is the minimum of the count of the
/// tokens of the pages, `limit` is the maximum number of items and `sort` is the order (see
/// [`parse_sort`]). `kind` is the name of a kind (see [`parse_kind`]).
///
/// The function has the three parameters of each command and the eight options of `list`.
#[allow(clippy::too_many_arguments)]
pub fn list(
    api: &dyn Api,
    out: &mut dyn Write,
    json: bool,
    kind: String,
    project: Option<String>,
    status: Option<String>,
    tag: Vec<String>,
    related_to: Option<String>,
    min_tokens: Option<u32>,
    limit: Option<u32>,
    sort: Option<String>,
) -> Result<()> {
    let request = ListItemsRequest {
        kind: parse_kind(&kind)?,
        project,
        status: match status.as_deref() {
            None => StatusFilter::Active,
            Some(value) => parse_status(value)?,
        },
        tags: (!tag.is_empty()).then_some(tag),
        related_to: related_to.as_deref().map(parse_related_to).transpose()?,
        min_tokens,
        limit,
        sort: match sort.as_deref() {
            None => Sort::UpdatedDesc,
            Some(name) => parse_sort(name)?,
        },
    };
    let response = api.list_items(&Auth::Human, request)?;
    print_answer(&response, list_text, json, out)
}

/// Shows an item with its page. `item` is the id of the item or its slug. `project` is the
/// name of a project: when `item` is a slug that is in more than one project, the command
/// shows the item of that project. `format` is the format of the page: `markdown` by
/// default, `blocks`, or `clean` (see [`parse_format`]). With `history`, the answer has the
/// history of the item, in the three formats.
///
/// The answer of the format `markdown` has the row of the item and the Markdown of its page:
/// it has no field, no relation and no tag. The format `clean` gives the same text with no
/// marker line, and without the blocks that are phantom for the human.
pub fn show(
    api: &dyn Api,
    out: &mut dyn Write,
    json: bool,
    item: String,
    project: Option<String>,
    format: Option<String>,
    history: bool,
) -> Result<()> {
    let request = GetItemRequest {
        item,
        format: match format.as_deref() {
            None => ItemFormat::Markdown,
            Some(name) => parse_format(name)?,
        },
        history,
        project,
    };
    let response = api.get_item(&Auth::Human, request)?;
    print_answer(&response, show_text, json, out)
}

/// Shows the items that are reachable from an item, and the relations between them. `item` is
/// the id of the item or its slug, and `project` the name of a project when the slug is in
/// more than one project. `depth` is the number of steps: 1 by default, 3 at most.
pub fn graph(
    api: &dyn Api,
    out: &mut dyn Write,
    json: bool,
    item: String,
    project: Option<String>,
    depth: Option<u8>,
) -> Result<()> {
    let response = api.graph(
        &Auth::Human,
        GraphRequest {
            item,
            depth,
            project,
        },
    )?;
    print_answer(&response, graph_text, json, out)
}

/// The filter of the status from `--status`: `active`, `all`, or a list of statuses separated
/// by commas. A status keeps the name of the specification, for example `Initial` or `PR`.
///
/// An empty status in the list gives an `invalid_argument` error for the field `status`. A
/// status that is not a status of the kind is an error of the use case.
pub fn parse_status(value: &str) -> Result<StatusFilter> {
    match value {
        "active" => Ok(StatusFilter::Active),
        "all" => Ok(StatusFilter::All),
        _ => {
            let names: Vec<&str> = value.split(',').map(str::trim).collect();
            if names.iter().any(|name| name.is_empty()) {
                return Err(Error::invalid(
                    "status",
                    "the status is active, all or a list of statuses separated by commas",
                ));
            }
            Ok(StatusFilter::Only(
                names
                    .iter()
                    .map(|name| Status((*name).to_string()))
                    .collect(),
            ))
        }
    }
}

/// The order from `--sort`: a JSON name of `Sort`. Another name gives an `invalid_argument`
/// error for the field `sort`.
pub fn parse_sort(name: &str) -> Result<Sort> {
    match name {
        "updated_desc" => Ok(Sort::UpdatedDesc),
        "updated_asc" => Ok(Sort::UpdatedAsc),
        "title_asc" => Ok(Sort::TitleAsc),
        "title_desc" => Ok(Sort::TitleDesc),
        "status" => Ok(Sort::Status),
        "tokens_desc" => Ok(Sort::TokensDesc),
        "tokens_asc" => Ok(Sort::TokensAsc),
        _ => Err(Error::invalid(
            "sort",
            "the sort is updated_desc, updated_asc, title_asc, title_desc, status, \
             tokens_desc or tokens_asc",
        )),
    }
}

/// The kind from `--kind`: the name of a kind. Another name gives an `invalid_argument` error
/// for the field `kind`.
pub fn parse_kind(name: &str) -> Result<Kind> {
    Kind::parse(name).ok_or_else(|| {
        let names: Vec<&str> = Kind::ALL.iter().map(|kind| kind.as_str()).collect();
        Error::invalid("kind", format!("the kind is {}", names.join(", ")))
    })
}

/// The format of the page from `--format`: `blocks`, `markdown` or `clean`. Another name
/// gives an `invalid_argument` error for the field `format`.
pub fn parse_format(name: &str) -> Result<ItemFormat> {
    match name {
        "blocks" => Ok(ItemFormat::Blocks),
        "markdown" => Ok(ItemFormat::Markdown),
        "clean" => Ok(ItemFormat::Clean),
        _ => Err(Error::invalid(
            "format",
            "the format is blocks, markdown or clean",
        )),
    }
}

/// The item of `--related-to`: `<id>` (digits only) or `<type>:<id>`. Another form gives an
/// `invalid_argument` error for the field `related_to`.
pub fn parse_related_to(value: &str) -> Result<RelatedTo> {
    let invalid = || Error::invalid("related_to", "the form is <id> or <type>:<id>");
    let (type_name, id) = match value.rsplit_once(':') {
        Some((type_name, id)) => (Some(type_name), id),
        None => (None, value),
    };
    // The id is after the last colon, thus a type can have a colon.
    let type_is_valid = type_name.is_none_or(|type_name| !type_name.is_empty());
    if !is_digits(id) || !type_is_valid {
        return Err(invalid());
    }
    let id: i64 = id.parse().map_err(|_| invalid())?;
    Ok(RelatedTo {
        id: ItemId(id),
        type_: type_name.map(|type_name| RelationType(type_name.to_string())),
    })
}

/// The text form of the answer of `list`: a table with one line per item, or `no items`. The
/// kind is in snake_case. The title of a deleted item ends with ` (deleted)`.
pub fn list_text(response: &ListItemsResponse) -> String {
    if response.items.is_empty() {
        return NO_ITEMS.to_string();
    }
    items_table(&response.items)
}

/// The text form of the answer of `show`.
///
/// The first lines give the item: its id, its kind and its slug; then its title, its status,
/// its project, its version and the time of its last change; then its tags. A blank line, then
/// the page: the Markdown of the answer as it is, or one line per block with its flags and its
/// Markdown. When the answer has the history of the item, the text ends with `History:` and the
/// table of `history`.
///
/// The answer of the format `blocks` is the full item: the first lines have also its fields
/// and its relations. The answer of the format `markdown` has the row of the item only: the
/// line of its facts has no version, and the text has no tag, no field and no relation.
pub fn show_text(response: &GetItemResponse) -> String {
    match response {
        GetItemResponse::Full(item) => full_text(item),
        GetItemResponse::Markdown {
            item,
            markdown,
            history,
        } => markdown_text(item, markdown, history.as_deref()),
    }
}

/// The text form of the answer of `graph`: the table of `list`, then `Edges:` and one line per
/// relation. A dangling relation ends with ` dangling`: the database does not have the item
/// that the relation points to.
pub fn graph_text(response: &GraphResponse) -> String {
    let mut text = items_table(&response.items);
    text.push_str("Edges:\n");
    let lines: Vec<String> = response.edges.iter().map(edge_line).collect();
    text.push_str(&lines.join("\n"));
    text
}

/// The table of the rows of items: the headers, then one line per item.
fn items_table(items: &[ItemRow]) -> String {
    let rows: Vec<Vec<String>> = items.iter().map(item_cells).collect();
    table(&HEADERS, &rows)
}

/// The cells of the row of an item. A project that is absent gives `-` in the table.
fn item_cells(item: &ItemRow) -> Vec<String> {
    let mut title = item.title.clone();
    if item.deleted {
        title.push_str(" (deleted)");
    }
    vec![
        item.id.to_string(),
        item.kind.as_str().to_string(),
        title,
        item.status.as_str().to_string(),
        item.project.clone().unwrap_or_default(),
        item.token_count.to_string(),
        item.updated_at.clone(),
    ]
}

/// The line of a relation of `graph`: the item that starts the relation, the type of the
/// relation and the item that it points to.
fn edge_line(edge: &Edge) -> String {
    let mut line = format!("  {}  {}  {}", edge.from, edge.type_.as_str(), edge.to);
    if edge.dangling {
        line.push_str(" dangling");
    }
    line
}

/// The text of `show` for the answer of the format `blocks`: the lines of the item (with its
/// fields, by name, and its relations), the list of its blocks, and its history when the answer
/// has it.
fn full_text(item: &ItemFull) -> String {
    let mut head = item_head(
        item.id,
        item.kind,
        &item.slug,
        &facts_line(
            &item.title,
            &item.status,
            item.project.as_deref(),
            Some(&item.version.to_string()),
            item.token_count,
            &item.updated_at,
            item.deleted_at.is_some(),
        ),
        Some(&item.tags),
    );
    head.extend(
        item.fields
            .iter()
            .map(|(name, value)| format!("  {name}={}", field_value(value))),
    );
    head.extend(item.relations.iter().map(relation_line));
    show_parts(vec![
        head.join("\n"),
        blocks_page(&item.blocks),
        history_part(item.history.as_deref()),
    ])
}

/// The text of `show` for the answer of the format `markdown`: the lines of the row of the
/// item, then the Markdown of the page, and the history when the answer has it.
fn markdown_text(item: &ItemRow, markdown: &str, history: Option<&[HistoryView]>) -> String {
    let head = item_head(
        item.id,
        item.kind,
        &item.slug,
        // The row has no version: the line of the facts has none.
        &facts_line(
            &item.title,
            &item.status,
            item.project.as_deref(),
            None,
            item.token_count,
            &item.updated_at,
            item.deleted,
        ),
        // The row has no tag: the text has no line of the tags.
        None,
    );
    show_parts(vec![
        head.join("\n"),
        without_end_of_line(markdown),
        history_part(history),
    ])
}

/// The first lines of `show`: `#<id> <kind> <slug>`, then the line of the facts of the item,
/// then the line of its tags when the answer has them.
fn item_head(
    id: ItemId,
    kind: Kind,
    slug: &str,
    facts: &str,
    tags: Option<&[String]>,
) -> Vec<String> {
    let mut lines = vec![format!("#{id} {} {slug}", kind.as_str()), facts.to_string()];
    lines.extend(tags.map(tags_line));
    lines
}

/// The line of the facts of an item: its title, its status, its project, its version when the
/// answer has it, its count of tokens, and the time of its last change. A value that is empty
/// gives `-`. The line of a deleted item ends with `  deleted`.
fn facts_line(
    title: &str,
    status: &Status,
    project: Option<&str>,
    version: Option<&str>,
    token_count: i64,
    updated_at: &str,
    deleted: bool,
) -> String {
    let mut facts = vec![
        ("title", title.to_string()),
        ("status", status.as_str().to_string()),
        ("project", project.unwrap_or_default().to_string()),
    ];
    // The row of the format `markdown` has no version.
    facts.extend(version.map(|version| ("version", version.to_string())));
    facts.push(("tokens", token_count.to_string()));
    facts.push(("updated", updated_at.to_string()));
    let mut line = one_line(&facts);
    if deleted {
        line.push_str("  deleted");
    }
    line
}

/// The line of the tags of an item: the tags separated by commas, or `-` when the item has no
/// tag.
fn tags_line(tags: &[String]) -> String {
    one_line(&[("tags", tags.join(","))])
}

/// The text of the value of a field: a scalar as text, a list with commas, an object as
/// compact JSON.
fn field_value(value: &Value) -> String {
    match value {
        Value::Array(values) => values.iter().map(field_value).collect::<Vec<_>>().join(","),
        Value::Object(_) => value.to_string(),
        Value::String(text) => text.clone(),
        Value::Null => "null".to_string(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number.to_string(),
    }
}

/// The line of a relation of the item: `->` when the item starts the relation, `<-` when the
/// relation points to it. Then the type of the relation and the id of the item at the other
/// end. A dangling relation ends with ` dangling`: the database does not have the item that
/// the relation points to.
fn relation_line(relation: &RelationView) -> String {
    let mark = match relation.direction {
        Direction::Out => OUT,
        Direction::In => IN,
    };
    let mut line = format!("{mark} {} {}", relation.type_.as_str(), relation.other.id);
    if relation.dangling {
        line.push_str(" dangling");
    }
    line
}

/// The page in the format `blocks`: one line per block, then the Markdown of the block. A
/// blank line separates two blocks.
fn blocks_page(blocks: &[BlockView]) -> String {
    blocks
        .iter()
        .map(block_text)
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The text of a block: the line `[<id>] <kind>  gate=<g>  origin=<o>` (a block that has no
/// gate gives `-`), then its Markdown.
fn block_text(block: &BlockView) -> String {
    let flags = one_line(&[
        ("gate", block.gate.clone().unwrap_or_default()),
        ("origin", block.origin.as_str().to_string()),
    ]);
    let markdown = without_end_of_line(&block.markdown);
    if markdown.is_empty() {
        format!("[{}] {}  {flags}", block.id, block.kind.as_str())
    } else {
        format!(
            "[{}] {}  {flags}\n{markdown}",
            block.id,
            block.kind.as_str()
        )
    }
}

/// The history of the item in `show`: `History:`, then the table of the command `history`.
/// An answer that has no history gives an empty text.
fn history_part(entries: Option<&[HistoryView]>) -> String {
    match entries {
        None => String::new(),
        Some(entries) => format!("History:\n{}", history_entries_text(entries)),
    }
}

/// Joins the parts of the text of `show`: a blank line separates two parts. A part that is
/// empty is absent.
fn show_parts(parts: Vec<String>) -> String {
    parts
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The text without the line breaks at its end. `print_text` adds one line break at the end of
/// a text form.
fn without_end_of_line(text: &str) -> String {
    text.trim_end_matches('\n').to_string()
}

/// `true` when `text` has one digit or more, and digits only.
fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use nazarick_app::dto::IdentityView;
    use nazarick_core::model::{BlockId, BlockKind, Gap, Origin};
    use serde_json::Map;

    /// The Markdown of the page of the item of the tests, with the id of each block.
    const MARKDOWN: &str =
        "<!-- a1b2c3d4 -->\n# Do the thing\n\n<!-- e5f6g7h8 -->\n\nThe first step.";

    /// The lines of the item 12 of the tests: its title, its facts and its tags.
    const LINES: [&str; 3] = [
        "#12 task do-the-thing",
        "title=Do the thing  status=Initial  project=nazarick  version=3  \
         tokens=57  updated=2026-11-27T09:30:00Z",
        "tags=cli,phase-3",
    ];

    /// A row of an item: the task `do-the-thing` of the project `nazarick`.
    fn item_row(id: i64, deleted: bool) -> ItemRow {
        ItemRow {
            id: ItemId(id),
            kind: Kind::Task,
            slug: "do-the-thing".to_string(),
            title: "Do the thing".to_string(),
            status: Status("Initial".to_string()),
            project: Some("nazarick".to_string()),
            priority: None,
            updated_at: "2026-11-26T10:00:00Z".to_string(),
            token_count: 57,
            deleted,
        }
    }

    /// A row of an item that has no project.
    fn item_row_without_project(id: i64) -> ItemRow {
        ItemRow {
            project: None,
            ..item_row(id, false)
        }
    }

    /// A block of a page, with an id, a kind and a Markdown text. Its gate is `draft`.
    fn block(id: &str, kind: BlockKind, markdown: &str) -> BlockView {
        BlockView {
            id: BlockId(id.to_string()),
            position: 0,
            kind,
            gap_before: Gap::Newline,
            markdown: markdown.to_string(),
            gate: Some("draft".to_string()),
            origin: Origin::Human,
            phantom: false,
            phantom_for_you: false,
            created_at: "2026-11-26T10:00:00Z".to_string(),
            updated_at: "2026-11-26T10:00:00Z".to_string(),
        }
    }

    /// The item 12 of the tests: the task of [`item_row`], with two fields, one relation (it
    /// starts a relation `parent` to the item 7) and two blocks. It is not deleted, and the
    /// answer has no history.
    fn item_full() -> ItemFull {
        let mut fields = Map::new();
        fields.insert("priority".to_string(), Value::from(2));
        fields.insert("labels".to_string(), serde_json::json!(["a", "b"]));
        ItemFull {
            id: ItemId(12),
            kind: Kind::Task,
            slug: "do-the-thing".to_string(),
            title: "Do the thing".to_string(),
            project: Some("nazarick".to_string()),
            status: Status("Initial".to_string()),
            tags: vec!["cli".to_string(), "phase-3".to_string()],
            fields,
            source: None,
            version: 3,
            created_at: "2026-11-26T10:00:00Z".to_string(),
            updated_at: "2026-11-27T09:30:00Z".to_string(),
            deleted_at: None,
            token_count: 57,
            relations: vec![RelationView {
                type_: RelationType("parent".to_string()),
                direction: Direction::Out,
                other: item_row(7, false),
                dangling: false,
            }],
            blocks: vec![
                block("a1b2c3d4", BlockKind::Heading, "# Do the thing"),
                block("e5f6g7h8", BlockKind::Paragraph, "The first step."),
            ],
            history: None,
        }
    }

    /// An entry of the history of the item 12: the identity `agent` made the item.
    fn entry() -> HistoryView {
        HistoryView {
            seq: 4,
            entry: 9,
            at: "2026-11-27T09:30:00Z".to_string(),
            identity: IdentityView {
                name: "agent".to_string(),
                workspace: "ws".to_string(),
                project: None,
                branch: Some("main".to_string()),
                gate: None,
            },
            item_id: Some(ItemId(12)),
            block_id: None,
            operation: "item_update".to_string(),
            entity: None,
            before: None,
            after: None,
            ref_seq: None,
        }
    }

    #[test]
    fn list_text_says_no_items_when_there_is_no_item() {
        assert_eq!(
            list_text(&ListItemsResponse { items: Vec::new() }),
            "no items"
        );
    }

    #[test]
    fn list_text_gives_the_headers_and_the_title_of_a_deleted_item() {
        let response = ListItemsResponse {
            items: vec![
                item_row(12, false),
                ItemRow {
                    deleted: true,
                    ..item_row_without_project(7)
                },
            ],
        };
        assert_eq!(
            list_text(&response),
            [
                "id  kind  title                   status   project   tokens  updated",
                "12  task  Do the thing            Initial  nazarick  57      2026-11-26T10:00:00Z",
                "7   task  Do the thing (deleted)  Initial  -         57      2026-11-26T10:00:00Z",
            ]
            .join("\n")
                + "\n"
        );
    }

    #[test]
    fn list_text_gives_the_kind_in_snake_case() {
        let response = ListItemsResponse {
            items: vec![ItemRow {
                kind: Kind::Pr,
                ..item_row_without_project(7)
            }],
        };
        let text = list_text(&response);
        let row = text.lines().nth(1).unwrap();
        assert_eq!(row.split_whitespace().nth(1), Some("pr"));
    }

    #[test]
    fn show_text_gives_the_item_its_blocks_and_its_markdown_with_the_format_blocks() {
        let text = show_text(&GetItemResponse::Full(item_full()));
        assert_eq!(
            text,
            [
                "#12 task do-the-thing",
                "title=Do the thing  status=Initial  project=nazarick  version=3  \
                 tokens=57  updated=2026-11-27T09:30:00Z",
                "tags=cli,phase-3",
                // The map of the fields keeps them by name.
                "  labels=a,b",
                "  priority=2",
                "-> parent 7",
                "",
                "[a1b2c3d4] heading  gate=draft  origin=human",
                "# Do the thing",
                "",
                "[e5f6g7h8] paragraph  gate=draft  origin=human",
                "The first step.",
            ]
            .join("\n")
        );
    }

    #[test]
    fn show_text_gives_the_markdown_as_it_is_with_the_format_markdown() {
        let response = GetItemResponse::Markdown {
            item: item_row(12, false),
            markdown: MARKDOWN.to_string(),
            history: None,
        };
        let text = show_text(&response);
        assert_eq!(
            text,
            [
                "#12 task do-the-thing",
                // The row has no version and no tag: the text has neither.
                "title=Do the thing  status=Initial  project=nazarick  \
                 tokens=57  updated=2026-11-26T10:00:00Z",
                "",
                MARKDOWN,
            ]
            .join("\n")
        );
        assert!(!text.contains("version="));
        assert!(!text.contains("tags="));
    }

    #[test]
    fn show_text_marks_a_deleted_item() {
        let item = ItemFull {
            deleted_at: Some("2026-11-27T10:00:00Z".to_string()),
            token_count: 57,
            ..item_full()
        };
        assert!(
            show_text(&GetItemResponse::Full(item))
                .lines()
                .nth(1)
                .is_some_and(|line| line.ends_with("  deleted"))
        );
        let response = GetItemResponse::Markdown {
            item: item_row(12, true),
            markdown: MARKDOWN.to_string(),
            history: None,
        };
        assert_eq!(
            show_text(&response).lines().nth(1),
            Some(
                "title=Do the thing  status=Initial  project=nazarick  \
                 tokens=57  updated=2026-11-26T10:00:00Z  deleted"
            )
        );
    }

    #[test]
    fn show_text_gives_the_other_end_of_a_relation_that_points_to_the_item() {
        let item = ItemFull {
            relations: vec![RelationView {
                type_: RelationType("parent".to_string()),
                direction: Direction::In,
                other: item_row(7, false),
                dangling: false,
            }],
            ..item_full()
        };
        assert!(show_text(&GetItemResponse::Full(item)).contains("\n<- parent 7\n"));
    }

    #[test]
    fn show_text_gives_an_object_as_compact_json_and_a_scalar_as_text() {
        let mut item = item_full();
        item.fields
            .insert("meta".to_string(), serde_json::json!({"a": 1}));
        item.fields.insert("done".to_string(), Value::from(true));
        item.fields
            .insert("note".to_string(), Value::from("see #7"));
        item.fields.insert("score".to_string(), Value::from(2.5));
        let text = show_text(&GetItemResponse::Full(item));
        assert!(text.contains("\n  meta={\"a\":1}\n"));
        assert!(text.contains("\n  done=true\n"));
        assert!(text.contains("\n  note=see #7\n"));
        assert!(text.contains("\n  score=2.5\n"));
    }

    #[test]
    fn show_text_ends_with_the_history_when_the_answer_has_it() {
        let item = ItemFull {
            history: Some(vec![entry()]),
            ..item_full()
        };
        let text = show_text(&GetItemResponse::Full(item));
        let lines = [
            // The map of the fields keeps them by name.
            "  labels=a,b",
            "  priority=2",
            "-> parent 7",
            "",
            "[a1b2c3d4] heading  gate=draft  origin=human",
            "# Do the thing",
            "",
            "[e5f6g7h8] paragraph  gate=draft  origin=human",
            "The first step.",
            "",
            "History:",
            "seq  at                    identity  item  operation",
            "4    2026-11-27T09:30:00Z  agent     12    item_update",
        ];
        assert_eq!(text, [LINES.join("\n"), lines.join("\n")].join("\n") + "\n");
    }

    #[test]
    fn show_text_has_no_history_when_the_answer_has_none() {
        assert!(!show_text(&GetItemResponse::Full(item_full())).contains("History:"));
    }

    #[test]
    fn show_text_ends_with_the_history_when_the_answer_of_the_format_markdown_has_it() {
        let response = GetItemResponse::Markdown {
            item: item_row(12, false),
            markdown: MARKDOWN.to_string(),
            history: Some(vec![entry()]),
        };
        let lines = [
            "#12 task do-the-thing",
            "title=Do the thing  status=Initial  project=nazarick  tokens=57  updated=2026-11-26T10:00:00Z",
            "",
            MARKDOWN,
            "",
            "History:",
            "seq  at                    identity  item  operation",
            "4    2026-11-27T09:30:00Z  agent     12    item_update",
        ];
        assert_eq!(show_text(&response), lines.join("\n") + "\n");
    }

    #[test]
    fn show_text_has_no_history_with_the_format_markdown_when_the_answer_has_none() {
        let response = GetItemResponse::Markdown {
            item: item_row(12, false),
            markdown: MARKDOWN.to_string(),
            history: None,
        };
        assert!(!show_text(&response).contains("History:"));
    }

    #[test]
    fn show_text_marks_a_dangling_relation() {
        // The answer of the format `markdown` has no relation: the mark is in the lines of
        // the relations of the format `blocks`.
        let item = ItemFull {
            relations: vec![RelationView {
                type_: RelationType("parent".to_string()),
                direction: Direction::Out,
                other: item_row(7, false),
                dangling: true,
            }],
            ..item_full()
        };
        assert_eq!(
            show_text(&GetItemResponse::Full(item)).lines().nth(5),
            Some("-> parent 7 dangling")
        );
        // A relation that is not dangling has no mark.
        let text = show_text(&GetItemResponse::Full(item_full()));
        assert_eq!(text.lines().nth(5), Some("-> parent 7"));
        assert!(!text.contains(" dangling"));
    }

    #[test]
    fn graph_text_gives_the_table_then_the_edges_and_marks_a_dangling_edge() {
        let response = GraphResponse {
            items: vec![item_row(12, false), item_row(7, false)],
            edges: vec![
                Edge {
                    from: ItemId(12),
                    type_: RelationType("parent".to_string()),
                    to: ItemId(7),
                    dangling: false,
                },
                Edge {
                    from: ItemId(7),
                    type_: RelationType("parent".to_string()),
                    to: ItemId(3),
                    dangling: true,
                },
            ],
        };
        assert_eq!(
            graph_text(&response),
            [
                "id  kind  title         status   project   tokens  updated",
                "12  task  Do the thing  Initial  nazarick  57      2026-11-26T10:00:00Z",
                "7   task  Do the thing  Initial  nazarick  57      2026-11-26T10:00:00Z",
                "Edges:",
                "  12  parent  7",
                "  7  parent  3 dangling",
            ]
            .join("\n")
        );
    }

    #[test]
    fn graph_text_gives_the_title_of_the_edges_when_the_graph_has_no_edge() {
        let response = GraphResponse {
            items: vec![item_row(12, false)],
            edges: Vec::new(),
        };
        assert!(graph_text(&response).ends_with("Edges:\n"));
    }

    #[test]
    fn parse_status_reads_the_two_words_and_a_list_of_statuses() {
        assert_eq!(parse_status("active").unwrap(), StatusFilter::Active);
        assert_eq!(parse_status("all").unwrap(), StatusFilter::All);
        assert_eq!(
            parse_status("Initial, PR").unwrap(),
            StatusFilter::Only(vec![
                Status("Initial".to_string()),
                Status("PR".to_string())
            ])
        );
    }

    #[test]
    fn parse_status_refuses_an_empty_status() {
        let error = parse_status("Initial,").unwrap_err();
        assert_eq!(
            error.message,
            "the status is active, all or a list of statuses separated by commas"
        );
    }

    #[test]
    fn parse_sort_reads_the_seven_names() {
        assert_eq!(parse_sort("updated_desc").unwrap(), Sort::UpdatedDesc);
        assert_eq!(parse_sort("updated_asc").unwrap(), Sort::UpdatedAsc);
        assert_eq!(parse_sort("title_asc").unwrap(), Sort::TitleAsc);
        assert_eq!(parse_sort("title_desc").unwrap(), Sort::TitleDesc);
        assert_eq!(parse_sort("status").unwrap(), Sort::Status);
        assert_eq!(parse_sort("tokens_desc").unwrap(), Sort::TokensDesc);
        assert_eq!(parse_sort("tokens_asc").unwrap(), Sort::TokensAsc);
    }

    #[test]
    fn parse_sort_refuses_another_name() {
        let error = parse_sort("updated").unwrap_err();
        assert_eq!(
            error.message,
            "the sort is updated_desc, updated_asc, title_asc, title_desc, status, tokens_desc \
             or tokens_asc"
        );
    }

    #[test]
    fn parse_kind_reads_the_name_of_a_kind() {
        assert_eq!(parse_kind("ticket").unwrap(), Kind::Ticket);
        assert_eq!(parse_kind("pr").unwrap(), Kind::Pr);
    }

    #[test]
    fn parse_kind_refuses_another_name() {
        let error = parse_kind("epic").unwrap_err();
        assert_eq!(
            error.message,
            "the kind is task, plan, ticket, branch, pr, memory, skill, doc"
        );
    }

    #[test]
    fn parse_format_reads_the_three_names() {
        assert_eq!(parse_format("blocks").unwrap(), ItemFormat::Blocks);
        assert_eq!(parse_format("markdown").unwrap(), ItemFormat::Markdown);
        assert_eq!(parse_format("clean").unwrap(), ItemFormat::Clean);
    }

    #[test]
    fn parse_format_refuses_another_name() {
        let error = parse_format("html").unwrap_err();
        assert_eq!(error.message, "the format is blocks, markdown or clean");
    }

    #[test]
    fn parse_related_to_reads_an_id_and_a_type_with_an_id() {
        assert_eq!(
            parse_related_to("12").unwrap(),
            RelatedTo {
                id: ItemId(12),
                type_: None,
            }
        );
        assert_eq!(
            parse_related_to("parent:12").unwrap(),
            RelatedTo {
                id: ItemId(12),
                type_: Some(RelationType("parent".to_string())),
            }
        );
    }

    #[test]
    fn parse_related_to_refuses_another_form() {
        for value in ["", "a1", ":12", "-12", "parent:", "parent:1a"] {
            let error = parse_related_to(value).unwrap_err();
            assert_eq!(error.message, "the form is <id> or <type>:<id>", "{value}");
        }
    }
}
