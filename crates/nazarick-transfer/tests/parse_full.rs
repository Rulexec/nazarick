//! The parser of a file `nazarick-full`: the property P4 and the errors of the plan.

mod common;

use common::{fixture_item, paths};
use nazarick_core::model::{BlockKind, Kind, Origin};
use nazarick_transfer::full::{
    Direction, Flavor, FullRelation, parse_full, parse_full_for_edit, render_full,
};

/// Compares the item of the parse with the item `expected`. The file does not carry all the
/// fields of the item at the other end of a relation: the slug, the deleted mark, and the kind
/// when the line of the relation has none.
fn assert_same_item(
    parsed: &nazarick_transfer::full::FullItem,
    expected: &nazarick_transfer::full::FullItem,
    flavor: Flavor,
) {
    assert_eq!(parsed.format, expected.format, "{flavor:?}: format");
    assert_eq!(
        parsed.format_version, expected.format_version,
        "{flavor:?}: format_version"
    );
    assert_eq!(parsed.id, expected.id, "{flavor:?}: id");
    assert_eq!(parsed.kind, expected.kind, "{flavor:?}: kind");
    assert_eq!(parsed.slug, expected.slug, "{flavor:?}: slug");
    assert_eq!(parsed.title, expected.title, "{flavor:?}: title");
    assert_eq!(parsed.status, expected.status, "{flavor:?}: status");
    assert_eq!(parsed.project, expected.project, "{flavor:?}: project");
    assert_eq!(parsed.tags, expected.tags, "{flavor:?}: tags");
    assert_eq!(parsed.version, expected.version, "{flavor:?}: version");
    assert_eq!(parsed.source, expected.source, "{flavor:?}: source");
    assert_eq!(parsed.fields, expected.fields, "{flavor:?}: fields");
    assert_eq!(
        parsed.created_at, expected.created_at,
        "{flavor:?}: created_at"
    );
    assert_eq!(
        parsed.updated_at, expected.updated_at,
        "{flavor:?}: updated_at"
    );
    assert_eq!(
        parsed.default_origin, expected.default_origin,
        "{flavor:?}: default_origin"
    );
    assert_eq!(
        parsed.blocks.len(),
        expected.blocks.len(),
        "{flavor:?}: the count of the blocks"
    );
    for (parsed, expected) in parsed.blocks.iter().zip(&expected.blocks) {
        assert_eq!(parsed, expected, "{flavor:?}: the block {}", expected.id);
    }
    // The file carries each outgoing relation by its id. It carries an incoming relation
    // by its id when its line is a text line, and by a link otherwise: a link has no id, and
    // the relation keeps the target of the link.
    assert_eq!(
        parsed.relations.len(),
        expected.relations.len(),
        "{flavor:?}: the count of the relations"
    );
    for relation in &parsed.relations {
        let other = expected
            .relations
            .iter()
            .find(|candidate| {
                candidate.type_ == relation.type_ && candidate.direction == relation.direction
            })
            .unwrap_or_else(|| {
                panic!(
                    "{flavor:?}: the relation {} is not expected",
                    relation.type_
                )
            });
        assert_same_relation(relation, other, flavor);
    }
}

