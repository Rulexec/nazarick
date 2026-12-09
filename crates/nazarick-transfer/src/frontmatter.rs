//! An ordered map for the frontmatter of a Markdown file.
//!
//! The keys are in the order of their insertion, and [`Frontmatter::to_yaml`] writes them in
//! that order. A value is a JSON value, thus the map keeps the difference between a string,
//! a number, `null`, a list and a map.

use serde_json::{Map, Number, Value};

/// An ordered map of the keys of a frontmatter: the keys are in the order of their insertion.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Frontmatter(Vec<(String, Value)>);

impl Frontmatter {
    /// An empty frontmatter.
    pub fn new() -> Frontmatter {
        Frontmatter::default()
    }

    /// Sets `key` to `value`. A key that exists keeps its position.
    pub fn insert(&mut self, key: &str, value: Value) {
        match self.0.iter_mut().find(|(name, _)| name == key) {
            Some((_, old)) => *old = value,
            None => self.0.push((key.to_string(), value)),
        }
    }

    /// The value of `key`.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }

    /// The keys with their values, in the order of the map.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.0.iter().map(|(key, value)| (key.as_str(), value))
    }

    /// The number of keys.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// `true` when the map has no key.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The YAML text of the frontmatter, with the `---` lines.
    ///
    /// A string is plain, or in double quotes when YAML would read it as another type. A
    /// number stays a number. A list of scalars is in the flow form `[a, b]`. Each other list
    /// is a block list, and a map is a block map, with 2 spaces of indentation by level.
    pub fn to_yaml(&self) -> String {
        let mut text = String::from("---\n");
        for (key, value) in &self.0 {
            write_entry(&mut text, &scalar(&Value::String(key.clone())), value, 0);
        }
        text.push_str("---\n");
        text
    }

    /// Makes the frontmatter of the YAML text `text`, without the `---` lines. An error gives
    /// the message of the parser.
    ///
    /// The text must be a map. A tagged value keeps only its value. A key that is not a string
    /// becomes the text of the key.
    pub fn parse_yaml(text: &str) -> std::result::Result<Frontmatter, String> {
        let yaml: serde_yaml_ng::Value =
            serde_yaml_ng::from_str(text).map_err(|error| error.to_string())?;
        match yaml {
            serde_yaml_ng::Value::Mapping(mapping) => {
                let mut frontmatter = Frontmatter::new();
                for (key, value) in mapping {
                    let key = match to_json(key)? {
                        Value::String(key) => key,
                        other => other.to_string(),
                    };
                    // A key that appears twice keeps its last value.
                    frontmatter.insert(&key, to_json(value)?);
                }
                Ok(frontmatter)
            }
            serde_yaml_ng::Value::Null => Err("the frontmatter is empty".to_string()),
            _ => Err("the frontmatter is not a map".to_string()),
        }
    }
}

/// The YAML of one key of a block map. A value in the block form goes to the next line.
fn write_entry(text: &mut String, key: &str, value: &Value, indent: usize) {
    if is_flow(value) {
        push_indent(text, indent);
        text.push_str(key);
        text.push_str(": ");
        text.push_str(&scalar(value));
        text.push('\n');
    } else {
        push_indent(text, indent);
        text.push_str(key);
        text.push_str(":\n");
        write_block(text, value, indent + 2);
    }
}

/// The YAML of a value in the block form at `indent` spaces.
fn write_block(text: &mut String, value: &Value, indent: usize) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                write_entry(text, &scalar(&Value::String(key.clone())), value, indent);
            }
        }
        Value::Array(elements) => {
            for element in elements {
                if is_flow(element) {
                    push_indent(text, indent);
                    text.push_str("- ");
                    text.push_str(&scalar(element));
                    text.push('\n');
                } else if let Value::Object(map) = element {
                    // The first key of the map stands on the line of the item.
                    let mut entries = map.iter();
                    if let Some((key, first)) = entries.next() {
                        let key = scalar(&Value::String(key.clone()));
                        if is_flow(first) {
                            push_indent(text, indent);
                            text.push_str("- ");
                            text.push_str(&key);
                            text.push_str(": ");
                            text.push_str(&scalar(first));
                            text.push('\n');
                        } else {
                            push_indent(text, indent);
                            text.push_str("- ");
                            text.push_str(&key);
                            text.push_str(":\n");
                            write_block(text, first, indent + 4);
                        }
                        for (key, value) in entries {
                            write_entry(
                                text,
                                &scalar(&Value::String(key.clone())),
                                value,
                                indent + 2,
                            );
                        }
                    } else {
                        push_indent(text, indent);
                        text.push_str("- {}\n");
                    }
                } else {
                    push_indent(text, indent);
                    text.push_str("-\n");
                    write_block(text, element, indent + 2);
                }
            }
        }
        _ => {
            push_indent(text, indent);
            text.push_str(&scalar(value));
            text.push('\n');
        }
    }
}

fn push_indent(text: &mut String, indent: usize) {
    text.extend(std::iter::repeat_n(' ', indent));
}

