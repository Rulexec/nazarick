//! The property test of the block grammar.
//!
//! A generator makes a document from 1 to 12 random constructs. The constructs are those
//! of the fixtures, with random text of Latin words, Cyrillic words and emoji. The
//! constructs have 0 to 3 random empty lines between them. P1, P2 and P3 are true for each
//! document.
//!
//! The source of the test is in ASCII: the Cyrillic letters and the emoji are escapes.

// Each test file compiles the shared module, and does not use every function of it.
#[allow(dead_code)]
mod common;

use std::ops::RangeInclusive;

use common::failures;
use proptest::prelude::*;

/// Four emoji, as escapes.
const EMOJI: [&str; 4] = ["\u{1F98A}", "\u{1F680}", "\u{2705}", "\u{1F3AF}"];

/// A lowercase letter: ASCII, or a Cyrillic small letter.
fn letter() -> BoxedStrategy<char> {
    prop_oneof![
        (b'a'..=b'z').prop_map(|byte| byte as char),
        (0x0430u32..=0x044F).prop_map(|code| char::from_u32(code).unwrap()),
    ]
    .boxed()
}

/// An uppercase letter: ASCII, or a Cyrillic capital letter.
fn capital() -> BoxedStrategy<char> {
    prop_oneof![
        (b'A'..=b'Z').prop_map(|byte| byte as char),
        (0x0410u32..=0x042F).prop_map(|code| char::from_u32(code).unwrap()),
    ]
    .boxed()
}

/// A word: lowercase letters, a word with a capital letter, or an emoji.
fn word() -> BoxedStrategy<String> {
    prop_oneof![
        prop::collection::vec(letter(), 1..=8)
            .prop_map(|letters| -> String { letters.into_iter().collect() }),
        (capital(), prop::collection::vec(letter(), 0..=7))
            .prop_map(|(first, rest)| { std::iter::once(first).chain(rest).collect::<String>() }),
        (0..EMOJI.len()).prop_map(|index| EMOJI[index].to_string()),
    ]
    .boxed()
}

/// A line of text: one to five words.
fn line() -> BoxedStrategy<String> {
    prop::collection::vec(word(), 1..=5)
        .prop_map(|words| words.join(" "))
        .boxed()
}

/// One to three lines of text.
fn text() -> BoxedStrategy<String> {
    prop::collection::vec(line(), 1..=3)
        .prop_map(|lines| lines.join("\n"))
        .boxed()
}

/// The lines with the prefix of the blockquote before each one.
fn quoted(lines: &str) -> String {
    lines.split('\n').map(|line| format!("> {line}")).collect()
}

fn atx_heading() -> BoxedStrategy<String> {
    (1..=6usize, line())
        .prop_map(|(level, text)| format!("{} {text}", "#".repeat(level)))
        .boxed()
}

fn setext_heading() -> BoxedStrategy<String> {
    (text(), any::<bool>())
        .prop_map(|(text, level_one)| format!("{text}\n{}", if level_one { "===" } else { "---" }))
        .boxed()
}

fn two_paragraphs() -> BoxedStrategy<String> {
    (text(), text())
        .prop_map(|(first, second)| format!("{first}\n\n{second}"))
        .boxed()
}

/// A list item: the marker and the text, with sometimes a continuation line.
fn list_item(marker: &'static str, content_indent: &'static str) -> BoxedStrategy<String> {
    (line(), prop::option::of(line()))
        .prop_map(move |(text, continuation)| match continuation {
            Some(next) => format!("{marker}{text}\n{content_indent}{next}"),
            None => format!("{marker}{text}"),
        })
        .boxed()
}

/// A list of items with one marker.
fn list(
    marker: &'static str,
    content_indent: &'static str,
    count: RangeInclusive<usize>,
    loose: bool,
) -> BoxedStrategy<String> {
    prop::collection::vec(list_item(marker, content_indent), count)
        .prop_map(move |items| items.join(if loose { "\n\n" } else { "\n" }))
        .boxed()
}

fn nested_list() -> BoxedStrategy<String> {
    (line(), line(), prop::option::of(line()), line(), line())
        .prop_map(|(parent, child, continuation, child_two, parent_two)| {
            let mut list = format!("- {parent}\n  - {child}\n");
            if let Some(next) = continuation {
                list.push_str(&format!("    {next}\n"));
            }
            list.push_str(&format!("  - {child_two}\n- {parent_two}"));
            list
        })
        .boxed()
}