/// Compares the relation of the parse with the relation `expected`. The file gives the
/// relation by its id, or by a link: then it has no id, no kind and no slug, and its title
/// is the title of the link.
fn assert_same_relation(parsed: &FullRelation, expected: &FullRelation, flavor: Flavor) {
    assert_eq!(parsed.type_, expected.type_, "{flavor:?}: type");
    assert_eq!(
        parsed.direction, expected.direction,
        "{flavor:?}: direction"
    );
    // The item of the store has no link. An outgoing relation has its id in the frontmatter.
    // An incoming relation is by a link when the item at the other end is in the same export.
    let by_link = expected.direction == Direction::In && paths().contains_key(&expected.to);
    assert_eq!(parsed.link.is_some(), by_link, "{flavor:?}: link");
    match &parsed.link {
        None => {
            assert_eq!(parsed.to, expected.to, "{flavor:?}: to");
            assert_eq!(parsed.other.id, expected.other.id, "{flavor:?}: the id");
            assert_eq!(
                parsed.other.title, expected.other.title,
                "{flavor:?}: the title"
            );
            // The kind is compared for an incoming relation: its line is a text line that
            // has it. The slug and the deleted mark are never in the file.
            if parsed.direction == Direction::In {
                assert_eq!(
                    parsed.other.kind, expected.other.kind,
                    "{flavor:?}: the kind"
                );
            }
        }
        Some(link) => {
            assert!(!link.is_empty(), "{flavor:?}: the link has a target");
            assert_eq!(parsed.to, 0, "{flavor:?}: a link has no id");
            assert_eq!(parsed.other.id, 0, "{flavor:?}: a link has no id");
            assert_eq!(parsed.other.slug, "", "{flavor:?}: a link has no slug");
            assert!(
                !parsed.other.deleted,
                "{flavor:?}: a link has no deleted mark"
            );
            let title: String = expected
                .other
                .title
                .chars()
                .map(|character| match character {
                    '[' | ']' | '|' => ' ',
                    other => other,
                })
                .collect();
            assert_eq!(
                parsed.other.title, title,
                "{flavor:?}: the title of the link"
            );
        }
    }
}

#[test]
fn a_link_gives_its_target_to_the_relation() {
    // The incoming relation `parent-task` is a link to the item 41 of the same export.
    let obsidian = parse_full(&common::render(Flavor::Obsidian)).unwrap();
    let link = |item: &nazarick_transfer::full::FullItem| {
        item.relations
            .iter()
            .find(|relation| relation.type_ == "parent-task")
            .unwrap()
            .link
            .clone()
    };
    assert_eq!(link(&obsidian).as_deref(), Some("do the work"));
    let plain = parse_full(&common::render(Flavor::Plain)).unwrap();
    assert_eq!(link(&plain).as_deref(), Some("../task/do%20the%20work.md"));
}

#[test]
fn p4_the_fixture_comes_back_equal_in_each_flavor() {
    let item = fixture_item();
    for flavor in [Flavor::Obsidian, Flavor::Plain] {
        let text = render_full(&item, flavor, &paths());
        let parsed =
            parse_full(&text).unwrap_or_else(|error| panic!("{flavor:?}: {error:?} in\n{text}"));
        assert_same_item(&parsed, &item, flavor);
    }
}

#[test]
fn the_parser_is_the_inverse_of_the_renderer() {
    // The two relations that the file reads without ambiguity, and each field of the item.
    let mut item = fixture_item();
    item.relations
        .retain(|relation| relation.direction == Direction::Out);
    item.relations[0].other.title = "Workforce plan".to_string();
    item.relations[0].other.kind = Kind::Task;
    item.relations[0].other.slug = String::new();
    item.relations[1].other.slug = String::new();
    item.relations[1].other.deleted = false;
    for flavor in [Flavor::Obsidian, Flavor::Plain] {
        let text = render_full(&item, flavor, &paths());
        let parsed = parse_full(&text).unwrap_or_else(|error| panic!("{error:?} in\n{text}"));
        for (parsed, expected) in parsed.relations.iter().zip(&item.relations) {
            assert_eq!(
                parsed, expected,
                "{flavor:?}: the relation {}",
                parsed.type_
            );
        }
        assert_eq!(parsed, item, "{flavor:?}");
    }
}

#[test]
fn the_golden_files_parse() {
    for flavor in [Flavor::Obsidian, Flavor::Plain] {
        let text = common::render(flavor);
        let item = parse_full(&text).expect("the golden file parses");
        assert_same_item(&item, &fixture_item(), flavor);
    }
}

/// The first error of the parse of the text `text`.
fn parse_error(text: &str) -> nazarick_transfer::full::FileError {
    match parse_full(text) {
        Ok(_) => panic!("the file parses:\n{text}"),
        Err(error) => error,
    }
}

