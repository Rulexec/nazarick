//! The values of the arguments of a tool. clap reads the command line (see [`super::tools`]),
//! then [`from_matches`] changes each value of the terminal into the value of the tool, from
//! the type of its property in the schema.

use std::io::Read;

use clap::ArgMatches;
use serde_json::{Map, Value};

use super::tools::properties;

/// The arguments of the call: each argument that clap found, with its value changed from the
/// type of its property. The token is not here: it comes from `--token` or from the file of
/// `--token-file`.
pub(crate) fn from_matches(
    matches: &ArgMatches,
    tool: &Value,
) -> Result<Map<String, Value>, String> {
    let name = tool["name"].as_str().unwrap_or_default();
    let mut arguments = Map::new();
    for (key, property) in properties(tool) {
        if key == "token" {
            continue;
        }
        let json = format!("{key}-json");
        if let Some(value) = matches.get_one::<String>(&json) {
            let value = convert(value, property, true)
                .map_err(|error| format!("the argument `--{json}` of `{name}`: {error}"))?;
            arguments.insert(key.clone(), value);
        } else if let Some(value) = subject_or_option(matches, key) {
            // A value of `markdown` that starts with `@` is a file, or the standard input.
            let value = if key == "markdown" {
                file_or_text(value).map_err(|error| file_error(key, name, error))?
            } else {
                value.clone()
            };
            let value = convert(&value, property, false)
                .map_err(|error| format!("the argument `--{}` of `{name}`: {error}", dash(key)))?;
            arguments.insert(key.clone(), value);
        }
    }
    Ok(arguments)
}

/// The value of a property on the command line: the value of its option, or the value
/// without an option when the property is the subject of the tool (`get_item 7`).
fn subject_or_option<'a>(matches: &'a ArgMatches, key: &str) -> Option<&'a String> {
    matches.get_one::<String>(key).or_else(|| {
        matches
            .try_get_one::<String>(&super::tools::subject_id(key))
            .ok()
            .flatten()
    })
}

/// The text of a value of the property `markdown`: the value, or the content of the file
/// that `@<path>` names. `@-` is the standard input, to its end.
fn file_or_text(value: &str) -> Result<String, String> {
    let Some(path) = value.strip_prefix('@') else {
        return Ok(value.to_string());
    };
    if path == "-" {
        let mut text = String::new();
        std::io::stdin()
            .read_to_string(&mut text)
            .map_err(|error| format!("cannot read the standard input: {error}"))?;
        return Ok(text);
    }
    std::fs::read_to_string(path).map_err(|error| format!("cannot read `{path}`: {error}"))
}

/// The error of a file of the property `markdown` that the command cannot read.
fn file_error(key: &str, tool: &str, error: String) -> String {
    format!("the argument `--{}` of `{tool}`: {error}", dash(key))
}

/// The name of a property with hyphens, for the messages.
fn dash(key: &str) -> String {
    key.replace('_', "-")
}

/// The types that a schema accepts, without `null`. The list is empty when the schema names
/// no type.
pub(crate) fn types_of(schema: &Value) -> Vec<String> {
    let mut found = Vec::new();
    collect_types(schema, &mut found);
    let mut unique = Vec::new();
    for item in found {
        if !unique.contains(&item) {
            unique.push(item);
        }
    }
    unique
}

fn collect_types(schema: &Value, found: &mut Vec<String>) {
    let Some(object) = schema.as_object() else {
        return;
    };
    match object.get("type") {
        Some(Value::String(declared)) if declared != "null" => found.push(declared.clone()),
        Some(Value::Array(items)) => found.extend(
            items
                .iter()
                .filter_map(Value::as_str)
                .filter(|item| *item != "null")
                .map(str::to_string),
        ),
        _ => {}
    }
    for key in ["anyOf", "oneOf"] {
        if let Some(branches) = object.get(key).and_then(Value::as_array) {
            for branch in branches {
                collect_types(branch, found);
            }
        }
    }
}

