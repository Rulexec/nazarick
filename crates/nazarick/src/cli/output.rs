//! The answer of a tool on the standard output. The help is the help of clap (see
//! [`super::tools`]): this module prints no text of its own.

use serde_json::Value;

/// The answer of a tool as JSON: with indentation, or on one line with `compact`.
pub(crate) fn answer(value: &Value, compact: bool) -> String {
    if compact {
        format!("{}\n", serde_json::to_string(value).unwrap_or_default())
    } else {
        format!(
            "{}\n",
            serde_json::to_string_pretty(value).unwrap_or_default()
        )
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_answer_is_json() {
        let value = json!({ "id": 1, "title": "A \"title\"" });
        assert_eq!(
            answer(&value, false),
            "{\n  \"id\": 1,\n  \"title\": \"A \\\"title\\\"\"\n}\n"
        );
        assert_eq!(
            answer(&value, true),
            "{\"id\":1,\"title\":\"A \\\"title\\\"\"}\n"
        );
    }
}