/// The text of the plain flavor of the fixture after the change.
fn changed_text(change: impl FnOnce(String) -> String) -> String {
    change(common::render(Flavor::Plain))
}

/// A change in the text of the plain flavor of the fixture.
fn changed(change: impl FnOnce(String) -> String) -> nazarick_transfer::full::FileError {
    parse_error(&change(common::render(Flavor::Plain)))
}

#[test]
fn an_id_of_the_wrong_form_gives_the_line() {
    let error = changed(|text| text.replace("<!-- nz:a1b2c3d4 -->", "<!-- nz:A1B2C3D4 -->"));
    assert_eq!(error.line, Some(27));
    assert!(error.reason.contains("A1B2C3D4"), "{}", error.reason);
    // The inline id of the flavor `obsidian`.
    let error = parse_error(&common::render(Flavor::Obsidian).replace("^e5f6g7h8", "^e5f6g7h"));
    assert_eq!(error.line, Some(29));
    // A row of a table.
    let error = changed(|text| text.replace("\"m3n4o5p6\"", "\"m3n4o5p\""));
    assert_eq!(error.line, Some(46));
    // The line `^<id>` with an id of the wrong form is content. Thus the code block has no
    // id, and the error names the line of the code block.
    let error = changed(|text| text.replacen("<!-- nz:p6q7r8s9 -->", "^p6q7r8", 1));
    assert_eq!(error.line, Some(48));
    assert!(error.reason.contains("no id"), "{}", error.reason);
}

#[test]
fn a_block_with_no_id_gives_the_line_of_the_block() {
    let error = changed(|text| text.replace("<!-- nz:e5f6g7h8 -->\n", ""));
    assert_eq!(error.line, Some(29));
    assert!(error.reason.contains("no id"), "{}", error.reason);
}

#[test]
fn for_edit_a_block_with_no_id_gets_a_synthetic_id_in_the_order_of_the_page() {
    let text = changed_text(|text| {
        text.replace("<!-- nz:e5f6g7h8 -->\n", "")
            .replace("<!-- nz:a1b2c3d4 -->\n", "")
    });
    let parsed = parse_full_for_edit(&text).expect("the parse for the edit accepts the file");
    let ids: Vec<&str> = parsed
        .blocks
        .iter()
        .map(|block| block.id.as_str())
        .collect();
    // The code block (a1b2c3d4) is before the paragraph (e5f6g7h8) on the page.
    assert_eq!(&ids[..3], ["-1", "-2", "h9i0j1k2"]);
    assert!(!ids[3..].iter().any(|id| id.starts_with('-')), "{ids:?}");
    // The strict parser refuses the same file.
    let error = parse_error(&text);
    assert!(error.reason.contains("no id"), "{}", error.reason);
}

#[test]
fn for_edit_a_row_without_an_id_in_nz_rows_gets_a_synthetic_id() {
    // The line names 2 ids for 3 rows: the last row has no id.
    let text = changed_text(|text| text.replace(",\"o5p6q7r8\"]", "]"));
    let parsed = parse_full_for_edit(&text).expect("the parse for the edit accepts the file");
    let rows: Vec<&str> = parsed
        .blocks
        .iter()
        .filter(|block| block.kind == BlockKind::TableRow)
        .map(|block| block.id.as_str())
        .collect();
    assert_eq!(rows, ["m3n4o5p6", "n4o5p6q7", "-1"]);
    let error = parse_error(&text);
    assert!(
        error.reason.contains("2 ids for 3 table rows"),
        "{}",
        error.reason
    );
}

