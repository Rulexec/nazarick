//! The links of a Markdown text that point to a file (FR-44, "Links").
//!
//! [`relative_links`] gives the targets of the links of a text, relative to the file.
//! [`resolve_link`] gives the path of a target under the path of the source.

use pulldown_cmark::{Event, Options, Parser, Tag};

/// The prefixes of a target that is not a path to a file.
const NOT_RELATIVE: [&str; 5] = ["http://", "https://", "mailto:", "#", "obsidian:"];

/// Gives the targets of the links of the Markdown text `markdown`: each inline link and
/// each reference link with its definition in the text.
///
/// A target that starts with `http://`, `https://`, `mailto:`, `#` or `obsidian:` is
/// skipped. The part from `#` is removed. `%20` decodes to a space. `./` and `../` are
/// normalized. A link inside a code block is not a link. An empty target is skipped.
///
/// The result is relative to the directory of the file: [`resolve_link`] resolves it.
pub fn relative_links(markdown: &str) -> Vec<String> {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_MATH;
    let mut links = Vec::new();
    for event in Parser::new_ext(markdown, options) {
        let Event::Start(Tag::Link { dest_url, .. }) = event else {
            continue;
        };
        if let Some(target) = relative_target(dest_url.as_ref()) {
            links.push(target);
        }
    }
    links
}

/// Makes the relative target of the URL `url`, or `None` when the link is not relative.
pub fn relative_target(url: &str) -> Option<String> {
    if NOT_RELATIVE.iter().any(|prefix| url.starts_with(prefix)) {
        return None;
    }
    let url = url.split('#').next().unwrap_or("");
    let url = decode_spaces(url);
    let url = normalize(&url)?;
    (!url.is_empty()).then_some(url)
}

/// Decodes `%20` as a space.
fn decode_spaces(url: &str) -> String {
    url.replace("%20", " ")
}

/// Normalizes `./` and `../` in a relative path. The `..` that go above the start of the
/// path stay, for [`resolve_link`] to remove them.
fn normalize(url: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    let mut above = 0;
    for part in url.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    above += 1;
                }
            }
            other => parts.push(other),
        }
    }
    let mut normalized = String::new();
    for _ in 0..above {
        normalized.push_str("../");
    }
    normalized.push_str(&parts.join("/"));
    Some(normalized)
}

/// Resolves the target `target` of a link against the directory `dir` of the file, relative
/// to the path of the source. The result is a normalized relative path with `/`.
///
/// The result is `None` when the path goes above the path of the source.
pub fn resolve_link(dir: &str, target: &str) -> Option<String> {
    let joined = if dir.is_empty() {
        target.to_string()
    } else {
        format!("{dir}/{target}")
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in joined.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn links(text: &str) -> Vec<String> {
        relative_links(text)
    }

    #[test]
    fn a_relative_link_gives_its_target() {
        assert_eq!(links("See [the plan](plans/alpha.md)."), ["plans/alpha.md"]);
        assert_eq!(links("[a](./alpha.md)"), ["alpha.md"]);
        assert_eq!(links("[a](../plans/alpha.md)"), ["../plans/alpha.md"]);
        assert_eq!(links("[a](plans/alpha.md#step-2)"), ["plans/alpha.md"]);
        assert_eq!(links("[a](#step-2)"), Vec::<String>::new());
        assert_eq!(links("[a](plans/my%20plan.md)"), ["plans/my plan.md"]);
    }

    #[test]
    fn a_reference_link_with_its_definition_gives_its_target() {
        let text = "See [the plan][alpha].\n\n[alpha]: plans/alpha.md \"Alpha\"\n";
        assert_eq!(links(text), ["plans/alpha.md"]);
        let text = "See [the plan][alpha].\n\n[alpha]: https://example.com\n";
        assert!(links(text).is_empty());
    }

    #[test]
    fn an_absolute_url_and_a_mail_link_are_skipped() {
        let text = "[site](https://example.com/a) [other](http://example.com) [mail](mailto:a@b.c) [vault](obsidian://open?vault=v) [in](obsidian:open)";
        assert!(links(text).is_empty());
    }

    #[test]
    fn a_link_inside_a_code_block_is_skipped() {
        let text =
            "Text.\n\n```md\n[hidden](plans/hidden.md)\n```\n\n`[inline](plans/inline.md)`\n";
        assert!(links(text).is_empty(), "a code span is not a link either");
    }

    #[test]
    fn the_links_keep_their_order_and_their_repetitions() {
        assert_eq!(
            links("[a](one.md) and [b](two.md) and [c](one.md)"),
            ["one.md", "two.md", "one.md"]
        );
    }

    #[test]
    fn a_target_is_resolved_against_the_directory_of_the_file() {
        assert_eq!(
            resolve_link("tasks", "../plans/alpha.md").as_deref(),
            Some("plans/alpha.md")
        );
        assert_eq!(
            resolve_link("", "./plans/alpha.md").as_deref(),
            Some("plans/alpha.md")
        );
        assert_eq!(
            resolve_link("notes", "./sub/a.md").as_deref(),
            Some("notes/sub/a.md")
        );
        assert_eq!(
            resolve_link("", "../a.md"),
            None,
            "the path goes above the path"
        );
        assert_eq!(resolve_link("tasks", "../../a.md"), None);
        assert_eq!(resolve_link("", ""), None);
    }
}