/// `true` when the value stands on one line: a scalar, an empty list, a list of scalars, or
/// an empty map.
fn is_flow(value: &Value) -> bool {
    match value {
        Value::Array(elements) => elements
            .iter()
            .all(|element| !matches!(element, Value::Array(_) | Value::Object(_))),
        Value::Object(map) => map.is_empty(),
        _ => true,
    }
}

/// The YAML of a scalar or of a value in the flow form, on one line.
fn scalar(value: &Value) -> String {
    match value {
        Value::Null => "null".to_string(),
        Value::Bool(value) => value.to_string(),
        Value::Number(value) => number(value),
        Value::String(value) => yaml_string(value),
        Value::Array(elements) => {
            let elements: Vec<String> = elements.iter().map(scalar).collect();
            format!("[{}]", elements.join(", "))
        }
        Value::Object(_) => "{}".to_string(),
    }
}

fn number(value: &Number) -> String {
    if let Some(value) = value.as_i64() {
        value.to_string()
    } else if let Some(value) = value.as_u64() {
        value.to_string()
    } else if let Some(value) = value.as_f64() {
        let text = value.to_string();
        // The number stays a number when it has no decimal part in the text.
        if text.contains(['.', 'e', 'E']) {
            text
        } else {
            format!("{text}.0")
        }
    } else {
        value.to_string()
    }
}

/// The YAML of a string: plain, or in double quotes.
fn yaml_string(value: &str) -> String {
    if is_plain(value) {
        value.to_string()
    } else {
        let mut text = String::from("\"");
        for character in value.chars() {
            match character {
                '"' => text.push_str("\\\""),
                '\\' => text.push_str("\\\\"),
                '\n' => text.push_str("\\n"),
                '\r' => text.push_str("\\r"),
                '\t' => text.push_str("\\t"),
                character if character.is_control() => {
                    text.push_str(&format!("\\u{:04x}", u32::from(character)));
                }
                character => text.push(character),
            }
        }
        text.push('"');
        text
    }
}

/// The characters that end a plain scalar in YAML, or that start a comment: `: `, ` #`.
fn ends_plain(value: &str) -> bool {
    value.contains(": ") || value.contains(" #") || value.ends_with(':')
}

/// `true` when YAML reads the string as this string, with no quotes.
fn is_plain(value: &str) -> bool {
    if value.is_empty() || value.trim() != value {
        return false;
    }
    if value.starts_with(['-', '?', ' ', '\t']) {
        return false;
    }
    let forbidden = [
        '"', '\'', '[', ']', '{', '}', '&', '*', '!', '|', '>', '%', '@', '`', ',', '#', '\t',
    ];
    if value.contains(forbidden) || ends_plain(value) || value.chars().any(char::is_control) {
        return false;
    }
    !reads_as_another_type(value)
}

/// `true` when YAML reads the plain string as `null`, a boolean or a number. The test is
/// large: a word of digits with the letters and marks of a number (`0x`, `1e5`, `1:2:3` for
/// example), a date for example, is in the set.
fn reads_as_another_type(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "null"
            | "~"
            | "true"
            | "false"
            | "yes"
            | "no"
            | "on"
            | "off"
            | ".inf"
            | "-.inf"
            | "+.inf"
            | ".nan"
            | "-.nan"
            | "+.nan"
    ) {
        return true;
    }
    value.contains(|character: char| character.is_ascii_digit())
        && value
            .chars()
            // The marks of a number in YAML 1.1: the digits of base 16 and base 8, the
            // exponent and the signs.
            .all(|character| character.is_ascii_alphanumeric() || "+-_.'".contains(character))
}

