//! The tests of the block grammar: the fixtures with their golden files, the properties
//! P1, P2 and P3, and one test for each construct. The property test is in
//! `blocks_property.rs`.

mod common;

use std::fs;
use std::path::PathBuf;

use common::{check_properties, failures, shape};
use nazarick_core::blocks::{
    BlockDraft, heading_text, page_lines, parse_blocks, render_blocks, split_frontmatter,
};
use nazarick_core::model::{Block, BlockId, BlockKind, Gap, ItemId, Origin};

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn fixture(name: &str) -> String {
    fs::read_to_string(
        crate_dir()
            .join("tests/fixtures/blocks")
            .join(format!("{name}.md")),
    )
    .unwrap()
}

fn golden(name: &str) -> String {
    fs::read_to_string(
        crate_dir()
            .join("tests/golden/blocks")
            .join(format!("{name}.md")),
    )
    .unwrap()
}

/// The names of the fixtures. Each name is a file `tests/fixtures/blocks/<name>.md` and a
/// golden file `tests/golden/blocks/<name>.md`.
const FIXTURES: &[&str] = &[
    "atx-heading",
    "setext-heading",
    "paragraph-three-lines",
    "two-paragraphs",
    "tight-list",
    "loose-list",
    "nested-list",
    "continuation-paragraph",
    "task-list",
    "table-two-body-rows",
    "table-alignment",
    "code-fence-language",
    "code-fence-unclosed",
    "indented-code",
    "blockquote-two-paragraphs",
    "list-in-blockquote",
    "blockquote-in-list-item",
    "math-block",
    "html-block",
    "thematic-break",
    "link-reference-definitions",
    "russian-and-emoji",
    "empty-text",
    "heading-in-blockquote",
    "code-block-in-blockquote",
    "only-link-definitions",
    "only-link-definitions-blank",
];

/// The names of the Markdown files in a directory of the crate, in alphabetical order.
fn markdown_files(directory: &str) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(crate_dir().join(directory))
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            assert_eq!(
                path.extension().and_then(|e| e.to_str()),
                Some("md"),
                "{} is not a Markdown file",
                path.display()
            );
            path.file_stem().unwrap().to_string_lossy().into_owned()
        })
        .collect();
    names.sort();
    names
}

#[test]
fn each_fixture_has_a_golden_file_and_no_file_is_outside_the_list() {
    assert_eq!(FIXTURES.len(), 27);
    let mut names = FIXTURES.to_vec();
    names.sort();
    assert_eq!(markdown_files("tests/fixtures/blocks"), names);
    assert_eq!(markdown_files("tests/golden/blocks"), names);
}

/// The fixtures whose golden file is a copy of the fixture: the blocks give the source
/// back.
const GOLDEN_IS_A_COPY_OF_THE_FIXTURE: &[&str] = &[
    "atx-heading",
    "setext-heading",
    "paragraph-three-lines",
    "tight-list",
    "loose-list",
    "nested-list",
    "continuation-paragraph",
    "task-list",
    "table-two-body-rows",
    "table-alignment",
    "code-fence-language",
    "indented-code",
    "blockquote-in-list-item",
    "math-block",
    "html-block",
    "thematic-break",
    "link-reference-definitions",
    "russian-and-emoji",
    "empty-text",
    "heading-in-blockquote",
    "code-block-in-blockquote",
    "only-link-definitions",
    "only-link-definitions-blank",
];

/// The fixtures whose golden file is not a copy of the fixture. Each golden file shows one
/// rule of the grammar:
///
/// - `two-paragraphs`: two empty lines give one empty line.
/// - `blockquote-two-paragraphs`: two lines with the marker give one line, the gap `quote`.
/// - `list-in-blockquote`: the line with the marker before the list gives an empty line.
///   Rule 1 gives the gap `quote` only between two quote paragraphs.
/// - `code-fence-unclosed`: the open fence gets its closing fence.
const GOLDEN_IS_NOT_A_COPY_OF_THE_FIXTURE: &[&str] = &[
    "two-paragraphs",
    "blockquote-two-paragraphs",
    "list-in-blockquote",
    "code-fence-unclosed",
];

