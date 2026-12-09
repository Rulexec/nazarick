//! The snippet of a block: the text of the block around the first match (step 9 of the
//! execution of the search).

use nazarick_text::{Analyzer, TokenKind};

use crate::types::{How, Matched};

/// The maximum number of characters of the window.
const WINDOW: usize = 400;

/// The number of characters before the first occurrence.
const BEFORE: usize = 120;

/// `true` when the character is a part of a word. The limits of the window never cut
/// between two of these characters.
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric()
}

/// An occurrence of a term in the Markdown: the positions of its first and its last
/// characters in the list of the characters of the Markdown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Occurrence {
    start: usize,
    end: usize,
}

/// The first occurrence of the words `needle` in `text`, with no difference between
/// uppercase and lowercase. With `whole_words`, the occurrence has no word character
/// before its start and after its end.
fn find_ci(text: &[char], needle: &[char], whole_words: bool) -> Option<Occurrence> {
    if needle.is_empty() || needle.len() > text.len() {
        return None;
    }
    let mut lower: Vec<char> = Vec::with_capacity(needle.len());
    for c in needle {
        lower.extend(c.to_lowercase());
    }
    let needle = lower.as_slice();
    let inside_word = |position: usize| position < text.len() && is_word_char(text[position]);
    (0..=text.len().saturating_sub(needle.len()))
        .find(|&start| {
            if whole_words && (start > 0 && is_word_char(text[start - 1])) {
                return false;
            }
            let end = start + needle.len();
            if whole_words && inside_word(end) {
                return false;
            }
            text[start..end]
                .iter()
                .zip(needle)
                .all(|(c, n)| c.to_lowercase().eq(n.to_lowercase()))
        })
        .map(|start| Occurrence {
            start,
            end: start + needle.len(),
        })
}

/// The first occurrence of `matched` in `text`. The result is `None` when the term has no
/// occurrence.
fn occurrence_of(
    analyzer: &Analyzer,
    text: &[char],
    markdown: &str,
    matched: &Matched,
) -> Option<Occurrence> {
    let characters = |value: &str| value.chars().collect::<Vec<_>>();
    match &matched.how {
        How::Typo(word) => find_ci(text, &characters(word), true),
        How::Stem => analyzer.tokens(markdown).into_iter().find_map(|token| {
            let same = token.kind == TokenKind::Word
                && analyzer.stem(&token.text) == analyzer.stem(&matched.term);
            same.then(|| Occurrence::of_bytes(text, token.start, token.end))
        }),
        How::Exact | How::Substring | How::Identifier => find_ci(
            text,
            &characters(&matched.term),
            matches!(matched.how, How::Exact),
        ),
    }
}

impl Occurrence {
    /// The occurrence of the bytes from `start` to `end` of the Markdown that has the
    /// characters `text`.
    fn of_bytes(text: &[char], start: usize, end: usize) -> Occurrence {
        let mut offset = 0;
        let mut first = 0;
        let mut last = text.len();
        for (position, c) in text.iter().enumerate() {
            if offset < start {
                first = position + 1;
            }
            offset += c.len_utf8();
            if offset >= end {
                last = position + 1;
                break;
            }
        }
        Occurrence {
            start: first,
            end: last,
        }
    }
}

/// Moves the start of the window to the start of a word when it is inside a word.
fn start_of_word(text: &[char], start: usize, end: usize) -> usize {
    let mut start = start;
    if start > 0 && is_word_char(text[start - 1]) && start < end && is_word_char(text[start]) {
        while start < end && is_word_char(text[start]) {
            start += 1;
        }
    }
    start
}

/// Moves the end of the window out of a word: to the next space or line break when the
/// window stays in the maximum length, else to the end of the previous word.
fn end_of_word(text: &[char], start: usize, end: usize) -> usize {
    let mut end = end;
    if end < text.len() && is_word_char(text[end - 1]) && is_word_char(text[end]) {
        let mut next = end;
        while next < text.len() && is_word_char(text[next]) {
            next += 1;
        }
        if next - start <= WINDOW {
            end = next;
        } else {
            while end > start && is_word_char(text[end - 1]) {
                end -= 1;
            }
        }
    }
    end
}