/// Makes the JSON value of a YAML value.
fn to_json(yaml: serde_yaml_ng::Value) -> std::result::Result<Value, String> {
    use serde_yaml_ng::Value as Yaml;
    Ok(match yaml {
        Yaml::Null => Value::Null,
        Yaml::Bool(value) => Value::Bool(value),
        Yaml::Number(value) => {
            if let Some(value) = value.as_i64() {
                Value::Number(Number::from(value))
            } else if let Some(value) = value.as_u64() {
                Value::Number(Number::from(value))
            } else if let Some(value) = value.as_f64() {
                Number::from_f64(value).map_or(Value::Null, Value::Number)
            } else {
                return Err(format!("the number {value} is not a JSON number"));
            }
        }
        Yaml::String(value) => Value::String(value),
        Yaml::Sequence(elements) => {
            let mut list = Vec::with_capacity(elements.len());
            for element in elements {
                list.push(to_json(element)?);
            }
            Value::Array(list)
        }
        Yaml::Mapping(mapping) => {
            let mut map = Map::new();
            for (key, value) in mapping {
                let key = match to_json(key)? {
                    Value::String(key) => key,
                    other => other.to_string(),
                };
                map.insert(key, to_json(value)?);
            }
            Value::Object(map)
        }
        Yaml::Tagged(tagged) => to_json(tagged.value)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn round_trip(frontmatter: &Frontmatter) -> Frontmatter {
        let yaml = frontmatter.to_yaml();
        let text = yaml
            .strip_prefix("---\n")
            .unwrap()
            .strip_suffix("---\n")
            .unwrap();
        Frontmatter::parse_yaml(text).unwrap()
    }

    #[test]
    fn the_keys_keep_their_order() {
        let mut frontmatter = Frontmatter::new();
        frontmatter.insert("format", json!("nazarick-full"));
        frontmatter.insert("title", json!("Title"));
        frontmatter.insert("id", json!(42));
        frontmatter.insert("title", json!("Other"));
        assert_eq!(frontmatter.get("id"), Some(&json!(42)));
        assert_eq!(frontmatter.get("no"), None);
        assert_eq!(frontmatter.len(), 3);
        assert!(!frontmatter.is_empty());
        assert_eq!(
            frontmatter.iter().map(|(key, _)| key).collect::<Vec<_>>(),
            ["format", "title", "id"],
            "a key that exists keeps its position"
        );
        let back = round_trip(&frontmatter);
        assert_eq!(
            back.iter().map(|(key, _)| key).collect::<Vec<_>>(),
            ["format", "title", "id"]
        );
        assert_eq!(back, frontmatter);
    }

    #[test]
    fn a_title_with_marks_comes_back_equal() {
        for title in [
            "A: title",
            "It's \"quoted\"",
            "Line one\nline two",
            "# not a heading",
            "[not a list]",
            "- not a list",
            "",
            " leading and trailing ",
            "2026-11-26",
            "true",
            "NULL",
            "~",
            "1.5",
            "1e5",
            "0x10",
            "yes",
        ] {
            let mut frontmatter = Frontmatter::new();
            frontmatter.insert("title", json!(title));
            let yaml = frontmatter.to_yaml();
            assert_eq!(
                round_trip(&frontmatter).get("title"),
                Some(&json!(title)),
                "{title:?} in {yaml}"
            );
        }
    }

    #[test]
    fn a_number_stays_a_number_and_a_boolean_stays_a_boolean() {
        let mut frontmatter = Frontmatter::new();
        frontmatter.insert("id", json!(42));
        frontmatter.insert("ratio", json!(1.5));
        frontmatter.insert("whole", json!(3.0));
        frontmatter.insert("flag", json!(true));
        frontmatter.insert("negative", json!(-7));
        assert!(frontmatter.to_yaml().contains("\nid: 42\n"));
        assert_eq!(round_trip(&frontmatter), frontmatter);
    }

    #[test]
    fn a_time_and_a_word_with_a_colon_stay_strings() {
        for value in ["2026-11-26T10:00:00Z", "a:b", "0x10", "0o17", "1:30"] {
            let mut frontmatter = Frontmatter::new();
            frontmatter.insert("key", json!(value));
            let yaml = frontmatter.to_yaml();
            assert_eq!(
                round_trip(&frontmatter).get("key"),
                Some(&json!(value)),
                "{value:?} in {yaml}"
            );
        }
        let mut frontmatter = Frontmatter::new();
        frontmatter.insert("key", json!("2026-11-26T10:00:00Z"));
        assert!(
            frontmatter
                .to_yaml()
                .contains("\nkey: 2026-11-26T10:00:00Z\n"),
            "a time is plain, as in the plan"
        );
    }

    #[test]
    fn a_list_and_a_map_come_back_equal() {
        let mut frontmatter = Frontmatter::new();
        frontmatter.insert("tags", json!(["infra", "search"]));
        frontmatter.insert("empty", json!([]));
        frontmatter.insert(
            "fields",
            json!({"priority": "High", "estimate": 3, "nested": {"a": [1, "two"]}}),
        );
        frontmatter.insert(
            "relations",
            json!([{ "to": 43, "type": "has-plan" }, { "to": 41, "type": "blocks" }]),
        );
        let yaml = frontmatter.to_yaml();
        // A map is a JSON map: its keys are in the alphabetical order. The order of a list
        // stays.
        assert!(
            yaml.contains("  estimate: 3\n  nested:\n    a: [1, two]\n  priority: High\n"),
            "{yaml}"
        );
        assert!(
            yaml.contains(
                "relations:\n  - to: 43\n    type: has-plan\n  - to: 41\n    type: blocks\n"
            ),
            "{yaml}"
        );
        assert_eq!(round_trip(&frontmatter), frontmatter, "{yaml}");
        assert_eq!(
            round_trip(&frontmatter).get("relations"),
            Some(&json!([{ "to": 43, "type": "has-plan" }, { "to": 41, "type": "blocks" }]))
        );
    }

    #[test]
    fn an_empty_project_is_null() {
        let mut frontmatter = Frontmatter::new();
        frontmatter.insert("project", Value::Null);
        assert!(frontmatter.to_yaml().contains("\nproject: null\n"));
        assert_eq!(round_trip(&frontmatter), frontmatter);
    }

    #[test]
    fn an_error_gives_the_message_of_the_parser() {
        assert!(Frontmatter::parse_yaml("title: [a, b").is_err());
        assert!(Frontmatter::parse_yaml("").is_err());
        assert!(Frontmatter::parse_yaml("- a").is_err());
        assert!(Frontmatter::parse_yaml("title: a\n---\ntitle: b").is_err());
        assert!(Frontmatter::new().is_empty());
    }
}
