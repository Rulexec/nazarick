//! The command of clap of the tools. [`command`] builds it from the schemas that the daemon
//! gives to `tools/list`: the 4 options of `cli`, then one subcommand per tool, with one
//! argument per property of its schema. Thus the help of `cli` lists the tools, and the
//! help of a tool lists its arguments, in the form of the help of clap.
//!
//! clap reads the command line only. The values keep the form of the terminal: [`super::args`]
//! changes each one into the value of the tool, from the same schema.

use clap::{Arg, Args, Command};
use serde_json::{Map, Value};

use super::CliFlags;

/// The name of the command in the lines "Usage" of clap.
const BIN_NAME: &str = "nazarick cli";

/// The description of the command `cli`: the same as in the help of the binary.
const ABOUT: &str = "Run the tools of MCP from a command line";

/// The command of the second step: the 4 options of `cli` and the subcommand of each tool.
/// clap adds its subcommand `help`: `nazarick cli help <tool>` prints the help of the tool.
/// `note` is a text after the options.
pub(crate) fn command(tools: &[Value], note: Option<&str>) -> Command {
    let mut command = CliFlags::augment_args(Command::new("cli"))
        .about(ABOUT)
        .bin_name(BIN_NAME)
        .subcommand_required(false);
    if let Some(note) = note {
        command = command.after_help(note.to_string());
    }
    for tool in tools {
        command = command.subcommand(tool_command(tool));
    }
    command
}

/// `true` when the tool needs the token of an identity: its schema has `token` in `required`.
/// The daemon has `token` in `required` on each tool of a write only. On a tool of a read
/// (`describe`, `search`, `ask`, `list_items`, `get_item` and `graph`) the token is optional:
/// a call with no token is a read without an identity.
pub(crate) fn needs_token(tool: &Value) -> bool {
    tool["inputSchema"]["required"]
        .as_array()
        .is_some_and(|required| required.iter().any(|key| key == "token"))
}

/// The help of `cli`, as clap prints it for `--help`.
pub(crate) fn help(tools: &[Value], note: Option<&str>) -> clap::Error {
    // clap stops at `--help` with its error of the help: the text is on stdout.
    command(tools, note)
        .try_get_matches_from([BIN_NAME, "--help"])
        .expect_err("`--help` prints the help")
}