/// Changes the text of one argument into its value, from the type of its schema. With
/// `as_json`, the value is JSON.
fn convert(value: &str, schema: &Value, as_json: bool) -> Result<Value, String> {
    if as_json {
        return parse_json(value, "JSON");
    }
    let types = types_of(schema);
    let items_are_objects = schema.get("items").is_some_and(|items| {
        let types = types_of(items);
        types.is_empty() || types.iter().any(|kind| kind == "object")
    });
    let first = value.trim_start().chars().next();

    // An object, or a list of objects: the value is JSON.
    if types.iter().any(|kind| kind == "object") || items_are_objects {
        return parse_json(value, "JSON");
    }
    if types.is_empty() && first == Some('{') {
        return parse_json(value, "JSON");
    }

    let is_list =
        types.iter().any(|kind| kind == "array") || (types.is_empty() && first == Some('['));
    if is_list {
        if first == Some('[') {
            return parse_json(value, "JSON");
        }
        // A schema that accepts one text or a list: a comma makes the difference.
        if types.iter().any(|kind| kind == "string") && !value.contains(',') {
            return Ok(Value::String(value.to_string()));
        }
        return Ok(Value::Array(
            value
                .split(',')
                .filter(|item| !item.is_empty())
                .map(|item| Value::String(item.to_string()))
                .collect(),
        ));
    }

    for kind in ["integer", "number", "boolean"] {
        if types.iter().any(|item| item == kind) {
            return parse_json(value, &article(kind));
        }
    }
    Ok(Value::String(value.to_string()))
}

/// The name of a type for an error: `an integer`, `a boolean`.
fn article(kind: &str) -> String {
    if kind.starts_with(['a', 'e', 'i', 'o', 'u']) {
        format!("an {kind}")
    } else {
        format!("a {kind}")
    }
}