#[test]
fn for_edit_the_error_of_a_marker_with_no_block_before_gives_the_advice() {
    // A paragraph stands directly after the marker of another block, with no empty line:
    // the parser reads one block, and the marker has no block before it.
    let text = changed_text(|text| {
        let start = text.find("---\n").expect("the start of the frontmatter") + 4;
        let body_at = start
            + text[start..]
                .find("---\n")
                .expect("the end of the frontmatter")
            + 4;
        format!(
            "{}Text.\n<!-- nz:h9i0j1k2 -->\nExtra.\n\nMore.\n<!-- nz:i0j1k2l3 -->\n",
            &text[..body_at]
        )
    });
    let strict = parse_error(&text);
    let lenient = match parse_full_for_edit(&text) {
        Err(error) => error,
        Ok(_) => panic!("The file is refused for the edit too."),
    };
    assert_eq!(strict.reason, "no block stands before the marker");
    assert_eq!(lenient.line, strict.line);
    assert!(
        lenient.reason.starts_with(&format!(
            "{}. A marker <!-- nz:<id> --> must follow its block",
            strict.reason
        )),
        "{}",
        lenient.reason
    );
}

#[test]
fn for_edit_an_id_of_nz_rows_without_a_row_is_dropped() {
    let text = changed_text(|text| {
        text.replace(
            "<!-- nz-rows: [\"m3n4o5p6\",\"n4o5p6q7\",\"o5p6q7r8\"] -->",
            "<!-- nz-rows: [\"m3n4o5p6\",\"n4o5p6q7\",\"o5p6q7r8\",\"a1b2c3d4\"] -->",
        )
    });
    let parsed = parse_full_for_edit(&text).expect("the parse for the edit accepts the file");
    let ids: Vec<&str> = parsed
        .blocks
        .iter()
        .map(|block| block.id.as_str())
        .collect();
    assert_eq!(
        ids.iter().filter(|id| **id == "a1b2c3d4").count(),
        1,
        "{ids:?}"
    );
    assert!(!ids.iter().any(|id| id.starts_with('-')), "{ids:?}");
    let error = parse_error(&text);
    assert!(
        error.reason.contains("4 ids for 3 table rows"),
        "{}",
        error.reason
    );
}

#[test]
fn an_id_two_times_gives_the_line_of_the_second() {
    let error = changed(|text| text.replace("<!-- nz:e5f6g7h8 -->", "<!-- nz:a1b2c3d4 -->"));
    assert_eq!(error.line, Some(30));
    assert!(error.reason.contains("two times"), "{}", error.reason);
}

#[test]
fn a_version_and_a_format_that_are_not_ones_of_the_format_give_the_reason() {
    let error = changed(|text| text.replacen("format_version: 1", "format_version: 2", 1));
    assert_eq!(error.line, Some(1));
    assert_eq!(error.reason, "format_version is 2");
    let error = changed(|text| text.replacen("format: nazarick-full", "format: notes", 1));
    assert_eq!(error.line, Some(1));
    assert_eq!(error.reason, "format is notes");
}

#[test]
fn a_marker_inside_a_code_fence_is_content() {
    let text = "---\nformat: nazarick-full\nformat_version: 1\nid: 42\nkind: task\nslug: a\ntitle: A\n\
        status: Draft\nproject: null\ntags: []\nversion: 1\nsource: null\nfields: {}\n\
        created_at: 2026-11-26T10:00:00Z\nupdated_at: 2026-11-26T11:30:00Z\ndefault_origin: human\n\
        relations: []\n---\n\n\
        ```\n<!-- nz:a1b2c3d4 -->\n<!-- nz {\"gate\": \"g\"} -->\n<!-- nz-rows: [\"m3n4o5p6\"] -->\n^\n```\n\
        <!-- nz:e5f6g7h8 -->\n";
    let item = parse_full(text).expect("the file parses");
    assert_eq!(item.blocks.len(), 1);
    assert_eq!(item.blocks[0].kind, BlockKind::CodeBlock);
    assert_eq!(item.blocks[0].id, "e5f6g7h8");
    assert!(item.blocks[0].markdown.contains("<!-- nz:a1b2c3d4 -->"));
    assert_eq!(item.blocks[0].gate, None);

    // A fence of tildes closes with tildes only: the line that closes the fence of backticks
    // is content, thus the code block is not closed and the marker after it is content too.
    // The paragraph has no id.
    let text = text.replacen("```\n<!--", "~~~\n<!--", 1);
    let error = parse_error(&text);
    assert_eq!(error.line, Some(20));
}