#[test]
fn the_two_lists_of_the_golden_files_cover_the_fixtures() {
    let mut covered = [
        GOLDEN_IS_A_COPY_OF_THE_FIXTURE,
        GOLDEN_IS_NOT_A_COPY_OF_THE_FIXTURE,
    ]
    .concat();
    covered.sort_unstable();
    let mut fixtures = FIXTURES.to_vec();
    fixtures.sort_unstable();
    assert_eq!(covered, fixtures);
    for name in GOLDEN_IS_NOT_A_COPY_OF_THE_FIXTURE {
        assert_ne!(golden(name), fixture(name), "{name}");
    }
}

#[test]
fn the_blocks_of_a_fixture_give_the_source_back() {
    for name in GOLDEN_IS_A_COPY_OF_THE_FIXTURE {
        assert_eq!(golden(name), fixture(name), "{name}");
        assert_eq!(
            render_blocks(&parse_blocks(&fixture(name))),
            fixture(name),
            "{name}"
        );
    }
}

#[test]
fn each_fixture_renders_as_its_golden_file() {
    for name in FIXTURES {
        let doc = fixture(name);
        assert_eq!(render_blocks(&parse_blocks(&doc)), golden(name), "{name}");
    }
}

#[test]
fn each_fixture_obeys_p1_p2_and_p3() {
    for name in FIXTURES {
        check_properties(&fixture(name));
    }
}

#[test]
fn a_code_block_is_one_block_with_its_fences() {
    let blocks = parse_blocks("```rust\nfn main() {}\n```\n");
    assert_eq!(
        shape(&blocks),
        vec![(
            BlockKind::CodeBlock,
            Gap::Blank,
            "```rust\nfn main() {}\n```".to_string()
        )]
    );
    assert_eq!((blocks[0].start_line, blocks[0].end_line), (0, 2));
    check_properties("```rust\nfn main() {}\n```\n");
}

#[test]
fn a_code_block_with_no_closing_fence_gets_one() {
    let blocks = parse_blocks("text\n\n~~~~\ncode\n");
    assert_eq!(blocks[1].kind, BlockKind::CodeBlock);
    assert_eq!(blocks[1].markdown, "~~~~\ncode\n~~~~");
    assert_eq!(parse_blocks("~~~ a\n\nb\n")[0].markdown, "~~~ a\n\nb\n~~~");
    check_properties("text\n\n~~~~\ncode\n");
    check_properties("~~~ a\n\nb\n");
    check_properties("> ```\n> code\n");
    check_properties("````\n```\ncode\n");
}

#[test]
fn an_indented_code_block_keeps_its_indentation() {
    let blocks = parse_blocks("    let a = 1;\n\n    let b = 2;\n");
    assert_eq!(blocks[0].markdown, "    let a = 1;\n\n    let b = 2;");
    assert_eq!(blocks[0].kind, BlockKind::CodeBlock);
    check_properties("    let a = 1;\n\n    let b = 2;\n");
    // Fence characters are content in an indented code block: rule 4 does not apply.
    assert_eq!(
        parse_blocks("    ```\n    code\n")[0].markdown,
        "    ```\n    code"
    );
    check_properties("    ```\n    code\n");
}

#[test]
fn an_html_block_is_one_block() {
    let blocks = parse_blocks("<!-- a comment\n\nwith a blank line\n-->\n");
    assert_eq!(blocks[0].kind, BlockKind::Html);
    assert_eq!(blocks[0].end_line, 3);
    check_properties("<!-- a comment\n\nwith a blank line\n-->\n");
    check_properties("<div>\n\na\n</div>\n");
}

