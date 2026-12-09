//! The count of the tokens of a page.
//!
//! [`token_count`] gives the number of the tokens of a text with the tokenizer `o200k_base`
//! of GPT, in the crate `tiktoken-rs`. Nazarick has no model of its own: the count is an
//! approximation of what a large language model reads.
//!
//! Three rules hold:
//!
//! - The count is for the page of an item in the format `markdown` of `get_item`: each
//!   block, and the marker lines with the ids of the blocks.
//! - The count is stable: the same text gives the same count on each machine.
//! - The function reads no file and no network: the data of the tokenizer is in the binary.
//! - The count includes the marker lines with the ids of the blocks, and the ids are random.
//!   Thus two pages with the same text can have counts that differ by a token or two. A test
//!   must not suppose that two pages have the same count. Only two items with no page (count
//!   0) have a tie that is certain.

use std::sync::OnceLock;

use tiktoken_rs::CoreBPE;

/// The tokenizer, made one time at the first call.
static TOKENIZER: OnceLock<CoreBPE> = OnceLock::new();

/// The tokenizer `o200k_base`. Its data is a constant of the crate `tiktoken-rs`, thus its
/// construction cannot fail.
fn tokenizer() -> &'static CoreBPE {
    TOKENIZER.get_or_init(|| {
        tiktoken_rs::o200k_base().expect("the data of `o200k_base` is in the crate")
    })
}

/// The number of the tokens of `text` with the tokenizer `o200k_base` of GPT.
///
/// The text is read as ordinary text: no special token of the tokenizer is recognized. The
/// empty text has no token.
pub fn token_count(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    tokenizer().encode_ordinary(text).len()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page with a code block, in the format `markdown` of `get_item`.
    const CODE: &str = "# Title\n<!-- nz:abcd1234 -->\n\nThe function returns the count.\n\
         <!-- nz:wxyz5678 -->\n\n```rust\npub fn token_count(text: &str) -> usize {\n    \
         text.split_whitespace().count()\n}\n```\n<!-- nz:klmn9012 -->\n";

    /// A page with Cyrillic letters, in the format `markdown` of `get_item`.
    const CYRILLIC: &str = "# Заголовок\n<!-- nz:abcd1234 -->\n\nКаждая страница базы \
         состоит из блоков. Блок — это наименьшая единица содержимого страницы.\n\
         <!-- nz:wxyz5678 -->\n";

    /// A page with a table, in the format `markdown` of `get_item`.
    const TABLE: &str = "# Title\n<!-- nz:abcd1234 -->\n\n| Group | Commands |\n|---|---|\n\
         | Read | `search`, `ask` |\n| Write | `new`, `edit` |\n\
         <!-- nz-rows: [\"wxyz5678\", \"klmn9012\", \"qrst3456\"] -->\n";

    #[test]
    fn an_empty_text_has_no_token() {
        assert_eq!(token_count(""), 0);
    }

    #[test]
    fn the_same_text_gives_the_same_count() {
        assert_eq!(token_count(CODE), token_count(CODE));
        assert_eq!(token_count(CYRILLIC), token_count(CYRILLIC));
        assert_eq!(token_count(TABLE), token_count(TABLE));
    }

    #[test]
    fn a_longer_page_has_more_tokens() {
        let page = "One paragraph of English text.\n<!-- nz:abcd1234 -->\n";
        let longer =
            format!("{page}\nA second paragraph, with more words in it.\n<!-- nz:wxyz5678 -->\n");
        assert!(token_count(&longer) > token_count(page));
    }

    #[test]
    fn three_pages_have_fixed_counts() {
        // The numbers come from the tokenizer `o200k_base`: a change of the tokenizer or of
        // its data changes them.
        assert_eq!(token_count(CODE), 57);
        assert_eq!(token_count(CYRILLIC), 43);
        assert_eq!(token_count(TABLE), 63);
    }
}