fn parse_json(text: &str, expected: &str) -> Result<Value, String> {
    serde_json::from_str(text).map_err(|error| format!("`{text}` is not {expected}: {error}"))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The tool `search` of the fake daemon, with each form of a property.
    fn tool() -> Value {
        json!({
            "name": "search",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "token": { "type": "string" },
                    "query": { "type": "string" },
                    "kinds": { "type": "array", "items": { "type": "string" } },
                    "ops": { "type": "array", "items": { "oneOf": [
                        { "type": "object", "properties": { "op": { "const": "a" } } },
                        { "type": "object", "properties": { "op": { "const": "b" } } }
                    ] } },
                    "related_to": { "type": ["object", "null"], "properties": { "id": { "type": "integer" } } },
                    "limit": { "type": ["integer", "null"] },
                    "history": { "type": ["boolean", "null"] },
                    "status": { "anyOf": [
                        { "anyOf": [ { "type": "string" }, { "type": "array", "items": { "type": "string" } } ] },
                        { "type": "null" }
                    ] },
                    "gate": { "type": ["string", "null"] },
                    "note": { "description": "A property with no type." }
                },
                "required": ["token", "query", "kinds"]
            }
        })
    }

    /// The arguments of the command line `words` after the name of the tool, as the call
    /// sends them. The command of clap is the one of the tool.
    fn run(words: &[&str]) -> Result<Map<String, Value>, String> {
        let command = super::super::tools::tool_command(&tool());
        let matches = command
            .try_get_matches_from(words)
            .map_err(|error| error.to_string())?;
        from_matches(&matches, &tool())
    }

    #[test]
    fn types_of_removes_null_and_reads_any_of() {
        assert_eq!(
            types_of(&json!({ "type": ["integer", "null"] })),
            ["integer"]
        );
        assert_eq!(types_of(&json!({ "type": "null" })), Vec::<String>::new());
        assert_eq!(types_of(&json!({ "type": "string" })), ["string"]);
        let status = tool()["inputSchema"]["properties"]["status"].clone();
        assert_eq!(types_of(&status), ["string", "array"]);
        assert_eq!(
            types_of(&json!({ "description": "no type" })),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_list_of_texts_is_separated_by_commas() {
        let arguments = run(&["search", "--query", "x", "--kinds", "task,plan"]).unwrap();
        assert_eq!(arguments["kinds"], json!(["task", "plan"]));
        let arguments = run(&["search", "--query", "x", "--kinds", "task"]).unwrap();
        assert_eq!(arguments["kinds"], json!(["task"]));
        let arguments = run(&["search", "--query", "x", "--kinds", "[\"a\", \"b\"]"]).unwrap();
        assert_eq!(arguments["kinds"], json!(["a", "b"]));
    }

    #[test]
    fn an_object_and_a_list_of_objects_are_json() {
        let arguments = run(&[
            "search",
            "--query",
            "x",
            "--kinds",
            "task",
            "--related-to",
            r#"{"id": 1}"#,
            "--ops",
            r#"[{"op": "a"}]"#,
        ])
        .unwrap();
        assert_eq!(arguments["related_to"], json!({ "id": 1 }));
        assert_eq!(arguments["ops"], json!([{ "op": "a" }]));
    }

    #[test]
    fn a_number_and_a_boolean_are_json_and_a_flag_is_true() {
        let arguments = run(&[
            "search",
            "--query",
            "x",
            "--kinds",
            "task",
            "--limit",
            "3",
            "--history",
        ])
        .unwrap();
        assert_eq!(arguments["limit"], json!(3));
        assert_eq!(arguments["history"], json!(true));
        let arguments = run(&[
            "search",
            "--query",
            "x",
            "--kinds",
            "task",
            "--history",
            "false",
        ])
        .unwrap();
        assert_eq!(arguments["history"], json!(false));
    }

    #[test]
    fn a_schema_with_a_text_or_a_list_follows_the_comma() {
        let arguments = run(&[
            "search", "--query", "x", "--kinds", "task", "--status", "active",
        ])
        .unwrap();
        assert_eq!(arguments["status"], json!("active"));
        let arguments = run(&[
            "search", "--query", "x", "--kinds", "task", "--status", "a,b",
        ])
        .unwrap();
        assert_eq!(arguments["status"], json!(["a", "b"]));
    }

    #[test]
    fn a_property_with_no_type_is_a_text_or_json() {
        let arguments = run(&[
            "search", "--query", "x", "--kinds", "task", "--note", "a text",
        ])
        .unwrap();
        assert_eq!(arguments["note"], json!("a text"));
        let arguments =
            run(&["search", "--query", "x", "--kinds", "task", "--note", "[1]"]).unwrap();
        assert_eq!(arguments["note"], json!([1]));
        let arguments = run(&[
            "search",
            "--query",
            "x",
            "--kinds",
            "task",
            "--note",
            "{\"a\": 1}",
        ])
        .unwrap();
        assert_eq!(arguments["note"], json!({ "a": 1 }));
    }

    #[test]
    fn the_forms_of_the_name_and_of_the_value() {
        let arguments = run(&[
            "search",
            "--query=x",
            "--kinds=task",
            "--related_to={\"id\": 2}",
        ])
        .unwrap();
        assert_eq!(arguments["query"], json!("x"));
        assert_eq!(arguments["related_to"], json!({ "id": 2 }));
        let arguments = run(&["search", "--query", "x", "--kinds-json", "[1]"]).unwrap();
        assert_eq!(arguments["kinds"], json!([1]));
        let arguments = run(&["search", "--query", "x", "--gate=", "--kinds", "task"]).unwrap();
        assert_eq!(arguments["gate"], json!(""));
    }

    /// The command of clap is the one of the tool `tool`.
    fn run_tool(tool: &Value, words: &[&str]) -> Result<Map<String, Value>, String> {
        let command = super::super::tools::tool_command(tool);
        let matches = command
            .try_get_matches_from(words)
            .map_err(|error| error.to_string())?;
        from_matches(&matches, tool)
    }

    /// The tool `update_item`: the subject `id` is an integer.
    fn update_tool() -> Value {
        json!({
            "name": "update_item",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "token": { "type": "string" },
                    "id": { "type": "integer" },
                    "expected_version": { "type": "integer" },
                    "ops": { "type": "array", "items": { "type": "object" } }
                },
                "required": ["token", "id", "expected_version", "ops"]
            }
        })
    }

    /// The tool `create_item`: the property `markdown` is a text.
    fn create_tool() -> Value {
        json!({
            "name": "create_item",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "token": { "type": "string" },
                    "kind": { "type": "string" },
                    "title": { "type": "string" },
                    "markdown": { "type": "string" }
                },
                "required": ["token", "kind", "title"]
            }
        })
    }

    #[test]
    fn the_subject_of_a_tool_without_its_option() {
        let line = [
            "update_item",
            "9",
            "--expected-version",
            "3",
            "--ops",
            r#"[{"op": "set_title", "title": "T"}]"#,
        ];
        let arguments = run_tool(&update_tool(), &line).unwrap();
        assert_eq!(
            Value::Object(arguments.clone()),
            json!({
                "id": 9,
                "expected_version": 3,
                "ops": [{ "op": "set_title", "title": "T" }]
            })
        );
        // The option gives the same arguments.
        let with_option = [
            "update_item",
            "--id",
            "9",
            "--expected-version",
            "3",
            "--ops",
            r#"[{"op": "set_title", "title": "T"}]"#,
        ];
        assert_eq!(run_tool(&update_tool(), &with_option).unwrap(), arguments);
    }

    #[test]
    fn a_value_of_markdown_that_starts_with_at_is_a_file() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("page.md");
        std::fs::write(&path, "# Title\n\nThe page.\n").expect("the file of the page");
        let path = path.to_str().expect("a path in UTF-8");
        let arguments = |markdown: &str| {
            run_tool(
                &create_tool(),
                &[
                    "create_item",
                    "--kind",
                    "memory",
                    "--title",
                    "T",
                    "--markdown",
                    markdown,
                ],
            )
        };
        // The file, then the value itself.
        assert_eq!(
            arguments(&format!("@{path}")).unwrap()["markdown"],
            "# Title\n\nThe page.\n"
        );
        assert_eq!(
            arguments("The page itself.").unwrap()["markdown"],
            "The page itself."
        );
        // A file that is not there: the error names the argument, the tool and the file.
        let error = arguments("@no-such-file.md").unwrap_err();
        assert!(
            error.starts_with(
                "the argument `--markdown` of `create_item`: cannot read `no-such-file.md`: "
            ),
            "{error}"
        );
        // The hidden form `-json` is JSON: it does not read a file.
        let arguments = run_tool(
            &create_tool(),
            &[
                "create_item",
                "--kind",
                "memory",
                "--title",
                "T",
                "--markdown-json",
                "\"@x\"",
            ],
        )
        .unwrap();
        assert_eq!(arguments["markdown"], "@x");
    }

    #[test]
    fn the_token_is_not_an_argument_of_the_tool() {
        let arguments = run(&["search", "--query", "x", "--kinds", "task"]).unwrap();
        assert!(!arguments.contains_key("token"));
    }

    #[test]
    fn the_errors_of_a_value_name_the_tool_and_the_argument() {
        let error = run(&[
            "search", "--query", "x", "--kinds", "task", "--limit", "many",
        ])
        .unwrap_err();
        assert!(
            error.starts_with("the argument `--limit` of `search`: `many` is not an integer:"),
            "{error}"
        );
        let error = run(&[
            "search",
            "--query",
            "x",
            "--kinds",
            "task",
            "--related-to",
            "{",
        ])
        .unwrap_err();
        assert!(
            error.starts_with("the argument `--related-to` of `search`: `{` is not JSON:"),
            "{error}"
        );
        let error = run(&["search", "--query", "x", "--kinds-json", "task"]).unwrap_err();
        assert!(
            error.starts_with("the argument `--kinds-json` of `search`: `task` is not JSON:"),
            "{error}"
        );
    }

    #[test]
    fn clap_refuses_the_command_lines_that_have_no_sense() {
        // A necessary argument that is absent, an unknown argument, and the 2 forms of one
        // property together.
        for words in [
            vec!["search", "--query", "x"],
            vec![
                "search", "--query", "x", "--kinds", "task", "--kind", "task",
            ],
            vec![
                "search",
                "--query",
                "x",
                "--kinds",
                "task",
                "--kinds-json",
                "[1]",
            ],
        ] {
            let error = run(&words).unwrap_err();
            assert!(error.contains("error:"), "{words:?}: {error}");
        }
    }
}