/// The subcommand of one tool: one argument per property of its schema, without `token`./// The description of the tool has its lines cut in the source: the short description in the
/// list is its first sentence, and the long help (`--help`) is the full text.
pub(crate) fn tool_command(tool: &Value) -> Command {
    let name = tool["name"].as_str().unwrap_or_default().to_string();
    let description = one_line(tool["description"].as_str().unwrap_or_default());
    let mut command = Command::new(&name)
        .about(first_sentence(&description))
        .long_about(description);
    let schema = &tool["inputSchema"];
    let required: Vec<&str> = schema["required"]
        .as_array()
        .map(|keys| keys.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let positional = positional(tool);
    let mut necessary_keys = Vec::new();
    for (key, property) in properties(tool) {
        if key == "token" {
            // The token comes from `--token` or from the file of `--token-file`.
            continue;
        }
        let necessary = required.contains(&key.as_str());
        if necessary {
            necessary_keys.push(key.clone());
        }
        let is_subject = positional == Some(key.as_str());
        command = command
            .arg(argument(key, property, necessary, is_subject))
            .arg(json_argument(key, necessary, is_subject));
        if is_subject {
            command = command.arg(subject(key, property));
        }
    }
    command.override_usage(usage(&name, positional, &necessary_keys))
}

/// The property that is also a positional argument: the subject of the tool. It is the
/// necessary property that has the name `item` or `id` (today `item` of `get_item` and
/// `graph`, and `id` of `update_item`, `delete_item` and `undelete_item`). Thus
/// `nazarick cli get_item 7` and `nazarick cli get_item --item 7` are the same command line.
///
/// clap refuses one argument that is a positional argument and an option. Thus the subject
/// has two arguments with a link: the option, and [`subject`]. The option is necessary when
/// the positional argument and the form `-json` are absent, and the forms are in conflict.
/// [`super::args`] reads the value of the one that is there.
fn positional(tool: &Value) -> Option<&str> {
    let required = tool["inputSchema"]["required"].as_array()?;
    properties(tool).into_iter().find_map(|(key, _)| {
        let is_subject = (key == "item" || key == "id")
            && required.iter().any(|name| name.as_str() == Some(key));
        is_subject.then_some(key.as_str())
    })
}

/// The line "Usage" of a tool: the name of the command, `[OPTIONS]`, the subject of the tool,
/// then each necessary argument. The line of clap has `[OPTIONS]` only, because each
/// necessary argument can have its hidden form `-json`: the necessary arguments are not in
/// its line.
fn usage(name: &str, positional: Option<&str>, necessary: &[String]) -> String {
    let mut line = format!("nazarick cli {name} [OPTIONS]");
    if let Some(key) = positional {
        line.push_str(&format!(" <{}>", value_name(key)));
    }
    for key in necessary
        .iter()
        .filter(|key| Some(key.as_str()) != positional)
    {
        line.push_str(&format!(" --{} <{}>", dash(key), value_name(key)));
    }
    line
}

/// The name of a property with hyphens, as on the command line.
fn dash(key: &str) -> String {
    key.replace('_', "-")
}

/// The name of the value of a property in the help: the name with hyphens, in uppercase.
fn value_name(key: &str) -> String {
    dash(key).to_uppercase()
}

/// The name of the hidden form `--name-json` of a property.
fn json_name(key: &str) -> String {
    format!("{}-json", key.replace('_', "-"))
}

/// The properties of the schema of a tool. The list is empty when the schema has none.
pub(crate) fn properties(tool: &Value) -> Vec<(&String, &Value)> {
    tool["inputSchema"]["properties"]
        .as_object()
        .map(Map::iter)
        .into_iter()
        .flatten()
        .collect()
}

/// One argument of a tool: `--name value`. The name has hyphens (`related-to`), and the name
/// of the schema with underscores is a hidden alias. A boolean accepts no value (`--history`
/// is `--history true`). When the property is necessary, the argument is necessary, unless
/// its form `-json` is there, or its positional argument when the property is the subject of
/// the tool (`is_subject`).
fn argument(key: &str, property: &Value, necessary: bool, is_subject: bool) -> Arg {
    let long = dash(key);
    let description = property["description"].as_str().unwrap_or_default();
    let mut help = description.to_string();
    if key == "markdown" {
        help.push_str(" A value that starts with @ is a file. @- is the standard input.");
    }
    let mut argument = Arg::new(key.to_string())
        .long(&long)
        .value_name(value_name(key))
        .value_parser(clap::value_parser!(String))
        // The lines of the description make one text: the help wraps it.
        .help(one_line(&help));
    if long != key {
        argument = argument.alias(key.replace('-', "_"));
    }
    if super::args::types_of(property)
        .iter()
        .any(|kind| kind == "boolean")
    {
        argument = argument.num_args(0..=1).default_missing_value("true");
    }
    if necessary {
        argument = if is_subject {
            argument
                .required_unless_present_any([subject_id(key), json_id(key)])
                .conflicts_with(subject_id(key))
        } else {
            argument.required_unless_present(json_id(key))
        };
    }
    argument
}

/// The positional argument of the subject of a tool: the value without an option. Its id is
/// `<key>-subject`. It is in conflict with the option and with the form `-json`, which are
/// necessary without it.
fn subject(key: &str, property: &Value) -> Arg {
    let description = property["description"].as_str().unwrap_or_default();
    Arg::new(subject_id(key))
        .index(1)
        .value_name(value_name(key))
        .value_parser(clap::value_parser!(String))
        .help(one_line(description))
}

/// The id of the positional argument of the subject `key`.
pub(crate) fn subject_id(key: &str) -> String {
    format!("{key}-subject")
}

/// The hidden argument `--name-json`: the same property, and the value is JSON. When the
/// property is necessary, this form replaces the plain form. Its id is `<key>-json`, with
/// the name of the schema.
fn json_argument(key: &str, necessary: bool, is_subject: bool) -> Arg {
    let id = json_id(key);
    let long = json_name(key);
    let mut argument = Arg::new(id.clone())
        .long(long.clone())
        .value_name(long.to_uppercase())
        .value_parser(clap::value_parser!(String))
        .hide(true)
        .conflicts_with(key.to_string());
    if is_subject {
        argument = argument.conflicts_with(subject_id(key));
    }
    if necessary {
        argument = if is_subject {
            argument.required_unless_present_any([key.to_string(), subject_id(key)])
        } else {
            argument.required_unless_present(key.to_string())
        };
    }
    argument
}

/// The id of the form `-json` of a property.
fn json_id(key: &str) -> String {
    format!("{key}-json")
}

/// The lines of a text as one line, without the spaces at its ends.
fn one_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The message of an error of clap without the names of the forms `-json`. Clap names each
/// necessary argument that is absent, and the hidden form `-json` is necessary too when
/// the plain form is there: its line is noise in the message.
pub(crate) fn message(error: &clap::Error) -> String {
    error
        .to_string()
        .lines()
        .take_while(|line| !line.trim().is_empty())
        // The name of the hidden form is in a line of a list only.
        .filter(|line| !line.starts_with("  --") || !line.contains("-json <"))
        .map(|line| line.strip_prefix("error: ").unwrap_or(line))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The message of an error of clap for an argument that the tool `tool` does not have: the
/// message of clap, then the advice. Each argument of a tool is an option, and a value
/// without an option is correct for the subject of a tool only.
pub(crate) fn unknown_argument_message(error: &clap::Error, tool: &str) -> String {
    format!(
        "{}\nthe tool `{tool}` takes no value without an option. Its arguments: nazarick cli \
         help {tool}",
        message(error)
    )
}

/// The first sentence of a text, without its period: it ends at the first period that is
/// followed by a space, or at the end of the text.
fn first_sentence(text: &str) -> String {
    let end = text
        .char_indices()
        .filter(|(index, character)| *character == '.' && text[*index + 1..].starts_with(' '))
        .map(|(index, _)| index)
        .find(|index| *index > 0);
    let sentence = match end {
        Some(end) => &text[..end],
        None => text,
    };
    sentence.strip_suffix('.').unwrap_or(sentence).to_string()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_short_description_is_the_first_sentence_and_the_long_one_is_the_text() {
        assert_eq!(one_line("  Text\nNext \n\nEnd"), "Text Next End");
        assert_eq!(one_line(""), "");
        assert_eq!(
            first_sentence("Gives the identity of the token: the gate of the agent. Use it."),
            "Gives the identity of the token: the gate of the agent"
        );
        assert_eq!(first_sentence("Lists the gates."), "Lists the gates");
        assert_eq!(
            first_sentence("v1.2 is a version. End"),
            "v1.2 is a version"
        );
        assert_eq!(first_sentence("e.g. this. End"), "e.g");
        assert_eq!(first_sentence(""), "");
        let command = tool_command(&tool());
        assert_eq!(
            command.get_about().map(|text| text.to_string()),
            Some("Searches the items: with a lexical query".to_string())
        );
        assert_eq!(
            command.get_long_about().map(|text| text.to_string()),
            Some("Searches the items: with a lexical query. `query` is the text.".to_string())
        );
        // The lines of the description of an argument make one text.
        let related_to = command
            .get_arguments()
            .find(|argument| argument.get_id() == "related_to")
            .unwrap();
        assert_eq!(
            related_to.get_help().map(|text| text.to_string()),
            Some("The item. More.".to_string())
        );
    }

    #[test]
    fn the_message_of_clap_drops_the_hidden_form() {
        let error = tool_command(&tool())
            .try_get_matches_from(["search", "--query", "x"])
            .unwrap_err();
        assert_eq!(
            message(&error),
            "the following required arguments were not provided:\n  --kinds <KINDS>"
        );
        let error = tool_command(&tool())
            .try_get_matches_from(["search", "--nope"])
            .unwrap_err();
        assert_eq!(message(&error), "unexpected argument '--nope' found");
    }

    /// A tool with a subject: `item` is necessary, and `format` and `markdown` are optional.
    fn subject_tool() -> Value {
        json!({
            "name": "get_item",
            "description": "Reads one item.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "token": { "type": "string" },
                    "item": { "type": "string", "description": "The id or the slug." },
                    "format": { "type": "string" },
                    "markdown": { "type": "string", "description": "The page." }
                },
                "required": ["token", "item"]
            }
        })
    }

    /// The text of the help of one tool.
    fn help_of(tool: &Value) -> String {
        tool_command(tool)
            .try_get_matches_from([tool["name"].as_str().unwrap(), "--help"])
            .unwrap_err()
            .to_string()
    }

    #[test]
    fn the_subject_is_correct_without_its_option_and_with_it() {
        assert_eq!(positional(&tool()), None);
        assert_eq!(positional(&subject_tool()), Some("item"));
        let command = || tool_command(&subject_tool());

        // The value without an option, the option, and the hidden form `-json`.
        let matches = command()
            .try_get_matches_from(["get_item", "7", "--format", "markdown"])
            .unwrap();
        assert_eq!(matches.get_one::<String>("item"), None);
        assert_eq!(matches.get_one::<String>("item-subject").unwrap(), "7");
        let matches = command()
            .try_get_matches_from(["get_item", "--item", "7"])
            .unwrap();
        assert_eq!(matches.get_one::<String>("item").unwrap(), "7");
        assert!(
            matches
                .try_get_one::<String>("item-subject")
                .unwrap()
                .is_none()
        );
        let matches = command()
            .try_get_matches_from(["get_item", "--item-json", "\"7\""])
            .unwrap();
        assert_eq!(matches.get_one::<String>("item-json").unwrap(), "\"7\"");

        // The subject is absent: the error names the option.
        let error = command().try_get_matches_from(["get_item"]).unwrap_err();
        assert_eq!(
            error.kind(),
            clap::error::ErrorKind::MissingRequiredArgument
        );
        assert_eq!(
            message(&error),
            "the following required arguments were not provided:\n  --item <ITEM>"
        );
        // The subject comes twice: the forms are in conflict.
        for line in [
            vec!["get_item", "7", "--item", "8"],
            vec!["get_item", "7", "--item-json", "\"8\""],
            vec!["get_item", "--item", "7", "--item-json", "\"8\""],
        ] {
            let error = command().try_get_matches_from(line.clone()).unwrap_err();
            assert_eq!(
                error.kind(),
                clap::error::ErrorKind::ArgumentConflict,
                "{line:?}"
            );
        }
    }

    #[test]
    fn the_usage_line_has_the_subject_and_the_necessary_arguments() {
        assert_eq!(usage("whoami", None, &[]), "nazarick cli whoami [OPTIONS]");
        assert_eq!(
            usage("get_item", Some("item"), &["item".to_string()]),
            "nazarick cli get_item [OPTIONS] <ITEM>"
        );
        assert_eq!(
            usage(
                "create_item",
                None,
                &["kind".to_string(), "title".to_string()]
            ),
            "nazarick cli create_item [OPTIONS] --kind <KIND> --title <TITLE>"
        );
        assert_eq!(
            usage(
                "update_item",
                Some("id"),
                &[
                    "expected_version".to_string(),
                    "id".to_string(),
                    "ops".to_string()
                ]
            ),
            "nazarick cli update_item [OPTIONS] <ID> --expected-version <EXPECTED-VERSION> \
             --ops <OPS>"
        );
    }

    #[test]
    fn the_help_of_a_tool_has_its_usage_line_and_its_subject() {
        let text = help_of(&subject_tool());
        assert!(
            text.contains(
                "\nUsage: nazarick cli get_item [OPTIONS] <ITEM>\n\nArguments:\n  [ITEM]\n"
            ),
            "{text}"
        );
        // The option stays in the list of the options.
        assert!(text.contains("      --item <ITEM>\n"), "{text}");
        assert!(
            help_of(&tool()).contains(
                "\nUsage: nazarick cli search [OPTIONS] --kinds <KINDS> --query <QUERY>\n"
            ),
            "{}",
            help_of(&tool())
        );
    }

    #[test]
    fn the_message_of_an_unknown_argument_has_the_advice() {
        let error = tool_command(&subject_tool())
            .try_get_matches_from(["get_item", "7", "8"])
            .unwrap_err();
        assert_eq!(error.kind(), clap::error::ErrorKind::UnknownArgument);
        assert_eq!(
            unknown_argument_message(&error, "get_item"),
            "unexpected argument '8' found\n\
             the tool `get_item` takes no value without an option. Its arguments: nazarick \
             cli help get_item"
        );
    }

    #[test]
    fn the_help_of_markdown_gives_the_form_of_the_file() {
        let command = tool_command(&subject_tool());
        let markdown = command
            .get_arguments()
            .find(|argument| argument.get_id() == "markdown")
            .unwrap();
        assert_eq!(
            markdown.get_help().map(|text| text.to_string()),
            Some(
                "The page. A value that starts with @ is a file. @- is the standard input."
                    .to_string()
            )
        );
        // The other arguments have their description only.
        let format = command
            .get_arguments()
            .find(|argument| argument.get_id() == "format")
            .unwrap();
        assert_eq!(
            format.get_help().map(|text| text.to_string()),
            Some(String::new())
        );
    }

    /// The tool `search` of the fake daemon.
    fn tool() -> Value {
        json!({
            "name": "search",
            "description": "Searches the items: with a lexical query.\n`query` is the text.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "token": { "type": "string" },
                    "query": { "type": "string", "description": "The text of the query." },
                    "kinds": { "type": "array", "items": { "type": "string" } },
                    "related_to": { "type": ["object", "null"], "description": "The item.\nMore." },
                    "history": { "type": ["boolean", "null"] }
                },
                "required": ["token", "query", "kinds"]
            }
        })
    }

    #[test]
    fn a_tool_needs_the_token_when_its_schema_has_token_in_required() {
        assert!(needs_token(&tool()));
        let optional = |required: Value| {
            let mut tool = tool();
            tool["inputSchema"]["required"] = required;
            tool
        };
        // A tool of a read: the token is not necessary.
        assert!(!needs_token(&optional(json!(["query", "kinds"]))));
        // A tool with no list `required` at all.
        assert!(!needs_token(&optional(json!(null))));
    }

    #[test]
    fn the_subcommand_has_one_argument_per_property_without_the_token() {
        let command = tool_command(&tool());
        let names: Vec<&str> = command
            .get_arguments()
            .map(|argument| argument.get_id().as_str())
            .collect();
        assert_eq!(
            names,
            [
                "history",
                "history-json",
                "kinds",
                "kinds-json",
                "query",
                "query-json",
                "related_to",
                "related_to-json"
            ]
        );
        let matches = command
            .clone()
            .try_get_matches_from(["search", "--query", "x", "--kinds", "a,b"])
            .unwrap();
        assert_eq!(matches.get_one::<String>("query").unwrap(), "x");
        assert_eq!(matches.get_one::<String>("kinds").unwrap(), "a,b");
        assert_eq!(matches.get_one::<String>("history"), None);
        // The underscore is an alias, a boolean accepts no value, and `=` gives the value.
        let matches = command
            .clone()
            .try_get_matches_from([
                "search",
                "--query=x",
                "--kinds=task",
                "--related_to={\"id\": 1}",
                "--history",
            ])
            .unwrap();
        assert_eq!(
            matches.get_one::<String>("related_to").unwrap(),
            r#"{"id": 1}"#
        );
        assert_eq!(matches.get_one::<String>("history").unwrap(), "true");
        // The variant `-json` replaces a necessary argument, and the 2 together are refused.
        let matches = command
            .clone()
            .try_get_matches_from(["search", "--query", "x", "--kinds-json", "[1]"])
            .unwrap();
        assert_eq!(matches.get_one::<String>("kinds"), None);
        assert_eq!(matches.get_one::<String>("kinds-json").unwrap(), "[1]");
        let error = command
            .clone()
            .try_get_matches_from([
                "search",
                "--query",
                "x",
                "--kinds",
                "a",
                "--kinds-json",
                "[1]",
            ])
            .unwrap_err();
        assert_eq!(error.kind(), clap::error::ErrorKind::ArgumentConflict);
        // A necessary argument that is absent is an error of clap.
        let error = command
            .try_get_matches_from(["search", "--query", "x"])
            .unwrap_err();
        assert_eq!(
            error.kind(),
            clap::error::ErrorKind::MissingRequiredArgument
        );
    }

    #[test]
    fn the_command_of_cli_has_the_options_and_the_subcommands() {
        let tools = [
            tool(),
            json!({ "name": "identity", "description": "Makes the identity." }),
        ];
        let command = command(&tools, None);
        // clap adds its subcommand `help` when the command is built.
        let mut built = command.clone();
        built.build();
        let names: Vec<&str> = built
            .get_subcommands()
            .map(|subcommand| subcommand.get_name())
            .collect();
        assert_eq!(names, ["search", "identity", "help"]);
        assert_eq!(command.get_bin_name(), Some(BIN_NAME));
        assert_eq!(
            command.get_about().map(|text| text.to_string()),
            Some(ABOUT.to_string())
        );
        // The help of clap does not use stderr, and the note is after the help.
        let error = help(&tools, None);
        assert!(!error.use_stderr());
        let text = help(&tools, Some("A note.")).to_string();
        assert!(text.contains("A note."), "{text}");
        // The 4 options, then a tool.
        let matches = command
            .try_get_matches_from([
                "nazarick cli",
                "--url",
                "http://h/mcp",
                "--compact",
                "identity",
            ])
            .unwrap();
        assert_eq!(matches.get_one::<String>("url").unwrap(), "http://h/mcp");
        assert!(matches.get_flag("compact"));
        assert_eq!(matches.subcommand_name(), Some("identity"));
    }
}