fn continuation_paragraph() -> BoxedStrategy<String> {
    (text(), text())
        .prop_map(|(first, second)| format!("- {first}\n\n  {second}"))
        .boxed()
}

fn task_list() -> BoxedStrategy<String> {
    prop::collection::vec((any::<bool>(), line()), 2..=3)
        .prop_map(|items| {
            items
                .iter()
                .map(|(done, text)| format!("- [{}] {text}", if *done { "x" } else { " " }))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .boxed()
}

/// A table with two columns, two body rows, and the given separator line.
fn table(separator: &'static str) -> BoxedStrategy<String> {
    prop::collection::vec(line(), 6)
        .prop_map(move |cells| {
            let row = |first: &str, second: &str| format!("| {first} | {second} |");
            [
                row(&cells[0], &cells[1]),
                separator.to_string(),
                row(&cells[2], &cells[3]),
                row(&cells[4], &cells[5]),
            ]
            .join("\n")
        })
        .boxed()
}

/// A closed code fence with an info string.
fn code_fence(fence: &'static str) -> BoxedStrategy<String> {
    (word(), line(), prop::option::of(line()))
        .prop_map(move |(language, first, second)| {
            let mut block = format!("{fence}{language}\n{first}\n");
            if let Some(next) = second {
                block.push_str(&next);
                block.push('\n');
            }
            block.push_str(fence);
            block
        })
        .boxed()
}

/// A code fence that the text does not close. It is the last construct of the document.
fn unclosed_fence() -> BoxedStrategy<String> {
    (prop_oneof![Just("```"), Just("~~~"), Just("````")], text())
        .prop_map(|(fence, code)| format!("{fence}\n{code}"))
        .boxed()
}

/// An open code fence in a list item, or in a blockquote. The container ends at the next
/// construct, and lines without a block can join the block after the code.
fn open_fence_in_a_container() -> BoxedStrategy<String> {
    (any::<bool>(), text())
        .prop_map(|(in_item, code)| {
            if in_item {
                let code: Vec<String> = code.split('\n').map(|line| format!("  {line}")).collect();
                format!("- ```\n{}", code.join("\n"))
            } else {
                quoted(&format!("```\n{code}"))
            }
        })
        .boxed()
}

fn indented_code() -> BoxedStrategy<String> {
    prop_oneof![
        // Fence characters are content in an indented code block.
        line().prop_map(|code| format!("    ```\n    {code}")),
        (any::<bool>(), line(), line()).prop_map(|(blank_inside, first, second)| {
            if blank_inside {
                format!("    {first}\n\n    {second}")
            } else {
                format!("    {first}\n    {second}")
            }
        }),
    ]
    .boxed()
}

fn blockquote_two_paragraphs() -> BoxedStrategy<String> {
    (line(), prop::option::of(line()), line(), 1..=2usize)
        .prop_map(|(first, lazy, second, empty)| {
            let mut block = format!("> {first}\n");
            if let Some(next) = lazy {
                block.push_str(&next);
                block.push('\n');
            }
            let empty: Vec<&str> = vec![">"; empty];
            block.push_str(&empty.join("\n"));
            block.push_str(&format!("\n> {second}"));
            block
        })
        .boxed()
}

fn list_in_blockquote() -> BoxedStrategy<String> {
    (list_item("- ", "  "), list_item("- ", "  "))
        .prop_map(|(first, second)| format!("{}\n{}", quoted(&first), quoted(&second)))
        .boxed()
}

fn blockquote_in_list_item() -> BoxedStrategy<String> {
    (line(), text(), text())
        .prop_map(|(item, first, second)| {
            format!("- {item}\n  {}\n  >\n  {}", quoted(&first), quoted(&second))
        })
        .boxed()
}

fn math_block() -> BoxedStrategy<String> {
    (line(), line())
        .prop_map(|(left, right)| format!("$$\n{left} + {right}\n$$"))
        .boxed()
}

fn html_block() -> BoxedStrategy<String> {
    prop_oneof![
        line().prop_map(|text| format!("<!-- {text} -->")),
        line().prop_map(|text| format!("<div>\n{text}\n</div>")),
    ]
    .boxed()
}

fn thematic_break() -> BoxedStrategy<String> {
    prop_oneof![
        Just("---".to_string()),
        Just("***".to_string()),
        Just("___".to_string()),
        Just("- - -".to_string()),
        Just("* * *".to_string()),
    ]
    .boxed()
}

/// A link reference definition at the start of a text, or in the middle of a text.
fn link_reference_definition() -> BoxedStrategy<String> {
    (any::<bool>(), word(), text())
        .prop_map(|(at_start, name, text)| {
            let definition = format!("[{name}]: http://example.com/{name}");
            if at_start {
                format!("{definition}\n\n{text}")
            } else {
                format!("{text}\n\n{definition}")
            }
        })
        .boxed()
}

/// A text with Cyrillic words and emoji.
fn russian_and_emoji() -> BoxedStrategy<String> {
    prop::collection::vec((0..EMOJI.len(), line()), 1..=2)
        .prop_map(|lines| {
            lines
                .iter()
                .map(|(index, line)| format!("{} {line}", EMOJI[*index]))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .boxed()
}

fn empty_text() -> BoxedStrategy<String> {
    Just(String::new()).boxed()
}

fn heading_in_blockquote() -> BoxedStrategy<String> {
    (1..=6usize, line(), prop::option::of(line()))
        .prop_map(|(level, text, paragraph)| {
            let heading = format!("{} {text}", "#".repeat(level));
            match paragraph {
                Some(next) => format!("{}\n{}", quoted(&heading), quoted(&next)),
                None => quoted(&heading),
            }
        })
        .boxed()
}

fn code_block_in_blockquote() -> BoxedStrategy<String> {
    (line(), word(), line(), prop::option::of(line()))
        .prop_map(|(first, language, code, second)| {
            let block = format!("{first}\n```{language}\n{code}\n```");
            match second {
                Some(next) => format!("{}\n{}", quoted(&block), quoted(&next)),
                None => quoted(&block),
            }
        })
        .boxed()
}

/// One construct of the fixtures, with random text.
fn construct() -> BoxedStrategy<String> {
    prop_oneof![
        atx_heading(),
        setext_heading(),
        text(),
        two_paragraphs(),
        list("- ", "  ", 2..=4, false),
        list("1. ", "   ", 2..=3, false),
        list("- ", "  ", 2..=3, true),
        nested_list(),
        continuation_paragraph(),
        task_list(),
        table("|---|---|"),
        table("|:---|:---:|"),
        code_fence("```"),
        code_fence("~~~"),
        open_fence_in_a_container(),
        indented_code(),
        blockquote_two_paragraphs(),
        list_in_blockquote(),
        blockquote_in_list_item(),
        math_block(),
        html_block(),
        thematic_break(),
        link_reference_definition(),
        russian_and_emoji(),
        empty_text(),
        heading_in_blockquote(),
        code_block_in_blockquote(),
    ]
    .boxed()
}

/// A document of 1 to 12 constructs. Each construct is followed by a line break and 0 to
/// 3 empty lines. The last construct can be a code fence that the text does not close.
/// The document ends with a line break, or not. A fourth of the documents have the line
/// ending CRLF.
fn document() -> impl Strategy<Value = String> {
    (
        prop::collection::vec((construct(), 0usize..=3), 1..=12),
        prop::option::of((0usize..=2, unclosed_fence())),
        any::<bool>(),
        prop_oneof![Just(false), Just(false), Just(false), Just(true)],
    )
        .prop_map(|(parts, unclosed, line_break_at_the_end, crlf)| {
            let mut doc = String::new();
            for (construct, empty_lines) in parts {
                doc.push_str(&construct);
                doc.push('\n');
                doc.push_str(&"\n".repeat(empty_lines));
            }
            if let Some((empty_lines, fence)) = unclosed {
                doc.push_str(&"\n".repeat(empty_lines));
                doc.push_str(&fence);
                doc.push('\n');
            }
            if !line_break_at_the_end {
                while doc.ends_with('\n') {
                    doc.pop();
                }
            }
            if crlf {
                doc = doc.replace('\n', "\r\n");
            }
            doc
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn p1_p2_and_p3_hold_for_a_random_document(doc in document()) {
        let broken = failures(&doc);
        prop_assert!(broken.is_empty(), "{}\ndocument: {doc:?}", broken.join("\n\n"));
    }
}
