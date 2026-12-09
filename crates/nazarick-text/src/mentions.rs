//! The mention extractor: the inline code spans and the URLs of the links of a Markdown text.

use pulldown_cmark::{Event, Parser, Tag};

/// The maximum number of characters of a code span that is a mention.
const MAX_MENTION_CHARS: usize = 200;

/// Adds the mention when the list does not have it. The list keeps the order of the first
/// occurrence.
fn push_unique(mentions: &mut Vec<String>, mention: String) {
    if !mentions.contains(&mention) {
        mentions.push(mention);
    }
}

/// The mentions of a Markdown text: the text of each inline code span with no space and at
/// most 200 characters, and the URL of each link. The result has no duplicates and keeps the
/// order of the first occurrence.
pub(crate) fn mentions(markdown: &str) -> Vec<String> {
    let mut mentions = Vec::new();
    for event in Parser::new(markdown) {
        match event {
            Event::Code(text) => {
                let is_mention = !text.is_empty()
                    && !text.contains(char::is_whitespace)
                    && text.chars().count() <= MAX_MENTION_CHARS;
                if is_mention {
                    push_unique(&mut mentions, text.into_string());
                }
            }
            Event::Start(Tag::Link { dest_url, .. }) => {
                if !dest_url.is_empty() {
                    push_unique(&mut mentions, dest_url.into_string());
                }
            }
            _ => {}
        }
    }
    mentions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_paragraph_gives_the_code_spans_and_the_link() {
        let markdown = "The ticket `PRINTER-2256` is in `src/app.rs`, see the note `has space` \
                        and [the pull request 12](https://github.com/org/repo/pull/12).";
        assert_eq!(
            mentions(markdown),
            [
                "PRINTER-2256",
                "src/app.rs",
                "https://github.com/org/repo/pull/12",
            ]
        );
    }

    #[test]
    fn the_mentions_have_no_duplicates_and_keep_their_order() {
        let markdown =
            "`b` `a` `b` [x](https://a.example) [y](https://b.example) [z](https://a.example)";
        assert_eq!(
            mentions(markdown),
            ["b", "a", "https://a.example", "https://b.example"]
        );
    }

    #[test]
    fn a_code_span_with_200_characters_is_a_mention_and_one_with_201_is_not() {
        let short = format!("`{}`", "a".repeat(200));
        let long = format!("`{}`", "a".repeat(201));
        assert_eq!(mentions(&short), ["a".repeat(200)]);
        assert!(mentions(&long).is_empty());
    }

    #[test]
    fn a_code_block_an_image_and_a_code_span_with_a_newline_give_no_mention() {
        let markdown = "```\nPRINTER-2256\n```\n\n![alt](https://example.invalid/a.png)\n\n`two\nlines`\n\n[a]()";
        assert!(mentions(markdown).is_empty(), "{:?}", mentions(markdown));
    }

    #[test]
    fn an_autolink_and_a_reference_link_give_their_url() {
        let markdown = "See <https://example.invalid/t/1> and [the doc][doc].\n\n[doc]: https://example.invalid/doc \"The doc\"";
        assert_eq!(
            mentions(markdown),
            ["https://example.invalid/t/1", "https://example.invalid/doc",]
        );
    }

    #[test]
    fn a_text_without_mentions_gives_no_mention() {
        for markdown in [
            "",
            "Plain text with no mention.",
            "**bold** and *emph*",
            "a | b",
        ] {
            assert!(mentions(markdown).is_empty(), "{markdown:?}");
        }
    }
}