#[test]
fn lines_without_a_block_make_one_html_block_when_the_text_has_no_other_block() {
    let doc = "[ref]: http://x\n[other]: http://y\n";
    let blocks = parse_blocks(doc);
    assert_eq!(
        shape(&blocks),
        vec![(
            BlockKind::Html,
            Gap::Blank,
            "[ref]: http://x\n[other]: http://y".to_string()
        )]
    );
    assert_eq!((blocks[0].start_line, blocks[0].end_line), (0, 1));
    assert_eq!(render_blocks(&blocks), doc);
    check_properties(doc);

    // The empty lines between two groups are inside the text of the block.
    let doc = "[a]: x\n[b]: y\n\n[c]: z\n";
    let blocks = parse_blocks(doc);
    assert_eq!(
        shape(&blocks),
        vec![(
            BlockKind::Html,
            Gap::Blank,
            "[a]: x\n[b]: y\n\n[c]: z".to_string()
        )]
    );
    assert_eq!((blocks[0].start_line, blocks[0].end_line), (0, 3));
    assert_eq!(render_blocks(&blocks), doc);
    check_properties(doc);

    // The empty lines at the start and at the end of the text are not part of the block.
    let doc = "\n\n[a]: x\n\n\n";
    let blocks = parse_blocks(doc);
    assert_eq!(
        shape(&blocks),
        vec![(BlockKind::Html, Gap::Blank, "[a]: x".to_string())]
    );
    assert_eq!((blocks[0].start_line, blocks[0].end_line), (2, 2));
    assert_eq!(render_blocks(&blocks), "[a]: x\n");
    check_properties(doc);

    // A text with empty lines only gives no block.
    assert_eq!(parse_blocks("\n  \n>\n"), vec![]);
}

#[test]
fn a_thematic_break_is_an_html_block() {
    let blocks = parse_blocks("---\n\n***\n\n- - -\n");
    assert_eq!(blocks.len(), 3);
    assert!(blocks.iter().all(|b| b.kind == BlockKind::Html));
    assert_eq!(blocks[0].markdown, "---");
    check_properties("---\n\n***\n\n- - -\n");
}

#[test]
fn a_setext_underline_belongs_to_the_heading() {
    let blocks = parse_blocks("Title\n---\n\n---\n\nOther\n===\n");
    assert_eq!(
        shape(&blocks),
        vec![
            (BlockKind::Heading, Gap::Blank, "Title\n---".to_string()),
            (BlockKind::Html, Gap::Blank, "---".to_string()),
            (BlockKind::Heading, Gap::Blank, "Other\n===".to_string()),
        ]
    );
    check_properties("Title\n---\n\n---\n\nOther\n===\n");
}

#[test]
fn a_paragraph_of_one_display_math_span_is_a_math_block() {
    let blocks = parse_blocks("$$\nx = y\n$$\n\n$$inline$$\n\n$$a$$ and text\n\n$x$\n");
    assert_eq!(
        blocks.iter().map(|b| b.kind).collect::<Vec<_>>(),
        vec![
            BlockKind::Math,
            BlockKind::Math,
            BlockKind::Paragraph,
            BlockKind::Paragraph
        ]
    );
    check_properties("$$\nx = y\n$$\n\n$$inline$$\n\n$$a$$ and text\n\n$x$\n");
    check_properties("> $$\n> x\n> $$\n");
}

#[test]
fn a_tight_list_is_one_block_for_each_item() {
    let doc = "- one\n- two\n  continuation line\n- three\n";
    assert_eq!(
        shape(&parse_blocks(doc)),
        vec![
            (BlockKind::ListItem, Gap::Blank, "- one".to_string()),
            (
                BlockKind::ListItem,
                Gap::Newline,
                "- two\n  continuation line".to_string()
            ),
            (BlockKind::ListItem, Gap::Newline, "- three".to_string()),
        ]
    );
    check_properties(doc);
    check_properties("1. first\n2. second\n   with continuation\n");
    check_properties("* star\n\n+ plus\n\n10) ten\n");
}