#[test]
fn a_marker_nz_rows_with_a_count_that_is_not_the_count_of_the_rows_gives_the_line() {
    let error = changed(|text| text.replace(",\"o5p6q7r8\"]", "]"));
    assert_eq!(error.line, Some(46));
    assert!(
        error.reason.contains("2 ids for 3 table rows"),
        "{}",
        error.reason
    );
    let error = changed(|text| {
        text.replace(
            "<!-- nz-rows: [\"m3n4o5p6\",\"n4o5p6q7\",\"o5p6q7r8\"] -->",
            "<!-- nz-rows: [\"m3n4o5p6\",\"n4o5p6q7\",\"o5p6q7r8\",\"a1b2c3d4\"] -->",
        )
    });
    assert_eq!(error.line, Some(46));
    assert!(
        error.reason.contains("4 ids for 3 table rows"),
        "{}",
        error.reason
    );
}

#[test]
fn a_file_with_no_frontmatter_gives_the_line_1() {
    let error = parse_error("# Title\n\ntext\n");
    assert_eq!(error.line, Some(1));
    assert!(error.reason.starts_with("frontmatter:"), "{}", error.reason);
    let error = parse_error("");
    assert_eq!(error.line, Some(1));
}

#[test]
fn a_comment_gives_its_gate_and_its_origin_to_the_block() {
    let error = |text: &str| match parse_full(text) {
        Ok(item) => item,
        Err(error) => panic!("{error:?}"),
    };
    let head = "---\nformat: nazarick-full\nformat_version: 1\nid: 42\nkind: task\nslug: a\ntitle: A\n\
        status: Draft\nproject: null\ntags: []\nversion: 1\nsource: null\nfields: {}\n\
        created_at: 2026-11-26T10:00:00Z\nupdated_at: 2026-11-26T11:30:00Z\ndefault_origin: human\n\
        relations: []\n---\n\n";
    // The page has one paragraph, its id line, then its comment.
    let page = |comment: &str| format!("{head}Text.\n<!-- nz:e5f6g7h8 -->\n{comment}\n");
    // Any spacing inside the JSON.
    let item = error(&page(
        "<!-- nz { \"origin\" : { \"human\" : true } , \"gate\":  \"g1\" } -->",
    ));
    assert_eq!(item.blocks[0].gate.as_deref(), Some("g1"));
    assert_eq!(item.blocks[0].origin, Origin::Human);
    let agent = Origin::Agent {
        name: "code".to_string(),
        workspace: "ws-one".to_string(),
        branch: "feature/x".to_string(),
    };
    let text = page(
        "<!-- nz {\"origin\": {\"agent\": \"code\", \"workspace\": \"ws-one\", \"branch\": \"feature/x\"}} -->",
    );
    assert_eq!(error(&text).blocks[0].origin, agent);
    let text = page("<!-- nz {\"origin\": {\"import\": \"work\"}} -->");
    assert_eq!(
        error(&text).blocks[0].origin,
        Origin::Import {
            source: "work".to_string()
        }
    );
    // The default origin of the frontmatter: the string and the three forms of the map.
    for (value, origin) in [
        ("human", Origin::Human),
        (
            "{import: work}",
            Origin::Import {
                source: "work".to_string(),
            },
        ),
        (
            "{agent: code, workspace: ws-one, branch: feature/x}",
            agent.clone(),
        ),
        ("{human: true}", Origin::Human),
    ] {
        let head = head.replacen(
            "default_origin: human",
            &format!("default_origin: {value}"),
            1,
        );
        let text = format!("{head}Text.\n<!-- nz:e5f6g7h8 -->\n");
        let item = error(&text);
        assert_eq!(item.default_origin, origin);
        assert_eq!(item.blocks[0].origin, origin);
    }
    // A key of the comment that the format does not have is an error at its line.
    let error = parse_error(&page("<!-- nz {\"gate\": \"g1\", \"who\": \"x\"} -->"));
    assert_eq!(error.line, Some(22));
}

