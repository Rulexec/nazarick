//! The slug of a text.

/// The slug of a text that has no letter and no digit.
pub const FALLBACK_SLUG: &str = "item";

/// Makes the slug of the text `text`: the lowercase words with one `-` between the words.
/// A word is a maximal run of letters and digits, in any script. When the text has no word,
/// the slug is [`FALLBACK_SLUG`].
pub fn slugify(text: &str) -> String {
    let mut slug = String::with_capacity(text.len());
    let mut in_word = false;
    for ch in text.chars() {
        if !ch.is_alphanumeric() {
            in_word = false;
            continue;
        }
        if !in_word && !slug.is_empty() {
            slug.push('-');
        }
        in_word = true;
        slug.extend(ch.to_lowercase());
    }
    if slug.is_empty() {
        FALLBACK_SLUG.to_string()
    } else {
        slug
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slug_has_lowercase_words_with_one_dash_between_the_words() {
        for (text, slug) in [
            ("Hello, World!", "hello-world"),
            ("  École  Été  ", "école-été"),
            ("Task_42: done?", "task-42-done"),
            ("Задача 1", "задача-1"),
            ("ΔΟΚΙΜΗ", "δοκιμη"),
            ("a--b__c   d", "a-b-c-d"),
            ("nazarick-v1", "nazarick-v1"),
        ] {
            assert_eq!(slugify(text), slug, "{text}");
        }
    }

    #[test]
    fn a_letter_of_any_script_stays_and_an_uppercase_letter_becomes_lowercase() {
        assert_eq!(slugify("日本語 タスク"), "日本語-タスク");
        assert_eq!(slugify("Ça et là"), "ça-et-là");
    }

    #[test]
    fn a_text_without_a_letter_or_a_digit_gives_item() {
        for text in ["", "   ", "!!!", "---", "。。。"] {
            assert_eq!(slugify(text), FALLBACK_SLUG, "{text:?}");
            assert_eq!(slugify(text), "item");
        }
    }
}