/// Makes the snippet of a block. The result is the text and `true` when the text was cut.
/// The window starts `BEFORE` characters before the first occurrence of the matched terms
/// and has `WINDOW` characters at the most. Each occurrence in the window has `==` before
/// and `==` after.
pub fn make_snippet(analyzer: &Analyzer, markdown: &str, matched: &[Matched]) -> (String, bool) {
    let text: Vec<char> = markdown.chars().collect();
    let mut occurrences: Vec<Occurrence> = matched
        .iter()
        .filter_map(|matched| occurrence_of(analyzer, &text, markdown, matched))
        .collect();
    occurrences.sort_by_key(|occurrence| (occurrence.start, occurrence.end));

    let (start, end, truncated) = if text.len() <= WINDOW {
        (0, text.len(), false)
    } else {
        match occurrences.first() {
            None => (0, WINDOW, true),
            Some(first) => {
                let start = first.start.saturating_sub(BEFORE);
                (start, (start + WINDOW).min(text.len()), true)
            }
        }
    };
    let start = start_of_word(&text, start, end);
    let end = end_of_word(&text, start, end);

    let mut snippet = String::new();
    let mut cursor = start;
    for occurrence in &occurrences {
        if occurrence.start < cursor || occurrence.end > end {
            continue;
        }
        snippet.extend(&text[cursor..occurrence.start]);
        snippet.push_str("==");
        snippet.extend(&text[occurrence.start..occurrence.end]);
        snippet.push_str("==");
        cursor = occurrence.end;
    }
    snippet.extend(&text[cursor..end]);
    (snippet, truncated)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matched(term: &str, how: How) -> Matched {
        Matched {
            term: term.to_string(),
            how,
        }
    }

    fn without_marks(snippet: &str) -> String {
        snippet.replace("==", "")
    }

    /// `true` when `snippet` is a continuous part of `text` that does not start inside a
    /// word: its first character is not a word character, or the character before it in
    /// `text` is not one.
    fn on_word_boundary(text: &str, snippet: &str) -> bool {
        let Some(index) = text.find(snippet) else {
            return false;
        };
        let inside = snippet.chars().next().is_some_and(is_word_char)
            && index > 0
            && text[..index].chars().next_back().is_some_and(is_word_char);
        !inside
    }

    #[test]
    fn a_short_block_gives_its_full_text() {
        let markdown = "Open the Logscanner here.";
        let (snippet, truncated) = make_snippet(
            &Analyzer::new(),
            markdown,
            &[matched("logscanner", How::Exact)],
        );
        assert_eq!(snippet, "Open the ==Logscanner== here.");
        assert!(!truncated);
    }

    #[test]
    fn a_long_block_is_cut_to_400_characters() {
        let words = "lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod ";
        let mut markdown = String::new();
        while markdown.chars().count() < 900 {
            markdown.push_str(words);
        }
        let (snippet, truncated) =
            make_snippet(&Analyzer::new(), &markdown, &[matched("amet", How::Exact)]);
        assert!(truncated);
        assert!(without_marks(&snippet).chars().count() <= WINDOW);
        assert!(snippet.contains("==amet=="));
    }

    #[test]
    fn the_window_starts_120_characters_before_the_match() {
        let markdown = format!("{} the target {} end", "ab ".repeat(80), "cd ".repeat(200));
        let (snippet, truncated) = make_snippet(
            &Analyzer::new(),
            &markdown,
            &[matched("target", How::Exact)],
        );
        assert!(truncated);
        let before = snippet.split("==").next().unwrap();
        // The start of the window moves to the start of a word: at most 120 characters and
        // one word before the occurrence.
        assert!(before.chars().count() <= BEFORE);
        assert!(before.chars().count() >= BEFORE - 3);
        assert!(snippet.contains(" the ==target== "));
    }

    #[test]
    fn the_start_of_the_window_is_between_two_words() {
        let markdown = format!(
            "{} the target {}",
            "abcdefgh ".repeat(60),
            "cd ef ".repeat(100)
        );
        let (snippet, truncated) = make_snippet(
            &Analyzer::new(),
            &markdown,
            &[matched("target", How::Exact)],
        );
        assert!(truncated);
        // The window starts at a word start (`ab` of `abcdefgh`), 123 characters before
        // the occurrence. It ends between two words, at 400 characters at the most.
        assert!(snippet.starts_with(" abcdefgh abcdefgh "), "{snippet:?}");
        assert!(snippet.contains(" the ==target== cd"), "{snippet:?}");
        let length = without_marks(&snippet).chars().count();
        assert!(length <= WINDOW, "{length}");
        assert!(length >= WINDOW - 12, "{length}");
        assert!(on_word_boundary(&markdown, &without_marks(&snippet)));
    }

    #[test]
    fn a_stem_match_marks_a_word_with_the_same_stem() {
        let markdown = "The logscanners are here.";
        let (snippet, truncated) = make_snippet(
            &Analyzer::new(),
            markdown,
            &[matched("logscanner", How::Stem)],
        );
        assert_eq!(snippet, "The ==logscanners== are here.");
        assert!(!truncated);
    }

    #[test]
    fn a_typo_match_marks_the_word_of_the_vocabulary() {
        let markdown = "Open the Logscanner here.";
        let (snippet, _) = make_snippet(
            &Analyzer::new(),
            markdown,
            &[matched("logscanr", How::Typo("logscanner".to_string()))],
        );
        assert_eq!(snippet, "Open the ==Logscanner== here.");
    }

    #[test]
    fn a_phrase_marks_the_sequence() {
        let markdown = "See the load step of the graph.";
        let (snippet, truncated) = make_snippet(
            &Analyzer::new(),
            markdown,
            &[matched("load step", How::Exact)],
        );
        assert_eq!(snippet, "See the ==load step== of the graph.");
        assert!(!truncated);
    }

    #[test]
    fn a_substring_marks_the_part_of_the_word() {
        let markdown = "See the Logscanner here.";
        let (snippet, _) = make_snippet(
            &Analyzer::new(),
            markdown,
            &[matched("logsc", How::Substring)],
        );
        assert_eq!(snippet, "See the ==Logsc==anner here.");
    }

    #[test]
    fn the_earliest_occurrence_is_the_center_of_the_window() {
        let markdown = format!("first {} second {}", "ab ".repeat(300), "cd ".repeat(100));
        let matched_terms = [matched("second", How::Exact), matched("first", How::Exact)];
        let (snippet, truncated) = make_snippet(&Analyzer::new(), &markdown, &matched_terms);
        assert!(truncated);
        assert!(snippet.contains("==first=="));
        assert!(!snippet.contains("second"));
    }

    #[test]
    fn a_block_with_no_occurrence_gives_its_start() {
        let short = "A short block.";
        let (snippet, truncated) =
            make_snippet(&Analyzer::new(), short, &[matched("target", How::Exact)]);
        assert_eq!(snippet, short);
        assert!(!truncated);

        let long = "word ".repeat(200);
        let (snippet, truncated) =
            make_snippet(&Analyzer::new(), &long, &[matched("target", How::Exact)]);
        assert!(truncated);
        assert!(on_word_boundary(&long, &snippet));
        assert!(snippet.chars().count() <= WINDOW);
        assert!(!snippet.contains("=="));
        let last = snippet.chars().next_back().unwrap();
        assert!(!is_word_char(last), "the cut is between two words");
    }

    #[test]
    fn the_snippet_keeps_the_line_breaks() {
        let markdown = "First line.\nSecond line with target.\nThird line.";
        let (snippet, _) =
            make_snippet(&Analyzer::new(), markdown, &[matched("target", How::Exact)]);
        assert_eq!(
            snippet,
            "First line.\nSecond line with ==target==.\nThird line."
        );
    }

    #[test]
    fn a_cyrillic_text_is_not_cut_inside_a_character() {
        let word = "привет";
        let mut markdown = String::new();
        while markdown.chars().count() < 300 {
            markdown.push_str(word);
            markdown.push(' ');
        }
        markdown.push_str("здесь цель ");
        while markdown.chars().count() < 900 {
            markdown.push_str(word);
            markdown.push(' ');
        }
        let (snippet, truncated) =
            make_snippet(&Analyzer::new(), &markdown, &[matched("цель", How::Exact)]);
        assert!(truncated);
        assert!(snippet.contains("==цель=="));
        let plain = without_marks(&snippet);
        assert!(plain.chars().count() <= WINDOW);
        // Each character of the snippet is a character of the source.
        assert!(markdown.contains(&plain));
        assert!(on_word_boundary(&markdown, &plain));
    }
}