#[test]
fn a_loose_list_keeps_its_empty_lines_as_gaps() {
    let doc = "- first\n\n- second\n\n  second paragraph of the item\n\n- third\n";
    assert_eq!(
        shape(&parse_blocks(doc)),
        vec![
            (BlockKind::ListItem, Gap::Blank, "- first".to_string()),
            (
                BlockKind::ListItem,
                Gap::Blank,
                "- second\n\n  second paragraph of the item".to_string()
            ),
            (BlockKind::ListItem, Gap::Blank, "- third".to_string()),
        ]
    );
    check_properties(doc);
}

#[test]
fn a_nested_list_stops_the_parent_item_before_the_nested_item() {
    let doc = "- parent\n  - child one\n    child continuation\n  - child two\n- second parent\n";
    assert_eq!(
        shape(&parse_blocks(doc)),
        vec![
            (BlockKind::ListItem, Gap::Blank, "- parent".to_string()),
            (
                BlockKind::ListItem,
                Gap::Newline,
                "  - child one\n    child continuation".to_string()
            ),
            (
                BlockKind::ListItem,
                Gap::Newline,
                "  - child two".to_string()
            ),
            (
                BlockKind::ListItem,
                Gap::Newline,
                "- second parent".to_string()
            ),
        ]
    );
    check_properties(doc);
    check_properties("- parent\n  - child\n\n  parent continuation\n- second\n");
    check_properties("- a\n  - b\n    - c\n\n    text after c\n  - d\n- e\n");
}

#[test]
fn a_task_list_is_one_block_for_each_item() {
    let doc = "- [ ] unchecked task\n- [x] checked task\n";
    assert_eq!(
        shape(&parse_blocks(doc)),
        vec![
            (
                BlockKind::ListItem,
                Gap::Blank,
                "- [ ] unchecked task".to_string()
            ),
            (
                BlockKind::ListItem,
                Gap::Newline,
                "- [x] checked task".to_string()
            ),
        ]
    );
    check_properties(doc);
}

#[test]
fn the_constructs_of_a_list_item_are_part_of_the_item() {
    let doc = "- item\n\n  ```rust\n  let a = 1;\n  ```\n- next item\n";
    assert_eq!(
        shape(&parse_blocks(doc)),
        vec![
            (
                BlockKind::ListItem,
                Gap::Blank,
                "- item\n\n  ```rust\n  let a = 1;\n  ```".to_string()
            ),
            (BlockKind::ListItem, Gap::Newline, "- next item".to_string()),
        ]
    );
    check_properties(doc);
    // An item that ends with a fenced code block that the text does not close.
    assert_eq!(
        parse_blocks("- ```\n  code\n")[0].markdown,
        "- ```\n  code\n  ```"
    );
    check_properties("- ```\n  code\n");
    check_properties("- item\n\n  ```\n  code\n\n- next item\n");
    check_properties("- item\n\n  | a | b |\n  |---|---|\n  | 1 | 2 |\n");
}

#[test]
fn a_table_is_one_block_for_each_row() {
    let doc = "| Name | Value |\n|---|---|\n| alpha | 1 |\n| beta | 2 |\n";
    assert_eq!(
        shape(&parse_blocks(doc)),
        vec![
            (
                BlockKind::TableRow,
                Gap::Blank,
                "| Name | Value |\n|---|---|".to_string()
            ),
            (
                BlockKind::TableRow,
                Gap::Newline,
                "| alpha | 1 |".to_string()
            ),
            (
                BlockKind::TableRow,
                Gap::Newline,
                "| beta | 2 |".to_string()
            ),
        ]
    );
    check_properties(doc);
}

#[test]
fn a_table_with_alignment_colons_and_escaped_pipes() {
    let doc = "| Left | Center | Right |\n|:-----|:------:|------:|\n| a \\| b | 2 | 3 |\n";
    let blocks = parse_blocks(doc);
    assert_eq!(blocks.len(), 2);
    assert_eq!(
        blocks[0].markdown,
        "| Left | Center | Right |\n|:-----|:------:|------:|"
    );
    assert_eq!(blocks[1].markdown, "| a \\| b | 2 | 3 |");
    check_properties(doc);
    check_properties("> | a | b |\n> |---|---|\n> | 1 | 2 |\n");
    // A row with a number of cells that is not the number of the header is a paragraph.
    check_properties("| a | b |\n|---|---|---|\n| 1 | 2 |\n");
}