#[test]
fn the_times_of_a_comment_give_the_times_of_the_block() {
    let text = common::render(Flavor::Plain);
    let item = parse_full(&text).unwrap();
    let last = item.blocks.last().unwrap();
    assert_eq!(last.created_at.as_deref(), Some("2026-11-26T10:30:00Z"));
    assert_eq!(last.updated_at.as_deref(), Some("2026-11-26T11:00:00Z"));
    // The blocks with no times have `None`.
    assert_eq!(item.blocks[0].created_at, None);
}

#[test]
fn an_item_with_an_empty_page_parses() {
    let mut item = fixture_item();
    item.blocks.clear();
    item.relations.clear();
    item.default_origin = Origin::Human;
    for flavor in [Flavor::Obsidian, Flavor::Plain] {
        let text = render_full(&item, flavor, &paths());
        let parsed = parse_full(&text).unwrap_or_else(|error| panic!("{error:?}"));
        assert_eq!(parsed, item, "{flavor:?}");
    }
}

#[test]
fn a_title_with_a_colon_comes_back_equal() {
    let mut item = fixture_item();
    item.title = "A: title".to_string();
    item.slug = "a-title".to_string();
    let text = render_full(&item, Flavor::Plain, &paths());
    let parsed = parse_full(&text).unwrap();
    assert_eq!(parsed.title, "A: title");
}

#[test]
fn an_unknown_key_of_the_frontmatter_gives_the_key() {
    let error = changed(|text| text.replacen("version: 7", "version: 7\nextra: 1", 1));
    assert_eq!(error.line, Some(1));
    assert!(error.reason.contains("extra"), "{}", error.reason);
    // A key that is missing.
    let error = changed(|text| text.replace("version: 7\n", ""));
    assert_eq!(error.line, Some(1));
    assert_eq!(error.reason, "frontmatter: version: the key is missing");
    // A key of the wrong type.
    let error = changed(|text| text.replacen("tags: [infra, search]", "tags: infra", 1));
    assert_eq!(error.reason, "frontmatter: tags: the value is not a list");
}

#[test]
fn the_section_of_the_relations_gives_the_incoming_text_lines() {
    let item = parse_full(&common::render(Flavor::Plain)).unwrap();
    let incoming: Vec<&FullRelation> = item
        .relations
        .iter()
        .filter(|relation| relation.direction == Direction::In)
        .collect();
    // The text line `blocks` gives its id. The link `parent-task` gives its target: the
    // parser keeps the relation with the target of the link.
    assert_eq!(incoming.len(), 2);
    assert_eq!(incoming[0].type_, "parent-task");
    assert_eq!(incoming[0].to, 0);
    assert_eq!(
        incoming[0].link.as_deref(),
        Some("../task/do%20the%20work.md")
    );
    assert_eq!(incoming[0].other.kind, Kind::Task);
    assert_eq!(incoming[0].other.title, "Do  the  work");
    assert_eq!(incoming[1].type_, "blocks");
    assert_eq!(incoming[1].to, 60);
    assert_eq!(incoming[1].link, None);
    assert_eq!(incoming[1].other.kind, Kind::Ticket);
    assert_eq!(incoming[1].other.title, "Fix the login");
    assert!(!incoming[1].other.deleted);
    assert_eq!(incoming[1].other.slug, "");
    let see_also = item
        .relations
        .iter()
        .find(|relation| relation.type_ == "see-also")
        .unwrap();
    assert_eq!(see_also.direction, Direction::Out);
    assert_eq!(see_also.other.title, "Infra overview");
    assert_eq!(see_also.other.kind, Kind::Doc);
}