#[test]
fn the_items_of_a_list_in_a_blockquote_are_quote_blocks() {
    let doc = "> - item one\n>   continuation\n> - item two\n";
    assert_eq!(
        shape(&parse_blocks(doc)),
        vec![
            (
                BlockKind::Quote,
                Gap::Blank,
                "> - item one\n>   continuation".to_string()
            ),
            (BlockKind::Quote, Gap::Newline, "> - item two".to_string()),
        ]
    );
    check_properties(doc);
    check_properties("> - item one\n>\n> - item two\n");
}

#[test]
fn a_blockquote_in_a_list_item_is_part_of_the_item() {
    let doc = "- item\n  > quoted text\n  >\n  > second paragraph\n- second item\n";
    assert_eq!(
        shape(&parse_blocks(doc)),
        vec![
            (
                BlockKind::ListItem,
                Gap::Blank,
                "- item\n  > quoted text\n  >\n  > second paragraph".to_string()
            ),
            (
                BlockKind::ListItem,
                Gap::Newline,
                "- second item".to_string()
            ),
        ]
    );
    check_properties(doc);
}

#[test]
fn a_blockquote_with_two_paragraphs_has_a_quote_gap() {
    let doc = "> First paragraph.\n> line two\nlazy line\n>\n> Second paragraph.\n";
    assert_eq!(
        shape(&parse_blocks(doc)),
        vec![
            (
                BlockKind::Quote,
                Gap::Blank,
                "> First paragraph.\n> line two\nlazy line".to_string()
            ),
            (
                BlockKind::Quote,
                Gap::Quote,
                "> Second paragraph.".to_string()
            ),
        ]
    );
    assert_eq!(render_blocks(&parse_blocks(doc)), doc);
    check_properties(doc);
    // More than one empty line in the blockquote gives one line with the marker.
    assert_eq!(parse_blocks("> a\n>\n>\n> b\n")[1].gap_before, Gap::Quote);
    check_properties("> a\n>\n>\n> b\n");
}

#[test]
fn two_blockquotes_have_a_blank_gap() {
    let doc = "> First.\n\n> Second.\n";
    let blocks = parse_blocks(doc);
    assert_eq!(blocks[1].gap_before, Gap::Blank);
    assert_eq!(render_blocks(&blocks), doc);
    check_properties(doc);
    check_properties("> first.\n>\n\n> second.\n");
}

#[test]
fn the_constructs_in_a_blockquote_are_quote_blocks() {
    let doc = "> # Heading\n> paragraph\n> ```js\n> code\n> ```\n> ---\n> <!-- c -->\n> $$\n> m\n> $$\n> | a |\n> |---|\n> | 1 |\n";
    let blocks = parse_blocks(doc);
    assert!(blocks.iter().all(|block| block.kind == BlockKind::Quote));
    assert!(
        blocks
            .iter()
            .skip(1)
            .all(|block| block.gap_before == Gap::Newline)
    );
    assert_eq!(blocks[2].markdown, "> ```js\n> code\n> ```");
    assert_eq!(blocks[3].markdown, "> ---");
    assert_eq!(blocks[4].markdown, "> <!-- c -->");
    assert_eq!(blocks[5].markdown, "> $$\n> m\n> $$");
    assert_eq!(blocks[6].markdown, "> | a |\n> |---|");
    assert_eq!(blocks[7].markdown, "> | 1 |");
    assert_eq!(render_blocks(&blocks), doc);
    check_properties(doc);
    // A fenced code block that the blockquote does not close.
    check_properties("> ```\n> code\n\nafter\n");
    check_properties("> - item\n>\n> paragraph\n>\n> - item two\n");
}

#[test]
fn a_nested_blockquote_keeps_its_quote_paragraphs_in_the_same_quote() {
    let doc = "> > inner first.\n> >\n> > inner second.\n";
    let blocks = parse_blocks(doc);
    assert_eq!(blocks[1].gap_before, Gap::Quote);
    assert_eq!(blocks[1].markdown, "> > inner second.");
    check_properties(doc);
    check_properties("> outer.\n>\n> > inner.\n");
}

#[test]
fn split_frontmatter_gives_the_yaml_block_and_the_body() {
    let doc = "---\nkind: task\ntitle: Fix the login\n---\n# Fix the login\n\nBody.\n";
    let split = split_frontmatter(doc);
    assert_eq!(split.yaml, Some("kind: task\ntitle: Fix the login"));
    assert_eq!(split.body, "# Fix the login\n\nBody.\n");

    // An empty frontmatter block.
    let split = split_frontmatter("---\n---\nBody.\n");
    assert_eq!(split.yaml, Some(""));
    assert_eq!(split.body, "Body.\n");

    // A text with no frontmatter is the complete body.
    for text in [
        "# Title\n\nBody.\n",
        "\n---\na: 1\n---\n",
        "-- a: 1\n",
        "---\na: 1\n",
        "---",
        "",
    ] {
        let split = split_frontmatter(text);
        assert_eq!(split.yaml, None, "{text:?}");
        assert_eq!(split.body, text, "{text:?}");
    }

    // A line of the frontmatter with other content does not close the block.
    let split = split_frontmatter("---\na: ---\n---\nBody.\n");
    assert_eq!(split.yaml, Some("a: ---"));
    assert_eq!(split.body, "Body.\n");
    // The closing line can have trailing spaces.
    let split = split_frontmatter("---\na: 1\n---  \nBody.\n");
    assert_eq!(split.body, "Body.\n");
    // The body can be empty.
    let split = split_frontmatter("---\na: 1\n---\n");
    assert_eq!(split.body, "");
}

#[test]
fn heading_text_removes_the_marks_and_the_inline_markup() {
    assert_eq!(
        heading_text("## Fix the **login** `bug`"),
        "Fix the login bug"
    );
    assert_eq!(heading_text("Setext\n======"), "Setext");
    assert_eq!(heading_text("# Title #"), "Title");
    assert_eq!(heading_text("# Title   "), "Title");
    assert_eq!(
        heading_text("# A [link](http://x) and ![alt](i.png) and <b>html</b>"),
        "A link and alt and html"
    );
    assert_eq!(heading_text("# Много *жирафов* 🦒"), "Много жирафов 🦒");
    assert_eq!(heading_text("#"), "");
    assert_eq!(heading_text("## Two\nlines"), "Two lines");
}

#[test]
fn page_lines_counts_the_lines_of_the_rendering() {
    let doc = "# T\n\na\nb\n\n> q\n>\n> r\n";
    assert_eq!(page_lines(&parse_blocks(doc)), 8);
    assert_eq!(page_lines(&[] as &[BlockDraft]), 0);
    assert_eq!(page_lines(&parse_blocks("one")), 1);
}

#[test]
fn render_blocks_renders_the_blocks_of_the_store() {
    let doc = "# T\n\n- a\n- b\n";
    let drafts = parse_blocks(doc);
    let blocks: Vec<Block> = drafts
        .iter()
        .enumerate()
        .map(|(position, draft)| Block {
            id: BlockId(format!("abcd000{position}")),
            item_id: ItemId(7),
            position: position as i64,
            kind: draft.kind,
            gap_before: draft.gap_before,
            markdown: draft.markdown.clone(),
            gate: None,
            origin: Origin::Human,
            created_at: "2026-11-26T10:00:00Z".to_string(),
            updated_at: "2026-11-26T10:00:00Z".to_string(),
        })
        .collect();
    assert_eq!(render_blocks(&blocks), doc);
    assert_eq!(render_blocks(blocks.iter()), doc);
    assert_eq!(render_blocks(blocks.as_slice()), doc);
    assert_eq!(page_lines(&blocks), 4);
}

/// Documents that put the rules of the block grammar to the test.
const DIFFICULT: &[&str] = &[
    // Link reference definitions.
    "[ref]: http://x\n\nPara [ref].\n",
    "Para.\n\n[ref]: http://x\n\nPara 2.\n",
    "Para.\n[ref]: http://x\nPara 2.\n",
    "Para.\n\n[ref]: http://x\n",
    "Para.\n[ref]: http://x\n",
    "[a]: x\n[b]: y\n\n# H\n",
    "[^1]: a note\n\nText with a note[^1].\n",
    // An empty blockquote line between two other blocks.
    "a\n>\nb\n",
    // Unclosed fences.
    "```\n",
    "```\n\n",
    "~~~\n~~~\n",
    "~~~~~\ncode\n~~~~\n",
    "``` js\nlet a;\n",
    // CRLF and no line break at the end.
    "# H\r\n\r\npara one\r\nline two\r\n",
    "no line break",
    "- a\n- b",
    // Lists.
    "- \n  foo\n- bar\n",
    "- a\n  ---\n- b\n",
    "- Title\n  ===\n- b\n",
    "- a\n\n- b\n\n- c\n",
    "- a\nlazy\n\n- b\n",
    "-\tfoo\n-\tbar\n",
    "1. a\n2. b\n",
    "100. a\n101. b\n",
    "- a\n\n  ```\n  code\n\n- b\n",
    "- a\n  - b\n    - c\n  - d\n    - e\n- f\n",
    "- a\n  > q\n  > q2\n- b\n",
    "- a\n\n      code\n- b\n",
    "    ```\n    code\n",
    "    ~~~\n    x\n    ~~~\n",
    "- a\n\n      ```\n      code\n- b\n",
    // A line without a block joins a block that ends with an open fence.
    "- a\n- a\n    ```\n    a\n[a]: http://example.com/a\n\na\n",
    "> ```\n> code\n[a]: x\n",
    "- ```\n  code\n[a]: x\n",
    // Blockquotes.
    "> a\n>\n> b\n>\n> c\n",
    "> a\n>\n>\n> b\n",
    "> > a\n> >\n> > b\n",
    "> a\n>\n> > b\n",
    "> > a\n>\n> b\n",
    "> # a\n> b\n> ```\n> c\n> ```\n> - d\n> - e\n",
    "> a\nlazy\n> b\n",
    "> a\n>\n\n> b\n",
    "> - a\n>\n> b\n>\n> - c\n",
    "> | a |\n> |---|\n> | 1 |\n",
    // Code and HTML.
    "para\n    code\n",
    "    a\n\n    b\n\npara\n",
    "<div>\n\ntext\n",
    "<!-- a\n\nb -->\n\npara\n",
    "    ```\n    code\n    ```\n",
    // Tables.
    "| a |\n|---|\n",
    "| a |\n|---|\npara\n",
    "| a \\| b |\n|---|\n| 1 \\| 2 |\n| 3 |\n",
    // Headings and breaks.
    "a\nb\n===\n",
    "para\n\n===\n",
    "Text\n---\n",
    "Text\n***\n",
    "# H\ntext\n",
    "#\n\n##   \n",
    "---\nTitle\n---\n",
    // Math.
    "$$\na\n$$\ntext\n",
    "$$\na\n$$\n\nafter\n",
    "$ a $\n\nb\n",
    // Lines with spaces only.
    "a\n   \nb\n",
    "\n\n\na\n\n\n",
    "   \n",
    ">\n>\n",
    // More nesting.
    "- a\n\n\n  cont\n- b\n",
    "> a\n> > b\n> c\n",
    "- a\n  - b\n\n    c\n\n  d\n- e\n",
    "> a\n> ===\n",
    "| a |\n|---|\n- x\n",
    "- x\n| a |\n|---|\n",
    "~~~ ```\ncode\n~~~\n",
    "````\n```\n````\n",
    "- ```\n  code\n  ```\n- b\n",
    "> - ```\n>   code\n",
    "- <div>\n\n  x\n",
    "- a\n<!-- c -->\n- b\n",
    "|\ta\t|\n|---|\n",
    "- # h\n- b\n",
    "$$ x\n",
    "$$\n$$\n",
    "- a\n   - b\n- c\n",
    "1) a\n1) b\n",
    "1. a\n1) b\n",
    "-\n-\n-\n",
    "- \n- \n",
    "> - a\nb\n> - c\n",
    "10. a\n     - b\n",
    "- a\n  ```\n\n  code\n  ```\n",
];

#[test]
fn the_fixtures_have_the_kinds_of_the_constructs() {
    use BlockKind::{CodeBlock, Heading, Html, ListItem, Math, Paragraph, Quote, TableRow};
    let expected: &[(&str, &[BlockKind])] = &[
        (
            "atx-heading",
            &[Heading, Heading, Paragraph, Heading, Paragraph],
        ),
        (
            "setext-heading",
            &[
                Heading, Heading, Paragraph, Heading, Paragraph, Html, Paragraph,
            ],
        ),
        ("paragraph-three-lines", &[Paragraph, Paragraph]),
        ("two-paragraphs", &[Paragraph, Paragraph]),
        (
            "tight-list",
            &[ListItem, ListItem, ListItem, ListItem, ListItem],
        ),
        ("loose-list", &[ListItem, ListItem, ListItem]),
        (
            "nested-list",
            &[ListItem, ListItem, ListItem, ListItem, ListItem, Paragraph],
        ),
        ("continuation-paragraph", &[ListItem, ListItem, Paragraph]),
        ("task-list", &[ListItem, ListItem, ListItem]),
        (
            "table-two-body-rows",
            &[TableRow, TableRow, TableRow, Paragraph],
        ),
        (
            "table-alignment",
            &[TableRow, TableRow, TableRow, Paragraph],
        ),
        ("code-fence-language", &[CodeBlock, CodeBlock, Paragraph]),
        ("code-fence-unclosed", &[Paragraph, CodeBlock]),
        (
            "indented-code",
            &[Paragraph, CodeBlock, Paragraph, Paragraph],
        ),
        ("blockquote-two-paragraphs", &[Quote, Quote]),
        (
            "list-in-blockquote",
            &[Quote, Quote, Quote, Quote, Quote, Paragraph],
        ),
        ("blockquote-in-list-item", &[ListItem, ListItem, Paragraph]),
        ("math-block", &[Paragraph, Math, Paragraph]),
        ("html-block", &[Html, Html, Paragraph]),
        (
            "thematic-break",
            &[Paragraph, Html, Paragraph, Html, Paragraph, Html, Paragraph],
        ),
        (
            "link-reference-definitions",
            &[Paragraph, Paragraph, Paragraph],
        ),
        (
            "russian-and-emoji",
            &[
                Heading, Paragraph, ListItem, ListItem, Quote, TableRow, TableRow,
            ],
        ),
        ("empty-text", &[]),
        (
            "heading-in-blockquote",
            &[Quote, Quote, Quote, Quote, Paragraph],
        ),
        (
            "code-block-in-blockquote",
            &[Quote, Quote, Quote, Paragraph],
        ),
        ("only-link-definitions", &[Html]),
        ("only-link-definitions-blank", &[Html]),
    ];
    for (name, kinds) in expected {
        let blocks = parse_blocks(&fixture(name));
        assert_eq!(
            blocks.iter().map(|block| block.kind).collect::<Vec<_>>(),
            *kinds,
            "{name}"
        );
    }
}

#[test]
fn difficult_documents_obey_p1_p2_and_p3() {
    let mut broken = Vec::new();
    for doc in DIFFICULT {
        broken.extend(failures(doc));
    }
    assert!(broken.is_empty(), "{}", broken.join("\n\n"));
}
